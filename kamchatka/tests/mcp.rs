//! Somebody else's tools, in a run with nobody watching.
//!
//! note: `--mcp` and `--headless` are each covered elsewhere and had never been run together,
//! which is a gap rather than an omission: the two meet at a question. An MCP tool declares
//! `mcp:<server>` and nothing else, `Careful` asks about whatever nobody has answered for, and a
//! headless run has nobody to ask - so a server's tools are refused by default and `--auto-allow
//! mcp:py` is the whole of how an unattended run is given them. That answer is recorded while the
//! session is being wired, *before* the server has been spawned or said what it offers, which is
//! the ordering worth a test.
//!
//! note: a real child process rather than an in-process fixture, because the untested path is the
//! child: [`kamchatka::mcp::attach`] takes a command line, splits it on whitespace and spawns it.
//! The server is `tests/mcp_server.py`, and these skip when there is no interpreter to run it
//! with - the way the runtime's live tests skip without a key.

use std::sync::Arc;

use kamchatka::{
    app::App,
    headless::Headless,
    tools::Subject,
    wiring::{Setup, Wired},
};
use nachalnik::{
    ContextKind, Grant, ModelResponse, Record,
    test::{ScriptedProvider, call},
};
use nachalnik_providers::OpenAiCompatible;
use serde_json::json;

mod common;

/// `name=command` for the Python server, or `None` when it cannot be run here.
fn spec() -> Option<String> {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipped: python3 is not on the path");
        return None;
    }

    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mcp_server.py");
    // note: a spec is split on whitespace, so a path with a space in it cannot be given as one.
    // That is a limitation of `--mcp` rather than of this test, and working around it here would
    // hide it - a checkout under a directory with a space in the name skips, and says which
    if script.contains(char::is_whitespace) {
        eprintln!("skipped: an `--mcp` spec is split on whitespace, and this path has some in it");
        return None;
    }

    // the name is given rather than derived: taken from the program it would be `python3`, and
    // `python3` is not what anybody would write on a command line
    Some(format!("py=python3 {script}"))
}

macro_rules! spec {
    () => {
        match spec() {
            Some(spec) => spec,
            None => return,
        }
    };
}

/// What one headless run wrote, and the session it left behind.
struct Run {
    app: App,
    names: Vec<String>,
    prose: String,
}

/// Wires a session the way the program does and attaches the server to it, answering these
/// subjects in advance as `--auto-allow` does.
///
/// note: the servers come back rather than being held here, because whoever holds them decides how
/// long the tools work for - which is the one thing about this crate's MCP that a caller can get
/// wrong silently, and the last test below is about getting it wrong.
async fn session(
    spec: String,
    allow: &[&str],
    script: Vec<ModelResponse>,
) -> (Wired, Vec<nachalnik_mcp::Server>) {
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        allow: allow
            .iter()
            .map(|it| Subject::Server((*it).to_owned()))
            .collect(),
        ..Default::default()
    });
    wired
        .app
        .kernel
        .set_provider(Arc::new(ScriptedProvider::new(script)));

    let servers = kamchatka::mcp::attach(&wired.app.kernel, &wired.app.policy, &[spec])
        .await
        .expect("the server did not start");

    (wired, servers)
}

