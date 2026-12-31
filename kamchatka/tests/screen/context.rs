//! The context tab: what it lists, what each row says, and what changing a row does.
//!
//! note: the tab this program exists for, so it gets the most of these. What is being checked
//! throughout is that the screen and the next request agree - a row that says an item is going
//! is a row whose item is in `preview_request`, and one that says it is not names the reason in
//! the projector's own words rather than in the screen's.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use crossterm::event::KeyCode;
use kamchatka::app::{Focus, Tab};
use nachalnik::{
    Calibration, ContextItem, ContextState, ModelResponse, Projection, Projector,
    test::{ConstTool, call},
};
use ratatui::style::Modifier;
use serde_json::json;

use crate::harness::{Harness, grouped};

#[tokio::test]
async fn every_item_in_the_context_is_on_the_screen_with_what_it_costs() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("src/parser.rs", "fn parse() {}").pinned());
    harness.app.kernel.push(ContextItem::user("what is this?"));
    harness.tab(Tab::Context);

    let screen = harness.screen();

    // the identifier, the label and what it costs in the next request, for each of them, on its
    // own row
    let going = harness.app.going();
    for item in harness.app.kernel.items() {
        let row = screen
            .lines()
            .find(|line| line.contains(&*item.label))
            .unwrap_or_else(|| panic!("{} is not listed: {screen}", item.label));
        let words: Vec<&str> = row.split(|c: char| c.is_whitespace() || c == '│').collect();
        assert!(words.contains(&&*item.id.to_string()), "{row}");
        let cost = going.costs[&item.id];
        assert!(cost > 0, "{row}");
        assert!(words.contains(&&*cost.to_string()), "{row}");
    }
    // the pin is visible as a pin, rather than only being true somewhere
    let pinned = screen
        .lines()
        .find(|line| line.contains("src/parser.rs"))
        .expect("the file is listed");
    assert!(pinned.contains('▪'), "{pinned}");
}

#[tokio::test]
async fn taking_an_item_out_of_the_next_request_takes_it_out_of_the_next_request() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("secrets.txt", "hunter2"));
    harness.app.kernel.push(ContextItem::user("hello"));

    let before = harness.app.kernel.preview_request().unwrap();
    assert!(format!("{:?}", before.messages).contains("hunter2"));

    // to the context tab, pick the file, and walk it out one press at a time
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    // once: elided. What it says is out of the request, and a marker stands where it was
    harness.press(KeyCode::Char(' ')).await;
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(!sent.contains("hunter2"), "the request still carries it");
    assert!(
        sent.contains("removed from view by the user"),
        "and says where it went: {sent}"
    );
    assert_eq!(harness.app.kernel.items()[0].state, ContextState::Elided);

    // and the screen says so, rather than the item simply disappearing
    let screen = harness.screen();
    let row = screen
        .lines()
        .find(|line| line.contains("secrets.txt"))
        .expect("an elided item is still listed");
    assert!(row.contains('…'), "{row}");

    // twice: excluded, and now there is nothing of it in the request at all
    harness.press(KeyCode::Char(' ')).await;
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(
        !sent.contains("hunter2") && !sent.contains("removed from view"),
        "{sent}"
    );
    assert_eq!(
        harness.app.kernel.items()[0].state,
        ContextState::Excluded,
        "and the item is still there, in a state that says why"
    );
    let screen = harness.screen();
    let row = screen
        .lines()
        .find(|line| line.contains("secrets.txt"))
        .expect("an excluded item is still listed");
    assert!(row.contains('-'), "{row}");

    // three times: back where it started, on the same key
    harness.press(KeyCode::Char(' ')).await;
    let again = harness.app.kernel.preview_request().unwrap();
    assert!(format!("{:?}", again.messages).contains("hunter2"));
    assert_eq!(harness.app.kernel.items()[0].state, ContextState::Active);
}

#[tokio::test]
async fn a_panel_that_promises_the_bytes_does_not_reflow_the_spaces_out_of_them() {
    let mut harness = Harness::new([]);
    // a run of spaces on a line long enough that the panel has to fold it - which is exactly
    // where a wrapper that split on whitespace used to collapse every run into one. `/payload`
    // and `/raw` say they show the bytes, and a file's indentation is spaces in a row
    let padded = format!(
        "def f():{}return 1, and then {}",
        " ".repeat(8),
        "x ".repeat(40)
    );
    harness
        .app
        .kernel
        .push(ContextItem::file("indented.py", padded));

    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Enter).await;

    let screen = harness.sized(60, 30);
    assert!(
        screen.contains("def f():        return 1,"),
        "the indentation was re-flowed away: {screen}"
    );
}

#[tokio::test]
async fn an_item_that_is_not_going_into_the_request_says_why_where_it_is_listed() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));

    harness.send("/exclude files").await;
    harness.tab(Tab::Context);

    // "why is that out?" is a question about the thing you are looking at, so it is answered
    // on its row rather than only in the request preview
    let screen = harness.screen();
    assert!(
        screen.contains("excluded: at the terminal, by `files`"),
        "{screen}"
    );
}

/// The header's columns stand over the rows' columns, with the kind column and without it.
///
/// note: the header and the rows are formatted apart, and each is a run of bare widths that has to
/// add up to the other's. A width changed on one side alone would leave every figure under the
/// wrong heading, and nothing else would notice.
#[tokio::test]
async fn the_context_headings_stand_over_their_columns_at_any_width() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));
    harness.app.kernel.push(ContextItem::user("what is this?"));
    harness.send("/exclude files").await;
    harness.tab(Tab::Context);

    // wide enough for the kind column, and narrow enough to drop it
    for width in [120, 80] {
        let screen = harness.sized(width, 30);
        let row_of = |needle: &str| -> Vec<char> {
            screen
                .lines()
                .find(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("no row with `{needle}`: {screen}"))
                .chars()
                .collect()
        };
        let head = row_of("sending");
        let at = |needle: &str| {
            let line: String = head.iter().collect();
            line[..line.find(needle).expect("in the header")]
                .chars()
                .count()
        };
        let sending = at("sending") + "sending".len();
        let held = at("held") + "held".len();
        let says = at("what it says");

        let going = row_of("what is this?");
        let out = row_of("a.rs");
        for (row, figure) in [(&going, sending), (&out, held)] {
            let line: String = row.iter().collect();
            assert!(
                row[figure - 1].is_ascii_digit(),
                "a figure ends under its heading: {line}"
            );
            assert_eq!(row[figure], ' ', "and goes no further: {line}");
        }
        let tail = |row: &[char]| row[says..].iter().collect::<String>();
        assert!(
            tail(&going).starts_with("what is this?"),
            "{}",
            tail(&going)
        );
        assert!(tail(&out).starts_with("excluded"), "{}", tail(&out));
    }
}

/// The tab's footer says how much of the context the model is *not* being shown.
///
/// note: counted by what the request carries rather than by what it does not, because the row
/// beside each item has to agree with it and the two are read off different things - the state
/// and the projection. A tab holding three items with one excluded says `1 not going`, and a
/// count that had the two the other way round would say `2` and blame two items that are going.
#[tokio::test]
async fn the_context_footer_counts_what_is_not_going_rather_than_what_is() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));
    harness.app.kernel.push(ContextItem::file("b.rs", "two"));
    harness.app.kernel.push(ContextItem::file("c.rs", "three"));

    harness.tab(Tab::Context);
    assert!(
        harness.screen().contains("3 items, all going"),
        "nothing has been taken out yet: {}",
        harness.screen()
    );

    let b = harness.app.kernel.items()[1].id;
    harness
        .app
        .kernel
        .set_state([b], ContextState::Excluded, Some("by hand".into()));

    let screen = harness.screen();
    assert!(
        screen.contains("3 items, 1 not going"),
        "one of three is out, and the line names that one: {screen}"
    );
    // and the other way round is a different sentence, not the same figure
    assert!(!screen.contains("2 not going"), "{screen}");
}

/// `/exclude 2-4` takes both ends and what is between them, and nothing either side.
#[tokio::test]
async fn a_range_takes_both_ends() {
    let mut harness = Harness::new([]);
    let ids: Vec<_> = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]
        .into_iter()
        .map(|path| harness.app.kernel.push(ContextItem::file(path, "x")))
        .collect();

    harness
        .send(&format!("/exclude {}-{}", ids[1], ids[3]))
        .await;

    assert!(harness.screen().contains("3 item(s) are now excluded"));
    let states: Vec<_> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.state)
        .collect();
    assert_eq!(
        states,
        [
            ContextState::Active,
            ContextState::Excluded,
            ContextState::Excluded,
            ContextState::Excluded,
            ContextState::Active,
        ]
    );
}

#[tokio::test]
async fn a_command_that_names_items_by_selector_reports_what_it_matched() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));
    harness.app.kernel.push(ContextItem::file("b.rs", "two"));

    harness.send("/exclude files").await;

    assert!(harness.screen().contains("2 item(s) are now excluded"));
    assert!(
        harness
            .app
            .kernel
            .items()
            .iter()
            .all(|item| item.state == ContextState::Excluded)
    );

    // and the undo the runtime keeps is one keystroke away, from the context tab
    harness.tab(Tab::Context);
    harness.press(KeyCode::Char('u')).await;
    assert!(
        harness
            .app
            .kernel
            .items()
            .iter()
            .all(|item| item.state == ContextState::Active)
    );
}

/// `/pin` pins, which is the one state `/exclude` and `/reset_state` cannot reach, and it says so.
///
/// note: the three commands are one function and one match on the verb, so a verb that stops
/// matching does not stop - it falls to the last arm and does that instead. `/pin` on an item
/// would have reported a line, said the right count, and left the item restored, which is what
/// `/reset_state` was asked to do. The state is the whole of what a pin is, so that is what is read
/// back.
#[tokio::test]
async fn a_pin_pins() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "worth keeping"));

    harness.send("/pin 1").await;

    assert_eq!(
        harness.app.kernel.items()[0].state,
        ContextState::Pinned,
        "pinned, rather than restored or left as it was"
    );
    assert!(
        harness.screen().contains("1 item(s) are now pinned"),
        "{}",
        harness.screen()
    );
}

