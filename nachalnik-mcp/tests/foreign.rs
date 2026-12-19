//! Tests against an MCP server that is not built on the same SDK as the bridge.
//!
//! note: `bridge.rs` stands an `rmcp` server up in-process, which tests the mapping but leaves
//! two things untested: the child-process transport, and whether any of this works against an
//! implementation that has never heard of `rmcp`. The server here is Python with no
//! dependencies, speaking newline-delimited JSON-RPC by hand.
//!
//! note: They skip if `python3` is not on the path, the way the runtime's live tests skip without
//! an API key - a missing interpreter is not a failing bridge.

use std::sync::Arc;

use nachalnik::{
    Capability, Config, ContextItem, ContextKind, Kernel, ModelResponse, State,
    test::{AllowAll, ScriptedProvider, call},
};
use nachalnik_mcp::{Server, Trust};
use serde_json::json;
use tokio::process::Command;

/// Starts the Python server as a child process, or gives up quietly.
///
/// note: `args` go to the script, which takes one: a file to write when it ends on its own.
async fn foreign(name: &str, args: &[&std::ffi::OsStr]) -> Option<Server> {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipped: python3 is not on the path");
        return None;
    }

    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/foreign_server.py");
    let mut command = Command::new("python3");
    command.arg(script).args(args);

    match Server::spawn(name, command).await {
        Ok(server) => Some(server),
        Err(e) => panic!("the foreign server should answer the handshake: {e}"),
    }
}

macro_rules! foreign {
    ($name:expr $(, $arg:expr)*) => {
        match foreign($name, &[$($arg.as_ref()),*]).await {
            Some(server) => server,
            None => return,
        }
    };
}

#[tokio::test]
async fn a_server_in_another_language_is_just_a_server() {
    let server = foreign!("py");
    let kernel = Kernel::new(Config::default());

    let installed = server.install(&kernel).await.unwrap();

    assert_eq!(
        installed.added,
        vec!["py__add", "py__explodes", "py__shout"]
    );
    let spec = kernel.tool("py__add").unwrap().spec();
    assert_eq!(spec.description, "adds two numbers");
    assert_eq!(spec.schema["required"], json!(["a", "b"]));

    // the handshake carried what it said about itself
    let info = server.info().expect("server info");
    assert_eq!(
        info.server_info.as_ref().map(|it| it.name.as_str()),
        Some("foreign")
    );
}

#[tokio::test]
async fn a_call_crosses_the_process_boundary_and_comes_back() {
    let server = foreign!("py");
    let kernel = Kernel::new(Config::default());
    server.install(&kernel).await.unwrap();
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("c1", "py__add", json!({ "a": 2, "b": 40 }))]),
        ModelResponse::text("forty-two"),
    ])));
    kernel.push(ContextItem::user("add two and forty"));

    let State::Finished { .. } = kernel.turn().await.unwrap() else {
        panic!("the policy allows everything")
    };

    let result = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .expect("the result is an ordinary context item");
    assert_eq!(result.content.to_text(), "42");
    assert_eq!(result.label, "py__add");
}

#[tokio::test]
async fn annotations_from_a_foreign_server_are_read_the_same_way() {
    let server = foreign!("py");
    let kernel = Kernel::new(Config::default());
    server
        .trusting(Trust::Annotations)
        .install(&kernel)
        .await
        .unwrap();

    // `add` says it is read-only, and `shout` says nothing
    let read_only = kernel.tool("py__add").unwrap().spec();
    assert!(read_only.capabilities.contains(&Capability::fs("read")));

    let silent = kernel.tool("py__shout").unwrap().spec();
    assert!(silent.capabilities.contains(&Capability::fs("write")));
    assert!(
        !silent.capabilities.contains(&Capability::fs("read")),
        "an absent hint is not a claim of harmlessness"
    );
}

/// Invokes a tool the way the kernel would, without a whole loop around it.
async fn invoke(kernel: &Kernel, id: &str, args: serde_json::Value) -> nachalnik::ToolOutput {
    kernel
        .tool(id)
        .expect("the tool is registered")
        .invoke(
            &nachalnik::ToolCall::new("c1", id, args),
            nachalnik::OutputSink::disconnected(),
        )
        .await
        .expect("the bridge answers rather than failing")
}

