//! The trace tab: every event the session log is made of, as it happens.
//!
//! note: the screen's copy of the paper trail, so what is checked is that it is a copy - the same
//! events under the same names, in the order they were applied, with nothing invented and nothing
//! a chatty tool can push off the end.

use std::sync::Arc;

use crossterm::event::KeyCode;
use kamchatka::app::Tab;
use nachalnik::{
    Capability, ContextItem, Event, ModelResponse,
    test::{ConstTool, call},
};
use ratatui::style::Color;
use serde_json::json;

use crate::harness::Harness;

#[tokio::test]
async fn a_chatty_tool_does_not_wipe_out_the_trace() {
    let mut harness = Harness::new([]);

    harness.app.on_event(Event::ToolStarted {
        call: nachalnik::ToolCallId("c1".to_owned()),
        tool: "shell".to_owned(),
    });
    // `cat` of a thousand lines really did erase the whole trace, one `tool.output` at a time
    for _ in 0..900 {
        harness.app.on_event(Event::ToolOutput {
            call: nachalnik::ToolCallId("c1".to_owned()),
            tool: "shell".to_owned(),
            chunk: "a line of it\n".to_owned(),
        });
    }

    assert_eq!(
        harness.app.trace.len(),
        2,
        "the started, and one line counting the output up"
    );
    harness.tab(Tab::Trace);
    let screen = harness.screen();
    assert!(screen.contains("tool.started"), "{screen}");
    assert!(screen.contains("11,700 bytes so far"), "{screen}");
}

/// The count is of the call that is running, not of the session so far, so a second call begins at
/// nothing.
///
/// note: `tool.output` counts what the running tool has said, and the running tool is what the
/// last `tool.started` named. Carried over, a `cat` of a thousand lines left the next call's line
/// opening at 11,700 and counting - a figure answering a question about the wrong call, on the
/// one line that is supposed to be counting one call.
#[tokio::test]
async fn the_output_count_begins_again_at_every_call_that_starts() {
    let mut harness = Harness::new([]);
    let (first, second) = (
        nachalnik::ToolCallId("c1".to_owned()),
        nachalnik::ToolCallId("c2".to_owned()),
    );

    for call in [&first, &second] {
        harness.app.on_event(Event::ToolStarted {
            call: call.clone(),
            tool: "shell".to_owned(),
        });
        harness.app.on_event(Event::ToolOutput {
            call: call.clone(),
            tool: "shell".to_owned(),
            chunk: "a line of it\n".to_owned(),
        });
    }

    // the line counting the running call up says what that call has said
    let counting = |harness: &Harness| -> String {
        harness
            .app
            .trace
            .back()
            .expect("the running call has a line of its own")
            .detail
            .clone()
    };
    assert!(
        counting(&harness).contains("13 bytes so far"),
        "the second call opened carrying the first call's count: {}",
        counting(&harness)
    );
}

/// Calls running side by side are counted apart, each on a line of its own.
///
/// note: one count, begun again at every start, put the first call's bytes on the second call's
/// line once the two ran together.
#[tokio::test]
async fn calls_running_side_by_side_are_counted_apart() {
    let mut harness = Harness::new([]);
    let (first, second) = (
        nachalnik::ToolCallId("c1".to_owned()),
        nachalnik::ToolCallId("c2".to_owned()),
    );

    for (call, tool) in [(&first, "shell"), (&second, "fs")] {
        harness.app.on_event(Event::ToolStarted {
            call: call.clone(),
            tool: tool.to_owned(),
        });
    }
    for (call, tool, chunk) in [
        (&first, "shell", "a line of it\n"),
        (&second, "fs", "ab"),
        (&first, "shell", "a line of it\n"),
    ] {
        harness.app.on_event(Event::ToolOutput {
            call: call.clone(),
            tool: tool.to_owned(),
            chunk: chunk.to_owned(),
        });
    }

    let lines: Vec<String> = harness
        .app
        .trace
        .iter()
        .filter(|line| line.name == "tool.output")
        .map(|line| line.detail.clone())
        .collect();
    assert_eq!(lines, ["shell, 26 bytes so far", "fs, 2 bytes so far"]);
}

