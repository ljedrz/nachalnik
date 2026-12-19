//! Driving the loop from the keyboard: stepping, the tools on offer, and the next request.
//!
//! note: the seam between a key press and a `Kernel::step`. What is checked is that the screen's
//! account of the loop is the loop's - that stepping stops where a turn would walk through, that
//! a turn out of requests says so rather than looking finished, and that what the screen shows of
//! the next request is what would go out.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kamchatka::{app::Tab, tools::Limits};
use nachalnik::{
    Block, Capability, Config, Content, ContextItem, ContextState, Event, ModelInfo, ModelResponse,
    StopReason,
    test::{ConstTool, call},
};
use ratatui::style::{Color, Modifier};
use serde_json::json;

use crate::harness::Harness;

#[tokio::test]
async fn what_a_tool_wants_to_write_is_shown_as_the_lines_it_would_write() {
    let mut harness = Harness::new([ModelResponse::tool_calls(vec![call(
        "c1",
        "scribble",
        json!({ "path": "greet.py", "content": "def main():\n    print(\"hi\")\n" }),
    )])]);
    harness.app.kernel.add_tool(Arc::new(
        ConstTool::new("scribble", "done").with_capabilities([Capability::fs("write")]),
    ));

    harness.send("write something").await;
    harness.settle().await;

    // this is the moment somebody decides, so the argument they have to read is put back into
    // the lines it is, rather than left as `\n` in the middle of a JSON string. The one-line
    // summary in the transcript is still a one-line summary, which is why this looks at how the
    // *question* renders rather than at the whole screen
    let screen = harness.screen();
    assert!(screen.contains("  def main():"), "{screen}");
    assert!(screen.contains("      print(\"hi\")"), "{screen}");
    assert!(
        screen.contains("path: greet.py"),
        "a short argument should read as a plain line, not as JSON: {screen}"
    );
    // and nothing is hidden by making it readable
    assert!(screen.contains("the exact JSON"), "{screen}");
}

#[tokio::test]
async fn several_repairs_at_once_are_one_line_rather_than_a_wall_of_them() {
    let mut harness = Harness::new([]);

    // one compaction pass can orphan a handful of calls, and a notice each would push the answer
    // off the screen to say one thing
    harness.app.on_event(Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs: vec![
            "dropped the call `a`".to_owned(),
            "dropped the call `b`".to_owned(),
            "dropped the call `c`".to_owned(),
        ],
    });

    let screen = harness.screen();
    assert_eq!(screen.matches("dropped the call").count(), 0, "{screen}");
    assert!(screen.contains("repaired in 3 places"), "{screen}");
    // a command rather than a key, because this line reaches a headless run too and there is no
    // keyboard there; `/request` opens the same page `ctrl+p` does
    assert!(screen.contains("`/request` says where"), "{screen}");
}

/// A failed request is not timed, so a response whose own request was never seen is not timed
/// from the one that failed.
///
/// note: a request's start can be lost to a receiver that lagged, and the start left on hand would
/// then be the failed request's: the line would measure from the wrong moment.
#[tokio::test]
async fn a_failed_request_is_not_what_the_next_response_is_timed_from() {
    let mut harness = Harness::new([]);
    harness.app.response_stats = true;
    let item = harness
        .app
        .kernel
        .push(ContextItem::assistant(Content::text("an answer"), vec![]));
    let requested = || Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs: Vec::new(),
    };
    let finished = || Event::ModelFinished {
        stop: StopReason::EndTurn,
        usage: None,
        tool_calls: Vec::new(),
        item,
    };

    harness.app.on_event(requested());
    harness.app.on_event(Event::ModelFailed {
        error: "the endpoint refused it".to_owned(),
        overrun: None,
    });
    harness.app.on_event(finished());
    let screen = harness.flat();
    assert!(!screen.contains("this response took"), "{screen}");

    // and the control: a response whose request was seen is timed
    harness.app.on_event(requested());
    harness.app.on_event(finished());
    let screen = harness.flat();
    assert!(screen.contains("this response took"), "{screen}");
}

/// A repair that stands is said once, not after every message.
///
/// note: a repair is a property of the context rather than news about a turn. The projection is
/// built afresh for every request, so the projector re-does the repair and reports it again -
/// which is right of the projector and wrong of the conversation: one tool result taken out once
/// put a line about its orphaned call after every message for the rest of a session. The trace is
/// the other way round and stays that way, because `model.requested` really did carry it each
/// time, and a log that hid a repeated entry would be the wrong thing entirely.
#[tokio::test]
async fn a_repair_that_stands_is_said_once_rather_than_every_turn() {
    let mut harness = Harness::new([]);
    let requested = |repairs: Vec<String>| Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs,
    };
    let orphan = "dropped the call `c1` (shell) from item 4: its result is not in the projection";

    harness.app.on_event(requested(vec![orphan.to_owned()]));
    let first = harness.flat();
    assert!(first.contains("dropped the call `c1`"), "{first}");
    assert!(
        first.contains("will be while this stands"),
        "the past tense reads as something this turn did: {first}"
    );

    // three more requests with the same context, and the same repair every time
    for _ in 0..3 {
        harness.app.on_event(requested(vec![orphan.to_owned()]));
    }
    assert_eq!(
        harness.flat().matches("will be while this stands").count(),
        1,
        "said once: {}",
        harness.flat()
    );

    // the trace has every one of them, because that is what a log is
    harness.tab(Tab::Trace);
    assert_eq!(
        harness.flat().matches("repaired: dropped the call").count(),
        4,
        "the log keeps them all: {}",
        harness.flat()
    );

    // a second thing going wrong is news, and so is the first one coming back
    harness.tab(Tab::Chat);
    harness.app.on_event(requested(vec![
        orphan.to_owned(),
        "flattened item 9".to_owned(),
    ]));
    assert!(
        harness.flat().contains("repaired in 2 places"),
        "{}",
        harness.flat()
    );

    harness.app.on_event(requested(Vec::new()));
    harness.app.on_event(requested(vec![orphan.to_owned()]));
    assert_eq!(
        harness.flat().matches("will be while this stands").count(),
        2,
        "it stopped standing and started again: {}",
        harness.flat()
    );
}

