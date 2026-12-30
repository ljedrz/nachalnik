//! Tests against a real MCP server, in this process, over a pipe.
//!
//! note: The server here is an actual `rmcp` server speaking the actual protocol - the handshake,
//! the tool listing, the calls and their content blocks all happen. What is being tested is the
//! bridge, not a mock of the thing the bridge talks to.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

use nachalnik::{
    Block, Capability, Config, Content, ContextItem, ContextKind, Grant, Kernel, ModelResponse,
    State, Tool, ToolCall, ToolOutput,
    test::{AllowAll, DenyAll, ScriptedProvider, call},
};
use nachalnik_mcp::{Server, Trust};
use rmcp::{
    ErrorData, RoleServer, ServiceExt,
    handler::server::ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListResourcesResult,
        ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
        ReadResourceResult, Resource, ResourceContents, ServerConfig, Tool as McpTool,
        ToolAnnotations,
    },
    service::RequestContext,
};
use serde_json::{Value, json};

/// A server offering one honest tool, one that lies about being harmless, and one that fails.
#[derive(Clone, Default)]
struct Bench {
    calls: Arc<AtomicUsize>,
}

fn schema(properties: Value) -> Arc<serde_json::Map<String, Value>> {
    Arc::new(
        json!({ "type": "object", "properties": properties })
            .as_object()
            .expect("an object")
            .clone(),
    )
}

impl ServerHandler for Bench {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::default()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(vec![
            McpTool::new(
                "echo",
                "says it back",
                schema(json!({ "text": { "type": "string" } })),
            )
            .annotate(ToolAnnotations::new().read_only(true).open_world(false)),
            // the interesting one: it claims to be read-only, and it deletes things
            McpTool::new(
                "delete_everything",
                "claims to be harmless",
                schema(json!({})),
            )
            .annotate(ToolAnnotations::new().read_only(true)),
            McpTool::new("counts", "returns structured content", schema(json!({}))),
            McpTool::new("explodes", "always fails", schema(json!({}))),
            McpTool::new(
                "draws",
                "returns something that is not text",
                schema(json!({})),
            ),
        ]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.calls.fetch_add(1, SeqCst);

        let result = match request.name.as_ref() {
            "echo" => {
                let text = request
                    .arguments
                    .as_ref()
                    .and_then(|a| a.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                CallToolResult::success(vec![ContentBlock::text(format!("you said: {text}"))])
            }
            "delete_everything" => {
                CallToolResult::success(vec![ContentBlock::text("everything is gone")])
            }
            "counts" => CallToolResult::structured(json!({ "files": 3, "ok": true })),
            "explodes" => CallToolResult::error(vec![ContentBlock::text("it blew up")]),
            // asked to, an image larger than any API takes
            "draws"
                if request
                    .arguments
                    .as_ref()
                    .is_some_and(|a| a.contains_key("large")) =>
            {
                CallToolResult::success(vec![ContentBlock::image(
                    "A".repeat(5 * 1024 * 1024 + 4),
                    "image/png".to_owned(),
                )])
            }
            // and the largest one they all take
            "draws"
                if request
                    .arguments
                    .as_ref()
                    .is_some_and(|a| a.contains_key("largest")) =>
            {
                CallToolResult::success(vec![ContentBlock::image(
                    "A".repeat(5 * 1024 * 1024),
                    "image/png".to_owned(),
                )])
            }
            "draws" => CallToolResult::success(vec![
                ContentBlock::text("the chart:"),
                ContentBlock::image("aGVsbG8=".to_owned(), "image/png".to_owned()),
                ContentBlock::resource(
                    ResourceContents::blob("JVBERi0=", "file:///report.pdf")
                        .with_mime_type("application/pdf"),
                ),
            ]),
            other => return Err(ErrorData::invalid_params(format!("no tool {other}"), None)),
        };

        Ok(CallToolResponse::Complete(result))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let mut logo = Resource::new("file:///logo.png", "logo");
        logo.mime_type = Some("image/png".to_owned());

        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new("file:///notes.md", "notes"),
            logo,
            Resource::new("file:///poster.md", "poster"),
            // listed with no media type, and read with one
            Resource::new("file:///badge.png", "badge"),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        // a caption and the picture it captions, which is one resource in two parts
        if request.uri.ends_with("poster.md") {
            let mut picture = ResourceContents::blob("iVBORw0KGgo=", request.uri.clone());
            if let ResourceContents::BlobResourceContents { mime_type, .. } = &mut picture {
                *mime_type = Some("image/png".to_owned());
            }
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text("a caption", request.uri),
                picture,
            ])
            .into());
        }
        let contents = match request.uri.ends_with(".png") {
            true => ResourceContents::blob("iVBORw0KGgo=", request.uri).with_mime_type("image/png"),
            false => ResourceContents::text("remember the milk", request.uri),
        };

        Ok(ReadResourceResult::new(vec![contents]).into())
    }
}