/// A call's line keeps counting up after other events have been traced below it, and theirs are
/// left as they were.
#[tokio::test]
async fn an_output_count_goes_on_past_the_events_after_it() {
    let mut harness = Harness::new([]);
    let output = || Event::ToolOutput {
        call: nachalnik::ToolCallId("c1".to_owned()),
        tool: "shell".to_owned(),
        chunk: "a line of it\n".to_owned(),
    };
    let started = |call: &str| Event::ToolStarted {
        call: nachalnik::ToolCallId(call.to_owned()),
        tool: "shell".to_owned(),
    };

    harness.app.on_event(started("c1"));
    harness.app.on_event(output());
    for call in ["c2", "c3", "c4"] {
        harness.app.on_event(started(call));
    }
    harness.app.on_event(output());

    let lines: Vec<(&str, bool)> = harness
        .app
        .trace
        .iter()
        .map(|line| (line.name.as_str(), line.detail.contains("26 bytes so far")))
        .collect();
    assert_eq!(
        lines,
        [
            ("tool.started", false),
            ("tool.output", true),
            ("tool.started", false),
            ("tool.started", false),
            ("tool.started", false),
        ]
    );
}

/// Two calls streaming at once keep a line each, however often their chunks alternate.
///
/// note: a call's line used to count up only while its chunks came one after another, so two
/// commands printing side by side made a new line at every turn of theirs and pushed the rest of
/// the trace out.
#[tokio::test]
async fn calls_streaming_in_turn_keep_a_line_each() {
    let mut harness = Harness::new([]);
    let calls = [
        nachalnik::ToolCallId("c1".to_owned()),
        nachalnik::ToolCallId("c2".to_owned()),
    ];

    for call in &calls {
        harness.app.on_event(Event::ToolStarted {
            call: call.clone(),
            tool: "shell".to_owned(),
        });
    }
    for _ in 0..500 {
        for call in &calls {
            harness.app.on_event(Event::ToolOutput {
                call: call.clone(),
                tool: "shell".to_owned(),
                chunk: "x".to_owned(),
            });
        }
    }

    let lines: Vec<String> = harness
        .app
        .trace
        .iter()
        .filter(|line| line.name == "tool.output")
        .map(|line| line.detail.clone())
        .collect();
    assert_eq!(
        lines,
        ["shell, 500 bytes so far", "shell, 500 bytes so far"]
    );
}

/// A row on the trace is written in the colour the thing it accounts for is written in elsewhere:
/// a tool call is cyan on the chat tab and cyan here, a permission is the yellow the question is
/// drawn in. Two schemes for one session would mean learning which pane you were looking at before
/// you could read a colour.
#[tokio::test]
async fn a_tool_call_on_the_trace_is_the_colour_a_tool_call_is_everywhere_else() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
        ModelResponse::text("and there it was"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "a thing")));

    harness.send("look").await;
    harness.settle().await;
    harness.drain();
    harness.tab(Tab::Trace);

    let (called, _) = harness.style_of("tool.requested");
    assert_eq!(
        called,
        Color::Cyan,
        "a tool call is cyan, as it is on the chat tab"
    );

    // ... and every other kind of event is left where it was
    let (state, _) = harness.style_of("state.changed");
    assert_ne!(state, Color::Cyan, "only the tool events changed colour");
}

/// A failure is a failure before it is anything else: `tool.finished` is a cyan tool call and
/// `model.failed` is red, whichever word came first. An event whose name says it went wrong would
/// otherwise be read in the colour of the thing that went wrong.
#[tokio::test]
async fn a_failure_on_the_trace_is_the_colour_a_failure_is_everywhere_else() {
    // an empty script is the cheapest way to have a provider fail: it answers a request it has no
    // response for with an error, every time
    let mut harness = Harness::new([]);

    harness.send("what have you got?").await;
    harness.settle().await;
    harness.drain();
    harness.tab(Tab::Trace);

    assert_eq!(
        harness.style_of("model.failed").0,
        Color::Red,
        "a call that went wrong is a failure before it is a call: {}",
        harness.screen()
    );
}