/// A call to a server's tool that never answers is given up on at `--mcp-timeout-seconds`, naming
/// the server.
///
/// note: `hang` sleeps for ten minutes, and the call held the turn until somebody interrupted it -
/// a headless run until its `--max-run-seconds`, if it had one.
#[tokio::test]
async fn a_call_a_server_never_answers_is_given_up_on_at_its_limit() {
    let spec = spec!();
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "py__hang", json!({}))]),
        ModelResponse::text("it did not answer"),
    ];
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        allow: vec![Subject::Server("py".to_owned())],
        ..Default::default()
    });
    wired
        .app
        .kernel
        .set_provider(Arc::new(ScriptedProvider::new(script)));
    let _servers = kamchatka::mcp::attach_within(
        &wired.app.kernel,
        &wired.app.policy,
        &[spec],
        Some(std::time::Duration::from_secs(1)),
    )
    .await
    .expect("the server did not start");

    let run = tokio::time::timeout(std::time::Duration::from_secs(20), driven(wired, "wait\n"))
        .await
        .expect("a call nobody answers held the turn past its limit");
    let told = run.app.kernel.items().iter().any(|item| {
        matches!(item.kind, ContextKind::ToolResult { is_error: true, .. })
            && item
                .content
                .to_text()
                .contains("`py` did not answer within 1s")
    });
    assert!(
        told,
        "the call failed without naming the server and the limit: {}",
        run.prose
    );
}

/// Wires a session to a provider that reaches nothing: these tests are about what the wiring and
/// the servers do, not about an answer.
fn wire(setup: Setup) -> Wired {
    setup
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed")
}

/// Drives one with a line typed into it, and hands back what came out of both ends.
async fn driven(wired: Wired, line: &str) -> Run {
    let Wired {
        mut app,
        mut events,
        mut finished,
    } = wired;

    let (mut records, mut prose) = (Vec::new(), Vec::new());
    Headless::new(Grant::Deny, &mut records, &mut prose)
        .run(&mut app, &mut events, &mut finished, line.as_bytes())
        .await
        .expect("the run failed");

    Run {
        app,
        names: String::from_utf8(records)
            .expect("the records are text")
            .lines()
            .map(|line| {
                serde_json::from_str::<Record>(line)
                    .expect("every line is a record")
                    .event
                    .name()
                    .to_owned()
            })
            .collect(),
        prose: String::from_utf8(prose).expect("the prose is text"),
    }
}

/// A server's tool runs in a session nobody is watching, because somebody said so in advance.
#[tokio::test]
async fn an_answer_given_in_advance_covers_a_tool_that_did_not_exist_yet() {
    let spec = spec!();
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "py__add", json!({ "a": 2, "b": 40 }))]),
        ModelResponse::text("forty-two"),
    ];
    let (wired, _servers) = session(spec, &["py"], script).await;
    let run = driven(wired, "add two and forty\n").await;

    assert!(run.names.contains(&"tool.finished".to_owned()));
    assert!(run.prose.contains("forty-two"), "{}", run.prose);
    // the call crossed a process boundary and the answer came back into the context
    let answered = run
        .app
        .kernel
        .items()
        .iter()
        .any(|item| item.content.to_text() == "42");
    assert!(answered, "the tool's output is not in the context");
    // and it was never a question: the verdict was recorded against the `py` server while the session was
    // being wired, and the tool that carries that capability arrived afterwards. A question here
    // is refused, `driven` answering every one `deny`, in the policy's words
    assert!(
        !run.prose.contains("nobody is here to answer"),
        "it was asked after all: {}",
        run.prose
    );
}

/// A server's picture reaches the model whole, and only the text beside it is cut.
///
/// note: a screenshot is megabytes of base64, and measured with its text against the 32,000 bytes
/// a server's tool is cut at, it was replaced by a sentence naming it: the model never saw the
/// picture it asked for.
#[tokio::test]
async fn a_servers_picture_reaches_the_model_whole() {
    let spec = spec!();
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "py__screenshot", json!({}))]),
        ModelResponse::text("a picture"),
    ];
    let (wired, _servers) = session(format!("{spec} --pictures"), &["py"], script).await;
    let run = driven(wired, "take a screenshot\n").await;

    let results: Vec<_> = run
        .app
        .kernel
        .items()
        .into_iter()
        .filter(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .collect();
    let shown = results
        .iter()
        .find(|item| item.is_projected())
        .expect("a result the model is shown");
    let pictures = shown.content.blobs();
    assert_eq!(pictures.len(), 1, "{}", shown.content.to_text());
    assert_eq!(pictures[0].byte_len(), 100_011, "the picture, whole");
    assert!(
        shown
            .content
            .to_text()
            .contains("bytes truncated by an output limit"),
        "the text beside it is cut: {}",
        shown.content.to_text()
    );
    // and the whole of it is kept, as for any output that was cut: the text uncut, beside the
    // same picture
    let kept = results
        .iter()
        .find(|item| !item.is_projected())
        .expect("the whole output is not kept");
    assert!(
        !kept
            .content
            .to_text()
            .contains("bytes truncated by an output limit"),
        "the kept copy is cut too: {}",
        kept.content.to_text()
    );
    assert!(
        kept.content.to_text().len() > shown.content.to_text().len(),
        "the kept copy is no longer than the one shown"
    );
    let pictures = kept.content.blobs();
    assert_eq!(pictures.len(), 1, "{}", kept.content.to_text());
    assert_eq!(pictures[0].byte_len(), 100_011, "the picture, whole");
}