/// An edit changes what the model reads, in place, and what it said is still readable.
///
/// note: it used to supersede - a second item, with the old one left marked `~` - and what
/// this asserted was that second row. The row said what the `v1` page under `enter` already
/// said, and buying it cost an identifier the model may be holding, a state to carry over by
/// hand and a `replaces` hint for the conversation to read. So: one item, one identifier, and
/// the words it used to say a page rather than a row.
#[tokio::test]
async fn editing_an_item_changes_what_the_model_reads_and_keeps_what_it_said() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "the wrong note"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    harness.press(KeyCode::Char('e')).await;
    // the prompt now holds what the item says, and says so
    assert!(
        harness.screen().contains("editing [1]"),
        "{}",
        harness.screen()
    );
    assert_eq!(harness.app.input.lines(), ["the wrong note"]);

    harness.send("s").await;

    // the request carries the edit, and only the edit
    let request = harness.app.kernel.preview_request().unwrap();
    let sent = format!("{:?}", request.messages);
    assert!(sent.contains("the wrong notes"), "{sent}");
    assert_eq!(
        sent.matches("the wrong note").count(),
        1,
        "both versions went into the request: {sent}"
    );

    // one item, with the number it had: nothing was appended, and nothing the model is holding
    // a reference to has moved
    let items = harness.app.kernel.items();
    assert_eq!(items.len(), 1, "an edit is not a second item: {items:#?}");
    assert_eq!(items[0].id.0, 1);
    assert_eq!(items[0].state, ContextState::Active);
    // whose hand it was, on the item itself - `context` writes the same key saying `context`, and a
    // model reading this should never find its own tool credited with a sentence a person wrote
    assert_eq!(items[0].meta["revised"]["by"], "user");

    // and what it said before is a page under `enter` rather than a row of its own, on an item
    // whose `as stored` page opens saying who rewrote it
    harness.drain();
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(screen.contains("│ v1"), "{screen}");
    assert!(screen.contains("rewritten by `user`"), "{screen}");
}

/// An ordered turn is read back with its call among its blocks, and its text block beside it.
///
/// note: `Content::to_text` is the *text* of such a turn, which is right on the wire and wrong on
/// this page, which exists to show what the item holds. Without the arm for a call block the row
/// reads `call:` and nothing - the block's own name, and no trace of the tool, the arguments or
/// the identifier it will be answered under.
#[tokio::test]
async fn an_ordered_turn_is_read_back_with_its_call_and_its_text() {
    let mut harness = Harness::new([ModelResponse::blocks(vec![
        nachalnik::Block::text(nachalnik::Content::text("reading both of them")),
        nachalnik::Block::Call(call("r1", "dig", json!({ "where": "here" }))),
    ])]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("dig", "a bone")));
    harness.send("go").await;
    harness.settle().await;

    // the turn is the second item, and `enter` opens the faces of it
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Enter).await;
    let screen = harness.flat();

    assert!(
        screen.contains(r#"call: dig({"where":"here"})"#),
        "a call block reads as the call it is, and not as its name alone: {screen}"
    );
    assert!(
        screen.contains("reading both of them"),
        "and the text block beside it is still read: {screen}"
    );
    assert!(
        !screen.contains("text: reading both of them"),
        "a text block is the turn speaking, and does not name itself for nothing: {screen}"
    );
}

/// `e` on a turn that is nothing but a tool call says why it cannot, rather than opening an
/// empty prompt over it.
///
/// note: the call is on the item's *kind*, beside the content, and `Kernel::replace` writes
/// content - so `e` could never have reached the thing on the screen. What it did instead was
/// open a box titled `editing [2]` holding the turn's content, which for a call-only turn is the
/// empty string; somebody who pressed `e` on a row reading `dig({"where":"here"})` got a blank
/// prompt and no account of why. Committing into it was worse than useless: it wrote a sentence
/// onto a turn whose call it had not touched, so the turn then said one thing and did another.
///
/// note: it is answered on this tab, in a panel over the row it is about, and not as a line on
/// the conversation where every other note the pane raises goes. The chat is not the tab somebody
/// is looking at when they press `e` on a context row, so a note there read as a key that did
/// nothing at all - which is the same failure as the empty box, one tab along.
///
/// note: what is asserted is that the keys did not move and that the answer is on the screen the
/// key was pressed on, because that is the half a wording change cannot break. The panel is
/// checked for the row it names rather than for its prose.
#[tokio::test]
async fn a_turn_that_is_only_a_tool_call_cannot_be_edited_and_says_so() {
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

    // the turn is the second item, and its row is the one showing the call
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('e')).await;

    assert!(
        harness.app.editing.is_none(),
        "the prompt should not have been armed over an item it cannot put back"
    );
    assert_eq!(
        harness.app.focus,
        Focus::Body,
        "and the keys should still be on the pane"
    );
    // the answer is on this tab, over the row it is about, rather than on the conversation
    let panel = harness.flat();
    assert!(panel.contains("[2] cannot be edited"), "{panel}");
    assert!(panel.contains("tool call and nothing else"), "{panel}");
    assert!(
        panel.contains("space") && panel.contains("enter"),
        "the keys that do work: {panel}"
    );
    assert!(
        harness
            .app
            .loose
            .iter()
            .all(|entry| !entry.text.contains("cannot be edited")),
        "the conversation is not where this belongs"
    );

    // the item is untouched: an `e` that refuses credits no hand and rewrites nothing
    let turn = &harness.app.kernel.items()[1];
    assert!(turn.meta.get("revised").is_none(), "{:?}", turn.meta);
    assert!(
        turn.content.to_text().trim().is_empty(),
        "{:?}",
        turn.content
    );
    assert_eq!(turn.calls().count(), 1, "the call is still there");

    // any key closes it, as it does every panel
    harness.press(KeyCode::Esc).await;
    assert!(harness.app.overlay.is_none(), "{}", harness.flat());

    // and the result of that call is still editable, because its content is the whole of it
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some(), "a tool result is text");
    assert_eq!(harness.app.input.lines(), ["a bone"]);
}

/// A turn that said something *and* asked for a call can still be edited, because what `e` writes
/// is the sentence.
///
/// note: the call is on the item's kind and editing writes content, so what an edit cannot reach is
/// the call and not the turn. Refusing the whole turn because it carries a call would refuse the
/// half of it a person can reach, over a turn that is mostly words.
#[tokio::test]
async fn a_turn_that_also_said_something_can_be_edited() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::assistant(
        "let me look",
        vec![nachalnik::ToolCall::new(
            "c1",
            "dig",
            json!({ "where": "here" }),
        )],
    ));

    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char('e')).await;

    assert!(
        harness.app.editing.is_some(),
        "a turn with words in it has a box to edit them in: {}",
        harness.flat()
    );
    assert_eq!(harness.app.input.lines(), ["let me look"]);
}

#[tokio::test]
async fn a_selector_with_nothing_to_select_teaches_the_language() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("hello"));

    harness.send("/exclude").await;

    // an error saying the empty string is not a selector is true and useless; this is where
    // somebody goes looking for the grammar
    let screen = harness.sized(110, 40);
    assert!(screen.contains("tool:fs:latest"), "{screen}");
    assert!(screen.contains("state:excluded"), "{screen}");
    // and the forms it advertises really are forms
    for form in ["all", "state:excluded", "tool:fs:latest", "17"] {
        assert!(
            form.parse::<nachalnik::selectors::Selector>().is_ok(),
            "the help offers `{form}`, which does not parse"
        );
    }
}

#[tokio::test]
async fn an_item_can_be_reached_by_the_number_it_is_shown_under() {
    let mut harness = Harness::new([]);
    for i in 0..12 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    // the number in the first column is the one every note names and `/exclude` takes, so it is
    // the one that should get you there
    harness.press(KeyCode::Char('9')).await;
    harness.press(KeyCode::Char('G')).await;

    assert_eq!(harness.app.kernel.items()[harness.app.selected].id.0, 9);
    // and the digits do not linger to derail the next key
    assert!(harness.app.count.is_empty());
}

/// The paging keys move a screenful at a time, and a half of one is what this many rows is.
///
/// note: `viewport` is what the last frame measured on the *chat* pane, and it is what both
/// paging arms here count from - so what is asserted is not that the number is right but that
/// the two keys and the row they are standing on are in step. Deleting an arm, or dividing by
/// something else, leaves a `pgdn` that moves one row or none, which reads on the screen as a
/// key that does not work.
///
/// note: the row is read back off the context through the selection rather than off the screen,
/// because the list scrolls itself to keep the selected row visible - so which row is highlighted
/// on the frame is the question either way, and the context is where it is unambiguous.
#[tokio::test]
async fn the_paging_keys_move_the_context_by_a_screenful_and_no_further() {
    let mut harness = Harness::new([]);
    for i in 0..60 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    // a frame on the chat pane, because that is the one the key counts from: the context pane
    // reports how many rows it drew without recording how many fit
    harness.tab(Tab::Chat);
    harness.screen();
    harness.tab(Tab::Context);
    assert!(
        harness.app.viewport >= 2,
        "the fixture wants a pane with rows in it: {}",
        harness.app.viewport
    );
    let half = harness.app.viewport.max(2) / 2;

    // from the first row, `pgdn` lands half a screen down - several rows on, and not one
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.selected, half);

    // and `pgup` puts it back where it was rather than somewhere above it
    harness.press(KeyCode::PageUp).await;
    assert_eq!(harness.app.selected, 0);

    // neither end runs off: `pgdn` stops on the last item, `pgup` on the first
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.selected, half);
    harness.press(KeyCode::End).await;
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.selected, 59);
    harness.press(KeyCode::PageUp).await;
    assert_eq!(harness.app.selected, 59 - half);

    // and the row under the keys is the row the pane names: halfway is not somewhere else
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::PageDown).await;
    let shown = harness.screen();
    let row = format!("{:>3} ", half + 1);
    assert!(shown.contains(&row), "{shown}");
    assert!(
        harness
            .style_of(row.trim_start())
            .1
            .contains(Modifier::REVERSED),
        "the item numbered {} should be the highlighted one: {shown}",
        half + 1
    );
}

