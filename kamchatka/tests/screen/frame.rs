//! The window itself: the tabs, the borders, the scrollbars, the keys and the help.
//!
//! note: the part of the screen that is the same whatever is being drawn in it. A frame that
//! panics takes the session with it, and a tab drawn under another one is a tab nobody can read,
//! so the geometry is worth its own tests - and `tests/edges.rs` sweeps every window size that
//! these do not.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kamchatka::{
    app::{Focus, Tab},
    tools::Limits,
    ui,
};
use nachalnik::{
    Capability, ContextItem, ModelResponse,
    test::{ConstTool, call},
};
use ratatui::style::{Color, Modifier};
use serde_json::json;

use crate::harness::Harness;

#[tokio::test]
async fn a_slash_is_a_command_and_everything_else_is_a_message() {
    let mut harness = Harness::new([]);

    harness.send("/permissions").await;
    assert!(
        harness.app.kernel.items().is_empty(),
        "a command is not something the model is told about"
    );
    assert_eq!(harness.app.tab, Tab::Permissions);

    // it moved the focus to the tab it opened, so the prompt needs it back
    harness.tab(Tab::Chat);
    harness.send("/nonsense").await;
    assert!(harness.screen().contains("there is no `/nonsense`"));
}

#[tokio::test]
async fn each_tab_takes_the_whole_window_and_the_others_are_not_under_it() {
    let mut harness = Harness::new([ModelResponse::text("done")]);
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));
    harness.send("hello there").await;
    harness.settle().await;

    // the strip names every tab wherever you are, so the others are findable
    for tab in Tab::ALL {
        harness.tab(tab);
        let screen = harness.screen();
        for name in Tab::ALL.map(Tab::name) {
            assert!(
                screen.contains(name),
                "{name} is missing from the strip: {screen}"
            );
        }
    }

    harness.tab(Tab::Chat);
    let chat = harness.screen();
    assert!(chat.contains("hello there"), "{chat}");
    assert!(!chat.contains("state.changed"), "{chat}");
    assert!(!chat.contains("user_message"), "{chat}");

    harness.tab(Tab::Context);
    let context = harness.screen();
    assert!(context.contains("a.rs"), "{context}");
    assert!(
        context.contains("user_message"),
        "the kinds are a column: {context}"
    );
    assert!(!context.contains("state.changed"), "{context}");

    harness.tab(Tab::Trace);
    let trace = harness.screen();
    assert!(trace.contains("state.changed"), "{trace}");
    assert!(!trace.contains("user_message"), "{trace}");
}

#[tokio::test]
async fn the_next_tab_is_one_keystroke_and_each_of_them_is_two() {
    let mut harness = Harness::new([]);

    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL))
        .await;
    assert_eq!(harness.app.tab, Tab::Context);

    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT))
        .await;
    assert_eq!(harness.app.tab, Tab::Chat);

    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::ALT))
        .await;
    assert_eq!(harness.app.tab, Tab::Trace);

    // and the fourth is the permissions tab, reached by the same two keys as the others
    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::ALT))
        .await;
    assert_eq!(harness.app.tab, Tab::Permissions);
}

/// `tab` moves the keys to a waiting question and nowhere else.
///
/// note: on the chat tab there are two things a `tab` could answer - a question standing in the
/// prompt's place, and the prompt itself. Only the question takes them, and only while there is
/// one: the conversation is read rather than operated, so a `tab` with nothing waiting leaves
/// them where they are rather than handing them to a body with nothing to answer.
#[tokio::test]
async fn tab_moves_the_keys_to_a_waiting_question_and_nowhere_else() {
    let mut harness = Harness::new([ModelResponse::tool_calls(vec![call("c1", "rm", json!({}))])]);
    harness.app.kernel.add_tool(Arc::new(
        ConstTool::new("rm", "gone").with_capabilities([Capability::exec("run")]),
    ));

    harness.send("tidy up").await;
    harness.settle().await;
    assert!(harness.app.asked().is_some(), "a question is up");

    harness.press(KeyCode::Tab).await;
    assert_eq!(
        harness.app.focus,
        Focus::Body,
        "the question has the keys, and only while it is there"
    );

    // answered, the panel is gone, so there is nothing for `tab` to hand them to
    harness.press(KeyCode::Char('y')).await;
    harness.settle().await;
    assert!(harness.app.asked().is_none());

    harness.press(KeyCode::Tab).await;
    assert_eq!(
        harness.app.focus,
        Focus::Input,
        "and with nothing waiting, the prompt keeps them"
    );
    assert_eq!(harness.app.tab, Tab::Chat);
}

/// `?` is the keys' own key, so it is asked for on the tabs whose keys are not a prompt.
///
/// note: on the chat tab it is the end of a sentence, and at a question it is the question's.
#[tokio::test]
async fn a_question_mark_is_a_key_only_where_there_is_no_prompt_under_it() {
    let mut harness = Harness::new([]);

    // on the chat tab it is a character: it goes into the message being written
    harness.press(KeyCode::Char('?')).await;
    assert!(
        harness.app.overlay.is_none(),
        "a `?` of a sentence is not a request for the keys"
    );
    assert_eq!(harness.app.input.lines(), ["?"]);

    // and while the keys are on a question, it is the question's: a `?` pressed to ask what to do
    // about it must not open a panel over the prompt the question is standing in
    let mut asked = Harness::new([ModelResponse::tool_calls(vec![call("c1", "rm", json!({}))])]);
    asked.app.kernel.add_tool(Arc::new(
        ConstTool::new("rm", "gone").with_capabilities([Capability::exec("run")]),
    ));
    asked.send("tidy up").await;
    asked.settle().await;
    assert!(asked.app.asked().is_some(), "a question is up");
    asked.press(KeyCode::Tab).await;
    asked.press(KeyCode::Char('?')).await;
    assert!(
        asked.app.overlay.is_none(),
        "a `?` at a question is not a request for the keys"
    );
    assert!(
        asked.app.asked().is_some(),
        "and it did not answer the question either"
    );
}

