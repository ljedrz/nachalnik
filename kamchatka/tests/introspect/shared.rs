//! What is true of all four: the handle they reach the kernel through, the wrapper a call's
//! arguments arrive in, and the ceiling on what any of them hands back.

use crate::{agent, answered, answers_from, common, one_turn};
use kamchatka::{tools::Careful, tools::Limits};
use nachalnik::{ContextItem, ModelResponse, OutputSink, test::call};
use serde_json::json;
use std::{collections::BTreeSet, sync::Arc};

#[tokio::test]
async fn the_tools_stop_working_when_the_handle_goes() {
    let (kernel, _provider, anchor) = agent(one_turn(vec![call(
        "c1",
        "context",
        json!({ "action": "look" }),
    )]));

    kernel.push(ContextItem::user("look at yourself"));
    // whoever installed them has gone; the tools are still registered and still answer, and what
    // they answer is why they cannot do anything
    drop(anchor);

    kernel.turn().await.expect("the turn failed");

    assert!(answered(&kernel).contains("this session is over"));
}

/// An answer names only the tools this session actually has.
///
/// note: bought by a live run. `/tools toggle log` took the log away mid-session, and `setup tools`
/// went on ending with "`log` with `kinds: [\"tools.changed\"]` says when it went" - advice naming
/// a tool in the same breath as reporting that the model does not have it. It is the rule a
/// refusal already follows: everything named in an answer is read as something to try, so name
/// only what can be reached.
#[tokio::test]
async fn an_answer_does_not_point_at_a_tool_that_has_been_taken_away() {
    let (kernel, _provider, _anchor) = agent(vec![
        ModelResponse::tool_calls(vec![
            call("c1", "setup", json!({ "action": "tools" })),
            call("c2", "setup", json!({ "action": "permissions" })),
        ]),
        ModelResponse::text("done"),
        ModelResponse::tool_calls(vec![
            call("c3", "setup", json!({ "action": "tools" })),
            call("c4", "setup", json!({ "action": "permissions" })),
        ]),
        ModelResponse::text("done"),
    ]);

    kernel.push(ContextItem::user("what have you got?"));
    kernel.turn().await.expect("the turn failed");

    let with_it = answers_from(&kernel, &["setup"]);
    assert!(with_it[0].contains("tools.changed"), "{}", with_it[0]);
    assert!(with_it[1].contains("permission.decided"), "{}", with_it[1]);

    // the reader of the record goes; the record does not
    kernel.remove_tool("log");
    kernel.push(ContextItem::user("and now?"));
    kernel.turn().await.expect("the second turn failed");

    let without = answers_from(&kernel, &["setup"]);
    for said in &without[2..] {
        assert!(
            !said.contains("`log`"),
            "an answer that names a tool the session does not have is advice nobody can take: \
             {said}"
        );
    }
    // and the rest of the answer is untouched: what is gone is the sentence, not the report
    assert!(
        without[2].contains("tool(s), which is every one"),
        "{}",
        without[2]
    );
    assert!(
        without[3].contains("`ask` is nobody having decided yet"),
        "{}",
        without[3]
    );
}