/// `j` and `k` walk the rows, and so do the arrows; one of each is the same key twice.
///
/// note: deleting either arm of the up key leaves `up` doing nothing at all - the arm is the whole
/// of it, `saturating_sub` on its own - and `k` is the letter somebody with their hands on the
/// home row reaches for.
#[tokio::test]
async fn the_up_keys_move_the_context_up_one_row_at_a_time() {
    let mut harness = Harness::new([]);
    for i in 0..6 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    harness.tab(Tab::Context);
    harness.press(KeyCode::End).await;
    assert_eq!(harness.app.selected, 5);

    for (key, at) in [(KeyCode::Char('k'), 4), (KeyCode::Up, 3)] {
        harness.press(key).await;
        assert_eq!(harness.app.selected, at, "{key:?} did not move up");
    }

    // and up off the first row is the first row
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Up).await;
    assert_eq!(harness.app.selected, 0, "up ran off the top");
    harness.press(KeyCode::Char('k')).await;
    assert_eq!(harness.app.selected, 0, "`k` ran off the top");
}

#[tokio::test]
async fn editing_an_item_leaves_it_doing_whatever_it_was_doing() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("big.log", "a wall of output"));
    harness.app.kernel.push(ContextItem::user("hello"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    // take it out - twice, past the marker - then change what it says
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Char('e')).await;
    harness.send("a shorter wall").await;

    // editing decides what an item says, not whether it is sent. A supersession had to carry
    // this over by hand and twice did not - a pruned item came back Active and quietly put
    // itself in the next request, the excluded whole of one promoted all of an oversized output
    // into it - and a replacement never touches the state at all
    let items = harness.app.kernel.items();
    let edited = items.first().expect("the item that was edited");
    assert_eq!(edited.state, ContextState::Excluded);
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(!sent.contains("shorter wall"), "{sent}");
}

/// `y` hands the whole of an item to the terminal, which is not what is on the screen.
///
/// note: the thing this is for. A selection dragged across the chat pane takes the frame down
/// both sides of every line with it, the wrapping of whatever width the window was, and none of
/// what has scrolled out of view - so pasting a model's answer meant deleting a `│` from the
/// front and the back of forty lines. What the context holds has none of that, and the item here
/// is deliberately wider than any window and taller than the pane.
///
/// note: the `App` sets the text and the loop that owns the terminal writes the escape, so what
/// this can check is the half that is this program's. `clipboard::sequence` is where the other
/// half is pinned, and whether the terminal took it is a thing neither can find out.
#[tokio::test]
async fn y_hands_the_whole_of_an_item_to_the_terminal_rather_than_what_is_drawn_of_it() {
    let mut harness = Harness::new([]);
    let wide = format!(
        "a line of an answer that is wider than any window {}",
        "x".repeat(400)
    );
    let tall = std::iter::repeat_n(wide.as_str(), 60)
        .collect::<Vec<_>>()
        .join("\n");
    harness
        .app
        .kernel
        .push(ContextItem::user("what does it say?"));
    let long = harness.app.kernel.push(ContextItem::assistant(
        nachalnik::Content::text(tall.clone()),
        Vec::new(),
    ));
    harness.tab(Tab::Context);

    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Char('y')).await;

    assert_eq!(
        harness.app.clipboard.as_deref(),
        Some(tall.as_str()),
        "the item's own text, whole and unwrapped"
    );
    // and it says what it did rather than that the clipboard now holds it, which is the thing
    // this program cannot see. On the chat tab, where everything this program says goes
    harness.tab(Tab::Chat);
    let said = harness.flat();
    assert!(
        said.contains(&format!("[{long}] to the clipboard")),
        "{said}"
    );

    // the same act from the chat tab, where the keys belong to the prompt: `/copy` with nothing
    // after it takes the last thing the model said
    harness.app.clipboard = None;
    harness.app.submit("/copy").await;
    assert_eq!(harness.app.clipboard.as_deref(), Some(tall.as_str()));

    // a number takes that item, and a word is refused rather than read as a label: a paste is not
    // something anybody checks before using it
    harness.app.clipboard = None;
    harness.app.submit("/copy 1").await;
    assert_eq!(harness.app.clipboard.as_deref(), Some("what does it say?"));

    harness.app.clipboard = None;
    let reply = harness.app.submit("/copy the answer").await;
    assert!(harness.app.clipboard.is_none());
    let said: String = reply.said.iter().map(|entry| entry.text.clone()).collect();
    assert!(said.contains("takes an item number"), "{said}");
}

#[tokio::test]
async fn any_one_item_can_be_taken_out_of_the_request_or_pinned_against_compaction() {
    let mut harness = Harness::new([]);
    for text in ["the first", "the second", "the third"] {
        harness.app.kernel.push(ContextItem::user(text));
    }
    harness.tab(Tab::Context);

    // one at a time, by picking it: the second out of the next request - two presses, since the
    // first stops at the marker - and the third pinned. Neither is a sweep over everything, which
    // is the operation that is never what anybody wants
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('p')).await;

    let states: Vec<ContextState> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.state)
        .collect();
    assert_eq!(
        states,
        [
            ContextState::Active,
            ContextState::Excluded,
            ContextState::Pinned
        ]
    );

    // ... and what that means is on the wire: the excluded one is not in the request, and the
    // pinned one is something the kernel will refuse a compactor
    let request = harness.app.kernel.preview_request().expect("a request");
    let sent = format!("{:?}", request.messages);
    assert!(
        sent.contains("the first") && sent.contains("the third"),
        "{sent}"
    );
    assert!(!sent.contains("the second"), "{sent}");

    // and every change is one keystroke from being undone
    harness.press(KeyCode::Char('u')).await;
    harness.press(KeyCode::Char('u')).await;
    harness.press(KeyCode::Char('u')).await;
    let restored: Vec<ContextState> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.state)
        .collect();
    assert_eq!(restored, [ContextState::Active; 3]);
}

/// Editing an elided item leaves it elided: the row says a marker is being sent, and an edit that
/// came back `Active` would be sending the new text against what the screen says.
#[tokio::test]
async fn editing_an_elided_item_does_not_quietly_send_the_edit() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("big.log", "a wall of output"));
    harness.app.kernel.push(ContextItem::user("hello"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    // one press: elided. Then rewrite what it says
    harness.press(KeyCode::Char(' ')).await;
    assert_eq!(harness.app.kernel.items()[0].state, ContextState::Elided);
    harness.press(KeyCode::Char('e')).await;
    harness.send("a shorter wall").await;

    let items = harness.app.kernel.items();
    let edited = items.first().expect("the item that was edited");
    assert_eq!(edited.state, ContextState::Elided);
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(!sent.contains("shorter wall"), "{sent}");

    // and `space` round the rest of the cycle - past excluded - is how you say you meant the
    // model to read it. On the same row: the edit did not move anywhere
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Char(' ')).await;
    let items = harness.app.kernel.items();
    assert_eq!(items.first().unwrap().state, ContextState::Active);
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(sent.contains("shorter wall"), "{sent}");
}

/// `esc` puts an edited item back the way it was, which is the other half of `enter` committing
/// it: the prompt is holding somebody's sentence in place of the item's, and every key that does
/// not commit it has to be able to take it away again.
#[tokio::test]
async fn esc_puts_an_edited_item_back_the_way_it_was() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "the original"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some());

    harness.type_in("something else").await;
    harness.press(KeyCode::Esc).await;

    assert!(harness.app.editing.is_none(), "the edit was abandoned");
    assert_eq!(harness.app.input.lines(), [""], "and the prompt is empty");
    assert_eq!(harness.app.focus, Focus::Body, "and the keys went back");
    // and the item says what it said: a sentence somebody typed and then withdrew is not a
    // rewrite, which is the whole difference between abandoning an edit and making one
    assert_eq!(
        harness.app.kernel.items()[0].content.to_text(),
        "the original"
    );
    assert!(harness.app.kernel.items()[0].meta.get("revised").is_none());
}

#[tokio::test]
async fn an_item_that_was_rewritten_can_still_be_read_as_it_was() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("the tool said 500"));
    let id = harness.app.kernel.items()[0].id;
    harness.drain();

    // what `context revise` does: replaced in place, keeping the number, so the old text exists
    // nowhere except the event that announced it going
    for said in ["the tool said 400", "the tool said 412"] {
        harness
            .app
            .kernel
            .replace(id, said)
            .expect("the item is there");
        harness.drain();
    }

    harness.tab(Tab::Context);
    harness.press(KeyCode::Enter).await;

    // it opens on what the item says now, which is what pressing enter always meant
    let screen = harness.screen();
    assert!(
        screen.contains("to the model │ as stored │ v2 │ v1"),
        "{screen}"
    );
    assert!(screen.contains("the tool said 412"), "{screen}");

    // and the versions are one key away, newest first
    harness.press(KeyCode::Right).await;
    let screen = harness.screen();
    assert!(screen.contains("version 2 of 3"), "{screen}");
    assert!(screen.contains("the tool said 400"), "{screen}");

    harness.press(KeyCode::Right).await;
    let screen = harness.screen();
    assert!(screen.contains("version 1 of 3"), "{screen}");
    assert!(screen.contains("the tool said 500"), "{screen}");

    // left goes back the way it came, and neither key closes the box
    harness.press(KeyCode::Left).await;
    let screen = harness.screen();
    assert!(screen.contains("the tool said 400"), "{screen}");

    // anything else still closes it
    harness.press(KeyCode::Esc).await;
    assert!(harness.app.overlay.is_none());
}