/// The panel used to be the same eight sections wherever it was pressed from, six of which were
/// about one tab each - so somebody on the trace looking for `g` read past four screens of keys
/// that do nothing there. It opens at the tab they are on now.
#[tokio::test]
async fn the_help_opens_at_the_tab_it_was_asked_from() {
    let mut harness = Harness::new([]);

    // one key each, and the key is not the same one: `?` is the panes', because they have no
    // prompt for a letter to be typed into, and F1 is everybody's
    for (tab, key, says, and_not) in [
        (
            Tab::Context,
            KeyCode::Char('?'),
            "THE CONTEXT TAB",
            "THE TRACE TAB",
        ),
        (
            Tab::Trace,
            KeyCode::Char('?'),
            "THE TRACE TAB",
            "THE CONTEXT TAB",
        ),
        (
            Tab::Permissions,
            KeyCode::Char('?'),
            "THE PERMISSIONS TAB",
            "THE CONTEXT TAB",
        ),
        (Tab::Chat, KeyCode::F(1), "THE PROMPT", "THE TRACE TAB"),
    ] {
        harness.tab(tab);
        harness.press(key).await;
        let screen = harness.sized(110, 40);
        assert!(
            screen.contains(says),
            "{tab:?} should open at `{says}`: {screen}"
        );
        assert!(
            !screen.contains(and_not),
            "{tab:?} should not be showing `{and_not}`: {screen}"
        );

        // and the panel is short enough to be read at once, which is the whole point: every
        // section fits a forty-row window, where the eight of them together never did.
        //
        // note: off the panel's own footer rather than off the screen, because the tab underneath
        // has a `... of ...` of its own - `0 items, all of them going` - and it is drawn first
        let counted = screen
            .lines()
            .find(|line| line.contains("any key closes"))
            .and_then(|footer| footer.split(" of ").nth(1))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or_else(|| panic!("the panel counts its own lines: {screen}"));
        assert!(
            counted < 36,
            "`{says}` is {counted} lines, which is a scroll"
        );

        harness.press(KeyCode::Esc).await;
    }
}

#[tokio::test]
async fn the_help_lists_the_keys_that_exist() {
    let mut harness = Harness::new([]);

    harness.press(KeyCode::F(1)).await;
    let top = harness.sized(110, 40);
    // pressed from the chat tab, so what it opened at is the prompt's own keys - and not the
    // tab-switching ones, which are a page away
    assert!(top.contains("alt+enter"), "{top}");

    // every section starts at the same column, checked over the text rather than the screen
    // because only one of them is on it at a time. The first one used to sit flush against the
    // border, because a `\` continuation after the opening quote had eaten its indent
    for section in ui::SECTIONS {
        let first = section
            .body
            .lines()
            .next()
            .unwrap_or_else(|| panic!("`{}` says what it is", section.name));
        assert_eq!(
            first.len() - first.trim_start().len(),
            2,
            "`{}` starts at the wrong column: {first:?}",
            section.name
        );
    }

    // the strip names every page there is, so what is not on the screen is still visibly there
    for name in [
        "chat",
        "context",
        "trace",
        "permissions",
        "commands",
        "everywhere",
    ] {
        assert!(top.contains(name), "the strip should name `{name}`: {top}");
    }
    assert!(
        top.contains(" of "),
        "the panel should count its own lines: {top}"
    );

    // ... and the commands are reachable by turning pages rather than by scrolling, which is what
    // they were reachable by while all of this was one page
    let mut rest = String::new();
    for _ in 0..ui::SECTIONS.len() {
        harness.press(KeyCode::Right).await;
        rest = harness.sized(110, 40);
        if rest.contains("/exclude") {
            break;
        }
    }
    assert!(rest.contains("/exclude"), "{rest}");

    // and the whole of it is still in `everything`, which is what a run with no keys to press
    // reads. A page nobody can turn to is a page that is missing from that reading
    let all = ui::everything();
    for section in ui::SECTIONS {
        assert!(
            all.contains(section.body),
            "`{}` is not in the whole of it",
            section.name
        );
    }

    // ... and every command is listed once. `/seams` was in there twice, and a test that could
    // only see one screenful at a time had no way to notice
    //
    // note: from the COMMANDS section rather than from every line beginning with a slash, because
    // `/` is also a *key* - it opens the search box on two panes, and is listed under each of
    // them. Those are not commands and are supposed to appear twice; scanning the whole file for
    // a leading slash could not tell the two kinds apart and read a correctly documented key as a
    // command listed twice.
    //
    // the whole left column, not the first word: `/tools` and `/tools toggle ID` are two entries
    // for one command and belong in here twice
    let help = ui::everything();
    let commands: Vec<&str> = help
        .lines()
        .skip_while(|line| !line.contains("COMMANDS"))
        .map(str::trim_start)
        .filter(|line| line.starts_with('/'))
        .map(|line| line.split("  ").next().unwrap_or(line).trim_end())
        .collect();
    let mut seen = commands.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), commands.len(), "listed twice: {commands:?}");
    assert!(commands.contains(&"/seams"), "{commands:?}");

    // and every form `context`'s schema names to a model is one the selector language really takes.
    // A schema that offered a form the parser refuses would be teaching a model to make a call
    // that comes back as an error, which is the one thing a description is there to prevent
    let offered = kamchatka::introspect::install(
        &harness.app.kernel,
        harness.app.policy.clone(),
        Limits::default(),
        Default::default(),
    );
    // note: the tool's own description rather than the `select` argument's. Five operations take a
    // `select` and they are five branches of one schema now, so the grammar is stated once where
    // all five can be read against it - a copy per branch would be five places for one rule to
    // rot, which is the thing this whole check is about
    let context = harness.app.kernel.tool("context").expect("installed");
    let select = context.spec().description.clone();
    drop(offered);

    for form in [
        "17",
        "10-15",
        "all",
        "all:tool_results",
        "kind:assistant_message",
        "state:excluded",
        "tool:grep",
        "tool:grep:latest",
        "source:mcp",
        "file:src/x.rs",
        "label:cargo test",
    ] {
        assert!(
            form.parse::<nachalnik::selectors::Selector>().is_ok(),
            "the schema offers `{form}` and the language refuses it"
        );
    }
    // named as forms rather than as examples: a model that read `tool:shell` as a literal asked
    // to prune it in a session with no shell in it
    for prefix in [
        "kind:<kind>",
        "state:<state>",
        "tool:<name>",
        "source:<name>",
        "file:<path>",
    ] {
        assert!(
            select.contains(prefix),
            "the schema does not name `{prefix}`: {select}"
        );
    }

    // any other key closes it
    harness.press(KeyCode::Esc).await;
    assert!(harness.app.overlay.is_none());
}