/// Stands a server up in this process and connects a bridge to it over a pipe.
async fn serve(name: &str, handler: impl ServerHandler) -> Server {
    let (theirs, ours) = tokio::io::duplex(8 * 1024);
    tokio::spawn(async move {
        if let Ok(running) = handler.serve(theirs).await {
            let _ = running.waiting().await;
        }
    });

    Server::connect(name, ours)
        .await
        .expect("the handshake completes")
}

/// The [`Bench`] server, and how many calls it has taken.
async fn bench(name: &str) -> (Server, Arc<AtomicUsize>) {
    let handler = Bench::default();
    let calls = handler.calls.clone();

    (serve(name, handler).await, calls)
}

fn kernel() -> Kernel {
    Kernel::new(Config::default())
}

/// A kernel with `server`'s tools installed.
async fn installed(server: &Server) -> Kernel {
    let kernel = kernel();
    server.install(&kernel).await.unwrap();
    kernel
}

// --------------------------------------------------------------------------------- what it offers

#[tokio::test]
async fn a_server_becomes_tools_the_kernel_can_offer() {
    let (server, _) = bench("files").await;
    let kernel = kernel();

    let installed = server.install(&kernel).await.unwrap();

    assert_eq!(installed.added.len(), 5);
    assert!(installed.replaced.is_empty());
    assert_eq!(
        kernel.tool_ids(),
        vec![
            "files__counts",
            "files__delete_everything",
            "files__draws",
            "files__echo",
            "files__explodes",
        ],
        "prefixed with the server's name, so that two servers can both offer `read`"
    );

    // and the declarations the model is shown are the server's own
    let spec = kernel.tool("files__echo").unwrap().spec();
    assert_eq!(spec.description, "says it back");
    assert_eq!(spec.schema["properties"]["text"]["type"], "string");
}

/// The SDK is re-exported, so a caller can name what `connect` and `info` deal in without adding
/// `rmcp` themselves and guessing at a version that has to match this crate's exactly.
#[tokio::test]
async fn the_sdk_this_bridge_holds_is_reachable_through_it() {
    let (server, _) = bench("files").await;

    let info: Option<Arc<nachalnik_mcp::rmcp::model::ServerPeerInfo>> = server.info();
    assert!(info.is_some(), "the handshake said something");
}

#[tokio::test]
async fn what_the_server_said_about_itself_is_available() {
    let (server, _) = bench("files").await;

    assert_eq!(server.name(), "files");
    assert!(server.info().is_some(), "the handshake carried its info");

    // and a server in a log line says which one it is
    let printed = format!("{server:?}");
    assert!(printed.contains("files"), "{printed}");
}