/// `setup tools` says what cuts a server's tool short, which is the kernel's own ceiling.
///
/// note: the limits table is keyed by subject and a tool from a server declares none of those
/// subjects, so the sentence was built from an empty list: a session offering nothing but foreign
/// tools read `Nothing here cuts an answer short` while the kernel cut every one of them at
/// 32,000 bytes. A model told nothing is cut has no reason to ask for less.
#[tokio::test]
async fn setup_tools_says_what_cuts_a_tool_that_has_no_row_of_its_own() {
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "setup", json!({ "action": "tools" }))]),
        ModelResponse::text("read it"),
    ];
    // `setup` and a server's tools, and nothing else: the point is a list whose limits are not in
    // that table at all
    let wired = wire(Setup {
        tools: Some(vec!["setup".to_owned()]),
        compact: None,
        allow: vec![Subject::parse("setup"), Subject::Server("py".to_owned())],
        ..Default::default()
    });
    wired
        .app
        .kernel
        .set_provider(Arc::new(ScriptedProvider::new(script)));
    let _servers = kamchatka::mcp::attach(&wired.app.kernel, &wired.app.policy, &[spec!()])
        .await
        .expect("the server did not start");

    let run = driven(wired, "what are you offered?\n").await;

    let said = run
        .app
        .kernel
        .items()
        .iter()
        .find(|item| {
            item.content
                .to_text()
                .contains("tool(s), which is every one")
        })
        .map(|item| item.content.to_text().into_owned())
        .expect("`setup tools` answered");

    assert!(
        !said.contains("Nothing here cuts an answer short"),
        "the kernel cuts these at its own ceiling: {said}"
    );
    assert!(
        said.contains("A tool with no row of its own - one from a server - is cut at"),
        "and the answer says so: {said}"
    );
}

/// Without that answer it is a question, and a question here is a refusal.
///
/// note: this is what gives the test above its teeth. A run in which the tool is allowed and a run
/// in which nothing ever asks look the same from the outside, and the difference is whether
/// the `py` server is a subject at all - so the counterfactual is the assertion. It is also the
/// behaviour: a server named on a command line is not thereby trusted to run.
#[tokio::test]
async fn a_servers_tool_is_refused_when_nobody_has_answered_for_it() {
    let spec = spec!();
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "py__add", json!({ "a": 2, "b": 40 }))]),
        ModelResponse::text("told it was refused"),
    ];
    let (wired, _servers) = session(spec, &[], script).await;
    let run = driven(wired, "add two and forty\n").await;

    assert!(run.names.contains(&"permission.decided".to_owned()));
    assert!(!run.names.contains(&"tool.started".to_owned()));
    assert!(
        run.prose
            .contains("asked about by the rule for the `py` server, and nobody is here to answer"),
        "{}",
        run.prose
    );
}