/// A tool result put back behind the call it answers is not news, and the request preview is where
/// it is said.
///
/// note: `context: note` writes its item while the call that writes it is still in flight, so the
/// item lands between the assistant turn and that call's result and the projector moves the result
/// back up. Nothing is lost by it - the request carries every byte it would have - and it stands
/// for as long as the note does, so every note a model took put `the request is repaired` in the
/// conversation for the rest of the session and every session resumed from it. Watched live, on
/// every one of them. The move is `Projection::reordered` now, and only the losses reach here.
#[tokio::test]
async fn a_result_put_back_behind_its_call_is_not_something_to_tell_anybody() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("write it down"));
    harness.app.kernel.push(ContextItem::assistant(
        "noting it",
        vec![call("c1", "context", json!({ "action": "note" }))],
    ));
    // the note itself, pushed by the tool before the tool's own result exists
    harness
        .app
        .kernel
        .push(ContextItem::memory("q1", "the scale factor is 7"));
    harness.app.kernel.push(ContextItem::tool_result(
        "c1".into(),
        "context",
        "written down",
        false,
    ));

    let projection = harness.app.kernel.project();
    assert_eq!(projection.reordered.len(), 1, "{projection:?}");
    assert!(
        projection.repairs.is_empty(),
        "a move takes nothing out: {:?}",
        projection.repairs
    );

    harness.send("and now?").await;
    harness.settle().await;
    assert!(
        !harness.flat().contains("repaired"),
        "nothing went wrong, so nothing is said: {}",
        harness.flat()
    );

    // and the page that answers "why is the order not my context's order?" says exactly that
    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
        .await;
    let screen = harness.sized(120, 40);
    assert!(
        screen.contains("reordered: moved item 4"),
        "the preview is where it belongs: {screen}"
    );
}

#[tokio::test]
async fn what_the_screen_shows_of_the_next_request_is_the_next_request() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("the only thing in here"));

    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
        .await;

    let screen = harness.screen();
    assert!(screen.contains("the only thing in here"), "{screen}");
    // it is the kernel's own rendering, not a description of it
    assert!(screen.contains("\"role\""), "{screen}");
}

/// The tools that read and change this session are tools like any other, and `/tools toggle` is
/// how one stops being offered.
///
/// note: this was `/introspect`, one command for these four. It switched them off by dropping the
/// handle they reach the kernel through, which also threw away what `context` was remembering - and
/// it left every other tool with `/tools drop`, which had no way back. One word for every tool
/// replaced both, so what this now checks is that these four are not special.
#[tokio::test]
async fn the_tools_that_read_this_session_go_off_and_on_like_any_other() {
    let mut harness = Harness::new([]);
    assert!(harness.app.kernel.tool_ids().is_empty());
    let before = harness.app.undecided();

    harness.app.introspect = Some(kamchatka::introspect::install(
        &harness.app.kernel,
        harness.app.policy.clone(),
        harness.app.limits.clone(),
        Default::default(),
    ));
    let offered = harness.app.kernel.tool_ids();
    assert_eq!(offered, ["context", "fork", "log", "setup"]);
    // the policy has one more subject to ask about per subject these tools declare, because the
    // tab reads what the registered tools declare and what they declare is what they do. Reading
    // your own items, reading the record beside them and rewriting one are different questions,
    // and each is answerable on its own row - which is the whole point of a subject being
    // `context:read` rather than the name of whichever tool happened to serve it: context's six,
    // and one each for fork, setup and log
    let operations = 6 + 1 + 1 + 1;
    harness.tab(Tab::Permissions);
    assert_eq!(harness.app.undecided(), before + operations);
    let screen = harness.screen();
    assert!(
        screen.contains(&format!(
            "s shows the {} it asks about",
            before + operations
        )),
        "{screen}"
    );

    harness.tab(Tab::Chat);
    for tool in &offered {
        harness.send(&format!("/tools toggle {tool}")).await;
        let screen = harness.screen();
        assert!(
            screen.contains(&format!("`{tool}` is no longer offered")),
            "the withdrawal does not name `{tool}`: {screen}"
        );
    }
    assert!(harness.app.kernel.tool_ids().is_empty());
    // and the handle they reach the kernel through has *not* gone with them, which is the
    // difference this replaced: a tool that is not offered is still the same tool, so what
    // `context` pinned is still pinned and what it could walk back it still can
    assert!(harness.app.introspect.is_some());

    // and back, which is the half there was no way to do before
    for tool in &offered {
        harness.send(&format!("/tools toggle {tool}")).await;
    }
    assert_eq!(harness.app.kernel.tool_ids(), offered);
}