#[tokio::test]
async fn a_count_does_not_outlive_the_key_after_it() {
    let mut harness = Harness::new([]);
    for i in 0..12 {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("message {i}")));
    }
    harness.tab(Tab::Context);
    harness.press(KeyCode::End).await;

    // typed, then abandoned by a key that never reaches the context tab at all
    harness.press(KeyCode::Char('4')).await;
    harness.press(KeyCode::F(1)).await;
    harness.press(KeyCode::Esc).await;

    // so `G` is the last item, not item 4
    harness.press(KeyCode::Char('G')).await;
    assert_eq!(harness.app.kernel.items()[harness.app.selected].id.0, 12);
}

/// `r` edits a reply's reasoning in the prompt `e` uses, leaves its text alone, and is refused on
/// an item that has no reasoning to rewrite, before the box opens.
#[tokio::test]
async fn r_edits_the_reasoning_of_a_reply_and_nothing_else() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(
        ContextItem::assistant("the answer", Vec::new()).with_reasoning(Some("the thought".into())),
    );
    harness.app.kernel.push(ContextItem::user("a message"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    harness.press(KeyCode::Char('r')).await;
    assert!(harness.app.editing.is_some() && harness.app.editing_reasoning);
    assert_eq!(harness.app.input.lines(), ["the thought"]);
    assert!(
        harness.screen().contains("editing the reasoning of [1]"),
        "{}",
        harness.screen()
    );
    harness.type_in(" again").await;
    harness.press(KeyCode::Enter).await;

    let item = harness.app.kernel.items()[0].clone();
    assert_eq!(item.reasoning().unwrap().to_text(), "the thought again");
    assert_eq!(item.content.to_text(), "the answer");
    assert_eq!(item.meta["reasoning_revised"]["by"], "user");
    assert!(harness.app.editing.is_none() && !harness.app.editing_reasoning);

    // and the reply as it was is a version, as it would be after an `e`, with both its parts
    harness.drain();
    assert_eq!(harness.app.versions(item.id), 1);
    let was = harness.app.version(item.id, 1).expect("a version");
    assert_eq!(was.reasoning.unwrap().to_text(), "the thought");
    assert_eq!(was.content.to_text(), "the answer");

    // and the next `e` edits the text, not the reasoning
    harness.press(KeyCode::Char('e')).await;
    assert!(!harness.app.editing_reasoning);
    assert_eq!(harness.app.input.lines(), ["the answer"]);
    harness.press(KeyCode::Tab).await;
    harness.press(KeyCode::Esc).await;

    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Char('r')).await;
    assert!(harness.app.editing.is_none(), "a message has no reasoning");
    assert!(
        harness.screen().contains("reasoning cannot be edited"),
        "{}",
        harness.screen()
    );
}

/// `e` on a reply points at `r` for its reasoning, where `r` would take it.
///
/// note: `e` is the key people know, and the web page shows a reply's text and reasoning together,
/// so a reasoning that only `r` reaches was one people did not find. A reply that is only a call
/// refuses `e`, and its reasoning is still `r`'s to rewrite.
#[tokio::test]
async fn e_on_a_reply_points_at_r_for_its_reasoning() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(
        ContextItem::assistant("the answer", Vec::new()).with_reasoning(Some("the thought".into())),
    );
    harness.app.kernel.push(
        ContextItem::assistant("", vec![call("c1", "dig", json!({ "where": "here" }))])
            .with_reasoning(Some("dig there".into())),
    );
    harness
        .app
        .kernel
        .push(ContextItem::assistant("no thought", Vec::new()));
    harness.app.kernel.push(ContextItem::assistant(
        "",
        vec![call("c2", "dig", json!({ "where": "there" }))],
    ));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;

    harness.press(KeyCode::Char('e')).await;
    assert!(!harness.app.editing_reasoning);
    let screen = harness.flat();
    assert!(
        screen.contains("r on the row edits its reasoning"),
        "{screen}"
    );
    harness.press(KeyCode::Esc).await;

    // the keys are back on the row, and `r` is what the title said it would be
    harness.press(KeyCode::Char('r')).await;
    assert!(harness.app.editing_reasoning);
    assert_eq!(harness.app.input.lines(), ["the thought"]);
    assert!(!harness.flat().contains("r on the row edits its reasoning"));
    harness.press(KeyCode::Esc).await;

    // a reply that is only a call refuses `e`, and says `r` still reaches its reasoning
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_none());
    let panel = harness.flat();
    assert!(panel.contains("[2] cannot be edited"), "{panel}");
    assert!(panel.contains("`r` edits its reasoning"), "{panel}");
    harness.press(KeyCode::Esc).await;
    harness.press(KeyCode::Char('r')).await;
    assert_eq!(harness.app.input.lines(), ["dig there"]);
    harness.press(KeyCode::Esc).await;

    // and a reply with no reasoning is not offered any
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some() && !harness.app.editing_reasoning);
    assert!(!harness.flat().contains("edits its reasoning"));
    harness.press(KeyCode::Esc).await;

    // a reply that is only a call and has no reasoning is refused, and `r` is not offered for it
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_none());
    let panel = harness.flat();
    assert!(panel.contains("[4] cannot be edited"), "{panel}");
    assert!(!panel.contains("`r` edits its reasoning"), "{panel}");
}