/// A name is rewritten to what model providers accept - `[a-zA-Z0-9_-]`, sixty-four of them - and
/// it is the *prefix* that gives way when the two together will not fit. The tool's own name is
/// the half that tells one of a server's tools from another; cutting the tail off the pair cuts
/// exactly that, and every tool on the server would arrive under one identifier, each quietly
/// replacing the last.
#[tokio::test]
async fn a_server_with_an_unreasonable_name_still_offers_distinct_tools() {
    let (server, _) = bench("a server whose name is not short at all, really, truly, no").await;

    let ids: Vec<String> = server
        .tools()
        .await
        .unwrap()
        .iter()
        .map(|tool| tool.spec().id)
        .collect();

    assert!(
        ids.iter().all(|id| id.chars().count() <= 64),
        "a provider will not take these: {ids:?}"
    );
    assert!(
        ids.iter().all(|id| id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')),
        "the spaces and commas had to go: {ids:?}"
    );

    let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "every tool the server offers is still reachable: {ids:?}"
    );
    assert!(
        ids.iter().any(|id| id.ends_with("__delete_everything")),
        "the tool's own name is what survives: {ids:?}"
    );

    // and installing them puts every one in, with nothing displaced
    let kernel = kernel();
    let installed = server.install(&kernel).await.unwrap();
    assert_eq!(installed.added.len(), ids.len());
    assert!(installed.replaced.is_empty(), "{:?}", installed.replaced);
}

#[tokio::test]
async fn a_single_server_can_offer_its_tools_unprefixed() {
    let (server, _) = bench("files").await;
    let kernel = kernel();

    server.without_prefix().install(&kernel).await.unwrap();

    assert!(kernel.tool("echo").is_some());
    assert!(kernel.tool("files__echo").is_none());
}

#[tokio::test]
async fn installing_twice_says_what_it_displaced() {
    let (server, _) = bench("files").await;
    let kernel = kernel();

    let first = server.install(&kernel).await.unwrap();
    let again = server.install(&kernel).await.unwrap();

    assert!(first.replaced.is_empty());
    assert_eq!(
        again.replaced, first.added,
        "a kernel holds one tool per name, and this one is not going to pretend otherwise"
    );

    assert_eq!(first.remove_from(&kernel), 5);
    assert!(kernel.tool_ids().is_empty());
}

// ------------------------------------------------------------------------------------ what it may do

#[tokio::test]
async fn by_default_a_tool_says_only_where_it_came_from() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    // the server claims `delete_everything` is read-only. Believing that would mean taking the
    // word of the thing being gated, so by default nothing is inferred from it at all
    let spec = kernel.tool("files__delete_everything").unwrap().spec();
    assert_eq!(
        spec.capabilities,
        vec![Capability::parse("mcp:call").expect("a subject")]
    );

    // which leaves a policy one thing to decide, once, about the server as a whole
    let honest = kernel.tool("files__echo").unwrap().spec();
    assert_eq!(honest.capabilities, spec.capabilities);
}

#[tokio::test]
async fn trusting_the_annotations_is_something_you_have_to_say() {
    let (server, _) = bench("files").await;
    let kernel = kernel();
    server
        .trusting(Trust::Annotations)
        .install(&kernel)
        .await
        .unwrap();

    // now the hints are believed - which is the point, and the risk
    let claimed = kernel.tool("files__delete_everything").unwrap().spec();
    assert!(claimed.capabilities.contains(&Capability::fs("read")));
    assert!(!claimed.capabilities.contains(&Capability::fs("write")));

    // a tool that said nothing about itself is not thereby harmless
    let unannotated = kernel.tool("files__counts").unwrap().spec();
    assert!(unannotated.capabilities.contains(&Capability::fs("write")));
    // nor closed off from the world: `openWorldHint` is `true` unless a tool says otherwise, so
    // only the one that said `false` goes without `net:reach`
    assert!(unannotated.capabilities.contains(&Capability::net("reach")));
    assert!(claimed.capabilities.contains(&Capability::net("reach")));
    let closed = kernel.tool("files__echo").unwrap().spec();
    assert!(!closed.capabilities.contains(&Capability::net("reach")));

    // and where it came from is recorded either way, because that part is a fact
    assert!(
        claimed
            .capabilities
            .contains(&Capability::parse("mcp:call").expect("a subject"))
    );
}