#[tokio::test]
async fn a_turn_that_runs_out_of_requests_says_so_instead_of_looking_finished() {
    let mut harness = Harness::configured(
        [
            ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
            ModelResponse::text("and there it was"),
        ],
        Config {
            // one request per turn, so that carrying on is somebody's decision rather than
            // something that happens
            max_requests_per_turn: Some(1),
            ..Default::default()
        },
    );
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing")));

    harness.send("look around").await;
    harness.settle().await;

    // the tool ran, and then the turn stopped without an answer; a screen that said nothing here
    // would look exactly like one where the model had finished
    let screen = harness.screen();
    assert!(screen.contains("paused after 1 request;"), "{screen}");
    assert!(screen.contains("/continue"), "{screen}");

    harness.send("/continue").await;
    harness.settle().await;
    assert!(harness.screen().contains("and there it was"));
}

/// `/requests` shows how many requests a turn sends and changes it while the session runs, so a
/// paused turn can be given more room without a restart.
#[tokio::test]
async fn requests_changes_the_budget_while_the_session_runs() {
    let mut harness = Harness::configured(
        [
            ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
            ModelResponse::tool_calls(vec![call("c2", "look", json!({}))]),
            ModelResponse::text("and there it was"),
        ],
        Config {
            max_requests_per_turn: Some(1),
            ..Default::default()
        },
    );
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing")));

    harness.send("/requests").await;
    assert!(
        harness
            .screen()
            .contains("at most 1 request before it pauses"),
        "{}",
        harness.screen()
    );

    harness.send("look around").await;
    harness.settle().await;
    assert!(harness.screen().contains("paused after 1 request;"));

    harness.send("/requests nine").await;
    assert!(
        harness
            .screen()
            .contains("`nine` is not a number of requests"),
        "{}",
        harness.screen()
    );
    assert_eq!(harness.app.kernel.max_requests_per_turn(), Some(1));

    // raised, with the way on from the paused turn named
    harness.send("/requests 2").await;
    assert_eq!(harness.app.kernel.max_requests_per_turn(), Some(2));
    assert!(
        harness
            .screen()
            .contains("`/continue` carries on the paused one"),
        "{}",
        harness.screen()
    );

    // two requests are what the rest of the turn takes, and it finishes rather than pausing
    harness.send("/continue").await;
    harness.settle().await;
    assert!(
        harness.screen().contains("and there it was"),
        "{}",
        harness.screen()
    );

    // and `0` takes the limit away
    harness.send("/requests 0").await;
    assert_eq!(harness.app.kernel.max_requests_per_turn(), None);
}

/// `ctrl+r` is `/continue`, from whichever tab it is pressed on.
#[tokio::test]
async fn ctrl_r_carries_on_a_paused_turn_from_any_tab() {
    let mut harness = Harness::configured(
        [
            ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
            ModelResponse::text("and there it was"),
        ],
        Config {
            max_requests_per_turn: Some(1),
            ..Default::default()
        },
    );
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing")));

    // with nothing to answer it says why, as the command does, rather than sending a request
    harness.chord(KeyCode::Char('r')).await;
    assert!(
        harness.screen().contains("nothing to answer"),
        "{}",
        harness.screen()
    );

    harness.send("look around").await;
    harness.settle().await;
    assert!(harness.screen().contains("paused after 1 request;"));

    harness.tab(Tab::Context);
    harness.chord(KeyCode::Char('r')).await;
    harness.settle().await;
    harness.tab(Tab::Chat);
    assert!(
        harness.screen().contains("and there it was"),
        "{}",
        harness.screen()
    );
}