#[tokio::test]
async fn an_abandoned_edit_does_not_swallow_the_next_message() {
    let mut harness = Harness::new([ModelResponse::text("hello back")]);
    harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "the original"));
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some());

    // `e` puts the keys on the prompt, so `esc` there is the prompt's own key. Handed back to
    // the pane with `tab` - the edit belongs to this tab, and the pane's `esc` is what abandons it
    // in place rather than reaching into the box somebody is typing in
    harness.press(KeyCode::Tab).await;
    assert_eq!(harness.app.focus, Focus::Body);
    assert!(harness.app.editing.is_some(), "the edit is still armed");
    harness.press(KeyCode::Esc).await;
    assert!(harness.app.editing.is_none(), "esc abandoned the edit");
    assert_eq!(harness.app.input.lines(), [""], "and emptied the prompt");
    assert_eq!(
        harness.app.focus,
        Focus::Body,
        "and left the keys on the pane"
    );

    // an `esc` that abandoned it has nothing left to abandon, so a second one is not going to
    // reach into the prompt and throw away a half-typed message
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some());
    harness.press(KeyCode::Tab).await;
    harness.press(KeyCode::Esc).await;
    assert!(harness.app.editing.is_none());

    // and the other way of walking away from an armed edit does the same, which is what used to
    // matter: the edit used to stay armed with the item's text still in the prompt, so the next
    // message was committed into the context instead of sent
    harness.press(KeyCode::Char('e')).await;
    assert!(harness.app.editing.is_some());
    harness.tab(Tab::Chat);
    assert!(harness.app.editing.is_none(), "the edit was abandoned");
    assert_eq!(harness.app.input.lines(), [""], "and the prompt is empty");

    harness.send("hello").await;
    harness.settle().await;

    assert!(harness.screen().contains("hello back"), "it was sent");
    assert_eq!(
        harness.app.kernel.items()[0].content.to_text(),
        "the original",
        "and the item is untouched"
    );
}

/// A tab with no prompt on it takes the keys, and `tab` is the way back to the one that has one.
///
/// note: this used to assert the opposite, and the reason it did was real: `a`, `n`, `r` and `d`
/// are bare letters on the permissions tab and every one of them changes something, so a command
/// typed at the prompt handing the next keystroke to the tab was a trap. What made it a trap was
/// that the prompt was still *drawn* there, looking exactly as typeable as it does anywhere else,
/// with only the focus - invisible except as a border colour - deciding which of the two a letter
/// meant. The box is gone from this tab now, so the question a person has to answer before
/// pressing a letter is one the screen answers on its own.
#[tokio::test]
async fn a_tab_with_no_prompt_on_it_takes_the_keys() {
    let mut harness = Harness::new([]);

    harness.send("/permissions").await;
    assert_eq!(harness.app.tab, Tab::Permissions);
    assert_eq!(harness.app.focus, Focus::Body);
    assert!(!harness.app.prompted(), "and there is nowhere to type");
    assert!(
        !harness.screen().contains(" you "),
        "so the prompt is not drawn: {}",
        harness.screen()
    );

    // and the way back to typing is one key, from any of the three
    harness.press(KeyCode::Tab).await;
    assert_eq!(harness.app.tab, Tab::Chat);
    assert_eq!(harness.app.focus, Focus::Input);
    assert!(harness.app.prompted());
}

/// Every tab is framed the same, and the box with the keys in it is the one that says so.
///
/// note: the chat tab used to be the one screen in the program with no accent on it anywhere. The
/// window border took the accent when the keys were on the tab's body, and on the chat tab they never
/// are - `Focus::Body` there is the pinned question, which has a box of its own - so the tab a
/// session is mostly spent on could not look open while the other three did. The prompt did not
/// make up for it in white: against grey that is a difference in brightness rather than in hue.
#[tokio::test]
async fn every_window_is_framed_the_same_and_the_keys_say_where_they_are() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("notes.txt", "the wrong note"));
    let accent = harness.app.accent;

    // the open window is framed the same on the tab with a prompt and on the tab without one ...
    harness.tab(Tab::Chat);
    assert_eq!(harness.app.focus, Focus::Input);
    assert_eq!(
        harness.corners(),
        vec![accent, accent],
        "the window is framed, and the prompt under it has the keys"
    );

    harness.tab(Tab::Context);
    assert_eq!(harness.app.focus, Focus::Body);
    assert_eq!(harness.corners(), vec![accent]);

    // ... and while an item is being edited the prompt is the one that answers "where do the keys
    // go?", which it could not do while an edit was yellow whether it had them or not
    harness.press(KeyCode::Char('e')).await;
    assert_eq!(harness.corners(), vec![accent, accent]);
    harness.press(KeyCode::Tab).await;
    assert_eq!(harness.app.focus, Focus::Body);
    assert_eq!(harness.corners(), vec![accent, Color::Gray]);
    // and the box that has lost them says how to get back, the way the prompt's own title does
    assert!(
        harness.flat().contains("editing [1] · tab"),
        "{}",
        harness.flat()
    );
}

/// The frame is drawn in whatever colour it was given, and the vocabulary is not.
///
/// note: every border drawn in the accent to mean *the keys are here* moves together - the window, the
/// active tab in its title, the prompt while it has them - because they are one statement, and a
/// setting that moved two of three would leave the third reading as a different kind of thing.
/// The unfocused prompt stays grey for the same reason: grey is what "not here" looks like, and
/// it is not the accent in a darker shade.
///
/// note: and the yellows that *mean* something are checked to have stayed put. `ask` on the
/// permissions tab, a budget past seven tenths, a pinned row - those are a vocabulary the model
/// and the person both read, and a frame colour that swept them along would let somebody
/// configure the difference between `ask` and `allow` into one colour by accident.
#[tokio::test]
async fn the_frame_is_drawn_in_the_colour_it_was_given() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("a.rs", "one").pinned());

    // untouched, it is the program's own default, the colour a settings file leaves it at
    let default = Color::Rgb(0x1a, 0x93, 0x6f);
    assert_eq!(harness.corners(), vec![default, default]);

    // and the terminal's own foreground colour is one it can be given, which is what a `null`
    // `border-color` asks for
    harness.app.accent = Color::Reset;
    assert_eq!(harness.corners(), vec![Color::Reset, Color::Reset]);

    let blue = Color::Rgb(0x7a, 0xa2, 0xf7);
    harness.app.accent = blue;
    assert_eq!(
        harness.corners(),
        vec![blue, blue],
        "the window and the prompt that has the keys"
    );
    assert_eq!(harness.style_of("chat").0, blue, "the active tab with them");

    // the prompt without the keys is still grey, which is the other half of what the colour says
    harness.tab(Tab::Context);
    assert_eq!(harness.corners(), vec![blue]);
    harness.press(KeyCode::Char('e')).await;
    harness.press(KeyCode::Tab).await;
    assert_eq!(harness.corners(), vec![blue, Color::Gray]);

    // and a pinned row is yellow because pinned means something, not because the frame is
    harness.tab(Tab::Context);
    assert_eq!(
        harness.style_of("▪").0,
        Color::Yellow,
        "the vocabulary went with the frame"
    );
}