/// A server let go of takes its answers with it, and the run ends anyway.
///
/// note: `attach` hands back servers that have to be held, which is written in its documentation
/// twice and was checked nowhere: `main` keeps them in a `_servers` binding, and the whole of what
/// stops an embedder writing `let _ =` is that sentence. The tools stay in the registry either way
/// - that is why this cannot be seen by asking what is offered - so what a dropped server costs is
/// every call from then on.
///
/// note: what is actually being pinned is that it *fails*. An unattended run has nobody to notice
/// a call that never comes back, and a dead child process is the shape that could hang one, so the
/// timeout here is the assertion and the rest is reporting what the failure looks like.
#[tokio::test]
async fn a_dropped_server_fails_its_calls_instead_of_hanging() {
    let spec = spec!();
    let script = vec![
        ModelResponse::tool_calls(vec![call("c1", "py__add", json!({ "a": 2, "b": 40 }))]),
        ModelResponse::text("it did not answer"),
    ];
    let (wired, servers) = session(spec, &["py"], script).await;
    assert!(wired.app.kernel.tool("py__add").is_some());
    drop(servers);

    let run = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        driven(wired, "add two and forty\n"),
    )
    .await
    .expect("a call to a server that is gone never came back");

    assert!(run.names.contains(&"tool.finished".to_owned()));
    // and the model is told what went wrong, in the result of the call it made, rather than being
    // handed an empty answer to carry on from
    // the bridge's own sentence rather than the transport's. Which of its two it is depends on how
    // far the server had got in going: a connection already closed refuses the call before it is
    // sent, and one that closes while the call is out never answers it
    let told = run.app.kernel.items().iter().any(|item| {
        let said = item.content.to_text();
        matches!(item.kind, ContextKind::ToolResult { is_error: true, .. })
            && (said.contains("the MCP server went away")
                || said.contains("the call could not be sent to the MCP server"))
    });
    assert!(told, "the call failed without saying why: {}", run.prose);
}

/// The program spawns it, offers its tools, and writes that it did - with no screen anywhere.
///
/// note: the two above drive the loop in process, which says nothing about the half a caller
/// meets: `--mcp name=command` as an argument, the spec split into a program and its arguments,
/// and a server spawned after the wiring rather than during it. This one runs the binary, and it
/// needs no model to do it - `/tools` is answered here.
///
/// note: the server is started with `--needs KAMCHATKA_API_KEY`, so it stops before offering
/// anything unless it was handed the program's key. The shell's commands are not handed
/// `endpoint::KEYS`, and SECURITY.md says why a server is: it is a program the person chose, and
/// one that calls an API of its own may read one of these names for its key.
#[test]
fn the_program_offers_a_spawned_servers_tools() {
    let spec = format!("{} --needs KAMCHATKA_API_KEY", spec!());

    let mut child = common::no_model()
        .args(["-m", "nothing-serves-this", "--no-record", "--mcp", &spec])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin is a pipe");
        stdin.write_all(b"/tools\n").expect("the line was not sent");
    }
    let out = child.wait_with_output().expect("the program never ended");

    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("py__add"),
        "the server's tool was not offered: {said}"
    );
    assert!(
        out.status.success(),
        "a session that only listed its tools is not a failure: {said}"
    );

    // and the log says so: `--mcp` is attached after the subscription, so installing the tools is
    // on the stream like everything else rather than a fact only the screen ever knew
    let installed = common::records(&String::from_utf8(out.stdout).expect("the records are text"))
        .into_iter()
        .any(|record| {
            matches!(record.event,
            nachalnik::Event::ToolsChanged { tools } if tools.iter().any(|it| it == "py__add"))
        });
    assert!(installed, "the tools arriving is not on the record stream");
}