/// `/continue` typed into a running turn says that one is running rather than nothing at all.
#[tokio::test]
async fn continue_in_a_running_turn_says_so() {
    let mut harness = Harness::new([ModelResponse::text("still going")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("/continue").await;

    assert!(
        harness
            .app
            .loose
            .iter()
            .any(|entry| entry.text.contains("a turn is already running")),
        "it was ignored without a word"
    );
}

/// `/step` with a message, typed into a running turn, puts nothing into the context.
///
/// note: the text was pushed before `start_step` had said whether it could step at all, so it
/// went into a turn that was already running - which is the shape `App::submit` refuses a message
/// for: an item landing between a call and its result is one most of these APIs reject outright.
/// The step was then declined in silence, so the whole call did one thing and said nothing.
#[tokio::test]
async fn a_step_with_a_message_waits_for_the_turn_the_way_a_message_does() {
    let mut harness = Harness::new([ModelResponse::text("still going")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    let before = harness.app.kernel.items().len();

    harness.send("/step and this too").await;

    assert_eq!(
        harness.app.kernel.items().len(),
        before,
        "a message went into a running turn"
    );
    let screen = harness.screen();
    assert!(
        screen.contains("this message is not going in"),
        "and it says so rather than declining in silence: {screen}"
    );

    // note: read off `App::loose` rather than the screen, because the screen wraps and a wrapped
    // line cannot say what the sentence is. What it was: a string continuation written without
    // the `\`, so twenty-six spaces of source indentation sat in the middle of what somebody
    // reads. `cargo fmt` does not rewrap the inside of a literal and the assertion above passes
    // either way, so nothing here had an opinion about it
    let said = harness
        .app
        .loose
        .iter()
        .find(|entry| entry.text.contains("this message is not going in"))
        .expect("the line is in the conversation");
    assert!(
        !said.text.contains("  "),
        "the sentence has a hole in it: {:?}",
        said.text
    );
}

#[tokio::test]
async fn stepping_stops_where_a_turn_walks_straight_through() {
    let mut harness = Harness::new([ModelResponse::tool_calls(vec![call(
        "c1",
        "look",
        json!({"at": "the state machine"}),
    )])]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing to see")));

    // one transition: the request goes, the model asks for a tool, and the kernel comes to rest
    // in `Ready` - which a whole turn passes through without ever being visible. The message has
    // to come with it, because sending one on its own runs the turn and leaves nothing to step
    harness.send("/step look around").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("step \u{2192} ready"), "{screen}");
    // and it says what is about to happen, which is the only reason to stand here
    assert!(screen.contains("look"), "{screen}");
    assert!(screen.contains("the state machine"), "{screen}");
    assert_eq!(
        harness.app.kernel.pending_calls().len(),
        1,
        "the call is decided and waiting, not run"
    );
    assert!(
        harness
            .app
            .kernel
            .items()
            .iter()
            .all(|item| !matches!(item.kind, nachalnik::ContextKind::ToolResult { .. })),
        "nothing has run yet, so there is no result"
    );

    // the next transition runs it
    harness.app.start_step();
    harness.settle().await;
    // a fresh snapshot: printing the one captured before the step would show `step -> ready` at
    // exactly the moment somebody needs to see why the tool did not run
    let after = harness.screen();
    assert!(after.contains("nothing to see"), "{after}");
}

/// `esc` stops a turn that is running, wherever on the screen it is pressed.
///
/// note: it is the second gesture for what `ctrl+c` does, and it reaches the places `ctrl+c` does
/// not: `ctrl+c` is swallowed by a search box on some terminals, and `esc` is the key everybody
/// presses when a model has gone off down a path. Both halves matter - a search box takes `esc`
/// to close itself, and that is not a loss of the gesture, since `ctrl+c` is answered above it.
#[tokio::test]
async fn esc_stops_a_turn_that_is_running() {
    let mut harness = Harness::new([ModelResponse::text("an answer")]);
    harness.app.busy = true;

    harness.press(KeyCode::Esc).await;

    assert!(
        harness.app.kernel.is_interrupted(),
        "`esc` did not stop the running turn"
    );
    assert!(!harness.app.quit, "and it is not the leaving key");
}

/// `esc` in `ready` and nowhere else, which is the difference between stopping and saying so.
///
/// note: the guard is what makes the promise on `/help` a promise about a state rather than a
/// key. Dropped calls are one thing to say about, and a line saying there are none to drop -
/// about a turn that never started, or one that already finished - reads as something having
/// happened. What is asserted is the absence of the line, which is the whole of the difference:
/// `cancel_pending_calls` on a loop with nothing pending changes nothing at all, so the note is
/// the only thing an unguarded `esc` puts on the screen.
#[tokio::test]
async fn esc_at_a_prompt_with_nothing_waiting_to_run_says_nothing() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(nachalnik::ContextItem::user("hello"));
    harness.drain();

    harness.press(KeyCode::Esc).await;

    let said: String = harness
        .app
        .loose
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        !said.contains("dropped"),
        "esc at an idle prompt said it had dropped something: {said}"
    );
    assert!(
        harness.screen().contains("hello"),
        "and the conversation is still there"
    );
}

/// `esc` in `ready` drops the calls waiting to run, which is what `/stop` does there.
#[tokio::test]
async fn esc_in_ready_drops_the_calls_waiting_to_run() {
    let mut harness = Harness::new([ModelResponse::tool_calls(vec![call(
        "c1",
        "look",
        json!({}),
    )])]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing to see")));

    harness.send("/step look around").await;
    harness.settle().await;
    assert_eq!(harness.app.kernel.pending_calls().len(), 1);

    // and nothing carries the turn on, so there is no turn to settle
    harness.press(KeyCode::Esc).await;
    harness.drain();

    assert!(harness.app.kernel.pending_calls().is_empty());
    let screen = harness.screen();
    assert!(screen.contains("dropped without running"), "{screen}");
    assert!(!screen.contains("nothing to see"), "{screen}");
}

#[tokio::test]
async fn a_tool_can_stop_being_offered_without_restarting() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("shell", "ran")));
    harness.app.kernel.push(ContextItem::user("hello"));

    assert!(
        harness
            .app
            .kernel
            .preview_request()
            .unwrap()
            .tools
            .iter()
            .any(|spec| spec.id == "shell")
    );

    harness.send("/tools toggle shell").await;

    assert!(
        harness
            .app
            .kernel
            .preview_request()
            .unwrap()
            .tools
            .is_empty(),
        "the next request should not offer it"
    );
    assert!(harness.screen().contains("no longer offered"));

    // and the same word puts it back, which is what the tool being kept rather than dropped is
    // for. A `ConstTool` could be built again; an MCP server's could not
    harness.send("/tools toggle shell").await;

    assert!(
        harness
            .app
            .kernel
            .preview_request()
            .unwrap()
            .tools
            .iter()
            .any(|spec| spec.id == "shell"),
        "the next request should offer it again"
    );
    assert!(harness.screen().contains("offered again"));
}