#[tokio::test]
async fn a_tab_with_more_than_fits_says_so_down_its_border() {
    let mut harness = Harness::new([]);
    for i in 0..80 {
        harness
            .app
            .kernel
            .push(ContextItem::file(format!("src/f{i}.rs"), "fn f() {}"));
    }
    harness.tab(Tab::Context);

    let screen = harness.sized(100, 30);
    let thumb: Vec<_> = screen
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with('█'))
        .map(|(y, _)| y)
        .collect();

    assert!(
        !thumb.is_empty(),
        "eighty items in twenty-odd rows: {screen}"
    );
    assert!(
        thumb.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "the thumb is one run, not scattered: {thumb:?}"
    );

    // it sits at the top, because that is where the list is
    let top = screen
        .lines()
        .position(|line| line.contains("sending"))
        .expect("the header row");
    assert_eq!(
        thumb[0],
        top + 1,
        "the bar starts under the header: {screen}"
    );

    // ... and moves when the list does
    for _ in 0..60 {
        harness.press(KeyCode::Down).await;
    }
    let scrolled = harness.sized(100, 30);
    let moved = scrolled
        .lines()
        .position(|line| line.ends_with('█'))
        .expect("still a thumb");
    assert!(moved > thumb[0], "{scrolled}");

    // and at the end of the list it is at the end of the track: a bar that stopped short would be
    // saying there is more below when there is not
    harness.press(KeyCode::End).await;
    let bottom = harness.sized(100, 30);
    let rows: Vec<_> = bottom.lines().collect();
    let last = rows
        .iter()
        .rposition(|line| line.contains("src/f79.rs"))
        .expect("the last item is on screen");
    assert!(
        rows[last].ends_with('█'),
        "the thumb reaches the row the content does:\n{bottom}"
    );

    // ... and back at the top it starts at the top
    harness.press(KeyCode::Home).await;
    let top = harness.sized(100, 30);
    let rows: Vec<_> = top.lines().collect();
    let first = rows
        .iter()
        .position(|line| line.contains("src/f0.rs"))
        .expect("the first item is on screen");
    assert!(
        rows[first].ends_with('█'),
        "and the row the content starts on:\n{top}"
    );
}

#[tokio::test]
async fn a_tab_that_fits_draws_no_bar_at_all() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("src/parser.rs", "fn parse() {}"));
    harness.tab(Tab::Context);

    let screen = harness.sized(100, 30);

    assert!(
        !screen.contains('█'),
        "one item in thirty rows needs no scrollbar: {screen}"
    );
}

/// The bar is sized out of the scroll *positions* rather than the rows, and the two are one apart.
///
/// note: a pane of `n` rows in a window of `v` has `n - v + 1` positions - it stops at the last
/// full page, so the last position shows the final row at the top - and `content_length` is a
/// count of those. Handing ratatui the row count instead puts the last position a page further
/// down than anything here reaches, and the thumb stops short of the bottom. The two counts are
/// close enough that nothing short of a pane a page or two deep tells them apart by where the
/// thumb sits, and close enough that being one out the other way stops the bar being drawn at
/// all: a pane one row past the fold would answer with nothing, which is what a pane that fits
/// says, and those are opposites.
#[tokio::test]
async fn the_bar_measures_scroll_positions_and_a_pane_one_row_over_is_still_scrolling() {
    /// How many rows of thumb there are with `n` items in the context, and where it ends.
    fn thumb(n: usize) -> (usize, u16) {
        let mut harness = Harness::new([]);
        for i in 0..n {
            harness
                .app
                .kernel
                .push(ContextItem::file(format!("src/f{i}.rs"), "fn f() {}"));
        }
        harness.tab(Tab::Context);

        let screen = harness.sized(100, 30);
        let rows: Vec<u16> = screen
            .lines()
            .enumerate()
            .filter(|(_, line)| line.ends_with('█'))
            .map(|(y, _)| y as u16)
            .collect();
        (
            rows.len(),
            *rows
                .last()
                .expect("a thumb to have reached the bottom of its track"),
        )
    }

    // twenty-six rows fit on this window and the track runs from the first under the header to the
    // bottom border, so it is twenty-six rows long. One item more and the pane scrolls
    let (one_over, bottom_of_one) = thumb(27);
    assert_eq!(one_over, 25, "a pane one row over is still scrolling");
    assert_eq!(bottom_of_one, 26, "and the thumb is on the track");

    // its thumb is a row shorter than the track, because the row underneath is the part of the
    // content the window cannot show - and a pane two rows over is one row shorter again, which
    // is the whole of what the count between the two has to be for
    let (two_over, _) = thumb(28);
    assert_eq!(two_over, 24, "two rows over, and two fewer rows of thumb");
    assert_eq!(
        one_over - two_over,
        1,
        "one row further to scroll, one row of thumb shorter"
    );
}

/// Every command the prompt answers to is in the help.
///
/// note: read out of the source rather than listed here. A list in a test is one more copy for
/// somebody to forget, updated by the same person who forgot the help - and the thing worth
/// catching is a command that works and cannot be found, which is the shape `/help` itself was in.
#[test]
fn every_command_that_exists_is_in_the_help() {
    // note: line endings normalised first. `.gitattributes` pins the checkout to LF, and this is
    // the belt to that pair of braces: a test that reads source to see what it says should not be
    // the thing that notices how the source was checked out
    let source = include_str!("../../src/app/command/mod.rs").replace("\r\n", "\n");
    let handler = source
        .split_once("async fn command(")
        .expect("the slash commands are answered in one place")
        .1
        .split_once("\n    }\n")
        .expect("and that place ends")
        .0;

    let help = ui::everything();
    let mut listed = 0;
    for line in handler.lines() {
        // a match arm whose pattern is one or more quoted names: `"exclude" | "reset_state" =>`
        let Some((arms, _)) = line.split_once("=>") else {
            continue;
        };
        if !arms.trim_start().starts_with('"') {
            continue;
        }
        for name in arms.split('|') {
            let Some((name, _)) = name.trim().trim_start_matches('"').split_once('"') else {
                continue;
            };
            assert!(
                help.contains(&format!("/{name}")),
                "`/{name}` works and F1 does not mention it"
            );
            listed += 1;
        }
    }

    assert!(
        listed > 15,
        "only found {listed} commands; the scan is broken"
    );
}