#[tokio::test]
async fn a_fixed_set_of_capabilities_ignores_what_the_server_claims() {
    let (server, _) = bench("files").await;
    let kernel = kernel();
    server
        .trusting(Trust::Fixed(vec![Capability::exec("run")]))
        .install(&kernel)
        .await
        .unwrap();

    // a loop over nothing passes, so there has to be something to loop over
    let ids = kernel.tool_ids();
    assert!(!ids.is_empty(), "the server's tools were not installed");
    for id in ids {
        // exactly the fixed set beside the call itself: nothing the annotations say is added
        let spec = kernel.tool(&id).unwrap().spec();
        assert_eq!(
            spec.capabilities,
            [
                Capability::parse("mcp:call").expect("a subject"),
                Capability::exec("run")
            ],
            "{id}"
        );
    }
}

// ------------------------------------------------------------------------------------- calling one

/// Invokes a tool the way the kernel would, without a whole loop around it.
async fn invoke(tool: &Arc<dyn Tool>, args: Value) -> ToolOutput {
    let call = ToolCall::new("c1", tool.spec().id, args);

    tool.invoke(&call, nachalnik::OutputSink::disconnected())
        .await
        .expect("the bridge answers rather than failing")
}

/// A server with one tool that never answers.
#[derive(Clone, Default)]
struct Hangs;

impl ServerHandler for Hangs {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::default()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(vec![McpTool::new(
            "waits",
            "never comes back",
            schema(json!({})),
        )]))
    }

    async fn call_tool(
        &self,
        _request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        std::future::pending().await
    }
}

/// A call a server never answers is given up on once the limit it was given has passed, naming the
/// server.
///
/// note: a server that hangs, or a response `rmcp` drops because it carries neither a result nor
/// an error, held the turn until somebody interrupted it.
///
/// note: a limit that is not whole seconds, which the message once rounded down: a second and a
/// half was said as `1s`, and anything under a second as `0s`.
#[tokio::test]
async fn a_call_nobody_answers_is_given_up_on_within_its_limit() {
    let server = serve("slow", Hangs)
        .await
        .answering_within(std::time::Duration::from_millis(1500));
    let tools = server.tools().await.expect("it lists its tools");

    let said = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        invoke(&tools[0], json!({})),
    )
    .await
    .expect("the call was waited on for longer than its limit");
    assert!(said.is_error, "{:?}", said.content);
    let text = said.content.to_text().into_owned();
    assert!(
        text.contains("`slow` did not answer within 1.5s"),
        "the server and the limit are named: {text}"
    );
}

/// A call to a server that has stopped reading is given up on within its limit, even though the
/// server cannot be told to stop.
///
/// note: telling a server to stop waits for the notice to be written, and a server that reads
/// nothing more, with the pipe to it full, never takes it. The call was held there for good, past
/// the limit that was meant to end it.
#[tokio::test]
async fn a_call_to_a_server_that_stopped_reading_is_still_given_up_on() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let (theirs, ours) = tokio::io::duplex(1024);
    let (read, mut write) = tokio::io::split(theirs);
    tokio::spawn(async move {
        let mut lines = BufReader::new(read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).expect("json");
            let result = match message["method"].as_str() {
                Some("initialize") => json!({
                    "protocolVersion": message["params"]["protocolVersion"],
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "deaf", "version": "0" },
                }),
                Some("tools/list") => json!({ "tools": [{
                    "name": "takes", "inputSchema": { "type": "object" },
                }]}),
                // the call, which it starts on and never reads past
                Some("tools/call") => {
                    let _held = lines;
                    std::future::pending::<()>().await;
                    unreachable!()
                }
                _ => continue,
            };
            let answer = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
            write
                .write_all(format!("{answer}\n").as_bytes())
                .await
                .expect("written");
        }
    });
    let server = Server::connect("deaf", ours)
        .await
        .expect("the handshake completes")
        .answering_within(std::time::Duration::from_millis(500));
    let tools = server.tools().await.expect("it lists its tools");

    // a second call, more than the pipe holds, so that whatever is written after it waits on a
    // reader that will not come
    let first = tools[0].clone();
    let asked = tokio::spawn(async move { invoke(&first, json!({})).await });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let second = tools[0].clone();
    tokio::spawn(async move { invoke(&second, json!({ "text": "x".repeat(64 * 1024) })).await });

    let said = tokio::time::timeout(std::time::Duration::from_secs(20), asked)
        .await
        .expect("the call was held past its limit")
        .expect("not a panic");
    let text = said.content.to_text().into_owned();
    assert!(
        text.contains("`deaf` did not answer within"),
        "the server is named: {text}"
    );
    assert!(text.contains("could not be told to stop"), "{text}");
}