/// The question and the answer to it are the yellow the question was drawn in, so a permission on
/// the trace and the line on the chat tab it accounts for are one colour - and the events that
/// are neither tools nor permissions nor failures keep the colour that says nothing in
/// particular, which is how a row is told apart from the ones that mean something.
#[tokio::test]
async fn a_permission_on_the_trace_is_the_colour_the_question_is_drawn_in() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "dig", json!({}))]),
        ModelResponse::text("I did not dig"),
    ]);
    harness.app.kernel.add_tool(Arc::new(
        ConstTool::new("dig", "a bone").with_capabilities([Capability::exec("run")]),
    ));

    harness.send("dig somewhere").await;
    harness.settle().await;
    harness.answer(KeyCode::Char('n')).await;
    harness.settle().await;
    harness.drain();
    harness.tab(Tab::Trace);

    for name in ["permission.requested", "permission.decided"] {
        assert_eq!(
            harness.style_of(name).0,
            Color::Yellow,
            "a permission is the yellow the question was drawn in: {name}"
        );
    }

    // and the rest of the log is not painted yellow with it
    assert_eq!(
        harness.style_of("model.requested").0,
        Color::White,
        "an event that is not a tool, a permission or a failure says nothing in particular: {}",
        harness.screen()
    );
}

#[tokio::test]
async fn the_trace_shows_the_events_the_session_log_is_made_of() {
    let mut harness = Harness::new([ModelResponse::text("done")]);

    harness.send("go").await;
    harness.settle().await;
    harness.tab(Tab::Trace);

    let screen = harness.sized(120, 30);
    assert!(screen.contains("model.requested"), "{screen}");
    assert!(screen.contains("model.finished"), "{screen}");
    assert!(screen.contains("state.changed"), "{screen}");

    // nothing is cut off with an ellipsis in the middle of the part worth reading, which is what
    // the pane did while it was sharing forty columns with the context
    assert!(
        screen.contains("requesting → finished"),
        "a state change is truncated: {screen}"
    );
    assert!(
        screen.contains("/save keeps them all"),
        "the pane should say where the rest of them are: {screen}"
    );
}

#[tokio::test]
async fn every_event_the_session_recorded_is_on_the_trace_tab() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
        ModelResponse::text("and there it was"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "a thing")));

    harness.send("look").await;
    harness.settle().await;
    // the recount at the end of a turn is itself an event, and it is emitted by the outcome the
    // line above has just handed over
    harness.drain();
    harness.tab(Tab::Trace);
    let screen = harness.sized(120, 40);

    // the claim is the whole log, not a selection of it: whatever the runtime recorded, this tab
    // draws under the same name. Two exceptions, both of them nameable. The streaming fragments
    // are coalesced into one counting line and are not in the log either by default
    // (`Config::record_progress`), and the chat tab is where they are read; and `session.started`
    // is emitted by the kernel's constructor, before a subscriber to it can exist at all
    let recorded: std::collections::BTreeSet<String> = harness.app.kernel.with_history(|session| {
        session
            .records()
            .map(|record| record.event.name().to_owned())
            .collect()
    });
    assert!(recorded.len() > 8, "a turn records more than {recorded:?}");
    for name in recorded.iter().filter(|name| *name != "session.started") {
        assert!(
            screen.contains(name.as_str()),
            "`{name}` is not on the trace: {screen}"
        );
    }
}

#[tokio::test]
async fn the_trace_says_what_each_event_carries() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "dig", json!({ "where": "here" }))]),
        ModelResponse::text("a bone"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("dig", "a bone")));
    harness.send("dig").await;
    harness.settle().await;

    // the one event that carries content, and the only place the old text survives once the undo
    // window closes. It printed its own name against an empty line
    let id = harness.app.kernel.items()[0].id;
    harness
        .app
        .kernel
        .replace(id, "dig, please")
        .expect("the item is there");
    assert!(harness.app.kernel.undo().unwrap());
    harness.drain();

    harness.tab(Tab::Trace);
    let screen = harness.sized(110, 30);
    assert!(screen.contains("context.replaced"), "{screen}");
    assert!(screen.contains("it said: dig"), "{screen}");
    assert!(screen.contains("context.undone"), "{screen}");
    assert!(screen.contains("put back as they were"), "{screen}");

    // and nothing in the pane is a name with nothing beside it
    // counted, because a row the loop cannot read is skipped, and a screen of them passes
    let mut read = 0;
    for line in screen.lines().filter(|line| line.contains('.')) {
        let Some(name) = line.split_whitespace().find(|word| {
            word.contains('.') && word.chars().all(|c| c.is_ascii_lowercase() || c == '.')
        }) else {
            continue;
        };
        read += 1;
        let after = line.split_once(name).map(|(_, rest)| rest).unwrap_or("");
        assert!(
            after.trim_end_matches(['│', ' ', '█']).trim().len() > 1,
            "`{name}` says nothing: {line}"
        );
    }
    assert!(read > 0, "no event names on the trace: {screen}");
}