/// What the other tools say about a tool that has been taken away, and their own descriptions.
///
/// note: `/tools toggle context` takes the one a session reads its own context with, and two
/// places kept naming it. `setup policy` pointed at it for `request`, `restore` and `budget` -
/// except for `search`, which the tool beside it had wrapped - and `setup`'s own description
/// said "`context` is the tool that changes a context", in the tool definitions of every request
/// from then on. `fork ask` named it as where the item numbers come from. All of it is advice
/// for a call the session would be refused for, which is the same failure the sentence in an
/// answer is: everything named is read as something to try.
#[tokio::test]
async fn a_tool_taken_away_is_named_by_no_tool_that_is_still_there() {
    let (kernel, _provider, _anchor) = agent(vec![
        ModelResponse::tool_calls(vec![
            call("c1", "setup", json!({ "action": "policy" })),
            call(
                "c2",
                "fork",
                json!({ "action": "ask", "question": "why?", "without": [99] }),
            ),
        ]),
        ModelResponse::text("done"),
        ModelResponse::tool_calls(vec![
            call("c3", "setup", json!({ "action": "policy" })),
            call(
                "c4",
                "fork",
                json!({ "action": "ask", "question": "why?", "without": [99] }),
            ),
        ]),
        ModelResponse::text("done"),
    ]);
    // a compactor, so the sentence about putting compacted items back is in the answer at all
    kernel.set_compactor(Some(Arc::new(kamchatka::tools::Shedder {
        threshold: 0.8,
        target: 0.6,
    })));

    kernel.push(ContextItem::user("what can I do?"));
    kernel.turn().await.expect("the turn failed");

    let with_it = answers_from(&kernel, &["setup", "fork"]);
    for said in &with_it[0..2] {
        assert!(said.contains("`context`"), "{said}");
    }

    // the tool that changes a context is gone, and the definitions go with it
    kernel.remove_tool("context");
    assert!(
        !kernel
            .tool("setup")
            .expect("still here")
            .spec()
            .description
            .contains("`context`"),
        "a description goes into every request from here on, and it points at a tool the model \
         has just been told it does not have"
    );
    kernel.push(ContextItem::user("and now?"));
    kernel.turn().await.expect("the second turn failed");

    let without = answers_from(&kernel, &["setup", "fork"]);
    for said in &without[2..] {
        assert!(
            !said.contains("`context`"),
            "an answer that names a tool the session does not have is advice nobody can take: \
             {said}"
        );
    }
    // and the rest of each answer is untouched: what is gone is the sentences, not the report
    assert!(without[2].contains("the projector is"), "{}", without[2]);
    assert!(
        without[2].contains("`log` with `kinds: [\"context.compacted\"]`"),
        "a tool that *is* on offer is still named: {}",
        without[2]
    );
    assert!(
        without[3].contains("there is no item 99 to leave out"),
        "and what the refusal was for is still said: {}",
        without[3]
    );
}

/// The `file:` selector's advice names no tool the session does not have.
///
/// note: the one advice string left out of the conversion: it names `fs` and `tool:fs`, so a
/// session that took `fs` away with `/tools toggle fs` was sent to a tool it had just been told
/// it does not have, to spend a request learning so. The selector naming no tool is still named,
/// since `kind:tool_result` is a word `context` prints itself and is true either way.
#[tokio::test]
async fn the_file_selectors_advice_names_no_tool_that_has_been_taken_away() {
    let (kernel, _provider, _anchor) = agent(vec![
        ModelResponse::tool_calls(vec![call(
            "c1",
            "context",
            json!({ "action": "look", "select": "file:src/parser.rs" }),
        )]),
        ModelResponse::text("done"),
        ModelResponse::tool_calls(vec![call(
            "c2",
            "context",
            json!({ "action": "elide", "select": "file:src/parser.rs", "reason": "read it" }),
        )]),
        ModelResponse::text("done"),
    ]);
    // `fs` on offer, so the half of the sentence that names it is in the answer to begin with
    for tool in common::builtin(&common::scratch("file-advice"), false, Limits::default()) {
        if tool.spec().id == "fs" {
            kernel.add_tool(tool);
        }
    }

    kernel.push(ContextItem::user("look for the parser"));
    kernel.turn().await.expect("the first turn failed");

    let with_it = answers_from(&kernel, &["context"]);
    assert!(with_it[0].contains("`tool:fs`"), "{}", with_it[0]);

    // and gone, in the same session, the way `/tools toggle fs` does it
    kernel.remove_tool("fs");
    kernel.push(ContextItem::user("and now?"));
    kernel.turn().await.expect("the second turn failed");

    let without = answers_from(&kernel, &["context"]);
    for said in &without[1..] {
        assert!(
            !said.contains("`fs`"),
            "an answer that names a tool the session does not have is advice nobody can take: \
             {said}"
        );
    }
    // what is left is the part that is true either way
    assert!(
        without[1].contains("`kind:tool_result`"),
        "the selector that names no tool still stands: {}",
        without[1]
    );
    assert!(
        without[1].contains("nothing in your context matches"),
        "and the refusal the advice sits in is untouched: {}",
        without[1]
    );
}