#[tokio::test]
async fn the_first_line_of_a_session_names_keys_that_do_what_it_says() {
    let mut harness = Harness::new([]);
    harness.app.greet();
    let screen = harness.screen();
    assert!(screen.contains("ctrl+t"), "{screen}");
    let greeting = harness.flat();

    // it opened with `tab moves to the context`, which tab has never done: on the chat tab there
    // is nothing to move the focus to
    harness.press(KeyCode::Tab).await;
    assert_eq!(harness.app.tab, Tab::Chat, "tab does not open a tab");

    // what it names now is what happens, in the order it names it
    harness.chord(KeyCode::Char('t')).await;
    assert_eq!(harness.app.tab, Tab::Context);
    harness.chord(KeyCode::Char('t')).await;
    assert_eq!(harness.app.tab, Tab::Trace);
    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT))
        .await;
    assert_eq!(harness.app.tab, Tab::Chat);
    for (digit, tab) in [
        ('2', Tab::Context),
        ('3', Tab::Trace),
        ('4', Tab::Permissions),
    ] {
        harness
            .app
            .on_key(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::ALT))
            .await;
        assert_eq!(harness.app.tab, tab, "alt+{digit}");
    }

    // alt+tab is ctrl+t, and plain tab is still not
    for tab in [Tab::Chat, Tab::Context, Tab::Trace] {
        harness
            .app
            .on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::ALT))
            .await;
        assert_eq!(harness.app.tab, tab, "alt+tab goes round");
    }

    // and every key it names is one F1 lists, which is itself checked against the code
    let help = ui::everything();
    for key in ["ctrl+t", "alt+tab", "alt+1", "ctrl+p", "F1"] {
        assert!(
            greeting.contains(key),
            "the greeting no longer offers `{key}`: {greeting}"
        );
        assert!(
            help.contains(key) || help.contains(&key.to_lowercase()),
            "the greeting offers `{key}` and the help does not mention it"
        );
    }
}

/// The greeting is on the screen and nowhere a client reads, so a served session shows it too.
///
/// note: it was said into the conversation, and so left out of every served session, `--web`
/// included, to keep it from browsers that have none of its keys.
#[tokio::test]
async fn the_greeting_is_for_the_screen_alone() {
    let mut harness = Harness::new([]);
    harness.app.greet();
    let screen = harness.screen();
    assert!(screen.contains("alt+tab"), "{screen}");

    // a client reads the notes, and an attach reads the conversation
    assert_eq!(harness.app.notes(0).count(), 0, "a client is told nothing");
    let items = harness.app.kernel.items();
    let going = harness.app.going();
    assert!(
        harness
            .app
            .conversation(&items, &going)
            .iter()
            .all(|said| !said.text.contains("alt+tab")),
        "an attach is not told it"
    );

    // ctrl+l takes it away with the program's other lines
    harness.chord(KeyCode::Char('l')).await;
    let screen = harness.screen();
    assert!(!screen.contains("alt+tab"), "{screen}");
}

/// Where a session serves, and who on the network can reach it, is said on the screen and to no
/// client: it is for whoever started the program.
#[tokio::test]
async fn the_server_s_own_lines_are_for_the_screen_alone() {
    let mut harness = Harness::new([]);
    kamchatka::remote::opening(&mut harness.app, "tcp:127.0.0.1:41127");
    harness
        .app
        .tell("the page is reachable from the local network");
    let screen = harness.sized(200, 30);
    assert!(
        screen.contains("serving on tcp:127.0.0.1:41127"),
        "{screen}"
    );
    assert!(
        screen.contains("reachable from the local network"),
        "{screen}"
    );

    assert_eq!(harness.app.notes(0).count(), 0, "a client is told nothing");
    let items = harness.app.kernel.items();
    let going = harness.app.going();
    assert!(
        harness.app.conversation(&items, &going).is_empty(),
        "an attach is not told them"
    );
}

/// A panel with room for all it says shows all of it, on a terminal narrower than the panel.
///
/// note: the box was sized from the body wrapped at the widest a panel is, and drawn at the width
/// the terminal left it - so on an eighty-column window `/seams` came up in a box three lines
/// short of its thirteen, scrolled, with thirty rows of screen to spare.
#[tokio::test]
async fn a_panel_that_fits_is_not_scrolled_on_a_narrow_terminal() {
    for command in ["/seams", "/budget"] {
        let mut harness = Harness::new([]);
        harness.send(command).await;
        let screen = harness.sized(80, 40);

        let footer = screen
            .lines()
            .find(|line| line.contains("any key closes"))
            .unwrap_or_else(|| panic!("{command} opened a panel: {screen}"));
        let (shown, of) = footer
            .split_once('–')
            .and_then(|(_, rest)| rest.split_once(" of "))
            .map(|(shown, rest)| (shown.trim().to_owned(), rest.split_whitespace().next()))
            .unwrap_or_else(|| panic!("the footer counts its lines: {footer}"));
        assert_eq!(Some(shown.as_str()), of, "{command}: {screen}");
    }
}

/// A panel opens on a window taller than a `u16` of rows times the share a panel may take.
#[tokio::test]
async fn a_panel_opens_on_a_very_tall_window() {
    let mut harness = Harness::new([]);
    harness.send("/seams").await;

    let screen = harness.sized(80, 800);
    assert!(screen.contains("any key closes"), "{screen}");
}