/// Two servers under one name are refused, even when their tools would not clash - and the
/// refusal leaves the kernel as it found it.
///
/// note: two `npx` lines with no `name=` are the commonest way to get there: both are named for
/// their program. The name is what `--auto-allow-servers` grants, so letting both in would grant
/// them together.
#[tokio::test]
async fn two_servers_under_one_name_are_refused() {
    let spec = spec!();
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });

    let refused = kamchatka::mcp::attach(
        &wired.app.kernel,
        &wired.app.policy,
        &[format!("{spec} --only hang"), format!("{spec} --only add")],
    )
    .await
    .map(|servers| servers.len());
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("both named `py`") && why.contains("name=command")),
        "{refused:?}"
    );
    let left = wired.app.kernel.tool_ids();
    assert!(left.is_empty(), "{left:?}");
}

/// Servers are started at once, so a run with several waits for the slowest rather than for all
/// of them in turn.
///
/// note: the first `npx -y` of a server can take minutes to download, and each one more was
/// another wait of that length before the session began.
#[tokio::test]
async fn servers_are_started_together_rather_than_in_turn() {
    let spec = spec!();
    let command = spec.trim_start_matches("py=");
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });

    let began = std::time::Instant::now();
    let servers = kamchatka::mcp::attach(
        &wired.app.kernel,
        &wired.app.policy,
        &[
            format!("a={command} --only hang --slow 2"),
            format!("b={command} --only add --slow 2"),
        ],
    )
    .await
    .unwrap();
    let took = began.elapsed();

    assert_eq!(servers.len(), 2);
    assert!(
        took < std::time::Duration::from_millis(3500),
        "two servers that each take two seconds took {took:?}"
    );
}

/// A server named with no command is refused with the spec that named it, so one among several can
/// be found.
#[tokio::test]
async fn a_server_with_no_command_is_refused_by_its_spec() {
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });

    let refused = kamchatka::mcp::attach(&wired.app.kernel, &wired.app.policy, &["empty=".into()])
        .await
        .map(|servers| servers.len());
    assert!(
        refused.as_ref().is_err_and(|why| why.contains("`empty=`")),
        "{refused:?}"
    );
}

/// A server whose tools would take identifiers something else already has is refused, rather
/// than quietly take its place - and the refusal leaves the kernel as it found it.
///
/// note: a server before it that was let in is what would be left behind, its tools registered
/// under a server the `Err` has already dropped.
#[tokio::test]
async fn a_server_whose_tools_would_displace_another_is_refused() {
    let spec = spec!();
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });
    wired
        .app
        .kernel
        .add_tool(Arc::new(nachalnik::test::ConstTool::new("py__add", "")));

    let first = spec.replacen("py=", "first=", 1);
    let refused = kamchatka::mcp::attach(&wired.app.kernel, &wired.app.policy, &[first, spec])
        .await
        .map(|servers| servers.len());
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("py__add") && why.contains("another tool already has")),
        "{refused:?}"
    );
    assert_eq!(wired.app.kernel.tool_ids(), ["py__add"]);
}

/// A name taken already and offered twice as well is named once.
///
/// note: each copy of it was a clash of its own, so the refusal read "offers py__add, py__add",
/// which is a list of one name read as two.
#[tokio::test]
async fn a_name_taken_and_offered_twice_is_named_once() {
    let spec = spec!();
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });
    wired
        .app
        .kernel
        .add_tool(Arc::new(nachalnik::test::ConstTool::new("py__add", "")));

    let refused = kamchatka::mcp::attach(
        &wired.app.kernel,
        &wired.app.policy,
        &[format!("{spec} --twice")],
    )
    .await
    .map(|servers| servers.len());
    let why = refused.expect_err("the name is taken");
    assert!(why.contains("py__add"), "{why}");
    assert!(!why.contains("py__add, py__add"), "{why}");
}