/// A call asks permission for the one thing it does, however its arguments are wrapped.
///
/// note: the regression this is here for. These tools take their arguments inside a `call` object,
/// and `Tool::needs` on `context` was reading the outside of it - so it found no `action`, took
/// the branch meant for a call nobody can place, and declared every subject. A `look` at three
/// items asked the person to allow `context:revise` and `context:state` along with it, and a
/// session allowed to read the context and nothing else could not look at all.
///
/// note: over every tool this program installs rather than over `context`, because the bug was not
/// `context`'s. It was that `needs` and `invoke` read the arguments two different ways, which is
/// available to any tool here and invisible until somebody reads a permission question.
#[tokio::test]
async fn a_call_needs_the_one_subject_it_names_through_the_wrapper() {
    let (kernel, _provider, _anchor) = agent(Vec::new());
    for tool in common::builtin(std::path::Path::new("/w"), false, Limits::default()) {
        kernel.add_tool(tool);
    }

    let wanted = [
        (
            "context",
            json!({ "action": "look", "ids": [14, 15, 17], "whole": true }),
            "context:read",
        ),
        (
            "context",
            json!({ "action": "note", "content": "x", "reason": "y" }),
            "context:note",
        ),
        (
            "context",
            json!({ "action": "exclude", "ids": [3], "reason": "y" }),
            "context:state",
        ),
        (
            "context",
            json!({ "action": "pin", "ids": [3], "reason": "y" }),
            "context:pin",
        ),
        ("fs", json!({ "action": "read", "path": "a.rs" }), "fs:read"),
        ("fs", json!({ "action": "grep", "pattern": "x" }), "fs:read"),
        (
            "fs",
            json!({ "action": "edit", "path": "a.rs", "old": "x", "new": "y" }),
            "fs:write",
        ),
        ("shell", json!({ "action": "run", "cmd": "ls" }), "exec:run"),
        ("log", json!({ "action": "read" }), "log:read"),
        ("setup", json!({ "action": "tools" }), "setup:read"),
        ("fork", json!({ "action": "draft" }), "fork:ask"),
    ];

    for (id, args, subject) in wanted {
        let tool = kernel.tool(id).expect("it is installed");
        for (how, args) in [("wrapped", json!({ "call": args.clone() })), ("flat", args)] {
            let needs = tool.needs(&call("c1", id, args));
            let named: Vec<String> = needs.iter().map(ToString::to_string).collect();
            assert_eq!(
                named,
                [subject],
                "{id} asks for {} subjects on a {how} call that does one thing",
                needs.len()
            );
        }
    }
}

/// Every subject a registered tool declares has a row in the limits table, and nothing else does.
///
/// note: the vocabulary is written out a fourth time in `Limits::new`, and it is the copy nothing
/// held to the others. A tool that grew an operation would declare a subject the table had no row
/// for, and the consequence is quiet in both directions: `for_call` finds nothing and falls back
/// to the kernel's ceiling, and `/limit` cannot list a row it does not have, so the number a
/// person reads is not the number in force.
///
/// note: the table cannot be derived from the tools, because it is handed *to* them - they take it
/// at construction and read it afresh on every call, which is what lets `/limit` land on the next
/// one. So the two lists stay two, and this is what keeps them the same list.
#[tokio::test]
async fn the_limits_table_has_a_row_for_every_subject_a_tool_declares() {
    let (kernel, _provider, _anchor) = agent(Vec::new());
    for tool in common::builtin(std::path::Path::new("/w"), false, Limits::default()) {
        kernel.add_tool(tool);
    }

    let declared: BTreeSet<String> = kernel
        .tool_specs()
        .iter()
        .flat_map(|spec| spec.capabilities.iter().map(ToString::to_string))
        .collect();
    let rows: BTreeSet<String> = Limits::new()
        .all()
        .into_iter()
        .map(|(subject, _)| subject)
        .collect();

    let missing: Vec<&String> = declared.difference(&rows).collect();
    assert!(
        missing.is_empty(),
        "these are declared and have no limit row, so `/limit` cannot see them: {missing:?}"
    );
    let extra: Vec<&String> = rows.difference(&declared).collect();
    assert!(
        extra.is_empty(),
        "these have a limit row and nothing declares them, so `/limit` lists a number that is \
         never consulted: {extra:?}"
    );
}