/// A turn stopped on purpose is not a turn that ran out of requests, and is not said to be one.
///
/// note: both stop in `Idle`, and only the difference tells somebody reading the screen whether the
/// model finished or somebody reached in. A headless run reads `App::paused` for its exit status,
/// so a turn somebody interrupted would also exit as though the budget had stopped it - which is
/// the one thing `/continue` is not for.
#[tokio::test]
async fn a_stopped_turn_is_not_a_turn_that_paused() {
    let mut harness = Harness::configured(
        [ModelResponse::text("half an answer")],
        Config {
            // a ceiling it never reached: what stops this turn is the interrupt and nothing else
            max_requests_per_turn: Some(10),
            ..Default::default()
        },
    );

    harness.send("look around").await;
    harness.app.busy = true;
    // while the answer is still coming, which is the only moment an interrupt is answered
    harness.app.interrupt();
    harness.app.busy = false;
    harness.settle().await;

    assert!(
        !harness.app.paused(),
        "the turn was stopped, not out of requests"
    );
    let screen = harness.screen();
    assert!(
        !screen.contains("the turn paused after"),
        "nothing says a pause nobody asked for: {screen}"
    );
    assert!(
        !screen.contains("/continue to carry on"),
        "and nothing sends somebody to carry on from here: {screen}"
    );
}

/// A tool that is off offer is not something the model is sent to, and one offered again is.
///
/// note: turning a tool off does not change what it would be allowed to do if it ran - the rules
/// are still in the table - but every sentence that points a model at a tool asks the policy
/// whether that tool is there to be pointed at. Without the withdrawal the policy still sees it
/// offered, and a refusal from `fs` would go on naming `shell` in a session that had turned it
/// off; a model sent to a tool it does not have spends a request naming one that does not exist.
///
/// note: the policy is told what is on offer first, as `wiring` does - a policy told nothing
/// goes by its rules alone and there would be nothing for the withdrawal to turn off.
#[tokio::test]
async fn a_tool_that_is_off_is_not_what_a_refusal_points_the_model_at() {
    let mut harness = Harness::new([]);
    let run = Capability::exec("run");
    let shell = Arc::new(ConstTool::new("shell", "ran").with_capabilities([run.clone()]));
    harness.app.policy.offers(&*shell);
    harness.app.kernel.add_tool(shell);
    assert!(
        harness.app.policy.reachable(&run),
        "with `shell` on offer the policy can point a model at it"
    );

    assert_eq!(harness.app.toggle("shell"), Some(false));
    assert!(
        !harness.app.policy.reachable(&run),
        "a tool that is off offer is not something the model is sent to"
    );

    assert_eq!(harness.app.toggle("shell"), Some(true));
    assert!(
        harness.app.policy.reachable(&run),
        "and offering it again puts it back in reach"
    );
}

#[tokio::test]
async fn the_next_request_says_why_there_is_none_rather_than_reporting_a_fault() {
    let mut harness = Harness::new([]);

    // nothing has been said yet, and `the context projects to an empty request` is the runtime's
    // sentence for a rule it is enforcing correctly - it reads as a malfunction to somebody who
    // has simply not typed anything
    harness.send("/request").await;
    let screen = harness.screen();
    assert!(screen.contains("nothing yet"), "{screen}");
    assert!(!screen.contains("projects to an empty request"), "{screen}");
    harness.press(KeyCode::Esc).await;

    // a context that is not empty and still sends nothing is a different answer, and it is the
    // one moment the list of what was left out is worth most - which is when it used to be
    // dropped, because the error returned before the list was built
    harness
        .app
        .kernel
        .push(ContextItem::user("what about this"));
    let id = harness.app.kernel.items()[0].id;
    harness.app.kernel.set_state(
        [id],
        ContextState::Excluded,
        Some("thought better of it".into()),
    );
    harness.drain();

    harness.send("/request").await;
    let screen = harness.screen();
    assert!(
        screen.contains("excluded: thought better of it"),
        "{screen}"
    );
    assert!(screen.contains("not one of the 1 item(s)"), "{screen}");
}