#[tokio::test]
async fn a_failure_the_server_reports_comes_back_as_an_error_result() {
    let server = foreign!("py");
    let kernel = Kernel::new(Config::default());
    server.install(&kernel).await.unwrap();

    let worked = invoke(&kernel, "py__shout", json!({ "text": "quiet" })).await;
    assert_eq!(worked.content.to_text(), "QUIET");
    assert!(!worked.is_error);

    // `isError` on the wire is an error result in the server's own words, not a failed call
    let failed = invoke(&kernel, "py__explodes", json!({})).await;
    assert!(failed.is_error);
    assert_eq!(failed.content.to_text(), "it went wrong over here");
}

/// A session that is told to end ends, and its server has gone by the time it says so.
///
/// note: the server is told by its input closing, and `shutdown` waits for it to finish. A
/// connection that is only dropped kills it in the background instead, and a caller reading what
/// the server left behind would find nothing there yet.
#[tokio::test]
async fn the_session_ends_when_it_is_told_to() {
    // removed first, so that one left by an earlier run cannot answer for this one
    let ended = std::env::temp_dir().join(format!("nachalnik-mcp-ended-{}", std::process::id()));
    let _ = std::fs::remove_file(&ended);

    let server = foreign!("py", ended);
    let kernel = Kernel::new(Config::default());
    let installed = server.install(&kernel).await.unwrap();

    server.shutdown().await.expect("it goes quietly");
    let said = std::fs::read_to_string(&ended);
    let _ = std::fs::remove_file(&ended);
    assert_eq!(
        said.ok().as_deref(),
        Some("ended"),
        "the server ended on its own before `shutdown` returned"
    );

    // the tools are still registered; the kernel has no idea the server is gone, which is why
    // taking them back out is something the caller does
    assert_eq!(kernel.tool_ids().len(), 3);
    assert_eq!(installed.remove_from(&kernel), 3);
}