/// The subjects on the lower limit are the ones whose answer does not grow with the session.
///
/// note: `Limits` holds two numbers - 32,000 bytes for an answer made of what the session holds,
/// 8,000 for one that is a report of a fixed shape - and which tier a subject is in is a claim
/// about how its answer is built. This is that claim, checked: every operation of the three
/// subjects on it, `fs:write`, `context:note` and `context:revise`, against ten items and against a
/// thousand, and none of the answers may move. A `revise` that quoted what it wrote would be a
/// subject that had quietly changed tier, and the first anybody would otherwise know of it is a cut
/// answer in a live session.
///
/// note: the figures are the point of the pairing rather than the absolute sizes, so it asserts
/// both: no answer grows by more than the identifiers in it can (`[3]` becomes `[997]`), and every
/// one is inside the tier with room to spare.
#[tokio::test]
async fn the_answers_on_the_lower_limit_do_not_grow_with_the_session() {
    let dir = common::scratch("bounded-answers");
    std::fs::write(dir.join("w.rs"), "x".repeat(40_000)).expect("a file to act on");

    // `fs:write` by both its operations, `context:note` and `context:revise`
    let calls = |path: &std::path::Path| -> Vec<(&'static str, serde_json::Value)> {
        vec![
            (
                "fs",
                json!({"call": {"action": "write", "path": path.join("w.rs"),
                                   "content": "y".repeat(39_700) + &"z".repeat(300)}}),
            ),
            (
                "fs",
                // note: a run of `old` that occurs once. `y` three hundred times over occurs all
                // through a file of `y`, and the edit refused every time - so what this measured
                // was the refusal
                json!({"call": {"action": "edit", "path": path.join("w.rs"),
                                   "old": "z".repeat(300), "new": "w".repeat(300)}}),
            ),
            (
                "context",
                json!({"call": {"action": "note", "content": "a note",
                                        "reason": "measuring"}}),
            ),
            (
                "context",
                json!({"call": {"action": "revise", "ids": [3],
                                        "content": "q".repeat(30_000), "reason": "measuring"}}),
            ),
        ]
    };

    // one session of each size, answering the same calls
    let mut sizes: Vec<Vec<usize>> = Vec::new();
    for items in [10, 1_000] {
        let (kernel, _provider, _anchor) = agent(Vec::new());
        for tool in common::builtin(&dir, false, Limits::default()) {
            kernel.add_tool(tool);
        }
        for n in 0..items {
            let body = match n % 7 {
                0 => "x".repeat(40_000),
                _ => format!("item number {n}, saying a sentence about what it holds"),
            };
            kernel.push(ContextItem::file(format!("src/file_{n}.rs"), body));
        }

        let mut answers = Vec::new();
        for (n, (tool, args)) in calls(&dir).into_iter().enumerate() {
            let made = call(&format!("m{n}"), tool, args);
            let tool = kernel.tool(tool).expect("a registered tool");
            let out = nachalnik::Tool::invoke(&*tool, &made, nachalnik::OutputSink::disconnected())
                .await
                .expect("the call was answered");
            let said = out.content.to_text();
            assert!(
                !out.is_error,
                "the call has to have worked for its size to mean anything: {said}"
            );
            assert!(
                !said.contains("is required") && !said.contains("no such item"),
                "the call has to have worked for its size to mean anything: {said}"
            );
            answers.push(said.len());
        }
        sizes.push(answers);
    }

    let names = [
        "fs:write (write)",
        "fs:write (edit)",
        "context:note",
        "context:revise",
    ];
    for ((name, small), big) in names.iter().zip(&sizes[0]).zip(&sizes[1]) {
        assert!(
            *big <= small + 256,
            "{name} answers {small} bytes about ten items and {big} about a thousand, so it is \
             not a report of a fixed shape and does not belong on the lower limit"
        );
        assert!(
            *big < 8_000,
            "{name} answers {big} bytes, which the limit it is on would cut"
        );
    }
}