/// A picture in the context is named in the previews rather than printed into them.
///
/// note: `/request`, `/payload` and `/raw` are the three places this program shows raw JSON, and
/// a `Content::Blob` in any of them is several megabytes of `AAAAAAAA` where somebody was looking
/// for the shape of a request. The record keeps the whole of it - these are views. What a view
/// owes is the two things the context tab's own row says: that it is there, and how big it is.
///
/// note: the elision is by shape and not by length, and the second half of this checks that: long
/// text is a thing somebody opened `/request` to *read*, and cutting it would be solving the wrong
/// problem.
#[tokio::test]
async fn a_picture_is_named_in_the_previews_rather_than_printed_into_them() {
    // a real provider, because `/payload` is the provider's own rendering and a scripted one has
    // none - and because the two previews carry the blob in two different shapes: the kernel's
    // `{ media_type, data }` in `/request`, and this dialect's `data:` URI in `/payload`
    let mut harness = Harness::served_by(
        [],
        Arc::new(nachalnik_providers::OpenAiCompatible::new(
            "m",
            "http://127.0.0.1:1",
            "",
        )),
    );
    let payload = "A".repeat(4_000);
    harness
        .app
        .kernel
        .push(ContextItem::user(Content::blob("image/png", &*payload)));
    harness.drain();

    for command in ["/request", "/payload"] {
        harness.send(command).await;
        let screen = harness.flat();
        assert!(
            screen.contains("base64 blob") && screen.contains("image/png"),
            "{command} should name it: {screen}"
        );
        assert!(
            !screen.contains("AAAAAAAAAA"),
            "{command} should not print it: {screen}"
        );
        harness.press(KeyCode::Esc).await;
    }

    // and long text is not touched, because that is what somebody opened this to read: as long as
    // the picture's payload, and drawn, wrapped, rather than named
    harness
        .app
        .kernel
        .push(ContextItem::user("B".repeat(payload.len())));
    harness.drain();
    harness.send("/request").await;
    let screen = harness.flat();
    assert!(screen.contains(&"B".repeat(60)), "{screen}");
}

/// A string that only looks like a base64 payload is shown as it is.
///
/// note: the elision is by shape, and a `data:` URI is that shape rather than anything carrying
/// `;base64,` - the marker a shell command, a data file or a line of somebody's prose can carry
/// without being a picture. A dialect nobody here speaks is the right failure: showing too much
/// rather than replacing the words somebody asked about.
#[tokio::test]
async fn a_string_that_only_looks_like_a_payload_is_left_alone() {
    let mut harness = Harness::new([]);

    harness.app.kernel.push(ContextItem::user(
        "see notes.txt;base64,QUJDREVG for the bytes",
    ));
    harness.drain();
    harness.send("/request").await;

    let screen = harness.flat();
    assert!(
        screen.contains("notes.txt;base64,QUJDREVG"),
        "a `data:` URI is the shape being elided, and this is not one: {screen}"
    );
    assert!(
        !screen.contains("base64 blob"),
        "nothing here is a blob: {screen}"
    );
}

/// `/raw` after a request that failed says it failed, rather than showing the answer before it as
/// the provider's last.
///
/// note: the kernel keeps the last answer and a failure leaves it standing, so the page titled
/// "the provider's last answer" showed an older turn's bytes as the reply to a request that had
/// none.
#[tokio::test]
async fn raw_after_a_failed_request_says_it_failed() {
    let mut answered = ModelResponse::text("the first answer");
    answered.raw = Some(json!({ "said": "FIRST-RAW" }));
    // one answer, and then a script with nothing left in it, which fails the second request
    let mut harness = Harness::new([answered]);

    harness.send("the first question").await;
    harness.settle().await;
    harness.send("/raw").await;
    let screen = harness.flat();
    assert!(screen.contains("FIRST-RAW"), "{screen}");
    assert!(!screen.contains("failed"), "{screen}");
    harness.press(KeyCode::Esc).await;

    harness.send("the second question").await;
    harness.settle().await;
    harness.send("/raw").await;
    let screen = harness.flat();
    assert!(
        screen.contains("the last request failed") && screen.contains("ran out of responses"),
        "{screen}"
    );
    assert!(
        screen.contains("the answer before it"),
        "the older answer is labelled as older: {screen}"
    );
}