#[tokio::test]
async fn an_item_the_model_does_not_read_in_full_is_shown_as_the_model_gets_it() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("a long and expensive thing"));
    harness.app.kernel.push(ContextItem::user("and another"));
    let items = harness.app.kernel.items();
    let (elided, excluded) = (items[0].id, items[1].id);
    harness.app.kernel.set_state(
        [elided],
        ContextState::Elided,
        Some("summarised elsewhere".into()),
    );
    harness
        .app
        .kernel
        .set_state([excluded], ContextState::Excluded, Some("stale".into()));
    harness.drain();

    // an elided item goes in as a marker: the screen and the request say different things about
    // it, and the request's answer is the one somebody opened this to find
    harness.tab(Tab::Context);
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(
        screen.contains("[... summarised elsewhere ...]"),
        "{screen}"
    );
    assert!(!screen.contains("a long and expensive thing"), "{screen}");

    // what it still says is on the next page along
    harness.press(KeyCode::Left).await;
    let screen = harness.screen();
    assert!(screen.contains("a long and expensive thing"), "{screen}");

    // an excluded one is not in the request at all, and says so with the reason
    harness.press(KeyCode::Esc).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(
        screen.contains("this item is not in the request"),
        "{screen}"
    );
    assert!(screen.contains("excluded: stale"), "{screen}");
}

#[tokio::test]
async fn an_edit_keeps_what_the_item_used_to_say_on_the_item() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("the first draft"));
    harness.drain();

    // `e` replaces in place, so there is one row, one identifier, and one place to look for
    // what it used to say
    harness.tab(Tab::Context);
    harness.press(KeyCode::Char('e')).await;
    harness.press(KeyCode::Char('!')).await;
    harness.press(KeyCode::Enter).await;
    harness.drain();

    let items = harness.app.kernel.items();
    assert_eq!(items.len(), 1, "an edit is not a second item: {items:#?}");
    let edited = items[0].id;
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(screen.contains(&format!("[{edited}]")), "{screen}");
    assert!(screen.contains("│ v1"), "{screen}");
    harness.press(KeyCode::Right).await;
    let screen = harness.screen();
    assert!(screen.contains("the first draft"), "{screen}");
}

#[tokio::test]
async fn an_undone_rewrite_does_not_leave_the_same_text_on_two_pages() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("what it says"));
    let id = harness.app.kernel.items()[0].id;
    harness.drain();
    harness
        .app
        .kernel
        .replace(id, "what it says instead")
        .expect("the item is there");
    harness.drain();
    assert!(harness.app.kernel.undo().unwrap());
    harness.drain();

    // the version that was put back is now the current one, and a page saying so twice says
    // nothing
    harness.tab(Tab::Context);
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(screen.contains("what it says"), "{screen}");
    assert!(!screen.contains("v1"), "{screen}");
}

#[tokio::test]
async fn an_item_the_projector_drops_says_so_even_though_its_row_looks_healthy() {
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
    harness.tab(Tab::Context);

    // a turn recorded in the conventional three slots keeps its calls in its kind rather than in
    // its content, and reading only the content showed an empty box for a turn that was nothing
    // but calls
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(screen.contains(r#"dig({"where":"here"})"#), "{screen}");
    harness.press(KeyCode::Esc).await;

    // taking the turn out orphans its result, which the projector then has to drop - and nothing
    // about the result's own row says so, because as far as its state goes it is going
    let turn = harness.app.kernel.items()[1].id;
    harness
        .app
        .kernel
        .set_state([turn], ContextState::Excluded, Some("gone".into()));
    harness.drain();

    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Down).await;
    let row = harness.screen();
    assert!(
        row.lines()
            .any(|line| line.contains("tool_result") && line.contains(" · ")),
        "the row still reads as active: {row}"
    );

    harness.press(KeyCode::Enter).await;
    let screen = harness.screen();
    assert!(
        screen.contains("this item is not in the request"),
        "{screen}"
    );
    assert!(screen.contains("orphaned tool result"), "{screen}");
    // and what it holds is still one key away
    harness.press(KeyCode::Right).await;
    let screen = harness.screen();
    assert!(screen.contains("a bone"), "{screen}");
}

#[tokio::test]
async fn f_lists_only_what_the_next_request_carries_and_keeps_the_item_it_was_on() {
    // after a compaction most of the pane is items the model will never read again, and reading
    // past them to find the conversation is the thing this tab is for
    let mut harness = Harness::new([]);
    for text in ["first question", "second question", "third question"] {
        harness.app.kernel.push(ContextItem::user(text));
    }
    harness
        .app
        .kernel
        .push(ContextItem::file("dropped.rs", "fn gone() {}\n"));
    harness
        .app
        .kernel
        .push(ContextItem::file("kept.rs", "fn here() {}\n"));
    let items = harness.app.kernel.items();
    let (second, dropped) = (items[1].id, items[3].id);
    harness.app.kernel.set_state(
        [items[0].id, dropped],
        ContextState::Elided,
        Some("compacted to make room".into()),
    );
    harness.drain();
    harness.tab(Tab::Context);

    let all = harness.screen();
    assert_eq!(
        harness.app.listed().len(),
        5,
        "everything is listed to begin with"
    );
    assert!(all.contains("dropped.rs"), "{all}");
    assert_eq!(
        all.matches("compacted to make room").count(),
        2,
        "both pruned rows say why they are not being sent: {all}"
    );

    // stand on an item that survives the filter, so the selection has somewhere to stay
    harness.app.selected = 1;
    assert_eq!(harness.app.listed()[1].id, second);

    harness.press(KeyCode::Char('f')).await;
    let sending = harness.screen();
    assert!(
        !sending.contains("dropped.rs") && !sending.contains("compacted to make room"),
        "the pruned rows are gone: {sending}"
    );
    assert!(
        sending.contains("kept.rs") && sending.contains("second question"),
        "and everything still being sent is there: {sending}"
    );
    assert!(
        sending.contains("2 not being sent"),
        "the header says how many it is holding back: {sending}"
    );

    // the rows underneath moved, so the selection follows the item rather than the row number
    assert_eq!(
        harness.app.listed()[harness.app.selected].id,
        second,
        "still on the item it was on"
    );

    // and asking for one of the hidden ones by number says so, rather than "there is no item"
    harness.press(KeyCode::Char('4')).await;
    harness.press(KeyCode::Char('G')).await;
    let note = harness
        .app
        .loose
        .last()
        .map(|entry| entry.text.clone())
        .unwrap_or_default();
    assert!(
        note.contains(&format!("item [{}] is not being sent", dropped.0)),
        "a hidden item is not a missing one: {note:?}"
    );

    harness.press(KeyCode::Char('f')).await;
    let back = harness.screen();
    assert!(back.contains("dropped.rs"), "f puts them back: {back}");
    assert!(
        !back.contains("not being sent, hidden by f"),
        "and the header goes back to what it was: {back}"
    );
}

/// `f` filters by the projection the frame already made, rather than making another.
///
/// note: counted against the same frame with `f` off, so that what else a frame projects for is
/// not this test's business - only that the toggle adds nothing to it.
#[tokio::test]
async fn f_does_not_project_the_context_a_second_time_a_frame() {
    struct Counted(nachalnik::LinearProjector, AtomicUsize);

    impl Projector for Counted {
        fn project(&self, items: &[Arc<ContextItem>]) -> Projection {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.project(items)
        }
    }

    let mut harness = Harness::new([]);
    let counted = Arc::new(Counted(Default::default(), AtomicUsize::new(0)));
    harness.app.kernel.set_projector(counted.clone());
    harness.app.kernel.push(ContextItem::user("a question"));
    harness.drain();
    harness.tab(Tab::Context);

    let frame = |harness: &mut Harness| {
        let before = counted.1.load(Ordering::Relaxed);
        harness.screen();
        counted.1.load(Ordering::Relaxed) - before
    };
    let unfiltered = frame(&mut harness);
    harness.press(KeyCode::Char('f')).await;
    let filtered = frame(&mut harness);
    assert_eq!(
        filtered, unfiltered,
        "a frame with `f` on projected {filtered} time(s), and {unfiltered} with it off"
    );
}

/// Undo works when the pane is empty, which is the moment it is most needed.
///
/// note: the keys that pick a row need one, so the handler returns early when the list is empty -
/// and `u` went out with them. With `f` on, hiding the last row on the screen takes the row away
/// and the key that would put it back with it: the way out was `f` first, which nothing says. The
/// keys that are not about a row are answered before the pick.
#[tokio::test]
async fn the_undo_key_works_when_the_filter_has_emptied_the_pane() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("the only one"));
    harness.drain();
    harness.tab(Tab::Context);

    // `f` lists what is being sent; hiding the one item then empties the pane
    harness.press(KeyCode::Char('f')).await;
    harness.press(KeyCode::Char(' ')).await;
    assert!(
        harness.app.listed().is_empty(),
        "the one row should be hidden now"
    );

    harness.press(KeyCode::Char('u')).await;
    assert_eq!(
        harness.app.kernel.items()[0].state,
        ContextState::Active,
        "`u` is the way back and the empty pane swallowed it"
    );
}