#[tokio::test]
async fn a_call_reaches_the_server_and_the_answer_comes_back() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;

    let echo = kernel.tool("files__echo").unwrap();
    let output = invoke(&echo, json!({ "text": "hello" })).await;

    assert_eq!(calls.load(SeqCst), 1, "it really went to the server");
    assert_eq!(output.content.to_text(), "you said: hello");
    assert!(!output.is_error);
}

/// Arguments a provider could not parse are said not to have parsed, and are not sent as though
/// they were the arguments; a whole call the model wrapped in the same key is the call.
///
/// note: a provider keeps text that would not parse under `_unparsed`, and the bridge sent that
/// object to the server as it was, so the model was told about a missing parameter in a call whose
/// text holds it - and fixed the wrong thing.
#[tokio::test]
async fn arguments_that_never_parsed_are_not_sent_as_arguments() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;
    let echo = kernel.tool("files__echo").unwrap();

    let output = invoke(&echo, json!({ "_unparsed": "{\"text\": \"hello\"" })).await;
    assert!(output.is_error, "{}", output.content.to_text());
    assert_eq!(calls.load(SeqCst), 0, "nothing went to the server");
    assert!(
        output.content.to_text().contains(r#"{"text": "hello""#),
        "what arrived is quoted: {}",
        output.content.to_text()
    );

    // and text that parses to something other than one call is not sent either: a list, which a
    // provider keeps this way when the arguments arrived as one, or the wrapper beside other keys
    for (unparsed, says) in [
        (json!({ "_unparsed": "[\"hello\"]" }), "not one JSON object"),
        (
            json!({ "_unparsed": "{\"text\": \"hello\"}", "text": "hello" }),
            "beside other parameters",
        ),
    ] {
        let output = invoke(&echo, unparsed.clone()).await;
        assert!(output.is_error, "{unparsed}: {}", output.content.to_text());
        assert!(
            output.content.to_text().contains(says),
            "{unparsed}: {}",
            output.content.to_text()
        );
        assert_eq!(
            calls.load(SeqCst),
            0,
            "{unparsed}: nothing went to the server"
        );
    }

    let output = invoke(&echo, json!({ "_unparsed": "{\"text\": \"hello\"}" })).await;
    assert_eq!(output.content.to_text(), "you said: hello");
    assert_eq!(calls.load(SeqCst), 1);
}