#[tokio::test]
async fn every_tool_says_what_it_is_and_what_each_argument_is_for() {
    let harness = Harness::new([]);
    for tool in kamchatka::tools::builtin(
        kamchatka::tools::Shell {
            workdir: std::path::PathBuf::from("/w"),
            writable: Vec::new(),
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            policy: harness.app.policy.clone(),
            confined: true,
            limits: Limits::default(),
            stragglers: Default::default(),
            layout: kamchatka::tools::Layout::Wrapped,
            env_exclude: kamchatka::tools::env_exclude(),
        },
        kamchatka::sandbox::Reach {
            workdir: std::path::PathBuf::from("/w"),
            writable: Vec::new(),
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            confined: true,
        },
        Limits::default(),
    ) {
        harness.app.kernel.add_tool(tool);
    }
    let _offered = kamchatka::introspect::install(
        &harness.app.kernel,
        harness.app.policy.clone(),
        Limits::default(),
        Default::default(),
    );

    // a loop over nothing passes, so there has to be something to loop over
    let specs = harness.app.kernel.tool_specs();
    assert!(!specs.is_empty(), "no tools were installed");
    for spec in specs {
        assert!(
            !spec.description.trim().is_empty(),
            "{} says nothing",
            spec.id
        );
        // long enough to be useful, short enough to be read. `context` is twelve operations
        // over one object and earns its length - it is shorter than the two descriptions it
        // replaced, which came to 2,700 characters between them and spent a good deal of that
        // saying which of the two the other one was. A file tool that needed this much would be
        // describing something it should not be doing
        assert!(
            spec.description.len() < 2_500,
            "{} is {} chars",
            spec.id,
            spec.description.len()
        );

        // every description says where the arguments go, with an example call, and the example is
        // one the tool accepts. A model in a real session put `cmd` beside `call` twice before a
        // refusal told it the rule; an example the tool refused would teach the wrong shape
        let marker = "goes inside one `call` object: `";
        let at = spec
            .description
            .find(marker)
            .unwrap_or_else(|| panic!("{} does not say where its arguments go", spec.id));
        let example = &spec.description[at + marker.len()..];
        let example = &example[..example.rfind('`').expect("the example is closed")];
        let args: serde_json::Value = serde_json::from_str(example)
            .unwrap_or_else(|e| panic!("{}'s example `{example}` is not JSON: {e}", spec.id));
        let tool = harness.app.kernel.tool(&spec.id).expect("offered");
        let call = nachalnik::ToolCall::new("example", spec.id.clone(), args);
        assert_eq!(
            tool.malformed(&call),
            None,
            "{}'s example `{example}` is refused",
            spec.id
        );
        // the control: the same check refuses an operation the tool does not have, so the pass
        // above is the example being right and not the check accepting anything
        let wrong = nachalnik::ToolCall::new(
            "control",
            spec.id.clone(),
            json!({ "call": { "action": "no-such-operation" } }),
        );
        assert!(
            tool.malformed(&wrong).is_some(),
            "{} accepts any call, so its example was not checked",
            spec.id
        );

        // every argument says what it is for. A bare `{"type": "string"}` leaves a model to
        // guess whether a path is absolute, what `old` has to match, what a `select` accepts -
        // and a guess costs a turn each time
        //
        // note: walked into the branches rather than over the top level, which since the schema
        // grew a `call` wrapper is one property and would pass this vacuously. An argument belongs
        // to the operation that reads it now, and that is where it has to say what it is
        let inside = &spec.schema["properties"]["call"];
        let branches = match inside["anyOf"].as_array() {
            Some(several) => several.clone(),
            None => vec![inside.clone()],
        };
        let mut seen = 0;
        for branch in &branches {
            let properties = branch["properties"]
                .as_object()
                .unwrap_or_else(|| panic!("{} has no object schema: {}", spec.id, spec.schema));
            for (name, field) in properties {
                seen += 1;
                let said = field
                    .get("description")
                    .and_then(|text| text.as_str())
                    .is_some_and(|text| !text.trim().is_empty());
                assert!(
                    said || field.get("enum").is_some(),
                    "`{}`'s `{name}` has nothing to say for itself",
                    spec.id
                );
            }
        }
        assert!(
            seen >= branches.len(),
            "`{}` declares no arguments at all, so this checked nothing",
            spec.id
        );

        // every keyword in it is one both wire formats accept. The narrower is Google's, whose
        // `Schema` is a closed set of fields rather than a JSON Schema document; this is that set
        // intersected with what OpenAI documents. One schema goes to both dialects, so a keyword
        // outside it is a 400 from one endpoint and a silent drop from the other - and neither is
        // something a person would find without reading the bytes
        const BOTH: [&str; 22] = [
            "type",
            "format",
            "title",
            "description",
            "nullable",
            "enum",
            "items",
            "maxItems",
            "minItems",
            "properties",
            "required",
            "minProperties",
            "maxProperties",
            "minimum",
            "maximum",
            "minLength",
            "maxLength",
            "pattern",
            "example",
            "anyOf",
            "propertyOrdering",
            "default",
        ];
        fn keywords(node: &serde_json::Value, at: &str, found: &mut Vec<String>) {
            match node {
                serde_json::Value::Object(fields) => {
                    for (key, value) in fields {
                        // the keys of `properties` are argument names, not keywords
                        match at {
                            "properties" => keywords(value, key, found),
                            _ => {
                                found.push(key.clone());
                                keywords(value, key, found);
                            }
                        }
                    }
                }
                serde_json::Value::Array(items) => {
                    items.iter().for_each(|it| keywords(it, at, found))
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        keywords(&spec.schema, "", &mut found);
        for keyword in &found {
            assert!(
                BOTH.contains(&keyword.as_str()),
                "`{}` uses `{keyword}`, which one of the two dialects does not take",
                spec.id
            );
        }

        // and none of it is written in this program's own vocabulary. What reads these has never
        // heard of the program, the crates it is built from, or a terminal somebody is sitting
        // at; a word like that reads to a model as a thing it is supposed to recognise
        let text = format!("{} {}", spec.description, spec.schema);
        for insider in ["at the terminal", "nachalnik", "kamchatka", "the kernel"] {
            assert!(
                !text.contains(insider),
                "`{}` says `{insider}` to a reader who has never heard of it",
                spec.id
            );
        }
    }
}

/// The second failure is news too, even when it is word for word the first.
///
/// note: found in a live session, in the shape that hides best. A model with one canned refusal
/// failed three times; the first was red on the screen and the other two were silent, so a person
/// typed twice into what looked like a working session and got no answer and no reason. The
/// dedup that swallowed them is real and worth keeping - one failure arrives twice, as the event
/// the kernel emitted and as the end the turn came to, the second wrapping the first - but it was
/// asking whether the *last loose line* was this error, and a loose line outlives its turn.
/// Nothing said between two turns leaves one, because a message and an answer are both drawn from
/// the context, so the first red line stays the last loose line for the rest of the session.
///
/// note: an empty script is the cheapest way to have a provider fail twice with the same words:
/// `ScriptedProvider` answers a request it has no response for with "the script ran out of
/// responses", every time.
#[tokio::test]
async fn a_repeated_failure_is_said_every_time_it_happens() {
    let mut harness = Harness::new([]);

    harness.send("what have you got?").await;
    harness.settle().await;
    let once = harness.flat().matches("ran out of responses").count();
    assert_eq!(once, 1, "one failure, said once: {}", harness.flat());

    // the same failure, a turn later, with a message of somebody's in between - which is where
    // this went wrong, because pushing an item says nothing out loud
    harness.send("try again").await;
    harness.settle().await;
    assert_eq!(
        harness.flat().matches("ran out of responses").count(),
        2,
        "the second failure is a second piece of news: {}",
        harness.flat()
    );

    // and the two reports of one failure are still one line: the turn's own end wraps the event
    // the kernel emitted, and saying both would be the same news twice
    harness.send("and again").await;
    harness.settle().await;
    assert_eq!(
        harness.flat().matches("ran out of responses").count(),
        3,
        "three failures, three lines, not six: {}",
        harness.flat()
    );
}

/// An edit's two arguments are told apart by colour rather than by reading them.
///
/// note: both shapes `readable` draws are here, because an edit is where they meet: a value with
/// newlines in it is indented under its name, and a short one shares the line with it. The names
/// stay uncoloured in either shape, so that what is green is exactly what the file would end up
/// holding.
#[tokio::test]
async fn what_an_edit_takes_out_and_what_it_puts_in_are_a_diff_s_two_colours() {
    let mut harness = Harness::new([ModelResponse::tool_calls(vec![call(
        "c1",
        "edit",
        json!({
            "path": "greet.py",
            "old": "def main():\n    print(\"ancient\")\n",
            "new": "print(\"modern\")",
        }),
    )])]);
    harness.app.kernel.add_tool(Arc::new(
        ConstTool::new("edit", "done").with_capabilities([Capability::fs("write")]),
    ));

    harness.send("change it").await;
    harness.settle().await;

    // the JSON on the transcript above writes its quotes as `\"`, so these needles are the
    // question's own lines and nothing else
    assert_eq!(harness.style_of("print(\"ancient\")").0, Color::Red);
    assert_eq!(harness.style_of("print(\"modern\")").0, Color::Green);
    assert_eq!(harness.style_of("old:").0, Color::Reset);
    assert_eq!(harness.style_of("path: greet.py").0, Color::Reset);
}

/// A turn recorded as ordered blocks reads on the chat in the order it was produced, and a call in
/// it is one of the lines.
///
/// note: the chat drew every thought, then every sentence, then every call, which is right for a
/// turn with one of each and wrong for the interleaved ones `--api gemini` is there to keep: a turn
/// that thought, said, thought again and said again read as two thoughts and then two sentences.
///
/// note: and the call is there at all. A turn's blocks are its thoughts, its sentences and the
/// tools it asked for, in the order the model produced them, and reading the chat out of them
/// without the calls would show a conversation in which the model spoke and nothing ever ran -
/// which is a different history from the one that happened.
#[tokio::test]
async fn an_ordered_turn_reads_on_the_chat_in_its_own_order() {
    let mut harness = Harness::new([
        ModelResponse::blocks(vec![
            Block::reasoning(Content::text("aardvark thought")),
            Block::text(Content::text("badger sentence")),
            Block::Call(call("c1", "peek", json!({}))),
            // a thought carrying markdown is still a thought: what the model wrote is rendered,
            // and a thing it only thought is quoted as it arrived
            Block::reasoning(Content::text("**cormorant** weighed it")),
            Block::text(Content::text("dingo sentence")),
        ]),
        ModelResponse::text("echidna"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("peek", "echidna")));
    harness.send("go").await;
    harness.settle().await;

    let screen = harness.sized(120, 60);
    let at = |word: &str| {
        screen
            .find(word)
            .unwrap_or_else(|| panic!("no `{word}` on the chat: {screen}"))
    };
    assert!(at("aardvark") < at("badger"), "{screen}");
    assert!(at("badger") < at("cormorant"), "{screen}");
    assert!(at("cormorant") < at("dingo"), "{screen}");

    // and the call is a line of the conversation, where it stood rather than at the end of it
    assert!(
        screen.contains("⟩ peek({})"),
        "a tool the model asked for is a line of the conversation: {screen}"
    );
    assert!(at("badger") < at("peek("), "{screen}");
    assert!(at("peek(") < at("cormorant"), "{screen}");

    // and a thought is not an answer, which is a difference of voice rather than of wording: the
    // markdown in it is shown as it arrived rather than rendered, and it is drawn as the quiet
    // italic line rather than as prose
    assert!(
        screen.contains("**cormorant**"),
        "what the model only thought is quoted as it arrived, and not rendered: {screen}"
    );
    let (_, thought) = harness.style_of("cormorant");
    assert!(
        thought.contains(Modifier::ITALIC),
        "a thought is the quiet italic line rather than an answer: {thought:?}"
    );
}