/// A call that puts a file's contents where they do not go is refused in a few lines, which still
/// say what to do about it.
///
/// note: these refusals repeat what the model sent. Whole, that was tens of kilobytes in the
/// context, and where the limit cut it, the advice at the end was lost.
#[tokio::test]
async fn a_refusal_does_not_repeat_a_whole_file() {
    let dir = common::scratch("short-refusals");
    std::fs::write(dir.join("a.txt"), "hello").expect("a file to act on");
    let (kernel, _provider, _anchor) = agent(Vec::new());
    for tool in common::builtin(&dir, true, Limits::default()) {
        kernel.add_tool(tool);
    }

    let text = "a line of code;\n".repeat(3_000);
    let object: serde_json::Value = (0..1_500)
        .map(|n| (format!("node_modules/package-{n}"), json!("1.0.0")))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let mut spread = object.clone();
    spread["cmd"] = json!("ls");

    let calls = [
        (
            "fs",
            json!({"action": "write", "path": "p.json", "content": object}),
            "beside the others",
        ),
        (
            "fs",
            json!({"action": "edit", "path": "a.txt", "old": "h", "new": object}),
            "beside the others",
        ),
        (
            "fs",
            json!({"action": "write", "path": text, "content": "x"}),
            "do not go in `path`",
        ),
        (
            "fs",
            json!({"action": "write", "path": format!("{text}/"), "content": "x"}),
            "do not go in `path`",
        ),
        (
            "fs",
            json!({"action": "edit", "path": text, "old": "x", "new": "y"}),
            "do not go in `path`",
        ),
        (
            "fs",
            json!({"action": "read", "path": text}),
            "do not go in `path`",
        ),
        (
            "fs",
            json!({"action": text, "path": "a.txt"}),
            "it does read",
        ),
        ("fs", object.clone(), "and 1492 more"),
        (
            "fs",
            json!({"action": "write", "path": "a.txt", (text.as_str()): "x"}),
            "It takes `path`",
        ),
        ("shell", json!({"action": text, "cmd": "ls"}), "it does run"),
        ("shell", spread, "It takes `cmd`"),
        ("context", json!({"action": text}), "this tool does"),
        ("log", json!({"action": text}), "this tool does"),
    ];
    for (id, args, advice) in calls {
        for args in [args.clone(), json!({ "call": args })] {
            let made = call("m", id, args);
            let tool = kernel.tool(id).expect("a registered tool");
            let said =
                match nachalnik::Tool::invoke(&*tool, &made, nachalnik::OutputSink::disconnected())
                    .await
                {
                    Ok(out) => {
                        assert!(out.is_error, "{id}: {}", out.content.to_text());
                        out.content.to_text().into_owned()
                    }
                    Err(e) => e.to_string(),
                };
            assert!(said.len() < 2_000, "{id} answered {} bytes", said.len());
            assert!(said.contains(advice), "{id}: {said}");
        }
    }

    // arguments inside `call` and beside it, which is refused by naming the ones beside it
    let mut both = object;
    both["call"] = json!({ "action": "read", "path": "a.txt" });
    let made = call("m", "fs", both);
    let tool = kernel.tool("fs").expect("a registered tool");
    let refused = nachalnik::Tool::malformed(&*tool, &made).expect("it is refused");
    assert!(refused.len() < 2_000, "{} bytes", refused.len());
    assert!(refused.contains("goes inside `call`"), "{refused}");
}