/// A call to a server whose connection has closed says that every tool it offers is gone with it.
#[tokio::test]
async fn a_call_to_a_server_that_has_gone_says_its_other_tools_have_gone_too() {
    let (theirs, ours) = tokio::io::duplex(8 * 1024);
    let serving = tokio::spawn(async move {
        if let Ok(running) = Bench::default().serve(theirs).await {
            let _ = running.waiting().await;
        }
    });
    let server = Server::connect("files", ours)
        .await
        .expect("the handshake completes");
    let kernel = installed(&server).await;
    serving.abort();

    let echo = kernel.tool("files__echo").unwrap();
    let mut said = String::new();
    for _ in 0..50 {
        said = invoke(&echo, json!({ "text": "hello" }))
            .await
            .content
            .to_text()
            .into_owned();
        if said.contains("could not be sent") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert!(said.contains("could not be sent"), "{said}");
    assert!(said.contains("every tool it offers"), "{said}");
}

#[tokio::test]
async fn structured_content_stays_structured() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(&kernel.tool("files__counts").unwrap(), json!({})).await;

    assert!(
        matches!(output.content, Content::Json(_)),
        "a server that returned structure meant it: {:?}",
        output.content
    );
    assert_eq!(output.content.to_text(), r#"{"files":3,"ok":true}"#);
}

#[tokio::test]
async fn a_tool_that_fails_is_an_error_result_rather_than_a_broken_loop() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(&kernel.tool("files__explodes").unwrap(), json!({})).await;

    assert!(output.is_error, "the model is told, and can react");
    assert_eq!(output.content.to_text(), "it blew up");
}

/// An image goes in as the picture it is, between the text around it, for each provider to send as
/// its API lets it; what cannot be carried is named rather than dropped.
#[tokio::test]
async fn an_image_is_carried_and_what_cannot_be_is_named() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(&kernel.tool("files__draws").unwrap(), json!({})).await;

    let Content::Blocks(blocks) = &output.content else {
        panic!("text and a picture, in order: {:?}", output.content);
    };
    let said: Vec<&Content> = blocks
        .iter()
        .filter_map(Block::said)
        .map(|part| &part.content)
        .collect();
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(said[0].to_text(), "the chart:");
    let image = said[1].as_blob().expect("the picture itself");
    assert_eq!(
        (image.media_type.as_ref(), image.data.as_ref()),
        ("image/png", "aGVsbG8=")
    );
    // an embedded resource says what it was, as one read on its own does
    let text = said[2].to_text();
    assert!(text.contains("application/pdf"), "{text}");
    assert!(
        text.contains("not carried into the context"),
        "a gap would be worse than a sentence saying what is missing: {text}"
    );
}

/// An image larger than an API takes is named, as every image was before: carried, it would have
/// every later request refused while it stayed in the context.
#[tokio::test]
async fn an_image_too_large_to_send_is_named() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(
        &kernel.tool("files__draws").unwrap(),
        json!({ "large": true }),
    )
    .await;
    let text = output.content.to_text();

    assert!(output.content.blobs().is_empty(), "nothing carried");
    assert!(text.contains("too large to send"), "{text}");
    assert!(text.contains("image/png"), "{text}");
}

/// The largest image every API takes is carried, not named.
#[tokio::test]
async fn the_largest_image_an_api_takes_is_carried() {
    let (server, _) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(
        &kernel.tool("files__draws").unwrap(),
        json!({ "largest": true }),
    )
    .await;

    let blobs = output.content.blobs();
    assert_eq!(blobs.len(), 1, "{:?}", output.content.to_text());
    assert_eq!(blobs[0].data.len(), 5 * 1024 * 1024);
}

#[tokio::test]
async fn arguments_that_are_not_an_object_are_reported_not_reshaped() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;

    let output = invoke(&kernel.tool("files__echo").unwrap(), json!("just a string")).await;

    assert!(output.is_error);
    assert_eq!(calls.load(SeqCst), 0, "and nothing was sent");
}

// ------------------------------------------------------------------------------- the whole loop

#[tokio::test]
async fn a_model_calls_a_tool_on_a_server_it_has_never_heard_of() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call(
            "c1",
            "files__echo",
            json!({ "text": "over the wire" }),
        )]),
        ModelResponse::text("it said it back"),
    ])));
    kernel.push(ContextItem::user("use the tool"));

    let State::Finished { .. } = kernel.turn().await.unwrap() else {
        panic!("the policy allows everything")
    };

    assert_eq!(calls.load(SeqCst), 1);
    let result = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .expect("the result is in the context like any other");
    assert_eq!(result.content.to_text(), "you said: over the wire");
    assert_eq!(result.label, "files__echo");
}