/// `ctrl+c` with a turn running stops the turn, rather than leaving the session.
///
/// note: `ctrl+d` is the way out and it means the same thing wherever it is pressed - but `ctrl+c`
/// is the stop, and it is one only while there is something to stop. It used to be the stop
/// whichever the session was doing, which left a person with a turn running pressing it twice:
/// once to stop the turn, and once again - now a quit - to leave.
#[tokio::test]
async fn ctrl_c_stops_a_turn_rather_than_leaving() {
    let mut harness = Harness::new([ModelResponse::text("never finished")]);

    harness.send("say something long").await;
    assert!(harness.app.busy, "the turn is not running");

    harness.chord(KeyCode::Char('c')).await;

    assert!(
        !harness.app.quit,
        "`ctrl+c` while a turn is running is a stop, not a `/quit`"
    );
    assert!(
        harness.app.kernel.is_interrupted(),
        "and it stopped the turn"
    );

    // so the line before it ends is the one saying the session is going, not the turn
    harness.settle().await;
    assert!(!harness.app.quit, "stopping a turn does not leave");
}

/// The events queued behind a turn's outcome are all taken in ahead of it, past a lag.
///
/// note: read with `while let Ok`, the reading stopped at the lag, and the events after it were
/// taken in after the outcome, in the wrong order, with nothing said about the ones that went by.
#[test]
fn every_queued_event_is_read_past_a_lag() {
    let (sender, mut events) = tokio::sync::broadcast::channel(2);
    for n in 1..=4 {
        sender
            .send(nachalnik::Event::ToolsChanged {
                tools: vec![n.to_string()],
            })
            .expect("a receiver");
    }

    let read: Vec<Result<String, u64>> = kamchatka::app::queued(&mut events)
        .map(|event| {
            event.map(|event| match event {
                nachalnik::Event::ToolsChanged { tools } => tools.concat(),
                other => panic!("{other:?}"),
            })
        })
        .collect();
    assert_eq!(read, [Err(2), Ok("3".to_owned()), Ok("4".to_owned())]);
}

/// A session asked to restart and to leave leaves.
///
/// note: a `/quit`, or a `SIGTERM`, that lands while a `/restart` is still stopping the turn sets
/// both, and the program read the restart alone and started a new session for somebody who had
/// asked to leave.
#[tokio::test]
async fn a_session_asked_to_restart_and_to_leave_leaves() {
    let mut harness = Harness::new([]);

    harness.send("/restart").await;
    assert!(harness.app.restarting(), "a restart on its own is one");

    harness.send("/quit").await;
    assert!(harness.app.leaving());
    assert!(
        !harness.app.restarting(),
        "leaving cannot be undone by the other word"
    );
}

/// `ctrl+c` with a listing still out stops the listing, rather than leaving the session.
///
/// note: the other half of the same claim, and the state it is about. A `/models` is waiting at an
/// endpoint with no turn running, and it is what holds every line after it - so the key that stops
/// a turn has to stop this too, or the only way out of a listing against a dead endpoint is
/// `ctrl+d` and losing the session.
#[tokio::test]
async fn ctrl_c_stops_a_listing_rather_than_leaving() {
    let mut harness = Harness::new([]);

    // the listing is sent out to the endpoint and waited for, so nothing is running a turn
    harness.send("/models").await;
    assert!(
        harness.app.in_flight(),
        "the listing should still be out at the endpoint"
    );
    assert!(!harness.app.busy, "and no turn is running");

    harness.chord(KeyCode::Char('c')).await;

    assert!(
        !harness.app.quit,
        "`ctrl+c` while a listing is out is a stop, not a `/quit`"
    );
    assert!(
        !harness.app.in_flight(),
        "and the listing was stopped rather than waited for"
    );
    let screen = harness.flat();
    assert!(
        screen.contains("stopped waiting for the list of models"),
        "{screen}"
    );
}

/// A panel is read with the same keys everywhere else here: `up`, `down`, `pgup` and `pgdn` move
/// it a line and a window, and `←` and `→` move between its faces rather than closing it. Every
/// other key closes it, which is what the footer says.
///
/// note: the first page is longer than the window, because a page that fits needs no scrolling and
/// would make every one of these keys look the same. The footer counts the lines it is showing,
/// so it is what a reading is checked against rather than which words happen to be in view.
///
/// note: on the page turn: a single-face panel has nothing for `←` and `→` to move between, and
/// pressing one there closes it like any other key. A face that is one key away in either
/// direction and a box that shuts at the first key anybody presses are different things to be on
/// the same two keys.
#[tokio::test]
async fn a_panel_scrolls_by_a_line_and_by_a_window_and_turns_between_its_faces() {
    let mut harness = Harness::new([]);
    harness.press(KeyCode::F(1)).await;

    /// The window of the open page, as `(first line shown, of them all)`.
    fn showing(harness: &mut Harness) -> (usize, usize) {
        let screen = harness.sized(100, 12);
        let footer = screen
            .lines()
            .find(|line| line.contains("any key closes"))
            .unwrap_or_else(|| panic!("the panel counts its lines: {screen}"));
        let (shown, of) = footer
            .split_once('–')
            .and_then(|(_, rest)| rest.split_once(" of "))
            .and_then(|(shown, rest)| {
                rest.split_whitespace()
                    .next()
                    .map(|of| (shown.trim().to_owned(), of.to_owned()))
            })
            .unwrap_or_else(|| panic!("the footer counts its lines: {footer}"));
        (
            shown.parse().expect("a number"),
            of.parse().expect("a number"),
        )
    }

    let (top, of) = showing(&mut harness);
    assert!(
        of > 8,
        "the first page should be longer than a short window, so that the scroll keys have \
         somewhere to go: {of}"
    );

    // down and up move it one line
    harness.press(KeyCode::Down).await;
    assert_eq!(showing(&mut harness).0, top + 1, "down is one line");
    harness.press(KeyCode::Up).await;
    assert_eq!(showing(&mut harness).0, top, "and up puts it back");

    // a window at a time, both ways
    harness.press(KeyCode::PageDown).await;
    let (page, _) = showing(&mut harness);
    assert!(
        page > top + 1,
        "pgdn should move a whole window, and moved to {page}"
    );
    harness.press(KeyCode::PageUp).await;
    assert_eq!(showing(&mut harness).0, top, "pgup is the way back");

    // and the two that move between faces leave it open
    let scrolled = harness.sized(100, 12);
    harness.press(KeyCode::Right).await;
    let other = harness.sized(100, 12);
    assert!(
        harness.app.overlay.is_some(),
        "another face is not leaving the panel: {other}"
    );
    assert_ne!(
        other, scrolled,
        "and it is a different face of the same thing"
    );
    harness.press(KeyCode::Right).await;
    assert!(
        harness.app.overlay.is_some(),
        "a panel with several faces is not closed by the key that turns them"
    );
    harness.press(KeyCode::Left).await;
    harness.press(KeyCode::Left).await;
    assert!(
        harness.app.overlay.is_some(),
        "and nor by the one that goes back the way it came"
    );

    // and any other key closes it
    harness.press(KeyCode::Char('z')).await;
    assert!(
        harness.app.overlay.is_none(),
        "which is what the footer says it does"
    );
}