/// `shell` says where its output is cut off, and says the number this session is holding.
///
/// note: it said "long output is cut off at the end", which a model finds the edge of by spending
/// a call on it. The figure is read off the limits table rather than written into the sentence
/// because `/limit exec:run` moves it and a description is built afresh for every request - so a
/// session that raised the limit and a description that still quoted the old one would be this
/// program telling a model something it had itself just made untrue.
#[tokio::test]
async fn the_shell_says_how_much_of_an_answer_it_will_hand_back() {
    let limits = Limits::default();
    let shell = kamchatka::tools::Shell {
        workdir: std::path::PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: false,
        limits: limits.clone(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let said = nachalnik::Tool::spec(&shell).description;
    assert!(said.contains("32000 bytes is cut off"), "{said}");

    // and the sentence follows the table rather than repeating what it said at startup
    limits.set("exec:run", 4_000);
    let said = nachalnik::Tool::spec(&shell).description;
    assert!(said.contains("4000 bytes is cut off"), "{said}");
    assert!(!said.contains("32000"), "{said}");
}

/// Every operation works when its arguments arrive the way the schema asks for them.
///
/// note: the shape nothing was testing. The schema tells a model to put its arguments inside a
/// `call` object; `inner` also accepts them flat, because refusing an unambiguous call costs a
/// turn - and every test in this workspace was written before the wrapper existed, so they took
/// the flat path and the real one was exercised by almost nothing. Three readers had
/// already been found reading the outside of the wrapper by hand.
///
/// note: `invoke` directly rather than through a turn, because what is under test is reading the
/// arguments and not the policy, the projector or the provider. An operation that failed to unwrap
/// answers "`` is not something `fs` does" or "the `path` argument is required" - both errors, so
/// the assertion is simply that nothing came back as one.
#[tokio::test]
async fn every_operation_works_with_its_arguments_inside_the_wrapper() {
    let dir = common::scratch("every-operation-wrapped");
    std::fs::write(dir.join("a.rs"), "fn main() {}\n").expect("a file to act on");

    // the copies' answers, one for each `fork` call below
    let (kernel, _provider, _anchor) = agent(vec![
        nachalnik::ModelResponse::text("a draft"),
        nachalnik::ModelResponse::text("an answer"),
    ]);
    // confined, so a relative path resolves against the directory above rather than
    // against wherever cargo started this process
    for tool in common::builtin(&dir, true, Limits::default()) {
        kernel.add_tool(tool);
    }
    // a file rather than a message, since `revise` rewrites the first and a message the person
    // wrote is not the model's to rewrite
    kernel.push(ContextItem::file("notes.md", "something to act on"));
    kernel.push(ContextItem::user("and a second thing"));
    // and a turn of the model's with reasoning, for `revise_reasoning`
    kernel.push(
        ContextItem::assistant("an answer", vec![])
            .with_reasoning(Some(nachalnik::Content::text("some thinking"))),
    );

    // one call per operation, in an order that leaves the context usable for the next: the reads
    // first, then a note to have something of this tool's own to move, then the moves over it
    let wanted: Vec<(&str, serde_json::Value)> = vec![
        ("fs", json!({ "action": "read", "path": "a.rs" })),
        ("fs", json!({ "action": "glob", "pattern": "*.rs" })),
        ("fs", json!({ "action": "grep", "pattern": "fn" })),
        (
            "fs",
            json!({ "action": "write", "path": "b.rs", "content": "//\n" }),
        ),
        (
            "fs",
            json!({ "action": "edit", "path": "b.rs", "old": "//", "new": "// x" }),
        ),
        ("shell", json!({ "action": "run", "cmd": "echo hello" })),
        ("log", json!({ "action": "read" })),
        ("setup", json!({ "action": "model" })),
        ("setup", json!({ "action": "tools" })),
        ("setup", json!({ "action": "permissions" })),
        ("setup", json!({ "action": "policy" })),
        ("context", json!({ "action": "look" })),
        ("context", json!({ "action": "budget" })),
        ("context", json!({ "action": "request" })),
        ("fork", json!({ "action": "draft" })),
        (
            "fork",
            json!({ "action": "ask", "question": "is it there?" }),
        ),
        (
            "context",
            json!({ "action": "search", "text": "something" }),
        ),
        (
            "context",
            json!({ "action": "note", "content": "a finding", "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "revise", "ids": [1], "content": "changed", "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "revise_reasoning", "ids": [3], "content": "less", "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "elide", "ids": [1], "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "exclude", "ids": [1], "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "pin", "ids": [2], "reason": "why" }),
        ),
        (
            "context",
            json!({ "action": "reset_state", "ids": [2], "reason": "why" }),
        ),
        ("context", json!({ "action": "undo", "reason": "why" })),
    ];

    for (id, args) in wanted {
        let action = args["action"].as_str().expect("each names one").to_owned();
        let tool = kernel.tool(id).expect("it is installed");
        let call = call("c1", id, json!({ "call": args }));
        let out = tool
            .invoke(&call, OutputSink::disconnected())
            .await
            .unwrap_or_else(|e| panic!("`{id}: {action}` did not run at all: {e}"));

        assert!(
            !out.is_error,
            "`{id}: {action}` refused a call in the shape its own schema asks for: {}",
            out.content
        );
    }
}

/// A call none of the four could run is refused by its tool before anybody is asked, and a call it
/// can run is not.
///
/// note: `log` reads its arguments through a query of its own rather than the check the other
/// three share, so it is here beside them rather than left to whichever of them was tested.
#[test]
fn a_call_none_of_them_could_run_is_refused_before_it_is_asked() {
    let (kernel, _provider, _anchor) = agent([]);
    for (tool, wrong, right) in [
        (
            "context",
            json!({ "path": "x" }),
            json!({ "action": "budget" }),
        ),
        (
            "fork",
            json!({ "action": "fly" }),
            json!({ "action": "draft" }),
        ),
        (
            "log",
            json!({ "action": "read", "take": "all" }),
            json!({ "action": "read" }),
        ),
        (
            "setup",
            json!({ "action": "model", "path": "x" }),
            json!({ "action": "model" }),
        ),
    ] {
        let held = kernel.tool(tool).expect("installed");
        assert!(
            held.malformed(&call("c1", tool, wrong.clone())).is_some(),
            "{tool}: {wrong} was not refused"
        );
        assert_eq!(
            held.malformed(&call("c1", tool, right.clone())),
            None,
            "{tool}: {right} was refused"
        );
    }
}