/// A run whose server will not start still writes its session down, ended, as any run that stops
/// does.
///
/// note: recording starts before the servers do, and the refusal returned straight out of the
/// run, so the log it had claimed stayed with no `session.finished` and no snapshot beside it.
#[test]
fn a_run_whose_server_will_not_start_still_records_its_ending() {
    let dir = common::scratch("mcp-gone-recorded");
    let out = common::no_model()
        .args([
            "--headless",
            "-m",
            "nothing",
            "--mcp",
            "gone=/nowhere/server",
            "hello",
        ])
        .env("TMPDIR", &dir)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the binary under test is built");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("could not be started"), "{said}");

    let kept = dir.join("kamchatka");
    let logs: Vec<_> = std::fs::read_dir(&kept)
        .unwrap_or_else(|e| panic!("no record directory ({e}): {said}"))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|it| it == "jsonl"))
        .collect();
    assert_eq!(logs.len(), 1, "{logs:?}");
    let records = common::records(&std::fs::read_to_string(&logs[0]).expect("readable"));
    assert_eq!(
        records.last().map(|record| record.event.name()),
        Some("session.finished"),
        "{said}"
    );
    assert!(
        logs[0].with_extension("json").exists(),
        "and a snapshot beside it"
    );
}

/// A server offering one name twice is refused as that, a program that is not there as one that
/// could not be started, and one that runs without speaking MCP as a handshake it never answered -
/// neither as the fault it is not.
///
/// note: the two arrived as "a name another server's tools already have", with one server running,
/// and "did not answer the handshake" about a program that never ran. The third is the pair both
/// halves arrive as `Error::Connect` for, told apart by what failed underneath.
#[tokio::test]
async fn a_server_is_refused_for_what_actually_went_wrong() {
    let spec = spec!();
    let wired = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });
    let attached = |spec: String| {
        let wired = &wired;
        async move {
            kamchatka::mcp::attach(&wired.app.kernel, &wired.app.policy, &[spec])
                .await
                .map(|servers| servers.len())
        }
    };

    let twice = attached(format!("{spec} --twice")).await;
    assert!(
        twice
            .as_ref()
            .is_err_and(|why| why.contains("more than one tool called py__add")),
        "{twice:?}"
    );
    let missing = attached("gone=/nowhere/server".to_owned()).await;
    assert!(
        missing
            .as_ref()
            .is_err_and(|why| why.contains("could not be started")),
        "{missing:?}"
    );
    // and one that ran without speaking MCP: it was started, and it is the handshake that is
    // missing - told apart by what failed underneath, since both arrive as `Error::Connect`
    let silent = attached("quiet=echo".to_owned()).await;
    assert!(
        silent
            .as_ref()
            .is_err_and(|why| why.contains("did not answer the handshake")),
        "{silent:?}"
    );
}

/// A spec is a command unless what is before the `=` could be a name, and a name it could not be is
/// the half of the line nobody meant to be an instruction.
///
/// note: `env FOO=bar cmd` is the case the guard is written for - `env` and its argument are a
/// command that sets a variable, and read as a name there is nothing to run at all. A `/` in front
/// of the `=` is the same shape with the same consequence. The name is otherwise only visible in
/// the prefix the server's tools carry and in what `--auto-allow-servers` has to be given.
#[tokio::test]
async fn a_spec_is_read_as_a_command_wherever_a_name_could_not_be() {
    let server = spec!();
    let command = server.split_once('=').expect("the spec names its server").1;
    let wired = || {
        wire(Setup {
            tools: Some(Vec::new()),
            compact: None,
            ..Default::default()
        })
    };

    // the case in the note: `env` and its argument are a command, so that is what is run and what
    // the server is called
    let fresh = wired();
    let started = kamchatka::mcp::attach(
        &fresh.app.kernel,
        &fresh.app.policy,
        &[format!("env PYTHONUNBUFFERED=1 {command}")],
    )
    .await
    .unwrap_or_else(|why| panic!("`env PYTHONUNBUFFERED=1 {command}` was not started: {why}"));
    assert_eq!(started[0].name(), "env", "the server was named for `env`");
    let mut offered = fresh.app.kernel.tool_ids();
    offered.sort();
    assert_eq!(offered, ["env__add", "env__hang"]);

    // and a path is a command rather than a name: read as a name, `python3` is left holding the
    // script as an argument, and there is nothing at that to start
    let fresh = wired();
    let pathed = format!("servers/py={command}");
    let refused = kamchatka::mcp::attach(
        &fresh.app.kernel,
        &fresh.app.policy,
        std::slice::from_ref(&pathed),
    )
    .await
    .map(|servers| servers.len());
    assert!(
        refused
            .as_ref()
            .is_err_and(|why| why.contains("could not be started")),
        "a path was read as a name: {pathed} was {refused:?}"
    );
}