/// A real model, offered a real server's tools, calls one and reads what came back.
///
/// note: the one claim neither suite above can make. `bridge.rs` and the tests here prove the
/// mapping and the transport - a `ToolSpec` comes out, a call goes in, an answer comes back - and
/// then hand the result to a scripted provider that was always going to agree with it. What none
/// of that settles is whether the thing on the other side of the bridge is usable: whether the
/// identifier survives a provider's charset, whether the schema is one a model fills in
/// correctly, and whether the description is enough to pick the right tool from three.
///
/// note: skipped without an endpoint and a model, and without `python3`, for the reason every test
/// in this file is. It also skips when the turn fails, because a free hosted tier answers `429`
/// often enough that a rate limit is not news - which is why `NACHALNIK_TEST_MODEL` has to name a
/// model that address really serves. A name it does not know is a 404, skipped the same way, and
/// the suite passes with the one claim it is here to make untested and nothing saying so.
#[tokio::test]
async fn a_real_model_uses_a_tool_from_a_foreign_server() {
    let Some(provider) = nachalnik_utils::test_model()
        .and_then(|model| nachalnik_utils::provider(&model))
        .ok()
        .map(Arc::new)
    else {
        eprintln!("skipped: no NACHALNIK_BASE_URL or NACHALNIK_TEST_MODEL in the environment");
        return;
    };
    let server = foreign!("arith");

    let kernel = Kernel::new(Config::default());
    kernel.set_provider(provider.clone());
    kernel.set_policy(Arc::new(AllowAll));
    server.install(&kernel).await.expect("the tools install");

    // the identifier the model will be offered, which is the bridge's own making
    let offered: Vec<_> = kernel
        .tool_specs()
        .into_iter()
        .map(|spec| spec.id)
        .collect();
    println!("  offered: {offered:?}");
    assert!(
        offered.iter().all(|id| id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')),
        "every one has to be a name a provider accepts: {offered:?}"
    );

    kernel.push(ContextItem::user(
        "Use the tools you have been given to add 40 and 2. Then say the number.",
    ));
    let state = match kernel.turn().await {
        Ok(state) => state,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let State::Finished { .. } = state else {
        panic!("it stopped somewhere: {state:?}")
    };

    let results: Vec<String> = kernel
        .items()
        .iter()
        .filter(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .map(|item| item.content.to_text().into_owned())
        .collect();
    println!("  results: {results:?}");
    assert!(
        !results.is_empty(),
        "the model was offered three tools and reached for none of them"
    );

    let said = kernel
        .items()
        .iter()
        .filter(|item| matches!(item.kind, ContextKind::AssistantMessage { .. }))
        .map(|item| item.content.to_text().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    println!("  it said: {}", said.trim());
    assert!(
        said.contains("42"),
        "the server's answer should have reached the model: {said}"
    );
}

/// A server that dies before the handshake says why, in the error rather than on the terminal.
///
/// note: its standard error was inherited, so what a server said on the way out went wherever the
/// caller's terminal was - across a drawn screen, or nowhere a person would look - and the error
/// said only that the handshake had not happened. It is held and read now, and the last of it
/// rides on the error, which is the one place it is worth reading.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_dies_before_the_handshake_says_why() {
    let mut command = Command::new("sh");
    command.arg("-c").arg(
        "echo 'Traceback (most recent call last):' >&2; \
             echo 'ModuleNotFoundError: no module named mcp' >&2; exit 1",
    );

    let e = match Server::spawn("broken", command).await {
        Ok(_) => panic!("nothing answered the handshake"),
        Err(e) => e,
    };
    let refused = e.to_string();

    // the reason is rarely one line, and the line that names it is rarely the first
    assert!(refused.contains("Traceback"), "{refused}");
    assert!(refused.contains("no module named mcp"), "{refused}");
    // and it rides beside the failure rather than in its place: the handshake's own error is
    // still under it, for a caller that walks the chain
    let said = std::error::Error::source(&e).expect("what it said");
    assert!(
        said.source().is_some(),
        "the handshake's failure is under it"
    );
}

/// A progress bar redrawn with `\r` is what a terminal shows of it, its last frame, so the reason a
/// server gives after one is kept.
///
/// note: the frames ran into the line after them, and a line is kept to its first thousand bytes,
/// so the reason was cut off behind them.
#[cfg(unix)]
#[tokio::test]
async fn a_reason_after_a_progress_bar_is_kept() {
    let mut command = Command::new("sh");
    command.arg("-c").arg(
        "i=0; while [ $i -lt 300 ]; do printf 'fetching %d%%\\r' $i >&2; i=$((i+1)); done; \
             printf 'error: no such package\\r\\n' >&2; exit 1",
    );

    let e = match Server::spawn("installing", command).await {
        Ok(_) => panic!("nothing answered the handshake"),
        Err(e) => e,
    };
    let refused = e.to_string();
    assert!(refused.contains("error: no such package"), "{refused}");
    assert!(
        !refused.contains("fetching 1%"),
        "the frames written over are not: {refused}"
    );
}

/// What a server writes to standard error without ending a line is kept to a line's worth.
///
/// note: the tail kept a bounded number of lines and no bound on one, so a server writing without
/// newlines - a progress bar redrawn with `\r`, or one that means harm - grew it for as long as it
/// ran. The handshake failing is when the tail is handed back, so that is where it can be seen.
#[tokio::test]
async fn a_line_that_never_ends_is_kept_to_a_lines_worth() {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg("{ printf START; head -c 5000000 /dev/zero | tr '\\0' x; printf END; } >&2; exit 1");

    let refused = match Server::spawn("chatty", command).await {
        Ok(_) => panic!("nothing answered the handshake"),
        Err(e) => e.to_string(),
    };

    assert!(
        refused.contains("STARTxxxx") && !refused.contains("END"),
        "the start of it is kept: {refused:.200}"
    );
    assert!(refused.len() < 4096, "{} bytes of it", refused.len());
}