#[tokio::test]
async fn every_line_says_when_it_happened() {
    /// `HH:MM:SS` anywhere in a line - the pane is drawn inside a border, so it does not start
    /// in the first column.
    fn stamped(line: &str) -> bool {
        let glyphs: Vec<char> = line.chars().collect();
        glyphs.windows(8).any(|at| {
            at[2] == ':'
                && at[5] == ':'
                && [0, 1, 3, 4, 6, 7].iter().all(|n| at[*n].is_ascii_digit())
        })
    }

    let mut harness = Harness::new([ModelResponse::text("done")]);

    harness.send("go").await;
    harness.settle().await;
    harness.tab(Tab::Trace);

    // wide enough for the clock
    let screen = harness.sized(120, 30);
    // a line naming an event, `model.requested` and the like
    let names_an_event = |line: &str| {
        line.split_whitespace().any(|word| {
            word.split_once('.').is_some_and(|(kind, what)| {
                [kind, what].iter().all(|part| {
                    !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                })
            })
        })
    };
    let events: Vec<&str> = screen.lines().filter(|line| names_an_event(line)).collect();
    assert!(events.len() >= 3, "a turn is more than this: {screen}");
    let unstamped: Vec<&&str> = events.iter().filter(|line| !stamped(line)).collect();
    assert!(
        unstamped.is_empty(),
        "the trace should carry a time of day on every event: {unstamped:?}"
    );

    // and a window too narrow for it spends its columns on what happened rather than on when
    let narrow = harness.sized(48, 30);
    assert!(
        narrow.contains("model.requested"),
        "the names survive a narrow window: {narrow}"
    );
    assert!(
        !narrow.lines().any(stamped),
        "a narrow window should drop the clock, not the event: {narrow}"
    );
}

/// A detail that wraps hangs under the column its event's name is in, not under the row above.
///
/// note: the one pane whose promise is that a detail wraps rather than being cut, so the hang is
/// what makes a wrapped detail readable: the second row of a detail has to come back to where
/// the first one began, or the pane is a paragraph of prose with a couple of words of name
/// against its left. The column in front is the clock; its width is what is being asserted, and it
/// is what a pane that puts the clock in front of one row and not the other gets wrong.
#[tokio::test]
async fn a_detail_that_wraps_hangs_under_the_column_its_name_is_in() {
    use std::time::SystemTime;

    use kamchatka::app::Traced;

    let mut harness = Harness::new([]);

    // long enough to wrap in a 120-column window, and with one word of its own at each end so
    // that the two rows can be found separately
    harness.app.trace.push_back(Traced {
        name: "tool.started".to_owned(),
        detail:
            "X0 alpha bravo charlie delta echo foxtrot golf hotel india juliett kilo lima mike \
                 november oscar"
                .to_owned(),
        wall: SystemTime::now(),
    });
    harness.tab(Tab::Trace);

    let screen = harness.sized(120, 20);
    // where each of these starts, in cells rather than bytes - the pane is drawn in a frame, and
    // the border and the `─` of the date row are what make a byte offset and a column disagree
    let column = |needle: &str| {
        let line = screen
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"));
        line[..line.find(needle).unwrap()].chars().count()
    };

    // `november` is the first word of the continuation, so where it is is where that row begins.
    // It has to be a row of its own for any of this to be about hanging
    let hanging = screen
        .lines()
        .filter(|line| line.contains("november"))
        .count()
        == 1
        && screen.lines().any(|line| line.contains("oscar"));
    assert!(
        hanging,
        "the detail should have wrapped into two rows: {screen}"
    );
    assert_eq!(
        column("X0"),
        column("november"),
        "the continuation hangs where the detail began: {screen}"
    );
    // ... and that is out past the name's column, so a detail can never be read as part of the
    // name above it
    assert!(
        column("X0") > column("tool.started"),
        "the detail starts out past the name's column: {screen}"
    );
}