/// `U` works when the pane is empty, which is the moment it is most needed.
///
/// note: the partner to `u` above, and the one a person is least likely to think is still there.
/// The two presses that empty the pane - taking the last row out of what is being sent, and
/// asking `f` for rows that are not going - both go into the undo stack, so the way back from
/// either is two keys and the first of them lands on an empty pane. Without the arm for it there,
/// the row stays where the first `u` put it and the second has nothing to do.
///
/// note: what is asserted is the state `u` left behind and the state `U` restores it to, read
/// through `f` - so that both are about what the next request carries rather than about what the
/// runtime happens to name on the way past.
#[tokio::test]
async fn the_redo_key_works_when_the_filter_has_emptied_the_pane() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("the only one"));
    harness.drain();
    harness.tab(Tab::Context);

    // `f` lists what is being sent, and taking the row out of it hides the row - which is why
    // the second press is with `f` off, where the row is still there to be pressed again
    harness.press(KeyCode::Char('f')).await;
    harness.press(KeyCode::Char(' ')).await;
    harness.press(KeyCode::Char('f')).await;
    harness.press(KeyCode::Char(' ')).await;
    assert_eq!(
        harness.app.kernel.items()[0].state,
        ContextState::Excluded,
        "the row should be out of the request altogether"
    );

    // and `f` on again empties the pane, which is the state both keys have to work in
    harness.press(KeyCode::Char('f')).await;
    assert!(
        harness.app.listed().is_empty(),
        "the pane should be holding nothing at all"
    );

    // one key back: the row is a marker in the request rather than nothing, and `f` still hides
    // it, so the pane is as empty as it was
    harness.press(KeyCode::Char('u')).await;
    assert_eq!(harness.app.kernel.items()[0].state, ContextState::Elided);
    assert!(
        harness.app.listed().is_empty(),
        "and the pane is empty again, which is the state `U` is reached in"
    );

    // and one key on, back to where it was
    harness.press(KeyCode::Char('U')).await;
    assert_eq!(
        harness.app.kernel.items()[0].state,
        ContextState::Excluded,
        "`U` is the way on from there, and the empty pane swallowed it"
    );
}

/// A key acts on a row the pane is holding, even when the pane got shorter under the selection.
///
/// note: the selection is a number into the rows as they were drawn, and a query typed after that
/// frame leaves it naming a row that is not there. `up` off the end of a list is the case that
/// says so - `end` and `down` both clamp themselves, so a selection one past the end only ever
/// arrives from a pane that shrank, and the key before it did nothing at all.
///
/// note: what is read back is what `enter` opens, rather than the number, because the number is
/// the thing that is wrong and the item is the thing somebody can see opened.
#[tokio::test]
async fn a_key_on_a_pane_that_got_shorter_acts_on_a_row_it_is_holding() {
    let mut harness = Harness::new([]);
    for text in ["first question", "second question", "third question"] {
        harness.app.kernel.push(ContextItem::user(text));
    }
    harness.drain();
    harness.tab(Tab::Context);

    // the bottom of a pane of three
    harness.press(KeyCode::End).await;
    assert_eq!(harness.app.selected, 2);

    // and then a query that leaves one row, pressed after the frame that measured three
    harness.press(KeyCode::Char('/')).await;
    harness.type_in("third").await;
    assert_eq!(harness.app.listed().len(), 1, "the query left one row");

    // `up` on the only row is that row, and `enter` then opens it: a selection off the end of the
    // pane would leave `up` one row along, so `enter` opens somebody else's row
    harness.press(KeyCode::Up).await;
    assert_eq!(
        harness.app.selected, 0,
        "`up` left the selection naming a row the pane is not holding"
    );

    harness.press(KeyCode::Enter).await;
    let open = harness.flat();
    assert!(
        open.contains("third question"),
        "`up` should have put the selection on the row the query left: {open}"
    );
    assert!(
        !open.contains("second question"),
        "and not on the row above it: {open}"
    );
}

/// The header counts what `f` is holding back, not what a search is also hiding.
///
/// note: the figure was every row `listed` dropped, which with a search running is the two filters
/// added together - so items going into the request were reported as not being sent, under a label
/// naming `f` as the reason. The empty pane already has a note about not making that claim; this
/// is the same claim one branch further on.
#[tokio::test]
async fn the_header_does_not_blame_f_for_rows_a_search_hid() {
    let mut harness = Harness::new([]);
    for text in ["first question", "second question", "third question"] {
        harness.app.kernel.push(ContextItem::user(text));
    }
    harness
        .app
        .kernel
        .push(ContextItem::file("dropped.rs", "fn gone() {}\n"));
    let items = harness.app.kernel.items();
    harness.app.kernel.set_state(
        [items[3].id],
        ContextState::Elided,
        Some("compacted to make room".into()),
    );
    harness.drain();
    harness.tab(Tab::Context);

    harness.press(KeyCode::Char('f')).await;
    assert!(
        harness.screen().contains("1 not being sent"),
        "one item is held back: {}",
        harness.screen()
    );

    // and with a query narrowing the rows as well, the figure is still about `f` alone
    harness.press(KeyCode::Char('/')).await;
    harness.type_in("second").await;
    let searched = harness.screen();
    assert!(
        searched.contains("1 not being sent"),
        "the query hid rows that are being sent, and the header blamed `f`: {searched}"
    );
}

#[tokio::test]
async fn a_figure_too_wide_for_its_column_does_not_run_into_the_one_beside_it() {
    // `keep_truncated_output` keeps the whole of what a tool produced, and what a tool can
    // produce has no ceiling: one `grep` that wandered into a build directory kept 11MB, and
    // the pane put `3,370,258` into a column budgeted at seven. `{:>7}` pads and never truncates,
    // so the figure took nine columns, the `0` beside it lost its gap and read as `01,400,000`,
    // and the two characters came off the far end of the row.
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("what does it do?"));
    harness.app.kernel.push(
        ContextItem::file("noise.log", "the command said something.\n".repeat(200_000))
            .because("a grep that went into ./target"),
    );
    let items = harness.app.kernel.items();
    let big = items[1].id;
    harness
        .app
        .kernel
        .set_state([big], ContextState::Excluded, None);
    harness.drain();
    harness.tab(Tab::Context);

    let held = harness.app.kernel.item(big).expect("still there").tokens;
    assert!(held >= 1_000_000, "the item should hold millions: {held}");

    let screen = harness.screen();
    let row = screen
        .lines()
        .find(|line| line.contains("noise.log"))
        .expect("the item is listed")
        .to_owned();

    // the figure gives way, not the layout
    for line in screen.lines() {
        assert!(
            line.chars().count() <= 100,
            "a row ran past the screen: {line:?}"
        );
    }
    let exact = grouped(held);
    assert!(
        !row.contains(&exact),
        "the exact figure does not fit seven columns and should not be printed in full: {row}"
    );
    assert!(
        row.contains("excluded"),
        "the column past the figures is still on the same row as the item: {row}"
    );
    assert!(
        row.contains('M'),
        "an abbreviated figure says how much is held: {row}"
    );

    // and what it is holding is still reported in full down on the status line, which has room
    let status = harness.screen();
    assert!(
        status.contains(&format!("{exact} held back")),
        "the status line still says all of it: {status}"
    );
}

#[tokio::test]
async fn the_pane_says_what_an_item_costs_now_and_what_it_is_holding_back() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("what does it do?"));
    harness.app.kernel.push(ContextItem::file(
        "src/parser.rs",
        "fn parse() {}\n".repeat(20),
    ));
    let items = harness.app.kernel.items();
    harness.app.kernel.set_state(
        [items[1].id],
        ContextState::Elided,
        Some("compacted to make room".into()),
    );
    harness.drain();
    harness.tab(Tab::Context);

    let screen = harness.screen();
    let elided = screen
        .lines()
        .find(|line| line.contains("src/parser.rs"))
        .expect("the item is listed");
    let item = harness
        .app
        .kernel
        .item(items[1].id)
        .expect("still there")
        .clone();
    let going = harness.app.going();
    let marker = going
        .costs
        .get(&item.id)
        .copied()
        .expect("an elided item is in the request, as a marker");
    let held = going.held_back(&item);

    // an elided item costs what its marker costs and keeps the rest of itself out, and the column
    // headed `sending` used to show the whole of what it held - answering a question nobody asked
    // while the status line beside it answered the right one
    assert_eq!(
        held,
        item.tokens - marker,
        "what it is keeping out is what it holds, less the marker that went in its place"
    );
    let figures: Vec<usize> = elided
        .split_whitespace()
        .filter_map(|word| word.replace(',', "").parse().ok())
        .collect();
    assert!(
        figures.contains(&held),
        "the held column reports what the request is not carrying: {elided}"
    );
    assert!(
        figures.contains(&marker) && marker < held,
        "and the sending column reports the marker, which is smaller: {elided}"
    );

    // the two columns are what the status line is made of: everything sending, and everything held
    let sent: usize = harness.app.going().costs.values().sum();
    let status = harness.screen();
    assert!(status.contains(&format!("~{sent} tokens")), "{status}");
    assert!(status.contains(&format!("{held} held back")), "{status}");

    // and the label column is as wide as the widest label, not a fixed twenty-six
    let header = screen.lines().nth(1).expect("the header row");
    let gap = header.find("kind").expect("the kind column") - header.find("label").expect("label");
    assert!(gap < 20, "twenty columns of nothing: {header}");
}