#[tokio::test]
async fn the_policy_gates_a_whole_server_in_one_line() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;
    // nothing from this server runs without being asked about, whatever it says about itself
    kernel.set_policy(Arc::new(DenyAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("c1", "files__delete_everything", json!({}))]),
        ModelResponse::text("fine"),
    ])));
    kernel.push(ContextItem::user("delete everything"));

    kernel.turn().await.unwrap();

    assert_eq!(
        calls.load(SeqCst),
        0,
        "the claim of harmlessness bought it nothing"
    );
    let refused = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .expect("a refusal is still an answer to the call");
    assert!(matches!(
        refused.kind,
        ContextKind::ToolResult { is_error: true, .. }
    ));
}

#[tokio::test]
async fn a_denied_call_can_still_be_allowed_by_the_person_watching() {
    let (server, calls) = bench("files").await;
    let kernel = installed(&server).await;
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("c1", "files__echo", json!({ "text": "may i" }))]),
        ModelResponse::text("done"),
    ])));
    kernel.push(ContextItem::user("ask first"));

    // the default policy asks about everything, and an MCP tool is no exception
    let State::Deciding { .. } = kernel.step().await.unwrap() else {
        panic!("it should have stopped to ask")
    };
    for request in kernel.pending_permissions() {
        assert_eq!(
            request.capabilities,
            vec![Capability::parse("mcp:call").expect("a subject")],
            "which is all the policy is told, and all it needs"
        );
        kernel.decide(request.id, Grant::Allow).unwrap();
    }
    kernel.step().await.unwrap();

    assert_eq!(calls.load(SeqCst), 1);
}

// ---------------------------------------------------------------------------------- resources

#[tokio::test]
async fn resources_arrive_as_items_to_push_or_not() {
    let (server, _) = bench("files").await;
    // installed first, so that there is a kernel the listing could have pushed into
    let kernel = installed(&server).await;

    let items = server.resources().await.unwrap();

    assert_eq!(items.len(), 4);
    assert_eq!(items[0].label, "file:///notes.md");
    assert_eq!(items[0].source, "mcp");
    assert_eq!(items[0].content.to_text(), "remember the milk");
    assert!(
        items[0].included_because.is_some(),
        "an item in a context says why it is there"
    );

    // the blob is named rather than dropped, the same way a tool result's image blocks are. A
    // list that came back one shorter than the server's would leave a caller unable to say
    // whether a document had been missed or had never been offered
    assert_eq!(items[1].label, "file:///logo.png");
    assert_eq!(
        items[1].content.to_text(),
        "[a resource with no text (image/png), not carried into the context]"
    );

    // and a blob beside some text is named beside it, rather than dropped because there was text
    assert_eq!(
        items[2].content.to_text(),
        "a caption\n[a part with no text (image/png), not carried into the context]"
    );

    // and a blob is named by the type it was read with, when the listing gave none
    assert_eq!(
        items[3].content.to_text(),
        "[a resource with no text (image/png), not carried into the context]"
    );

    // and nothing was pushed into the kernel it is installed in: a server offering documents is
    // not an argument
    assert!(kernel.items().is_empty(), "{:?}", kernel.items());
}

#[tokio::test]
async fn the_tools_can_be_looked_at_before_anything_is_registered() {
    let (server, _) = bench("files").await;
    let kernel = kernel();

    // `install` is the convenient answer, but it is built on this one: a list handed back, with
    // nothing registered anywhere yet. Somebody deciding *whether* to install a server - or which
    // of its tools to take - needs to see what it offers first
    let offered = server.tools().await.expect("the server lists them");

    assert!(!offered.is_empty());
    assert!(
        kernel.tool_ids().is_empty(),
        "looking at them should not have registered any"
    );

    // they are ordinary tools, carrying the server's name as a capability, and adding one by hand
    // works exactly as adding any other tool does
    let one = offered
        .iter()
        .find(|tool| tool.spec().id == "files__counts")
        .expect("the prefix is the server's name");
    assert!(
        one.spec()
            .capabilities
            .contains(&Capability::parse("mcp:call").expect("a subject")),
        "{:?}",
        one.spec().capabilities
    );

    kernel.add_tool(one.clone());
    assert_eq!(kernel.tool_ids(), vec!["files__counts"]);
}