#[tokio::test]
async fn a_run_that_outlasts_a_day_says_which_day_each_line_is_on() {
    use std::time::{Duration, SystemTime};

    use kamchatka::app::Traced;

    let mut harness = Harness::new([ModelResponse::text("done")]);
    harness.send("go").await;
    harness.settle().await;

    // the shape of run this clock is for: one that was still going the next morning. Without the
    // date these two are both `00:00:01` and nothing on the screen tells them apart
    let midnight = SystemTime::UNIX_EPOCH + Duration::from_secs(1_789_171_201);
    harness.app.trace.clear();
    for (n, name) in ["tool.started", "tool.finished"].into_iter().enumerate() {
        harness.app.trace.push_back(Traced {
            name: name.to_owned(),
            detail: "the long one".to_owned(),
            wall: midnight + Duration::from_secs(86_400 * n as u64),
        });
    }

    harness.tab(Tab::Trace);
    let screen = harness.sized(120, 30);

    let dates: Vec<&str> = screen
        .lines()
        .filter(|line| line.contains("──") && line.contains("-"))
        .collect();
    assert!(
        dates.len() >= 2,
        "two days should be marked, found {}: {screen}",
        dates.len()
    );
    assert_ne!(
        dates[0], dates[1],
        "the second day should be a different date: {screen}"
    );
    // and each is a rule out to the pane's edge, so it reads as a break between days rather than as
    // a row that lost its columns
    for date in &dates {
        assert!(date.trim_end().ends_with("─│"), "{date}");
    }
}

/// The trace is a log, so it is read backwards from its newest line, and every key moves one
/// amount in one direction: `pgup` and `pgdn` take a whole window at a time, and `end` - or `G`,
/// which is what it is called on every other list here - is the way back to the newest line from
/// wherever the reading has got to.
///
/// note: read off the rows rather than off a figure the pane prints, because the trace says how
/// many events there are and not which window of them is on the screen. Each row carries the item
/// it accounts for, so the rows say where the reading has got to.
#[tokio::test]
async fn the_trace_pages_a_window_at_a_time_and_end_returns_to_the_newest_line() {
    let mut harness = Harness::new([]);
    for n in 0..400 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("line {n} of the session")));
    }
    harness.drain();
    // the chat first, as a session opens on it: its pane is shorter than this one, and a page here
    // went by its height
    harness.screen();
    harness.tab(Tab::Trace);

    /// The item numbers the pane is currently drawing, oldest first.
    fn drawn(harness: &mut Harness) -> Vec<usize> {
        let screen = harness.screen();
        let ids = screen
            .match_indices('[')
            .filter_map(|(at, _)| {
                let digits: String = screen[at + 1..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.parse().ok()
            })
            .collect::<Vec<_>>();
        assert!(!ids.is_empty(), "the trace is drawing rows: {screen}");
        ids
    }

    let newest = 400;
    let fresh = drawn(&mut harness);
    assert_eq!(
        fresh.last().copied(),
        Some(newest),
        "a fresh trace is read from its newest line: {fresh:?}"
    );
    assert!(
        fresh.len() < 400,
        "and there is more than a window of it: {fresh:?}"
    );

    // one page up, and one page back. The window moves by itself, so the reading has to move with
    // it - a pgup that only moved the reading would put a hole where the newest line was
    harness.press(KeyCode::PageUp).await;
    let up = drawn(&mut harness);
    assert!(
        !up.contains(&newest),
        "pgup should have taken a whole window off the newest line: {up:?}"
    );
    assert!(
        up.len() > 1 && up[1] - up[0] == 1,
        "and what is left is the top of that window rather than a hole in it: {up:?}"
    );
    assert!(
        up.last() < fresh.first(),
        "a whole window, not a line: nothing on it was on the one before: {up:?} {fresh:?}"
    );

    harness.press(KeyCode::PageDown).await;
    assert_eq!(
        drawn(&mut harness).last().copied(),
        Some(newest),
        "pgdn is the way back to where it was"
    );

    // a line at a time, both ways
    harness.press(KeyCode::Up).await;
    assert_eq!(
        drawn(&mut harness).last().copied(),
        Some(newest - 1),
        "up moves one line: {:?}",
        drawn(&mut harness)
    );
    harness.press(KeyCode::Char('j')).await;
    assert_eq!(
        drawn(&mut harness).last().copied(),
        Some(newest),
        "`j` is the same key"
    );

    // `g` parks it at the top, so the oldest line is on the screen - and `G` and `end`, which are
    // one key there and the same key here, are the way back from wherever the reading got to
    harness.press(KeyCode::Char('g')).await;
    assert_eq!(
        drawn(&mut harness).first().copied(),
        Some(1),
        "`g` is the top of the log"
    );

    for key in [KeyCode::Char('G'), KeyCode::End] {
        harness.press(KeyCode::Char('g')).await;
        harness.press(key).await;
        assert_eq!(
            drawn(&mut harness).last().copied(),
            Some(newest),
            "{key:?} is the newest line, and the way back without paging down through everything \
             that arrived"
        );
    }
}