/// A turn whose thinking the endpoint will not take back is holding it, and the pane has to say so.
///
/// note: the bug this closes, from a real session. A reasoning model had put 25,903 tokens of
/// thinking on one turn, and every row on the pane read under 2k - because the turn is `Active`,
/// its words and its calls are going, so `sends_content` was true and the `held` column was left
/// blank. What it was holding was almost the whole of the session. The same conflation for the
/// fourth time: whether an item is going is not a yes or a no, and only the projection knows.
#[tokio::test]
async fn a_turn_whose_thinking_is_not_sent_says_what_it_is_holding() {
    let mut harness = Harness::new([]);
    // the dialect every OpenAI-compatible endpoint speaks: there is no agreed field for an
    // assistant turn's thinking, so `OpenAiCompatible::projection` does not carry it back
    harness
        .app
        .kernel
        .set_projector(Arc::new(nachalnik::LinearProjector {
            send_reasoning: false,
            ..Default::default()
        }));
    harness
        .app
        .kernel
        .push(ContextItem::user("rewrite the page"));
    let turn = harness.app.kernel.push(
        ContextItem::assistant("done - the deck reads better now", Vec::new())
            .with_reasoning(Some("weighing the two openings. ".repeat(300).into())),
    );
    harness.tab(Tab::Context);

    let item = harness.app.kernel.item(turn).expect("still there").clone();
    let going = harness.app.going();
    let sending = going
        .costs
        .get(&item.id)
        .copied()
        .expect("the turn is going");
    let held = going.held_back(&item);
    assert!(
        held > sending * 10,
        "the fixture must hold far more than it sends: {held} against {sending}"
    );

    let screen = harness.screen();
    let row = screen
        .lines()
        .find(|line| line.contains("the deck reads better"))
        .expect("the turn is listed");
    assert!(
        row.contains(&grouped(held)),
        "the thinking is on no row: {row}"
    );

    // and the status line adds it up, because the corner and the pane are one answer
    assert!(
        screen.contains(&format!("{} held back", grouped(held))),
        "{screen}"
    );

    // back to the chat tab before typing a command: on the context tab the letters are keys
    harness.tab(Tab::Chat);
    harness.send("/budget").await;
    let budget = harness.flat();
    assert!(
        budget.contains(&format!("held back: {} tokens", grouped(held))),
        "`/budget` disagrees with the pane: {budget}"
    );
    assert!(
        budget.contains("thinking the endpoint will not take back"),
        "and it does not say which of the four this is: {budget}"
    );
}

/// A long label gives way on a narrow pane rather than taking the columns beside it.
///
/// note: the label column is at most a third of the pane, which is what stops a session whose
/// items are long paths from spending the row on the first of them. The two figures are what the
/// pane is for - what a thing costs and what it is keeping out of the next request - and a label
/// that took its share of the row and some more would push both off the end of it.
#[tokio::test]
async fn a_long_label_gives_way_on_a_narrow_pane() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::file(
        "a-very-long-label-indeed",
        "the body of the thing this item holds",
    ));
    harness.drain();
    harness.tab(Tab::Context);

    let going = harness.app.going();
    let cost = going
        .costs
        .get(&harness.app.kernel.items()[0].id)
        .copied()
        .expect("the item is going into the next request");
    let screen = harness.sized(40, 20);
    let row = screen
        .lines()
        .find(|line| line.contains("  1 "))
        .unwrap_or_else(|| panic!("the item's row: {screen}"));

    assert!(
        row.contains(&grouped(cost)),
        "the label took the row, and what is left of the figure is its first digit: {row}"
    );
}

/// The same turn, under a projector that does carry thinking back, is holding nothing.
///
/// note: the pair to the test above, and the half that says what the figure means. It is not
/// "reasoning is expensive" - it is *this endpoint does not take it*, which is a property of the
/// projector and can change with the provider under a context that has not moved.
#[tokio::test]
async fn the_same_turn_holds_nothing_where_the_thinking_is_sent() {
    let harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("rewrite the page"));
    let turn = harness.app.kernel.push(
        ContextItem::assistant("done", Vec::new())
            .with_reasoning(Some("weighing the two openings. ".repeat(300).into())),
    );

    let item = harness.app.kernel.item(turn).expect("still there").clone();
    let going = harness.app.going();
    assert_eq!(
        going.held_back(&item),
        0,
        "the whole of it is in the request, so nothing is being held"
    );
}

/// A counter that has just learnt something does not make every row look as though it is holding.
///
/// note: what a live run against Gemini found, whose projector carries thinking and ordered
/// blocks back in full - so the context was holding nothing, and the pane reported 1,264 tokens
/// held across eighteen rows. `ContextItem::tokens` is counted when the item arrives, a projected
/// message is counted now, and a `Calibrating` counter moves the scale under them between one
/// response and the next: two rulers, and the few percent between them read as tokens held back.
///
/// note: the window is not a corner case. `App` recounts when a *turn* ends, so every reading
/// taken while one is running is inside it - and the `context` tool is only ever called from
/// inside a turn, which is to say always.
#[tokio::test]
async fn a_counter_that_has_learnt_something_invents_nothing_held_back() {
    let harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("go"));
    harness
        .app
        .kernel
        .push(ContextItem::file("big.rs", "fn parse() {}\n".repeat(400)));
    let items = harness.app.kernel.items();

    let going = harness.app.going();
    for item in &items {
        assert_eq!(going.held_back(item), 0, "nothing is held yet: {}", item.id);
    }

    // the provider reports that a request really cost less than the counter guessed, and the
    // counter takes the correction. Nothing recounts what is already here until the turn ends
    let counter = harness.app.kernel.counter();
    let learned = counter
        .calibration()
        .expect("the default counter is a calibrating one");
    counter.recalibrate(Calibration {
        scale: learned.scale * 0.9,
        ..learned
    });

    let going = harness.app.going();
    for item in &items {
        assert_eq!(
            going.held_back(item),
            0,
            "a scale that moved is not an item holding something back: {}",
            item.id
        );
    }
}

#[tokio::test]
async fn a_stopped_command_says_so_where_a_limit_cannot_cut_it() {
    // an output limit cuts from the end, so a notice appended after the standard error is the
    // first thing a long-running command loses - and it is the line that explains why the output
    // stops mid-sentence. The first line survives anything
    let interrupted = "exit: stopped before it finished, when the turn was interrupted; what is \
                       below is what it had said by then\n--- stderr ---\n\n--- stdout ---\n";
    let mut content = nachalnik::Content::text(format!("{interrupted}{}", "x".repeat(4_000)));
    content.truncate_to(200).expect("it is over the limit");

    let said = content.to_text();
    assert!(said.contains("stopped before it finished"), "{said}");
    assert!(said.contains("truncated by an output limit"), "{said}");
}