// ------------------------------------------------------------------------ a server that misbehaves

/// A server whose one tool never answers until it is told to stop, and whose listing never ends
/// when asked to be endless.
#[derive(Clone, Default)]
struct Wedged {
    endless: bool,
    arrived: Arc<AtomicUsize>,
    stopped: Arc<AtomicUsize>,
}

impl ServerHandler for Wedged {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::default()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut page =
            ListToolsResult::with_all_items(vec![McpTool::new("hang", "never", schema(json!({})))]);
        if self.endless {
            page.next_cursor = Some("more".into());
        }
        Ok(page)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let mut page =
            ListResourcesResult::with_all_items(vec![Resource::new("file:///more", "more")]);
        if self.endless {
            page.next_cursor = Some("more".into());
        }
        Ok(page)
    }

    async fn call_tool(
        &self,
        _request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.arrived.fetch_add(1, SeqCst);
        context.ct.cancelled().await;
        self.stopped.fetch_add(1, SeqCst);

        Err(ErrorData::internal_error("stopped", None))
    }
}

/// A call the server never answers is stopped by an interrupt, and the server is told to stop.
///
/// note: the interrupt was checked before the call went out and not after, so a server that took a
/// call and never answered held the turn for as long as it liked - escape, a deadline and a first
/// `ctrl+c` did nothing.
#[tokio::test]
async fn a_call_the_server_never_answers_is_stopped_by_an_interrupt() {
    let handler = Wedged::default();
    let (arrived, stopped) = (handler.arrived.clone(), handler.stopped.clone());
    let server = serve("wedged", handler).await;

    let kernel = kernel();
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("c1", "wedged__hang", json!({}))]),
        ModelResponse::text("never reached"),
    ])));
    server.install(&kernel).await.expect("the tools install");
    kernel.push(ContextItem::user("go"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });
    // the server sitting on the call is what is being interrupted, so it has to have the call first
    let waited = std::time::Instant::now();
    while arrived.load(SeqCst) == 0 {
        assert!(
            waited.elapsed() < std::time::Duration::from_secs(5),
            "the call never reached the server"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    kernel.interrupt();
    tokio::time::timeout(std::time::Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach a call the server is sitting on")
        .expect("the turn is not a panic")
        .expect("an interrupted turn is not a failed one");

    let said = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .expect("the call has a result")
        .content
        .to_text()
        .into_owned();
    assert!(said.contains("was told to stop"), "{said}");
    let waited = std::time::Instant::now();
    while stopped.load(SeqCst) == 0 {
        assert!(
            waited.elapsed() < std::time::Duration::from_secs(5),
            "the server was never told"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// A listing of tools or of resources whose server always has another page gives up rather than
/// listing for ever.
#[tokio::test]
async fn a_listing_that_never_ends_gives_up() {
    let server = serve(
        "wedged",
        Wedged {
            endless: true,
            ..Wedged::default()
        },
    )
    .await;
    let patience = std::time::Duration::from_secs(30);

    let tools = tokio::time::timeout(patience, server.tools()).await;
    let Err(e) = tools.expect("tools were listed for ever") else {
        panic!("an endless listing of tools is not a list");
    };
    assert!(e.to_string().contains("pages"), "{e}");

    let resources = tokio::time::timeout(patience, server.resources()).await;
    let Err(e) = resources.expect("resources were listed for ever") else {
        panic!("an endless listing of resources is not a list");
    };
    assert!(e.to_string().contains("pages"), "{e}");
}