/// A switch of model says the address beside each name, and only where the two differ by it.
///
/// note: the address is the only thing telling a switch that kept the model's name but moved to
/// another endpoint from one that changed model where it was. Printing both addresses on every
/// switch is noise the great majority of the time; printing neither loses the switch entirely,
/// and this pane is where somebody reading a session finds out what it was talking to.
#[tokio::test]
async fn a_switch_of_model_names_the_address_only_where_the_two_differ_by_it() {
    let mut harness = Harness::new([]);
    let info = |model: &str, endpoint: &str| {
        Some(
            nachalnik::ModelInfo::new("openai-compatible", model)
                .with_endpoint(endpoint.to_owned()),
        )
    };

    // the name went and the address stayed, which is the switch that needs no address saying
    harness.app.on_event(Event::ModelChanged {
        from: info("first", "http://one.test/v1"),
        to: info("second", "http://one.test/v1"),
    });
    // and the other way about: the name held and the endpoint moved
    harness.app.on_event(Event::ModelChanged {
        from: info("kept", "http://one.test/v1"),
        to: info("kept", "http://two.test/v1"),
    });

    harness.tab(Tab::Trace);
    let screen = harness.sized(120, 30);
    let row = |wanted: &str| {
        screen
            .lines()
            .find(|line| line.contains(wanted))
            .unwrap_or_else(|| panic!("`{wanted}` is not on the trace: {screen}"))
    };

    let named = row("first → second");
    assert!(
        !named.contains("http://"),
        "one address for the two names, said neither of the times: {named}"
    );
    let moved = row("kept at http://one.test/v1");
    assert!(
        moved.contains("http://two.test/v1"),
        "a switch that kept the name has to say where it went: {moved}"
    );
}

/// A rule the policy was given is the yellow of the question it answers, on the trace as a
/// permission is.
#[tokio::test]
async fn a_rule_on_the_trace_is_the_colour_of_a_permission() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .record_rule("exec:run", nachalnik::Verdict::Allow, None, false);
    harness.drain();
    harness.tab(Tab::Trace);

    assert_eq!(
        harness.style_of("policy.ruled").0,
        Color::Yellow,
        "{}",
        harness.screen()
    );
}

/// A client filtering the trace is told the same lines `/` leaves, by numbers that keep naming
/// the same lines while the oldest drop off the ring.
///
/// note: the numbers are counted from the session's first line, so a line keeps its number after
/// the four hundred before it have gone; a position in the ring would name another line by then.
#[tokio::test]
async fn a_client_filtering_the_trace_names_the_lines_by_number() {
    let mut harness = Harness::new([]);
    let from = harness.app.trace.len() as u64;
    harness.app.trace("thing.happened", "a walrus went by");
    // a continuation is kept with the line it continues
    harness.app.trace("", "and it was large");
    harness.app.trace("thing.happened", "nothing to see");

    let walrus = kamchatka::app::Search::of("walrus");
    assert_eq!(harness.app.trace_found(&walrus), vec![from, from + 1]);
    // the same lines as the trace tab's own filter
    harness.tab(Tab::Trace);
    harness.press(KeyCode::Char('/')).await;
    harness.type_in("walrus").await;
    let shown: Vec<_> = harness
        .app
        .traced()
        .iter()
        .map(|event| event.detail.clone())
        .collect();
    assert_eq!(shown, ["a walrus went by", "and it was large"]);

    // push the first walrus off the ring, and add another: the new one is numbered past the end,
    // and the old numbers are gone rather than reused
    for _ in 0..400 {
        harness.app.trace("thing.happened", "filler");
    }
    harness.app.trace("thing.happened", "a second walrus");
    assert_eq!(harness.app.trace_found(&walrus), vec![from + 403]);
}