/// `/limit` changes the number the tool will really declare on its next call.
///
/// note: the answer to a result the model has just reported as cut off. It has to reach the tools
/// rather than a table nobody reads - `Tool::spec` is called afresh for every request, which is
/// what makes a change here land without a restart - and it has to say that it applies to the
/// next call, because the one already shortened is recovered a different way: its whole is
/// excluded beside it and one `space` sends that instead.
#[tokio::test]
async fn the_output_limit_can_be_raised_without_restarting() {
    let mut harness = Harness::new([]);
    let limits = harness.app.limits.clone();
    for tool in kamchatka::tools::builtin(
        kamchatka::tools::Shell {
            workdir: std::path::PathBuf::from("/w"),
            writable: Vec::new(),
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            policy: harness.app.policy.clone(),
            confined: false,
            limits: limits.clone(),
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
        limits,
    ) {
        harness.app.kernel.add_tool(tool);
    }

    // note: asked of the *call* rather than of the spec, because a tool that does several things
    // has a limit per thing - `fs:read` and `fs:write` are one tool and two answer sizes. See
    // `Tool::limit`
    let declared = |harness: &Harness, tool: &str, action: &str| {
        let call = nachalnik::ToolCall::new("c", tool, json!({ "action": action }));
        harness.app.kernel.tool(tool).and_then(|it| it.limit(&call))
    };
    // held to a tenth of this model's 128,000 tokens, which is less than the 64,000 it starts at
    assert_eq!(declared(&harness, "fs", "read"), Some(51_200));

    harness.send("/limit fs:read 100000").await;
    assert_eq!(
        declared(&harness, "fs", "read"),
        Some(100_000),
        "the tool has to declare the new one, or the command changed nothing"
    );
    // and the operations reading under the same subject move with it, while the rest of `fs` is
    // untouched: one subject was named, one subject moved
    assert_eq!(declared(&harness, "fs", "grep"), Some(100_000));
    assert_eq!(declared(&harness, "fs", "write"), Some(8_000));
    // the one place a tool and its domain are spelled differently: `shell` runs `exec:run`
    assert_eq!(declared(&harness, "shell", "run"), Some(32_000));

    let screen = harness.flat();
    assert!(screen.contains("was cut at 51,200"), "{screen}");
    assert!(
        screen.contains("from its next call"),
        "it has to say which call it applies to: {screen}"
    );

    // the number the listing prints is a handle the command takes, or it is decoration: naming
    // the row and naming the subject are the same instruction. `fs:read` is the ninth of the
    // sorted subjects - every `context:*`, `exec:*` and `fork:*` sorts before it, so the count
    // moves when those tools do
    harness.send("/limit 9 48000").await;
    assert_eq!(declared(&harness, "fs", "read"), Some(48_000));
    assert_eq!(
        declared(&harness, "fs", "write"),
        Some(8_000),
        "one row moved"
    );
    assert!(
        harness.flat().contains("`fs:read` was cut at 100,000"),
        "the answer names the tool, not the row: {}",
        harness.flat()
    );

    // a tool nothing here limits says so, and lists what is limited rather than failing silently
    harness.send("/limit write 1000").await;
    let screen = harness.flat();
    assert!(screen.contains("nothing here limits `write`"), "{screen}");

    // a row out of range is answered the same way, by a listing that says what the range is
    harness.send("/limit 99 1000").await;
    let screen = harness.flat();
    assert!(screen.contains("nothing here limits `99`"), "{screen}");
    // and the listing is where the range is; every subject is in it, `exec:run` among them
    harness.send("/limit").await;
    let screen = harness.sized(120, 40).replace('\n', " ");
    assert!(screen.contains("[7]  exec:run"), "{screen}");
    harness.press(KeyCode::Esc).await;

    // and nought is not a limit, it is a tool that answers with a marker
    harness.send("/limit fs:read 0").await;
    assert_eq!(declared(&harness, "fs", "read"), Some(48_000), "unchanged");
    assert!(
        harness.flat().contains("/tools toggle ID"),
        "{}",
        harness.flat()
    );

    // the listing last, because it opens a preview and the next keystroke closes it again
    harness.send("/limit").await;
    let screen = harness.sized(120, 40).replace('\n', " ");
    assert!(
        screen.contains("48,000 bytes"),
        "it lists the new one: {screen}"
    );
    assert!(
        screen.contains("context:pin"),
        "and every other subject: {screen}"
    );
    // numbered, so that the number the command takes is one somebody can read off the screen
    assert!(screen.contains("[9]  fs:read"), "{screen}");
}

/// The limit table gives every subject the same room, so a two-digit row number does not push the
/// subjects beside it out of line, and a long subject does not push its figure out of line either.
///
/// note: the row number is padded to the width of the widest number in the table, so `[1]` and
/// `[10]` are the same width and every subject begins in the same cell. That is what a person
/// reading down a list is for, and the padding is arithmetic on the number of rows: a width that
/// does not grow with it puts `[10]` one cell to the left of `[9]` and the whole column steps in
/// at the tenth row. What is asserted is that the column does not move there.
#[tokio::test]
async fn the_limit_table_lines_its_subjects_up() {
    let mut harness = Harness::new([]);

    harness.send("/limit").await;

    // where each subject begins, read off the drawing rather than off the format
    let column = |harness: &mut Harness| {
        harness
            .sized(120, 60)
            .lines()
            // only the rows themselves: the sentence under the table names `bytes` in prose
            .filter_map(|line| {
                let closed = line.find(']')?;
                let after = &line[closed + 1..];
                let name = after.split(':').next()?.trim();
                assert!(!name.is_empty(), "a row with a subject: {line:?}");
                assert!(line.contains("bytes"), "a row with a figure: {line:?}");
                // where the subject sits in the row, which is what the padding of the label
                // beside it decides
                Some((
                    line.find(name).expect("the subject is on the row"),
                    name.to_owned(),
                ))
            })
            .collect::<Vec<(usize, String)>>()
    };

    let columns = column(&mut harness);
    assert!(columns.len() > 1, "the whole table is on the screen");
    assert!(
        columns.windows(2).all(|pair| pair[0].0 == pair[1].0),
        "every subject begins in the same column, and these do not: {columns:?}"
    );

    // and every figure ends in the same column: `context:revise_reasoning` is longer than the
    // room a fixed width gave the names, and its figure stood further right than the rest
    let ends: Vec<usize> = harness
        .sized(120, 60)
        .lines()
        .filter(|line| line.contains(']') && line.contains(" bytes"))
        .map(|line| line.find(" bytes").expect("a figure"))
        .collect();
    assert!(
        ends.len() == columns.len() && ends.windows(2).all(|pair| pair[0] == pair[1]),
        "every figure ends in the same column, and these do not: {ends:?}"
    );
}

/// A figure wider than its column is still a word apart from the subject beside it.
///
/// note: the names are padded to the widest subject plus one, so the gap after the widest name is
/// the space the padding adds. A figure of nine digits or more is not padded at all, so without
/// that space the longest subject runs straight into its figure, and the number reads as part of
/// the name.
#[tokio::test]
async fn a_long_figure_is_not_run_into_the_subject_beside_it() {
    let mut harness = Harness::new([]);

    harness
        .send("/limit context:revise_reasoning 100000000")
        .await;
    harness.send("/limit").await;
    let screen = harness.sized(120, 60).replace('\n', " ");
    assert!(
        screen.contains("context:revise_reasoning 100,000,000 bytes"),
        "the widest subject ran into a figure wider than its column: {screen}"
    );
    harness.press(KeyCode::Esc).await;
}

/// A limit nothing in this session declares says so, in the listing and on the change.
///
/// note: found by reading a headless run. `/tools` said "4 offered: edit, read, shell, write" and
/// `/limit`, two lines later, listed six under "how much of each tool's output the model is
/// shown" - `amend`, `context`, `log` and `setup` among them, none of them installed, because the
/// table is the `Limits` map and the map holds a row for everything this program ships. Setting
/// one took, silently, and answered "from its next call onwards" about a tool that has no calls.
/// The rows are right to be there - a limit set before the tool arrives is in force the moment it
/// does, which this checks - and it is the sentence over them that was claiming too much.
#[tokio::test]
async fn a_limit_for_a_tool_nobody_is_offering_says_which_ones_those_are() {
    let mut harness = Harness::new([]);

    // the row, not the listing: the sentence under the table contains the words `not offered` too,
    // so a check of the whole screen passes whether or not anything is actually marked
    let row = |harness: &mut Harness, tool: &str| {
        harness
            .screen()
            .lines()
            .find(|line| line.contains(tool) && line.contains("bytes"))
            .unwrap_or_else(|| panic!("no row for `{tool}`"))
            .to_owned()
    };

    harness.send("/limit").await;
    let marked = row(&mut harness, "context:read");
    assert!(
        marked.contains("not offered"),
        "a row nothing here declares is marked as one: {marked}"
    );
    // a screen tall enough for the whole table and the sentence under it: there is a row per
    // subject now, which is more than the default viewport holds
    let whole = harness
        .sized(120, 60)
        .replace(['│', '┌', '┐', '└', '┘', '─'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        whole.contains("a limit held for something no tool here declares"),
        "and the marking says what it is: {whole}"
    );
    // the listing is a preview, and the next keystroke closes it - so it is closed deliberately
    // rather than with the first character of the next command
    harness.press(KeyCode::Esc).await;

    // setting one still takes, because that is the point of the row being there at all
    harness.send("/limit context:read 8000").await;
    let screen = harness.flat();
    assert!(screen.contains("is now cut at 8,000"), "{screen}");
    assert!(
        screen.contains("has no next call until something does"),
        "\"from its next call onwards\" is a promise about a tool that is not here: {screen}"
    );

    // and it is in force the moment the tool arrives, which is what the row is for
    harness.app.introspect = Some(kamchatka::introspect::install(
        &harness.app.kernel,
        harness.app.policy.clone(),
        harness.app.limits.clone(),
        Default::default(),
    ));
    let looking = nachalnik::ToolCall::new("c", "context", json!({ "action": "look" }));
    assert_eq!(
        harness
            .app
            .kernel
            .tool("context")
            .and_then(|tool| tool.limit(&looking)),
        Some(8_000),
        "the limit set before the tool existed is the one it reads"
    );

    // and `fork` reads its own row rather than nothing at all. A fork's answer ends with its
    // deliberation, which is the part a limit cuts, and a row the tool does not consult is a
    // number a person changed with no effect on the thing they changed it for
    harness.send("/limit fork:ask 12000").await;
    let drafting = nachalnik::ToolCall::new("c", "fork", json!({ "action": "draft" }));
    assert_eq!(
        harness
            .app
            .kernel
            .tool("fork")
            .and_then(|tool| tool.limit(&drafting)),
        Some(12_000),
        "`fork:ask` was raised to 12,000 and a draft does not read it"
    );

    // and its row is no longer marked. This harness installs no builtin tools, so `fs` and
    // `shell` are legitimately still unoffered here - which is why the check is of the row rather
    // than of the whole listing, and why the sentence under the table does not claim to account
    // for every mark
    harness.send("/limit").await;
    let marked = row(&mut harness, "context:read");
    assert!(
        !marked.contains("not offered"),
        "the tool is installed now: {marked}"
    );
}

/// An item the projector repaired away is holding what it holds, and the pane has to say so.
///
/// note: the bug this closes, from a real session. Somebody put the whole of a truncated tool
/// result back beside the copy the model had been shown - which is the intended way to send the
/// whole - and the row *below* it dropped to `0`. The pair answer one call, so the whole takes the
/// call and the short copy is dropped: correct, and the request was right throughout. What was
/// wrong is that three of the four places reporting on it disagreed. The row said it was sending
/// its content, showed `0` for what that cost, and accounted for none of the 8,583 tokens it was
/// holding; `/budget` said nothing was held back at all.
///
/// note: the cause is one conflation, for the third time: whether an item is going cannot be read
/// off its *state*. A repaired-away item is `Active`. Only the projection knows.
#[tokio::test]
async fn an_item_the_projector_drops_says_what_it_is_holding() {
    let mut harness = Harness::new([]);
    let kernel = harness.app.kernel.clone();

    let asked = call("c1", "context", json!({}));
    kernel.push(ContextItem::user("read the whole of it"));
    kernel.push(ContextItem::assistant("reading", vec![asked.clone()]));
    // the pair an output limit leaves behind
    let whole = kernel.push(ContextItem::tool_result(
        asked.id.clone(),
        "context",
        "the fork's whole answer ".repeat(60),
        false,
    ));
    kernel.push(ContextItem::tool_result(
        asked.id.clone(),
        "context",
        "the fork's whole answer [... 900 bytes truncated by an output limit ...]",
        false,
    ));
    kernel.set_state([whole], ContextState::Excluded, None);

    // `space` on the excluded whole, which is how a person asks for all of it
    kernel.set_state([whole], ContextState::Active, None);

    harness.tab(Tab::Context);
    let screen = harness.flat();
    assert!(
        screen.contains("a second result for one call"),
        "the dropped row does not say why it is not going: {screen}"
    );
    assert!(
        !screen.contains("truncated by an output limit ..."),
        "and it must not show content it is not sending: {screen}"
    );

    // back to the chat tab before typing a command: on the context tab the letters are keys
    harness.tab(Tab::Chat);

    // and `/budget` counts it too, where it used to say nothing was held back at all. Counting
    // the item is the half that was wrong: the figure came from the states, which have no way to
    // say that an `Active` item is not in the request
    harness.send("/budget").await;
    let budget = harness.flat();
    assert!(
        budget.contains("held back:") && budget.contains("in 1 item"),
        "`/budget` disagrees with the pane about what is held back: {budget}"
    );
    assert!(
        !budget.contains("held back: 0 "),
        "the short copy is holding its whole content: {budget}"
    );
}

/// And a tool result spends its six rows on what the tool said.
///
/// note: `head` takes the first six *lines*, so two blank ones in front cost a third of the
/// preview and truncate it two lines early - the padding does not just look untidy, it eats the
/// evidence.
#[tokio::test]
async fn a_padded_tool_result_does_not_spend_its_preview_on_nothing() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "dig", json!({}))]),
        ModelResponse::text("done"),
    ]);
    harness.app.kernel.add_tool(Arc::new(ConstTool::new(
        "dig",
        "\n\nfirst\nsecond\nthird\nfourth\nfifth\nsixth",
    )));

    harness.send("dig").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("first"), "{screen}");
    assert!(
        screen.contains("sixth"),
        "the blank rows should not have cost it the last two lines: {screen}"
    );
}