/// A restart holds the servers already running to the same rule: one whose tools would take
/// another's identifiers is left out and said, rather than let displace them.
///
/// note: two servers that were each let in on their own are the plainest way to get a clash
/// into a restart. What it stands for is a server whose list changed since the run began, which
/// `attach` never saw.
#[tokio::test]
async fn a_restart_leaves_out_a_server_whose_tools_would_displace_another() {
    let spec = spec!();
    let (_, mut servers) = session(spec.clone(), &[], Vec::new()).await;
    let (_, more) = session(spec, &[], Vec::new()).await;
    servers.extend(more);

    let fresh = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });
    let left_out = kamchatka::mcp::reinstall(&fresh.app.kernel, &fresh.app.policy, &servers).await;

    assert_eq!(left_out.len(), 1, "{left_out:?}");
    assert!(left_out[0].contains("py__add"), "{left_out:?}");
    let mut offered = fresh.app.kernel.tool_ids();
    offered.sort();
    assert_eq!(offered, ["py__add", "py__hang"]);
}

/// A restart says a server offering one name twice offers it twice, as a start does.
///
/// note: it said every clash was a name another tool already had, and a server whose list came
/// back with one name twice was told it collided with a tool nothing else offered.
#[tokio::test]
async fn a_restart_says_a_server_offering_a_name_twice_offers_it_twice() {
    let spec = spec!();
    let (_, line) = spec.split_once('=').expect("the spec names its server");
    let mut words = line.split_whitespace();
    let mut command = tokio::process::Command::new(words.next().expect("a program"));
    command.args(words).arg("--twice");
    let server = nachalnik_mcp::Server::spawn("py", command)
        .await
        .expect("the server starts");

    let fresh = wire(Setup {
        tools: Some(Vec::new()),
        compact: None,
        ..Default::default()
    });
    let left_out = kamchatka::mcp::reinstall(&fresh.app.kernel, &fresh.app.policy, &[server]).await;

    assert_eq!(left_out.len(), 1, "{left_out:?}");
    assert!(
        left_out[0].contains("more than one tool called py__add"),
        "{left_out:?}"
    );
}

/// The line that says the old session ended is the first thing the new one says.
///
/// note: a restart hands the new session two things: where the old one went, and what the servers
/// still running could not offer it. Both go into that conversation, and a server that has
/// stopped in between answers nothing - so when the reinstalling is said first, `py would not
/// list its tools again` is the first line of a fresh session, and it is about the old one.
#[test]
fn a_restart_says_the_old_session_ended_before_it_says_what_a_server_could_not() {
    let spec = match spec() {
        Some(spec) => spec,
        None => return,
    };

    let mut child = common::no_model()
        .args([
            "--headless",
            "--no-record",
            "-m",
            "nothing-serves-this",
            "--mcp",
            &format!("{spec} --die-after-first"),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin is a pipe");
        stdin
            .write_all(b"/restart\n/quit\n")
            .expect("the lines were not sent");
    }
    let out = child.wait_with_output().expect("the program never ended");

    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "the restart failed: {said}");
    let (first, _) = said
        .split_once("would not list its tools again")
        .unwrap_or_else(|| panic!("the server was not asked for its tools again: {said}"));
    assert!(
        first.contains("ended, and was not written"),
        "the first thing the new session says is about a server, not about the old session: {said}"
    );
}