/// A panel with one face has nowhere for `←` and `→` to go, and they close it like any other key.
///
/// note: a separate test from the one above because it is the guard's own subject: `pages.len()`
/// is what decides whether those two keys are a page turn or the closing gesture, and with one
/// page there is no page turn to make. Turned into a page turn anyway, the panel would sit on a
/// key that no longer means anything and could not be read.
#[tokio::test]
async fn a_panel_with_one_face_is_closed_by_the_keys_that_turn_the_others() {
    let mut harness = Harness::new([]);
    harness.send("/seams").await;
    assert!(
        harness.app.overlay.is_some(),
        "`/seams` answered with a panel"
    );

    for key in [KeyCode::Left, KeyCode::Right] {
        harness.send("/seams").await;
        harness.press(key).await;
        assert!(
            harness.app.overlay.is_none(),
            "{key:?} is not a page turn in a panel with one face"
        );
    }
}

/// `/web` draws the code white on black whatever the terminal's colours, in a panel no wider than
/// the code.
#[cfg(feature = "webui")]
#[tokio::test]
async fn the_page_panel_is_as_wide_as_its_code() {
    let mut harness = Harness::new([]);
    let address = "http://192.168.1.5:8080/0123abcd";
    harness.app.web = Some(address.to_owned());
    harness.send("/web").await;

    let screen = harness.screen();
    let top = screen
        .lines()
        .find(|line| line.contains("┌ the page"))
        .expect("`/web` opened a panel");
    let left = top.chars().position(|c| c == '┌').expect("a corner");
    let right = top.chars().position(|c| c == '┐').expect("a corner");
    let code = kamchatka::qr::Code::new(address).expect("it fits");
    // the code and its quiet zone, and the borders and the padding either side
    assert_eq!(
        right - left + 1,
        code.lines()[0].chars().count() + 4,
        "{screen}"
    );
    assert_eq!(harness.style_of("▀▀▀").0, Color::White);
}

/// An address wider than its code makes the panel as wide as the address, which has no space to
/// be folded at.
#[cfg(feature = "webui")]
#[tokio::test]
async fn the_page_panel_is_as_wide_as_an_address_wider_than_its_code() {
    let mut harness = Harness::new([]);
    let address = "http://[fd00:1234:5678:9abc:def0:1234:5678:9abc]:65535/0123abcd";
    let code = kamchatka::qr::Code::new(address).expect("it fits");
    assert!(address.len() > code.lines()[0].chars().count());
    harness.app.web = Some(address.to_owned());
    harness.send("/web").await;

    let screen = harness.screen();
    let top = screen
        .lines()
        .find(|line| line.contains("┌ the page"))
        .expect("`/web` opened a panel");
    let left = top.chars().position(|c| c == '┌').expect("a corner");
    let right = top.chars().position(|c| c == '┐').expect("a corner");
    assert_eq!(right - left + 1, address.len() + 4, "{screen}");
    assert!(screen.contains(address), "{screen}");
}

/// A box drawn again in a narrower window folds its text to the new width, not to the old one.
///
/// note: what a box is folded to is kept between frames, by its words and the width. A fold kept
/// by its words alone would draw the wide lines into the narrow box and cut every one of them off
/// at its border.
#[tokio::test]
async fn a_box_folds_again_when_the_window_narrows() {
    let mut harness = Harness::new([]);
    harness.app.submit("/help").await;
    let lines = |screen: &str| -> usize {
        let (before, _) = screen
            .split_once(" · any key closes")
            .unwrap_or_else(|| panic!("a footer: {screen}"));
        before
            .split_whitespace()
            .last()
            .and_then(|count| count.parse().ok())
            .unwrap_or_else(|| panic!("a count of lines: {screen}"))
    };

    let wide = lines(&harness.sized(140, 40));
    let narrow = lines(&harness.sized(50, 40));
    assert!(narrow > wide, "{narrow} lines at 50 columns, {wide} at 140");
    // and back at the first width, the first folding again
    assert_eq!(lines(&harness.sized(140, 40)), wide);
}

/// `ctrl+alt+r` draws the window in Midnight Commander's colours, and again puts them back. It does
/// not reach `ctrl+r`, which would carry on a conversation nobody asked to carry on.
#[tokio::test]
async fn ctrl_alt_r_turns_the_window_blue_and_back() {
    let mut harness = Harness::new([]);
    let window = harness.corners()[0];
    let retro = KeyEvent::new(
        KeyCode::Char('r'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );

    harness.app.on_key(retro).await;
    assert!(harness.app.retro);
    assert_eq!(harness.corners()[0], Color::White);
    assert_eq!(harness.backdrop(), Color::Blue);

    harness.app.on_key(retro).await;
    assert!(!harness.app.retro);
    assert_eq!(harness.corners()[0], window);
    assert_eq!(harness.backdrop(), Color::Reset);
}

/// In Midnight Commander's colours, text in the terminal's own colour is MC's light grey, and only
/// what is bold stands out in white.
#[tokio::test]
async fn in_retro_colours_plain_text_is_grey() {
    let mut harness = Harness::new([nachalnik::ModelResponse::text(
        "an answer of plain words, and **strong** ones",
    )]);
    harness.send("hello there").await;
    harness.settle().await;
    assert_eq!(
        harness.style_of("an answer of plain words"),
        (Color::Reset, Modifier::empty())
    );
    assert_eq!(harness.style_of("strong"), (Color::Reset, Modifier::BOLD));

    harness.app.retro = true;

    assert_eq!(harness.style_of("an answer of plain words").0, Color::Gray);
    assert_eq!(harness.style_of("strong").0, Color::White);
}