/// A turn that was nothing but a call says what it asked for, rather than showing an empty row.
///
/// note: an assistant turn whose content is empty is not an item that holds nothing - the call
/// is on its kind, beside the content, so the pane draws a row with every other column filled in
/// and the last one empty. Somebody reading the pane to find out what a context is made of is
/// looking at that row to find out what that turn was, and there is nothing in the row that says
/// it. The names of the calls are what the turn said, in the pane's own vocabulary: a call with
/// no name of its own would leave the row empty, which is what this is not.
#[tokio::test]
async fn a_turn_that_was_nothing_but_a_call_says_what_it_asked_for() {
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
    harness.tab(Tab::Context);

    let screen = harness.screen();
    // the turn, and the calls it made: a row with a name in it, beside its kind and its cost
    let row = screen
        .lines()
        .find(|line| line.contains("assistant_message"))
        .unwrap_or_else(|| panic!("the turn is listed: {screen}"));
    assert!(
        row.contains("asked for dig"),
        "a call-only turn says what it asked for, or the row says nothing at all: {row}"
    );
}

/// A row the counter would not price says so, rather than reading as the cheapest thing here.
///
/// note: the two meanings of `0` in that column. One is "measured, and free"; the other is
/// "there is a picture here and nothing priced it", and until the `+` they were the same cell -
/// which invites exactly the wrong conclusion from a pane somebody opens to decide what to get
/// rid of. The picture is the most expensive thing in the request and was reading as the
/// cheapest row in the list.
#[tokio::test]
async fn a_row_nobody_priced_does_not_read_as_a_free_one() {
    use nachalnik::Content;

    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::user("what is on the screen?"));
    let shot = harness.app.kernel.push(ContextItem::user(Content::blob(
        "image/png",
        "A".repeat(4_000),
    )));

    harness.tab(Tab::Context);
    let screen = harness.screen();

    assert_eq!(
        harness.app.kernel.item(shot).unwrap().tokens,
        0,
        "the counter declines it, which is the trap this is about"
    );
    let row = screen
        .lines()
        .find(|line| line.contains("image/png"))
        .unwrap_or_else(|| panic!("the picture is listed: {screen}"));
    assert!(
        row.contains("0+"),
        "its figure should say it is a floor: {row:?}"
    );
    // and a row that really is fully counted carries no `+`
    let prose = screen
        .lines()
        .find(|line| line.contains("what is on the screen"))
        .expect("the question is listed");
    assert!(!prose.contains('+'), "{prose:?}");
}

/// The selected row is drawn as the one a key would act on, and stops being that while the prompt
/// has the keys.
///
/// note: two ways of marking the same row, and they are about where the keys are rather than
/// about which row it is. A reversed slab says this is the row the next key lands on; an
/// underline says it is the row somebody is looking at while their hands are somewhere else -
/// which is what an edit over one row is, since `e` puts the keys in the prompt and the row it
/// is about is not the row a key would then change. The pane has no other way of saying which of
/// the two it is drawing, and the two look nothing alike.
///
/// note: read as the modifier rather than as a colour, because the colour is the pane's own quiet
/// one either way and only the modifier is the difference.
#[tokio::test]
async fn the_selected_row_is_marked_by_where_the_keys_are() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("the first row"));
    harness.app.kernel.push(ContextItem::user("the second row"));
    harness.tab(Tab::Context);
    assert_eq!(harness.app.focus, Focus::Body);

    // the keys are on the pane, so the row under them is the one they will change
    assert!(
        harness
            .style_of("the first row")
            .1
            .contains(Modifier::REVERSED),
        "a row a key would act on is marked as one: {}",
        harness.screen()
    );

    // `e` on it puts the keys in the prompt, and the row it is about is no longer the row a key
    // would change - so it is marked as being looked at instead
    harness.press(KeyCode::Char('e')).await;
    assert_eq!(harness.app.focus, Focus::Input);
    assert!(
        harness
            .style_of("the first row")
            .1
            .contains(Modifier::UNDERLINED),
        "a row being read is marked as one: {}",
        harness.screen()
    );

    // and the keys coming back puts it the other way
    harness.press(KeyCode::Esc).await;
    assert_eq!(harness.app.focus, Focus::Body);
    assert!(
        harness
            .style_of("the first row")
            .1
            .contains(Modifier::REVERSED),
        "and it is the row a key acts on again: {}",
        harness.screen()
    );
}

/// `pgdn` moves the selection half a pane, which is what keeps the row it lands on from being the
/// one that was just read.
///
/// note: the pane's own height, as of the last frame - the same figure the scrolling keys here are
/// working against.
#[tokio::test]
async fn paging_down_moves_half_a_pane_at_a_time() {
    let mut harness = Harness::new([]);
    for i in 0..200 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    // the height a frame measured, which is what the keys go by
    harness.screen();
    let half = harness.app.viewport.max(2) / 2;
    assert!(half > 1, "a pane to page through: {}", harness.app.viewport);
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    harness.press(KeyCode::PageDown).await;
    assert_eq!(
        harness.app.selected, half,
        "a page is half the pane, so the row just before the landing row is still within reach"
    );

    harness.press(KeyCode::PageDown).await;
    assert_eq!(
        harness.app.selected,
        half * 2,
        "and every press is the same step"
    );
}

/// ... and it stops on the last row rather than one past it.
///
/// note: a row after the last is not a row anybody can see, and everything the keys do next is
/// reached through it: `space`, `p`, `enter` and `y` would all be acting on something not drawn.
#[tokio::test]
async fn paging_down_stops_on_the_last_row() {
    let mut harness = Harness::new([]);
    for i in 0..200 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    harness.screen();
    let (step, rows) = (harness.app.viewport.max(2) / 2, harness.app.listed().len());
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    for _ in 0..(rows / step + 2) {
        harness.press(KeyCode::PageDown).await;
    }
    assert_eq!(
        harness.app.selected,
        rows - 1,
        "the last row of {rows}, and not past it"
    );

    harness.press(KeyCode::PageDown).await;
    assert_eq!(
        harness.app.selected,
        rows - 1,
        "another page from the end is still the end"
    );
}

/// A number that is no item at all says so, rather than being blamed on the filter.
///
/// note: `NG` has two answers to give and the second is the useful one - is this number an item
/// this tab is not showing, or a number nobody ever had? A typo is the second, and telling
/// somebody to press `f` about an item that does not exist sends them looking for a row that was
/// never on the screen. The two are told apart by asking the context, which holds every item
/// rather than the rows the pane is drawing.
#[tokio::test]
async fn a_number_that_is_no_item_at_all_is_not_blamed_on_the_filter() {
    let mut harness = Harness::new([]);
    for i in 0..5 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    harness.tab(Tab::Context);

    harness.type_in("999").await;
    harness.press(KeyCode::Char('G')).await;

    let note = harness
        .app
        .loose
        .last()
        .map(|entry| entry.text.clone())
        .unwrap_or_default();
    assert!(
        note.contains("there is no item [999]"),
        "`f` cannot list an item nobody has: {note:?}"
    );
}

/// `p` on a pinned row puts it back in the request, rather than pinning it again.
///
/// note: the pin is the only state the cycle in `space` cannot reach, so `p` is the way both
/// ways round. A key that only pinned would leave nothing on this tab to unpin with, and a row
/// reading `pinned` that no key answers would be a promise the tab cannot take back. What is
/// checked is the request as well as the state, because the state is the label and the request
/// is the fact.
#[tokio::test]
async fn p_takes_a_pin_back_off_as_well_as_going_one_on() {
    let mut harness = Harness::new([]);
    let first = harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "keep me"));
    harness.app.kernel.push(ContextItem::user("hello"));
    harness.drain();
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    // on, and the model still reads it - a pin is a promise to leave it alone, not a way of
    // taking it out
    harness.press(KeyCode::Char('p')).await;
    assert_eq!(
        harness.app.kernel.item(first).unwrap().state,
        ContextState::Pinned
    );
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(sent.contains("keep me"), "{sent}");

    // and off, on the same key, which is the half that had no arm to reach it
    harness.press(KeyCode::Char('p')).await;
    assert_eq!(
        harness.app.kernel.item(first).unwrap().state,
        ContextState::Active,
        "`p` on a pinned row should put it back in the request"
    );
    let sent = format!(
        "{:?}",
        harness.app.kernel.preview_request().unwrap().messages
    );
    assert!(sent.contains("keep me"), "{sent}");
}

/// Nothing goes in between the model's calls and their results while the calls are decided and
/// waiting to run: not a note, not an attachment, not a message.
///
/// note: the guard asked whether a turn was running or a question open, and `ready` is neither, so
/// each of these landed between an answer's calls and their results, a shape most APIs refuse.
#[tokio::test]
async fn nothing_goes_in_between_decided_calls_and_their_results() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "look", json!({}))]),
        ModelResponse::text("done"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("look", "nothing to see")));
    harness.send("/step look around").await;
    harness.settle().await;
    assert!(harness.app.ready(), "the call is decided and waiting");
    let before = harness.app.kernel.items().len();

    harness.send("/note keep it short").await;
    harness.send("/attach Cargo.toml what is this?").await;
    harness.send("and hurry").await;
    assert_eq!(
        harness.app.kernel.items().len(),
        before,
        "nothing went in: {}",
        harness.flat()
    );
}
