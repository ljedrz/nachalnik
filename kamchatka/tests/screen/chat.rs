//! The conversation: how an answer arrives, and what it looks like once it has.
//!
//! note: what a model wrote goes through a markdown renderer, a highlighter and a wrapper before
//! anybody sees it, and every one of those can lose something. These check that it does not -
//! that a stream of fragments is one paragraph, that indentation survives, that a table keeps its
//! shape at any width, and that a long answer is never shortened on the way to the screen.

use std::{cell::RefCell, sync::Arc};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kamchatka::app::{Outcome, Speaker, Tab};
use nachalnik::{
    ContextItem, ContextKind, ContextState, Delta, Event, ModelInfo, ModelResponse, State,
    StopReason, Usage,
    test::{ConstTool, call},
};
use proptest::{prelude::*, test_runner::TestCaseError};
use ratatui::style::{Color, Modifier};
use serde_json::json;

use crate::harness::Harness;

/// note: fed as events, because the scripted provider hands an answer over as one fragment, and
/// the joining is what is under test.
#[tokio::test]
async fn an_answer_that_arrives_in_fragments_is_one_paragraph_on_the_screen() {
    let mut harness = Harness::new([]);

    harness.app.on_event(Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs: Vec::new(),
    });
    for fragment in ["a whole ", "sentence, ", "eventually"] {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(fragment.to_owned()),
        });
    }

    // while it streams, and once it is recorded
    let streaming = harness.screen();
    assert!(
        streaming.contains("a whole sentence, eventually"),
        "{streaming}"
    );
    let item = harness.app.kernel.push(ContextItem::assistant(
        "a whole sentence, eventually",
        Vec::new(),
    ));
    harness.app.on_event(Event::ModelFinished {
        stop: StopReason::EndTurn,
        usage: None,
        tool_calls: Vec::new(),
        item,
    });
    let screen = harness.screen();
    assert_eq!(
        screen.matches("a whole sentence, eventually").count(),
        1,
        "{screen}"
    );
}

#[tokio::test]
async fn an_answer_stopped_partway_is_shown_once_rather_than_twice() {
    let mut harness = Harness::new([]);

    // exactly what the loop sees when a streamed answer is stopped mid-sentence: fragments, then
    // the interrupt, then the shortened turn being recorded. The note in the middle used to make
    // the transcript look as though nothing had streamed, and the answer was printed again
    harness.app.on_event(Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs: Vec::new(),
    });
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("the beginning of a sentence".to_owned()),
    });
    harness.app.on_event(Event::Interrupted);

    let item = harness.app.kernel.push(ContextItem::assistant(
        "the beginning of a sentence",
        Vec::new(),
    ));
    harness.app.on_event(Event::ModelFinished {
        stop: StopReason::Other("interrupted".to_owned()),
        usage: None,
        tool_calls: Vec::new(),
        item,
    });

    let screen = harness.screen();
    assert_eq!(
        screen.matches("the beginning of a sentence").count(),
        1,
        "{screen}"
    );
    assert!(screen.contains("stopped"), "{screen}");

    // and it reads in the order it happened. "stopped" is said mid-sentence, so the newest item
    // at the time is the *question* - anchoring there would put the interruption above the
    // half-answer it interrupted, describing an order the session never had
    let row = |needle: &str| screen.lines().position(|line| line.contains(needle));
    assert!(
        row("the beginning of a sentence") < row("stopped"),
        "the interruption goes after what it interrupted: {screen}"
    );
}

#[tokio::test]
async fn an_answer_from_a_provider_that_does_not_stream_still_appears() {
    let mut harness = Harness::new([]);

    // the same events, minus the fragments: nothing was drawn while it was arriving, so the
    // finished turn has to be read back off the item the kernel recorded
    harness.app.on_event(Event::ModelRequested {
        model: ModelInfo::new("scripted", "scripted"),
        messages: 1,
        tools: 0,
        tokens: 4,
        items: Default::default(),
        skipped: Vec::new(),
        repairs: Vec::new(),
    });
    let item = harness.app.kernel.push(ContextItem::assistant(
        "all at once, at the end",
        Vec::new(),
    ));
    harness.app.on_event(Event::ModelFinished {
        stop: StopReason::EndTurn,
        usage: None,
        tool_calls: Vec::new(),
        item,
    });

    assert!(harness.screen().contains("all at once, at the end"));
}

#[tokio::test]
async fn a_models_markdown_is_shown_as_formatting_rather_than_as_punctuation() {
    // a raw literal, because what is under test is markdown and the escapes would be the first
    // thing to get it wrong
    const ANSWER: &str = r#"## What I found

The `median` function is **wrong** for even lengths:

```rust
let mid = sorted.len() / 2;
```

---

- `mean` is fine.
"#;

    let mut harness = Harness::new([ModelResponse::text(ANSWER)]);

    harness.send("look").await;
    harness.settle().await;

    let screen = harness.screen();
    // the punctuation of the format is not the message
    assert!(!screen.contains("##"), "{screen}");
    assert!(!screen.contains("**"), "{screen}");
    assert!(!screen.contains("```"), "{screen}");
    assert!(!screen.contains('`'), "{screen}");

    // ... but everything it was marking up is still there, and marked up
    assert!(screen.contains("What I found"), "{screen}");
    assert!(screen.contains("let mid = sorted.len() / 2;"), "{screen}");
    assert!(screen.contains("- mean is fine."), "{screen}");

    let (_, heading) = harness.style_of("What I found");
    assert!(heading.contains(Modifier::BOLD), "a heading should be bold");

    let (_, emphasis) = harness.style_of("wrong");
    assert!(emphasis.contains(Modifier::BOLD), "**bold** should be bold");

    let (code, _) = harness.style_of("median");
    assert_eq!(code, Color::Cyan, "`code` should be told apart from prose");

    // a horizontal rule is drawn rather than spelled
    assert!(!screen.contains("---"), "{screen}");
    assert!(screen.contains("────"), "{screen}");

    // a fenced block gets a rule down its left rather than a slab of background
    let fenced = screen
        .lines()
        .find(|line| line.contains("let mid"))
        .expect("the block is on the screen");
    assert!(fenced.trim_start().starts_with('│'), "{fenced}");
}

/// A heading says how deep it is by how it is dressed, since the `#` is dropped.
///
/// note: an H1 is underlined and the rest are not, and the two share a colour - weight and colour
/// say the same thing and survive a background this program does not know. See the note on
/// [`Markdown`] in `markdown.rs`.
#[tokio::test]
async fn a_heading_is_dressed_by_how_deep_it_is() {
    let mut harness = Harness::new([ModelResponse::text(
        "# The finding\n\n## The detail\n\n### The footnote\n",
    )]);
    harness.send("look").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("The finding"), "{screen}");
    assert!(screen.contains("The detail"), "{screen}");
    assert!(screen.contains("The footnote"), "{screen}");

    let (h1, bold) = harness.style_of("The finding");
    assert_eq!(h1, Color::Yellow);
    assert!(
        bold.contains(Modifier::BOLD | Modifier::UNDERLINED),
        "{bold:?}"
    );

    let (h2, bold) = harness.style_of("The detail");
    assert_eq!(h2, Color::Yellow, "an H2 is in the same colour as an H1");
    assert!(bold.contains(Modifier::BOLD), "{bold:?}");
    assert!(
        !bold.contains(Modifier::UNDERLINED),
        "only an H1 is underlined"
    );

    let (h3, bold) = harness.style_of("The footnote");
    assert_ne!(h3, Color::Yellow, "and an H3 is not in it");
    assert!(bold.contains(Modifier::BOLD), "but it is still a heading");
}

/// The punctuation of the format is dropped rather than drawn.
///
/// note: the `#` and the ``` are the punctuation of markdown, and what is wanted on the screen is
/// what they mean. A marker this program drew instead would be punctuation just as surely.
#[tokio::test]
async fn the_punctuation_of_a_heading_and_of_an_indented_block_is_not_drawn() {
    let mut harness = Harness::new([ModelResponse::text(
        "# The finding\n\nhere is the call:\n\n    parse(input);\n",
    )]);
    harness.send("look").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("The finding"), "{screen}");
    assert!(screen.contains("parse(input);"), "{screen}");

    // the `#` and the fence are the renderer's to drop, and neither it nor this program draws one
    assert!(!screen.contains('#'), "the marker of a heading: {screen}");

    // and a heading sits where it was asked to rather than after a marker of this program's own
    let heading = screen
        .lines()
        .find(|line| line.contains("The finding"))
        .expect("the heading is on the screen");
    assert!(heading.contains("│The finding"), "{heading}");

    // an indented block is drawn as itself - a rule down its left and the code - and the answer
    // carries no further rule after it; a fence this program drew for itself would add a row above
    // and below the code
    let rows: Vec<&str> = screen
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('└'))
        .filter_map(|line| line.trim_start().strip_prefix('│'))
        .filter(|line| !line.trim().is_empty())
        .collect();
    let block = rows
        .iter()
        .position(|line| line.contains("parse(input);"))
        .expect("the block is on the screen");
    assert!(rows[block].starts_with('│'), "{}", rows[block]);
    assert!(
        !rows[block - 1].starts_with('│'),
        "nothing is drawn inside the answer above the block: {}",
        rows[block - 1]
    );
    assert_eq!(
        rows[block + 1..]
            .iter()
            .filter(|line| line.starts_with('│'))
            .count(),
        0,
        "and none below it either: {screen}"
    );
}

/// A quote and a link are told apart from the prose around them, rather than being read as part of
/// it.
///
/// note: both are cases where the words are ordinary and only the markup says what they are, so
/// both lean on weight and colour rather than on punctuation the reader would have to know.
#[tokio::test]
async fn a_quote_and_a_link_are_told_apart_from_the_prose_around_them() {
    let mut harness = Harness::new([ModelResponse::text(
        "> the answer is in the parser\n\nsee [the parser](https://example.com/parser) for the rest\n",
    )]);
    harness.send("look").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("the answer is in the parser"), "{screen}");
    assert!(screen.contains("the parser"), "{screen}");

    // a quote is held apart from the program's own words, by a colour and a slope
    let (quoted, modifier) = harness.style_of("the answer is in");
    assert_eq!(quoted, Color::Gray, "a quote is not the terminal's white");
    assert!(modifier.contains(Modifier::ITALIC), "{modifier:?}");

    // and a link is named as somewhere to go
    let (link, modifier) = harness.style_of("https://example.com/parser)");
    assert_eq!(
        link,
        Color::Blue,
        "a link is not the colour of the words around it"
    );
    assert!(modifier.contains(Modifier::UNDERLINED), "{modifier:?}");
}

/// A tool's output in wide characters is shortened like any other, rather than taking the session
/// with it.
///
/// note: the bound is in bytes, and the cut was counted in characters from it - so an output past
/// the bound in bytes and short of half of it in characters subtracted below zero.
#[tokio::test]
async fn a_long_output_in_wide_characters_is_shortened_rather_than_fatal() {
    let mut harness = Harness::new([]);
    let call = nachalnik::ToolCallId("c1".to_owned());
    harness.app.on_event(Event::ToolStarted {
        call: call.clone(),
        tool: "shell".to_owned(),
    });
    for _ in 0..900 {
        harness.app.on_event(Event::ToolOutput {
            call: call.clone(),
            tool: "shell".to_owned(),
            chunk: "日本語テスト\n".to_owned(),
        });
    }

    let live = harness
        .app
        .loose
        .last()
        .expect("the output is on the screen");
    assert!(live.text.len() < 8_000, "{} bytes", live.text.len());
    assert_eq!(
        live.text.matches("not repeated here").count(),
        1,
        "one marker, however many fragments went past it"
    );
    assert!(live.text.ends_with("日本語テスト\n"));
}

/// The cut lands on a character boundary, rather than inside a character.
///
/// note: the bound and the cut are both in bytes and the output is not all ASCII - `find` on a
/// Japanese checkout, a `grep` over a source file with an accent in it. Cutting inside a
/// character is a panic on the slice, so the count walks up to the next boundary.
#[tokio::test]
async fn a_cut_inside_a_multi_byte_character_moves_on_to_the_next_boundary() {
    let mut harness = Harness::new([]);
    let call = nachalnik::ToolCallId("c1".to_owned());
    harness.app.on_event(Event::ToolStarted {
        call: call.clone(),
        tool: "shell".to_owned(),
    });
    // 8,002 bytes with a three-byte character at 4,000 - so the cut, which is half the bound back
    // from the end, lands at 4,002 and is inside it
    harness.app.on_event(Event::ToolOutput {
        call: call.clone(),
        tool: "shell".to_owned(),
        chunk: "o".repeat(4_000),
    });
    harness.app.on_event(Event::ToolOutput {
        call,
        tool: "shell".to_owned(),
        chunk: format!("日{}", "z".repeat(3_999)),
    });

    let live = harness
        .app
        .loose
        .last()
        .expect("the output is on the screen");
    assert!(
        !live.text.contains('日'),
        "the cut moved up to the end of the character rather than down to its start: {:?}",
        live.text.chars().take(100).collect::<String>()
    );
    assert!(
        live.text.ends_with(&"z".repeat(3_999)),
        "the whole of the tail past the cut is still there: {}",
        live.text.len()
    );
    assert!(
        live.text.len() < 8_000,
        "{} bytes is not under the bound",
        live.text.len()
    );
}

/// Two calls streaming at once are two lines, and the first to finish takes only its own away.
///
/// note: `--parallel-tool-calls` runs calls abreast, and their output was appended to whichever
/// line was open - so it interleaved fragment by fragment on one line, and the first call to finish
/// dropped the other's output with its own while that one was still running.
#[tokio::test]
async fn two_calls_streaming_at_once_are_two_lines() {
    let mut harness = Harness::new([]);
    let (one, two) = (
        nachalnik::ToolCallId("c1".to_owned()),
        nachalnik::ToolCallId("c2".to_owned()),
    );
    for call in [&one, &two] {
        harness.app.on_event(Event::ToolStarted {
            call: call.clone(),
            tool: "shell".to_owned(),
        });
    }
    for (call, chunk) in [
        (&one, "alpha "),
        (&two, "bravo "),
        (&one, "one"),
        (&two, "two"),
    ] {
        harness.app.on_event(Event::ToolOutput {
            call: call.clone(),
            tool: "shell".to_owned(),
            chunk: chunk.to_owned(),
        });
    }
    let live = |harness: &Harness| -> Vec<String> {
        harness
            .app
            .loose
            .iter()
            .filter(|entry| entry.open)
            .map(|entry| entry.text.clone())
            .collect()
    };
    assert_eq!(live(&harness), ["alpha one", "bravo two"]);

    // the first finishes, and the second goes on arriving where it was
    let item = harness.app.kernel.push(nachalnik::ContextItem::tool_result(
        one.clone(),
        "shell",
        nachalnik::Content::text("alpha one"),
        false,
    ));
    harness.app.on_event(Event::ToolFinished {
        call: one.clone(),
        tool: "shell".to_owned(),
        is_error: false,
        truncated: None,
        tokens: 3,
        item,
        whole: None,
    });
    harness.app.on_event(Event::ToolOutput {
        call: two.clone(),
        tool: "shell".to_owned(),
        chunk: " three".to_owned(),
    });
    assert_eq!(live(&harness), ["bravo two three"]);
}

#[tokio::test]
async fn what_a_tool_said_is_shown_as_the_tool_said_it() {
    let mut harness = Harness::new([]);

    // markdown is what the *model* writes. A tool's output is bytes, and running it through a
    // renderer would be inventing structure that the tool did not put there
    harness.app.say(
        kamchatka::app::Speaker::Result,
        "**not bold** and `not code` and # not a heading",
    );

    let screen = harness.screen();
    assert!(screen.contains("**not bold**"), "{screen}");
    assert!(screen.contains("`not code`"), "{screen}");
    assert!(screen.contains("# not a heading"), "{screen}");
}

#[tokio::test]
async fn a_fenced_block_is_coloured_by_what_the_tokens_are() {
    // note: a real string with real newlines; a `\` continuation would eat them, and the block
    // would arrive as one line of prose
    let answer = r#"how it works:

```rust
// the loop
fn step() { let x = 1; }
struct Loop { name: String }
fn say() { let _ = "hi"; }
```
"#;
    let mut harness = Harness::new([ModelResponse::text(answer)]);
    harness.send("go on").await;
    harness.settle().await;

    let screen = harness.screen();

    // the fences themselves are punctuation and are not shown; the rule down the left is
    assert!(!screen.contains("```"), "{screen}");
    let code = screen
        .lines()
        .find(|line| line.contains("fn step()"))
        .expect("the block is on screen");
    assert!(code.contains("│ fn step()"), "{code}");

    // and the tokens are told apart: a keyword, a number and a comment are three colours
    let (keyword, _) = harness.style_of("fn step");
    let (digit, _) = harness.style_of("1;");
    let (comment, _) = harness.style_of("// the loop");
    assert_eq!(keyword, Color::Magenta);
    assert_eq!(digit, Color::Yellow);
    assert_eq!(comment, Color::Gray);

    // and so is a string, a type name and a name being called: green, cyan and blue, none of them
    // the colour of the plain text around them, or a block of declarations would come out as one
    // flat run of the terminal's own foreground
    let (string, _) = harness.style_of("\"hi\"");
    let (ty, _) = harness.style_of("Loop ");
    let (call, _) = harness.style_of("step() {");
    assert_eq!(string, Color::Green, "a string is green");
    assert_eq!(ty, Color::Cyan, "a type name is cyan");
    assert_eq!(call, Color::Blue, "the name being called is blue");
}

#[tokio::test]
async fn markdown_within_a_fenced_block_keeps_its_weight() {
    // note: weight and colour are two channels, and a markdown block is told apart by the first:
    // `#` and `**` are the syntax, and a line carrying either is not plain text
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "here:\n\n```markdown\n# Title\n**bold**\n```\n",
    );

    let (heading, bold) = (harness.style_of("# Title"), harness.style_of("**bold**"));
    assert!(
        heading.1.contains(Modifier::BOLD),
        "a heading in a fenced block is still a heading: {heading:?}"
    );
    assert!(
        bold.1.contains(Modifier::BOLD),
        "and `**bold**` is still bold: {bold:?}"
    );
}

/// A fenced block is one blank row away from the prose either side of it.
///
/// note: the blank row is put in by this program rather than by the model, and the markdown
/// renderer would have put one in had it drawn the block itself. Both answers are here because
/// they answer different halves of the same question: a model that leaves a blank line already
/// there must not get a second one, and a model that does not must still get one. The assertion is
/// on the distance between the rows rather than on whether a row is empty, because the same
/// drawing answers both, and a test that could not tell them apart would pass with either of them
/// wrong.
#[tokio::test]
async fn a_fenced_block_is_a_blank_row_away_from_the_prose() {
    for answer in [
        "here is code:\n```rust\nfn f() {}\n```\nand that is all.\n",
        "here is code:\n\n```rust\nfn f() {}\n```\n\nand that is all.\n",
    ] {
        let mut harness = Harness::new([]);
        harness.app.say(Speaker::Model, answer);
        harness.tab(Tab::Chat);

        let screen = harness.sized(60, 20);
        let row = |needle: &str| {
            screen
                .lines()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
        };

        assert_eq!(
            row("fn f() {}") - row("here is code:"),
            2,
            "one blank row above the block: {screen}"
        );
        assert_eq!(
            row("and that is all.") - row("fn f() {}"),
            2,
            "one blank row below it: {screen}"
        );
    }
}

/// A table is one blank row away from the prose either side of it, and never two.
///
/// note: the same question as the fenced block above, asked of the other block this program
/// draws itself, and the two are drawn by different arms of the same match. What is not visible
/// from either is which side of the last chunk the blank belongs on: a table or a fence is put
/// one row away from what came before it, and the row after it is the next chunk's to put, so a
/// table that closed the answer ends a row before a message the model did not ask for is. The
/// second case here is a table at the very end of an answer - there is no next chunk at all, and
/// nothing else puts that row there.
#[tokio::test]
async fn a_table_is_a_blank_row_away_from_the_prose_either_side_of_it() {
    // the same answer, once with prose after the table and once ending in it: the rows below the
    // table are counted, not the row some particular text lands on, because the blank under a
    // table that ends an answer is the same row either way and only the chunk above it differs
    for answer in [
        "here is a table:\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\nand that is all.\n",
        "here is a table:\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n",
    ] {
        let mut harness = Harness::new([]);
        harness.app.say(Speaker::Model, answer);
        // and something after the answer, so the row below the table is bounded on both sides
        // and a blank row there is one this program put there rather than the frame's own
        harness.app.say(Speaker::User, "and then?");
        harness.tab(Tab::Chat);

        let screen = harness.sized(60, 20);
        let rows: Vec<&str> = screen.lines().collect();
        let row = |needle: &str| {
            rows.iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
        };
        let empty = |at: usize| rows[at].trim_start_matches(['│', ' ']).is_empty();

        let head = row("here is a table:");
        assert!(empty(head + 1), "one blank row above the table: {screen}");

        // ... and exactly one below it, whether the next chunk is a sentence, or the chat's own
        // blank under an answer that ends with its table
        let floor = row("└");
        let below = (floor + 1..rows.len()).find(|at| !empty(*at));
        assert_eq!(
            below,
            Some(floor + 2),
            "one blank row below the table, and no more: {screen}"
        );
    }
}

/// A fenced block at the end of an answer is one blank row away from what is drawn next.
///
/// note: the other end of the rule the test above checks. A blank goes in after a block and a
/// blank goes in after every answer, and where an answer ends with its block the two meet - so a
/// separator that fires on the last chunk as well as on the ones before it puts two blank rows
/// there instead of one, and the answer below it starts a row further down than it did.
#[tokio::test]
async fn a_fenced_block_at_the_end_of_an_answer_is_one_blank_row_from_the_next() {
    let mut harness = Harness::new([]);
    harness
        .app
        .say(Speaker::Model, "here is code:\n\n```rust\nfn f() {}\n```");
    harness.app.say(Speaker::Model, "and that is all.");
    harness.tab(Tab::Chat);

    let screen = harness.sized(60, 20);
    let row = |needle: &str| {
        screen
            .lines()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
    };

    assert_eq!(
        row("and that is all.") - row("fn f() {}"),
        2,
        "one blank row between the block and the answer under it: {screen}"
    );
}

/// A list item that has to be wrapped hangs its continuation under the item rather than under
/// the marker.
///
/// note: `- ` and `1. ` are indentation as far as reading it goes, and the width of the marker
/// is what the second row of an item is indented by - a two-column marker and a three-column one
/// hang by different amounts. A row back at the margin instead reads as a second item, which for
/// `1.` means a second item of a numbered list that has one, and for a `-` means a paragraph
/// beside a list rather than part of it.
///
/// note: asserted on the columns rather than on the text, because the text is the same either
/// way. And on both markers, because a marker of one width hanging correctly says nothing about
/// a marker of another.
#[tokio::test]
async fn a_wrapped_list_item_continues_under_the_item_rather_than_at_the_margin() {
    let item = "the first item is long enough that it has to be wrapped onto another row";

    for (marker, hang) in [("- ", 2), ("1. ", 3), ("12. ", 4)] {
        let mut harness = Harness::new([]);
        harness
            .app
            .say(Speaker::Model, format!("a list:\n\n{marker}{item}\n"));

        let screen = harness.sized(60, 20);

        // the item's row and the row that continues it. Which words land on the second row differs
        // with the width of the marker, so the row is found by position rather than by content -
        // and by content the prompt's help line below the pane has words in common with a list
        // of somebody's advice
        let pane = screen
            .lines()
            .take_while(|line| !line.starts_with("┌ you"))
            .collect::<Vec<_>>();
        let at_row = pane
            .iter()
            .position(|line| line.contains("the first item is"))
            .unwrap_or_else(|| panic!("the item is on the screen: {screen}"));
        let first = pane[at_row];
        let second = pane[at_row + 1..]
            .iter()
            .find(|line| !line.trim_matches(['│', ' ']).is_empty())
            .unwrap_or_else(|| panic!("the item is on one row only: {screen}"));

        // both counts are after the pane's own border, so what is compared is the indentation
        // inside the row rather than where the row starts
        let hang_of = |line: &str| {
            line.chars()
                .skip_while(|c| *c == '│')
                .take_while(|c| c.is_whitespace())
                .count()
        };

        // the continuation is indented to where the item's *text* starts, which is a marker's width in:
        // a row back at the margin reads as a second item, which for `1.` is a second item of a
        // numbered list that has one, and for `-` a paragraph beside a list rather than part of it
        assert_eq!(
            hang_of(second),
            hang,
            "with `{marker}` the continuation is not under the item's text:\n{first}\n{second}"
        );
        // and the marker itself is at the margin, or there would be nothing to hang under
        assert_eq!(
            hang_of(first),
            0,
            "with `{marker}` the item's marker is not at the margin:\n{first}\n{second}"
        );
    }
}

/// A language the fence named in words is coloured the way the language it names is.
///
/// note: models write `rust` and `python` where the highlighter thinks in `rs` and `py`, so there
/// is a table between them. A block that came out with nothing coloured in it because of a
/// spelling in that table looks like the highlighter had failed, and these are the spellings that
/// come back: `python`, `javascript`, `typescript`, `c#`, `golang` and `makefile`, with `node` and
/// `csharp` being two of them under another name. (`yaml`, `c++` and `ruby` the highlighter reads
/// as they are.)
///
/// note: what is asserted is that the two words are two colours apart, not which colours they
/// are. A block nothing recognises is drawn all in cyan, so in one of those a comment and a
/// keyword are a single colour - and the test then says what the reader is looking at rather than
/// what the highlighter calls a token.
#[tokio::test]
async fn a_language_named_in_words_is_coloured_as_the_language_it_names() {
    for (language, comment, keyword) in [
        ("python", "# a comment", "def step"),
        ("javascript", "// a comment", "const x"),
        ("node", "// a comment", "const x"),
        ("typescript", "// a comment", "let x"),
        ("c#", "// a comment", "int x"),
        ("csharp", "// a comment", "int x"),
        ("golang", "// a comment", "var x"),
        ("makefile", "# a comment", "all: x"),
        ("kotlin", "// a comment", "val x"),
        ("haskell", "-- a comment", "module x"),
        ("elixir", "# a comment", "def x"),
        ("powershell", "# a comment", "function x"),
        ("terraform", "# a comment", "resource x"),
    ] {
        let mut harness = Harness::new([]);
        harness.app.say(
            Speaker::Model,
            format!("```{language}\n{comment}\n{keyword} = 1;\n```\n"),
        );
        harness.tab(Tab::Chat);

        assert!(
            harness.screen().contains(comment),
            "a ```{language} block is drawn at all"
        );
        let (said, _) = harness.style_of(comment);
        let (word, _) = harness.style_of(keyword);
        assert_ne!(
            said, word,
            "```{language} came out with nothing in it coloured, which is what a language \
             nothing here recognises looks like: {comment} and {keyword} are one colour"
        );
    }
}

#[tokio::test]
async fn a_block_still_arriving_is_a_block_rather_than_prose() {
    // every code block is unterminated for as long as it is streaming in, and one read as prose
    // would jump from unstyled text to a coloured block the moment the closing fence landed
    let mut harness = Harness::new([]);
    harness
        .app
        .say(Speaker::Model, "here:\n\n```rust\nfn half(");

    let screen = harness.screen();

    let code = screen
        .lines()
        .find(|line| line.contains("fn half("))
        .expect("what there is of it is on screen");
    assert!(code.contains("│ fn half("), "{code}");
    assert!(!screen.contains("```"), "{screen}");
}

#[tokio::test]
async fn a_language_nothing_can_colour_is_still_a_block() {
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "look:\n\n```brainfuck\n+[----->+++<]>+.\n```\n",
    );

    let screen = harness.screen();

    let code = screen
        .lines()
        .find(|line| line.contains("+[----->+++<]>+."))
        .expect("the block is on screen");
    assert!(
        code.contains("│ +[----->+++<]>+."),
        "it gets the rule whether or not anybody can colour it: {code}"
    );
}

#[tokio::test]
async fn what_a_person_reads_is_lighter_than_what_holds_it_together() {
    let mut harness = Harness::new([]);
    harness
        .app
        .kernel
        .push(ContextItem::file("src/parser.rs", "fn parse() {}"));
    harness.app.kernel.set_state(
        [nachalnik::ContextId(1)],
        ContextState::Excluded,
        Some("too big".into()),
    );
    harness.tab(Tab::Context);

    // the reason an item is not being sent is the column this tab exists for, and it is read
    let (reason, _) = harness.style_of("excluded: too big");
    assert_eq!(reason, Color::Gray, "not the terminal's bright black");

    // the same for the header above it, and for the count along the bottom
    let (header, _) = harness.style_of("sending");
    assert_eq!(header, Color::Gray);

    // the rule down the left of a code block is not read, and stays out of the way
    harness.app.say(Speaker::Model, "```rust\nfn f() {}\n```\n");
    harness.tab(Tab::Chat);
    let (bar, _) = harness.style_of("│ fn f()");
    assert_eq!(bar, Color::DarkGray, "chrome, not words");
}

#[tokio::test]
async fn a_pasted_block_arrives_as_the_lines_it_was_pasted_as() {
    let mut harness = Harness::new([]);

    // what a terminal sends: the breaks inside a paste are carriage returns, because a paste is
    // spelled as though it had been typed and that is what enter sends
    harness.app.paste("first line\rsecond line\r\nthird line");

    assert_eq!(
        harness.app.input.lines(),
        ["first line", "second line", "third line"],
        "a paste is the lines it was, not one line with invisible characters in it"
    );
    let screen = harness.screen();
    for line in ["first line", "second line", "third line"] {
        assert!(
            screen.contains(line),
            "{line} is not in the prompt: {screen}"
        );
    }
}

/// `shift+enter` breaks the line, as `alt+enter` does, and neither of them sends it.
#[tokio::test]
async fn shift_enter_and_alt_enter_break_the_line_rather_than_send_it() {
    let mut harness = Harness::new([]);

    harness.press(KeyCode::Char('a')).await;
    harness
        .app
        .on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT))
        .await;
    harness.press(KeyCode::Char('b')).await;
    harness.alt(KeyCode::Enter).await;
    harness.press(KeyCode::Char('c')).await;

    assert_eq!(harness.app.input.lines(), ["a", "b", "c"]);
}

/// `up` in a paste that is one long line walks back through the rows it wraps over, and only the
/// top row goes on to scroll the conversation.
#[tokio::test]
async fn up_walks_back_through_a_wrapped_paste_before_it_scrolls() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    harness.app.paste(&"word ".repeat(100));
    // drawn, because how many rows a line wraps over is a fact about the width it was drawn at
    harness.screen();
    assert!(harness.app.follow);

    let mut presses = 0;
    while harness.app.follow {
        harness.press(KeyCode::Up).await;
        presses += 1;
        assert!(presses < 10, "up never reached the top of the paste");
    }
    assert!(
        presses > 1,
        "up scrolled the conversation from the paste's last row"
    );
    assert!(
        harness.app.input.cursor().1 < 98,
        "up scrolled the conversation from column {} of the paste",
        harness.app.input.cursor().1
    );
}

#[tokio::test]
async fn a_message_sent_into_a_running_turn_is_answered_when_it_ends() {
    let mut harness = Harness::new([
        ModelResponse::text("the first answer"),
        ModelResponse::text("the second answer"),
    ]);

    harness.send("the first question").await;
    // ... and this one goes in while that turn is still running. Nothing used to come back to it:
    // the turn was already going, so nothing started, and it sat in the context unanswered
    harness.app.busy = true;
    harness.send("the second question").await;
    harness.app.busy = false;
    harness.app.on_outcome(Outcome::Stopped(State::Idle));

    assert!(harness.app.busy, "a turn was started for it");
    harness.settle().await;
    let screen = harness.screen();
    assert!(screen.contains("the second answer"), "{screen}");
}

#[tokio::test]
async fn a_message_sent_into_a_running_turn_goes_in_after_the_answer_it_interrupted() {
    let mut harness = Harness::new([ModelResponse::text("the first answer")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("the second question").await;

    // ... which is not in the context yet, because the answer being written is not in it either
    let during: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.content.to_text().into_owned())
        .collect();
    assert!(
        !during.iter().any(|text| text.contains("the second")),
        "a message pushed here lands in front of the answer the model is still writing: {during:?}"
    );

    harness.app.busy = false;
    harness.settle().await;

    // the conversation reads in the order it happened, and ends with the person - which is the
    // one shape a request is allowed to have
    let after: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.content.to_text().into_owned())
        .collect();
    let question = after
        .iter()
        .position(|text| text.contains("the second question"))
        .expect("it went in when the turn ended");
    let answer = after
        .iter()
        .position(|text| text.contains("the first answer"))
        .expect("the answer it waited for");
    assert!(answer < question, "{after:?}");
}

#[tokio::test]
async fn a_message_that_has_to_wait_says_that_it_is_waiting() {
    let mut harness = Harness::new([ModelResponse::text("the first answer")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("the second question").await;

    // it is on the screen and not yet in the context, which is the one moment those two disagree.
    // Saying so is the difference between a message waiting and a message that went nowhere
    let screen = harness.screen();
    assert!(
        screen.contains("goes in when the turn stops"),
        "a queued message says it is queued: {screen}"
    );
}

/// A second message into the same turn waits behind the first, and each gets a turn of its own.
///
/// note: a queue, not a slot and not a merge. The newest used to win, which took a line away from
/// whoever typed first - a person at the desk, when a client typed after them - and merging them
/// would have handed the model two messages as one. So both are drawn waiting, in order, and they
/// go in one turn apart.
#[tokio::test]
async fn a_second_message_into_one_turn_waits_behind_the_first() {
    let mut harness = Harness::new([
        ModelResponse::text("the first answer"),
        ModelResponse::text("the second answer"),
        ModelResponse::text("the third answer"),
    ]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("the second question").await;
    harness.send("the third question").await;
    let screen = harness.screen();
    assert!(
        screen.contains("after the 1 message waiting ahead of it"),
        "the second one says what it waits behind: {screen}"
    );
    assert!(
        screen.contains("the second question") && screen.contains("the third question"),
        "and both are drawn waiting: {screen}"
    );

    harness.app.busy = false;
    for _ in 0..3 {
        harness.settle().await;
    }

    let said: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .map(|item| item.content.to_text().into_owned())
        .collect();
    assert_eq!(
        said,
        [
            "the first question",
            "the first answer",
            "the second question",
            "the second answer",
            "the third question",
            "the third answer",
        ],
        "each went in on its own, in the order it was sent, with an answer of its own"
    );
}

/// A message sent to a session resting with a backlog goes behind it, rather than overtaking it.
///
/// note: a turn that is stopped takes the oldest waiting message in without a turn and leaves the
/// rest, so a session can be resting with messages still queued. A line sent then ran at once and
/// overtook every line sent before it.
#[tokio::test]
async fn a_message_into_a_resting_session_with_a_backlog_waits_its_turn() {
    let mut harness = Harness::new([
        ModelResponse::text("the first answer"),
        ModelResponse::text("an answer to the backlog"),
        ModelResponse::text("an answer to the last"),
    ]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("the second question").await;
    harness.send("the third question").await;
    // the turn is stopped: the second goes in and nothing is started, so the third is left
    harness.app.interrupt();
    harness.app.busy = false;
    harness.settle().await;
    assert_eq!(
        harness.app.queued().collect::<Vec<_>>(),
        ["the third question"]
    );

    harness.send("the fourth question").await;
    assert_eq!(
        harness.app.queued().collect::<Vec<_>>(),
        ["the fourth question"],
        "the third went in ahead of it"
    );
    let users: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .filter(|item| item.label == "user")
        .map(|item| item.content.to_text().into_owned())
        .collect();
    assert_eq!(
        users,
        [
            "the first question",
            "the second question",
            "the third question"
        ]
    );
}

/// And <kbd>up</kbd> takes it back, which is the whole of what the key is for.
///
/// note: a message typed into a running turn used to be unreachable: the only way to change what
/// was waiting was to send a second one and hope the replacement was what you meant. There is a key now, and what it hands back is the message
/// itself rather than a copy - leaving it in the queue would mean editing one thing while another
/// was still going to be sent.
#[tokio::test]
async fn a_message_that_is_waiting_can_be_taken_back_and_changed() {
    let mut harness = Harness::new([ModelResponse::text("the first answer")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("check the diff").await;

    harness.press(KeyCode::Up).await;
    assert_eq!(
        harness.app.input.lines(),
        ["check the diff"],
        "the prompt holds what was waiting"
    );
    let screen = harness.screen();
    assert!(
        screen.contains("nothing is waiting now"),
        "a message that stopped waiting says so: {screen}"
    );
    // and it is in the prompt rather than above it: the line saying it was queued stays where it
    // is, because it was said and this program does not rewrite what it has said, but the message
    // it was about is no longer drawn at the end of the conversation waiting to go in
    let prompt_at = screen
        .lines()
        .position(|line| line.contains(" you "))
        .expect("the prompt box is on the screen");
    let message_at = screen
        .lines()
        .position(|line| line.contains("check the diff"))
        .expect("the message is on the screen");
    assert!(
        message_at > prompt_at,
        "it is still drawn as waiting above the prompt: {screen}"
    );

    // changed, and sent again: it is waiting again, as the message it is now
    harness.send(" and the test counts").await;
    harness.app.busy = false;
    harness.settle().await;

    let said: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .filter(|item| item.label == "user")
        .map(|item| item.content.to_text().into_owned())
        .collect();
    assert_eq!(
        said,
        ["the first question", "check the diff and the test counts"],
        "one message went in, and it is the amended one"
    );
}

/// Taking one back and leaving it there is how it is dropped.
///
/// note: the other half of the same key, and it follows from what taking it back means. Nothing
/// is waiting afterwards, so nothing goes in when the turn ends - the text is in the prompt, which
/// is where something nobody has sent belongs.
#[tokio::test]
async fn a_message_taken_back_does_not_go_in_by_itself() {
    let mut harness = Harness::new([ModelResponse::text("the first answer")]);

    harness.send("the first question").await;
    harness.app.busy = true;
    harness.send("on second thoughts, no").await;
    harness.press(KeyCode::Up).await;

    harness.app.busy = false;
    harness.settle().await;

    let said: Vec<String> = harness
        .app
        .kernel
        .items()
        .iter()
        .filter(|item| item.label == "user")
        .map(|item| item.content.to_text().into_owned())
        .collect();
    assert_eq!(said, ["the first question"], "{said:?}");
    assert_eq!(
        harness.app.input.lines(),
        ["on second thoughts, no"],
        "and it is still in the prompt, to send or to clear"
    );
}

/// With nothing waiting, the same key puts the last line back for reading or sending again.
#[tokio::test]
async fn up_puts_the_last_line_back_after_it_has_been_answered() {
    let mut harness = Harness::new([ModelResponse::text("it is a state machine")]);

    harness.send("what does the kernel do?").await;
    harness.settle().await;

    harness.press(KeyCode::Up).await;
    assert_eq!(harness.app.input.lines(), ["what does the kernel do?"]);

    // a copy: the message it came from is where it was, and nothing was taken out of anything
    let said = harness
        .app
        .kernel
        .items()
        .iter()
        .filter(|item| item.label == "user")
        .count();
    assert_eq!(said, 1, "the message it came from is still the only one");
    assert!(
        !harness.screen().contains("nothing is waiting now"),
        "nothing was waiting, so nothing is said about it"
    );
}

/// <kbd>ctrl+l</kbd> takes this program's own lines off the chat and leaves the conversation.
///
/// note: the chat is two things drawn as one, and only one of them is anybody's turn. A session
/// that excludes eleven items one at a time has eleven lines saying so interleaved with the run
/// somebody is trying to read - each worth saying once, none worth keeping.
#[tokio::test]
async fn ctrl_l_clears_what_the_program_said_and_keeps_what_was_said_to_it() {
    let mut harness = Harness::new([ModelResponse::text("it is a state machine")]);

    harness.send("what does the kernel do?").await;
    harness.settle().await;
    harness.app.kernel.push(ContextItem::file("a.rs", "one"));
    harness.send("/exclude files").await;
    // a line the program said that is nobody's turn: what a tool wrote, which is not the
    // program's own chrome and is not a notice either
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("the tool got there first".to_owned()),
    });
    harness.app.say(Speaker::Result, "a tool's own line");

    let screen = harness.screen();
    assert!(screen.contains("1 item(s) are now excluded"), "{screen}");

    harness.chord(KeyCode::Char('l')).await;

    let cleared = harness.screen();
    assert!(
        !cleared.contains("now excluded"),
        "the notice is gone: {cleared}"
    );
    // and everything that was not a notice is where it was, the answer that has arrived but is
    // not yet an item as much as the tool's own line
    assert!(
        cleared.contains("the tool got there first"),
        "a line that is not a notice was cleared too: {cleared}"
    );
    assert!(
        cleared.contains("a tool's own line"),
        "a tool's own line was cleared too: {cleared}"
    );
    // and the conversation is where it was, because the conversation is the context and nothing
    // here changed the context
    assert!(cleared.contains("what does the kernel do?"), "{cleared}");
    assert!(cleared.contains("it is a state machine"), "{cleared}");
    assert_eq!(
        harness.app.kernel.items().len(),
        3,
        "no item went anywhere: {cleared}"
    );

    // and the record has what happened, which is the reason a screen may be cleared at all
    harness.drain();
    harness.tab(Tab::Trace);
    assert!(
        harness.flat().contains("context.changed"),
        "the trace is not touched: {}",
        harness.flat()
    );
}

/// A system instruction is on the context tab and not on the chat.
///
/// note: it is in every request and nobody said it in this conversation. The announcement `/attach`
/// and `-f` are given is the one every other item that is nobody's turn gets, so reading a system
/// instruction as one of those puts the session's own instructions into the middle of what the
/// model and the person said to each other. It is on the tab that keeps the record, for anybody
/// who wants to read them.
#[tokio::test]
async fn a_system_instruction_is_not_a_line_of_the_conversation() {
    let mut harness = Harness::new([ModelResponse::text("answered")]);
    let system = harness
        .app
        .kernel
        .push(ContextItem::system("answer in Polish"));
    // an item of another kind, which the chat does announce: the difference between the two is
    // the kind, and a test that could not tell them apart would pass with either of them wrong
    let file = harness
        .app
        .kernel
        .push(ContextItem::file("notes.md", "some notes"));
    harness.send("what day is it").await;
    harness.settle().await;

    let screen = harness.screen();
    assert!(screen.contains("answered"), "{screen}");
    assert!(
        screen.contains(&format!("[{file}] notes.md (file)")),
        "an attached file is announced on the chat: {screen}"
    );
    assert!(
        !screen.contains(&format!("[{system}]")),
        "the session's own instructions are not something said in the conversation, and the \
         announcement another kind of item gets is not what they get either: {screen}"
    );

    // and the tab that keeps the record still has it, so nothing is hidden rather than dropped
    harness.tab(Tab::Context);
    let listed = harness.screen();
    assert!(listed.contains("answer in Polish"), "{listed}");
}

/// And <kbd>down</kbd> puts it away again, while the prompt still says exactly what was recalled.
#[tokio::test]
async fn down_clears_a_recalled_line_and_leaves_a_typed_one_alone() {
    let mut harness = Harness::new([ModelResponse::text("answered")]);

    harness.send("what does the kernel do?").await;
    harness.settle().await;

    harness.press(KeyCode::Up).await;
    harness.press(KeyCode::Down).await;
    assert_eq!(
        harness.app.input.lines(),
        [""],
        "down puts back what up took out: an empty prompt"
    );

    // typed over, it is a message being written rather than a recall, and the key that empties
    // the box is not one to hand somebody by accident
    harness.press(KeyCode::Up).await;
    harness.type_in(" exactly").await;
    harness.press(KeyCode::Down).await;
    assert_eq!(
        harness.app.input.lines(),
        ["what does the kernel do? exactly"]
    );
}

/// And it does not take a half-written message away to do it.
///
/// note: the guard is "the prompt is empty" rather than "the cursor is on the first line": `up` on
/// a line somebody is typing still moves the cursor, and at the top of the box it still scrolls
/// the conversation.
#[tokio::test]
async fn up_with_something_typed_leaves_it_alone() {
    let mut harness = Harness::new([ModelResponse::text("answered")]);

    harness.send("the first question").await;
    harness.settle().await;
    harness.type_in("half a thought").await;

    harness.press(KeyCode::Up).await;
    assert_eq!(harness.app.input.lines(), ["half a thought"]);
}

/// A running turn says how to stop it once, on the status line, rather than twice on the chat tab.
#[tokio::test]
async fn a_running_turn_says_how_to_stop_it_once() {
    let mut harness = Harness::new([]);
    harness.app.busy = true;

    let screen = harness.screen();
    assert_eq!(screen.matches("esc stops it").count(), 1, "{screen}");
}

/// And with nothing to put back, it is the key that scrolls, as it is at the top of any prompt.
#[tokio::test]
async fn up_with_nothing_to_recall_scrolls_the_conversation() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    harness.screen();
    assert!(
        harness.app.follow,
        "a fresh conversation follows the bottom"
    );

    harness.press(KeyCode::Up).await;
    assert!(
        !harness.app.follow,
        "up on an empty prompt with nothing sent did nothing"
    );
    assert_eq!(harness.app.input.lines(), [""]);
}

/// And `pgdn` pages the conversation from wherever it has been put, rather than being read as the
/// prompt's own page key and nothing else.
#[tokio::test]
async fn pgdn_pages_the_conversation_from_the_top() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    // drawn, because a page is half of what fitted last time and a window that has not been drawn
    // has no rows to count
    harness.screen();
    harness.chord(KeyCode::Home).await;
    let top = harness.screen();
    assert!(top.contains("line 0"), "{top}");

    harness.press(KeyCode::PageDown).await;
    let moved = harness.screen();
    assert!(
        !moved.contains("line 0"),
        "a page down from the top did not move the conversation: {moved}"
    );
}

#[tokio::test]
async fn a_conversation_stays_where_somebody_scrolled_it_while_the_model_keeps_writing() {
    let mut harness = Harness::new([]);
    let write = |harness: &mut Harness, from: usize, to: usize| {
        for n in from..to {
            harness.app.on_event(Event::ModelDelta {
                delta: Delta::Text(format!("line {n}\n\n")),
            });
        }
    };

    write(&mut harness, 0, 80);
    let screen = harness.screen();
    assert!(screen.contains("line 79"), "{screen}");

    // scroll back to read something from further up
    harness.press(KeyCode::PageUp).await;
    harness.press(KeyCode::PageUp).await;
    let read = harness.screen();
    let anchor = read
        .match_indices("line ")
        .next()
        .map(|(at, _)| {
            read[at..]
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .expect("something is on the screen");
    assert!(!read.contains("line 79"), "{read}");

    // the model writes another eighty lines under it. Every fragment used to yank the window back
    // to the newest of them, which made reading anything it had said earlier impossible until the
    // turn was over
    write(&mut harness, 80, 160);
    // the footer is built from what the last frame measured, so it takes one more frame for the
    // line and the app's own figures to be talking about the same conversation
    harness.screen();
    let after = harness.screen();
    assert!(after.contains(&anchor), "the view moved: {after}");
    assert!(!after.contains("line 159"), "{after}");
    // and the window says how much of it is underneath, rather than just stopping - one figure
    // for somebody to judge the walk down by, rather than two numbers they would have to put
    // together: the window they are looking at, and how far back from the end they are
    let below = harness.app.rendered - (harness.app.viewport + harness.app.scroll);
    assert!(below > 1, "there is something down there to count: {after}");
    assert!(
        after.contains(&format!("{below} line(s) below")),
        "{below} lines are underneath the window: {after}"
    );
    assert!(after.contains("ctrl+e follows"), "{after}");

    // ctrl+e is the way back down without paging through what arrived in between
    harness.chord(KeyCode::Char('e')).await;
    let back = harness.screen();
    assert!(back.contains("line 159"), "{back}");

    // and it keeps following from there
    write(&mut harness, 160, 200);
    let screen = harness.screen();
    assert!(screen.contains("line 199"), "{screen}");
}

/// `pgup` and `pgdn` move the transcript half a screen, and by the same half.
///
/// note: both read the pane the last frame measured rather than the window, so this draws one
/// before it presses anything - a page taken against a height of zero is a page that goes
/// nowhere. What is read back is `scroll` itself, because a page that is not a half is easy to
/// miss on the screen: one the whole height moves twice as far and clamps against either end of
/// the conversation, and one that is the remainder of the height is no page at all on the even
/// heights a terminal is nearly always at.
#[tokio::test]
async fn paging_the_transcript_moves_it_by_half_a_screen() {
    let mut harness = Harness::new([]);
    for n in 0..200 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }

    // a frame, so that the keys have a pane to work against
    harness.screen();
    let viewport = harness.app.viewport;
    assert!(viewport > 2, "the pane should have rows in it: {viewport}");
    let bottom = harness.app.rendered - viewport;
    assert_eq!(
        harness.app.scroll, bottom,
        "a fresh conversation is at the bottom"
    );

    harness.press(KeyCode::PageUp).await;
    assert_eq!(
        harness.app.scroll,
        bottom - viewport / 2,
        "half a screen back, of a pane {viewport} rows high"
    );

    harness.press(KeyCode::PageDown).await;
    assert_eq!(
        harness.app.scroll, bottom,
        "and back to the bottom, from the middle of the conversation"
    );

    // and paging down at the bottom stays there rather than walking off the end
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.scroll, bottom);

    // a page is a page, not an amount: from the top of the conversation a page down is half a
    // screen and another is the whole of one
    harness.chord(KeyCode::Home).await;
    assert_eq!(harness.app.scroll, 0);
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.scroll, viewport / 2);
    harness.press(KeyCode::PageDown).await;
    assert_eq!(harness.app.scroll, viewport);
}

/// A session too long for one frame to count: questions, answers with a code block in them, and
/// results long enough that the chat shows only the start of each.
fn long_session(turns: usize) -> Harness {
    let mut harness = Harness::new([]);
    for n in 0..turns {
        harness
            .app
            .kernel
            .push(ContextItem::user(format!("question {n}: why is it slow?")));
        let id = format!("call_{n}");
        harness.app.kernel.push(ContextItem::assistant(
            format!("answer {n}, with some code:\n\n```rust\nlet a = {n};\nlet b = a + 1;\n```\n"),
            vec![call(&id, "shell", json!({ "cmd": "cargo test" }))],
        ));
        let output: String = (0..60)
            .map(|line| format!("result {n} line {line}\n"))
            .collect();
        harness.app.kernel.push(ContextItem::tool_result(
            id.into(),
            "shell",
            nachalnik::Content::text(output),
            false,
        ));
        harness.drain();
    }

    harness
}

/// The transcript counts every row there is once it has drawn every block, though a frame draws
/// only the blocks it shows and a few more.
///
/// note: the count decides the scrollbar, the line saying how much is below, and how far the keys
/// move. Counted against a window tall enough to show the whole session, which draws every block
/// on the one frame.
#[tokio::test]
async fn the_transcript_counts_every_row_once_it_has_drawn_them() {
    let mut harness = long_session(120);
    for _ in 0..40 {
        harness.sized(100, 30);
    }
    let counted = harness.app.rendered;

    harness.sized(100, 20_000);
    assert_eq!(
        counted, harness.app.rendered,
        "a window showing every row counts the same rows"
    );
}

/// A long transcript's first frame draws the blocks on the screen and a few more rather than all of
/// them, so a page up from it says the count of what is below rests on estimates.
///
/// note: drawing every block of a long session on every frame after a resize was what made the
/// chat tab slow; how far up the blocks on a following screen are drawn is counted in rows.
#[tokio::test]
async fn a_long_transcript_at_first_draws_only_what_is_on_its_screen() {
    let mut harness = long_session(120);
    harness.sized(100, 30);
    harness.press(KeyCode::PageUp).await;

    let screen = harness.sized(100, 30);
    assert!(
        screen
            .lines()
            .any(|line| line.contains(" line(s) below") && line.contains('~')),
        "the rest is still an estimate: {screen}"
    );
}

/// `ctrl+home` after a resize shows the first row of the conversation, however the rows above the
/// view were estimated.
///
/// note: the view is held by the block the last frame showed, and a key's move counted from
/// there; a move to the top counted that way is off by every estimate between the top and that
/// block. `scroll` at zero is the top whatever moved it there.
#[tokio::test]
async fn ctrl_home_after_a_resize_is_the_top() {
    let mut harness = long_session(120);
    for _ in 0..40 {
        harness.sized(100, 30);
    }
    for _ in 0..30 {
        harness.press(KeyCode::PageUp).await;
        harness.sized(100, 30);
    }

    // on the frame that is the first at the new width, where every height above is scaled
    harness.chord(KeyCode::Home).await;
    let screen = harness.sized(80, 30);
    let first = screen.lines().nth(1).unwrap_or_default();
    assert!(first.contains("question 0:"), "{screen}");
}

/// A tall screen scrolled back stays where it is through a resize, though more blocks are on it
/// than a frame measures beyond it.
///
/// note: after a resize every height is an estimate, the last count scaled by the widths, and
/// for ten short lines a wider window scales it far under. The blocks on a held screen are drawn
/// first, so the bottom the view is held above is counted from what they really take. Left to the
/// few a frame measures beyond the screen, the rest of it were estimates, the bottom came out
/// above the view, and the view was moved up to it.
#[tokio::test]
async fn a_tall_screen_scrolled_back_stays_put_through_a_resize() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        let lines: String = (0..10).map(|line| format!("{n}.{line}\n")).collect();
        harness.app.kernel.push(ContextItem::user(lines));
    }
    harness.drain();
    for _ in 0..3 {
        harness.sized(100, 600);
    }
    harness.press(KeyCode::PageUp).await;
    let top = |screen: String| -> String {
        screen
            .lines()
            .skip(1)
            .map(|line| line.trim_matches(|c: char| !c.is_ascii_digit() && c != '.'))
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned()
    };
    let before = top(harness.sized(100, 600));

    let after = top(harness.sized(400, 600));
    assert_eq!(before, after, "the view moved in the resize");
}

/// A tall screen scrolled back to the start of a block near the end stays there when the window is
/// widened.
///
/// note: the blocks on a held screen are drawn from its top block down to as far as the screen
/// reaches, counted from where that block starts. Counted from nothing, as when the view starts
/// exactly at a block, the screen's last blocks were left at their estimates - a fraction of a
/// row each in a wider window - and the bottom came out above the view and pulled it up.
#[tokio::test]
async fn a_tall_screen_held_at_the_start_of_a_block_stays_there_when_widened() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        let lines: String = (0..10).map(|line| format!("{n}.{line}\n")).collect();
        harness.app.kernel.push(ContextItem::user(lines));
    }
    harness.drain();
    for _ in 0..3 {
        harness.sized(100, 600);
    }
    // six rows up from the bottom of 960 on a screen of 594 is row 360, where block 30 starts
    for _ in 0..6 {
        harness.press(KeyCode::Up).await;
        harness.sized(100, 600);
    }
    assert_eq!((harness.app.rendered, harness.app.scroll), (960, 360));
    let top = |screen: String| -> String {
        screen
            .lines()
            .skip(1)
            .map(|line| line.trim_matches(|c: char| !c.is_ascii_digit() && c != '.'))
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned()
    };
    let before = top(harness.sized(100, 600));

    let after = top(harness.sized(400, 600));
    assert_eq!(before, after, "the view moved in the resize");
}

/// A transcript scrolled back near its end and then widened is drawn, though what is below the
/// view no longer fills it.
///
/// note: the view is held by a block and how far into it, counted at the old width. Widened, long
/// paragraphs take a fraction of the rows, so the screen held that far into its block runs past
/// the last one, and the blocks are drawn only while there are any.
#[tokio::test]
async fn a_transcript_scrolled_back_near_its_end_can_be_widened() {
    let mut harness = Harness::new([]);
    for n in 0..10 {
        let paragraph = format!("paragraph {n} ") + &"words that wrap ".repeat(120);
        harness.app.kernel.push(ContextItem::user(paragraph));
    }
    harness.drain();
    harness.sized(40, 30);
    harness.press(KeyCode::PageUp).await;
    harness.sized(40, 30);
    assert!(!harness.app.follow);

    let screen = harness.sized(400, 30);
    assert!(screen.contains("paragraph 9"), "{screen}");
}

/// A transcript that follows shows its last row on the first frame, however many blocks fill the
/// screen.
///
/// note: the blocks on the screen are drawn before the few a frame measures beyond them. Left to
/// those few, a screen holding more blocks than they are drew the rest at their estimate, which a
/// block of short lines is far under, and the rows those really took pushed the end off the
/// bottom.
#[tokio::test]
async fn a_transcript_that_follows_shows_its_end_however_many_blocks_fill_the_screen() {
    let mut harness = Harness::new([]);
    for n in 0..60 {
        let lines: String = (0..10).map(|line| format!("{n}.{line}\n")).collect();
        harness.app.kernel.push(ContextItem::user(lines));
    }
    harness.drain();

    let screen = harness.sized(100, 500);
    assert!(
        screen.contains("59.9"),
        "the last row is on the screen:\n{screen}"
    );
}

/// A transcript scrolled to the top is counted a few blocks a frame after a resize, from the view
/// down, until every block is.
///
/// note: the frame measures the blocks it shows and a few dozen nearest them, so a resize costs
/// a frame about what a screenful does. The line saying how much is below keeps its `~` while any
/// block is an estimate, the ones below the view among them.
#[tokio::test]
async fn a_transcript_at_its_top_is_counted_a_few_blocks_a_frame() {
    let mut harness = long_session(120);
    for _ in 0..40 {
        harness.sized(100, 30);
    }
    // at the top, where every block is below the view
    harness.chord(KeyCode::Home).await;
    harness.sized(100, 30);
    let below = |screen: &str| -> Option<String> {
        screen
            .lines()
            .find(|line| line.contains(" line(s) below"))
            .map(str::to_owned)
    };

    // the line along the bottom is drawn before the chat, so it says what the frame before found
    harness.sized(80, 30);
    let first = harness.sized(80, 30);
    assert!(
        below(&first).is_some_and(|line| line.contains('~')),
        "the frames after a resize still estimate: {first}"
    );
    let mut screen = first;
    for _ in 0..60 {
        screen = harness.sized(80, 30);
    }
    assert!(
        below(&screen).is_some_and(|line| !line.contains('~')),
        "every block is counted by now: {screen}"
    );
}

/// A view scrolled back stays on its line when an item above it is excluded and restored, which
/// takes its block out of the transcript and puts it back.
///
/// note: the view is held by its block's place among the blocks and what the block says. A block
/// taken out above moves it one place up and one put back one place down, and it is found again
/// by what it says, nearest first.
#[tokio::test]
async fn a_view_scrolled_back_stays_put_when_an_item_above_it_comes_and_goes() {
    let mut harness = Harness::new([]);
    for n in 0..40 {
        let lines: String = (0..4).map(|line| format!("{n}.{line}\n")).collect();
        harness.app.kernel.push(ContextItem::user(lines));
    }
    harness.drain();
    for _ in 0..3 {
        harness.sized(100, 30);
    }
    for _ in 0..4 {
        harness.press(KeyCode::PageUp).await;
        harness.sized(100, 30);
    }
    let top = |screen: String| -> String {
        screen
            .lines()
            .nth(1)
            .map(|line| {
                line.trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
                    .to_owned()
            })
            .unwrap_or_default()
    };
    let before = top(harness.sized(100, 30));

    harness.send("/exclude 2").await;
    harness.tab(kamchatka::app::Tab::Chat);
    let excluded = top(harness.sized(100, 30));
    harness.send("/reset_state 2").await;
    harness.tab(kamchatka::app::Tab::Chat);
    let restored = top(harness.sized(100, 30));

    assert_eq!(
        before, excluded,
        "the view moved when an item above it went"
    );
    assert_eq!(
        before, restored,
        "the view moved when an item above it came back"
    );
}

/// A transcript scrolled back stays where it is while the blocks above it are counted.
///
/// note: after a resize every block off the screen is an estimate until a frame draws it, and a
/// frame draws a few. One above the view that comes out taller or shorter than estimated would
/// push what somebody is reading down or up by as much, frame after frame, unless the view moves
/// with it.
#[tokio::test]
async fn a_transcript_scrolled_back_stays_put_while_it_is_counted() {
    let mut harness = long_session(120);
    for _ in 0..40 {
        harness.sized(100, 30);
    }
    for _ in 0..30 {
        harness.press(KeyCode::PageUp).await;
    }
    assert!(!harness.app.follow);

    // what is being read, without the right-hand border: the scrollbar on it does move, as the
    // count of everything it measures against converges
    let pane = |screen: String| {
        screen
            .lines()
            .take(20)
            .map(|line| {
                let mut chars = line.chars();
                chars.next_back();
                chars.as_str().to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let before = pane(harness.sized(80, 30));
    for _ in 0..20 {
        let now = pane(harness.sized(80, 30));
        assert_eq!(
            before, now,
            "the view moved while the rows above it were counted"
        );
    }
}

/// A page while the rows above are still being counted is half a screen of what is on the screen,
/// and the line saying how much is below says the count is an estimate.
///
/// note: a page moves `scroll`, a row number, and the rows above change as they are counted. Read
/// against them afresh, a page landed wherever the new count put that number, not half a screen
/// from what was being read.
#[tokio::test]
async fn a_page_while_the_transcript_is_counted_is_half_a_screen_of_it() {
    let mut harness = long_session(120);
    for _ in 0..40 {
        harness.sized(100, 30);
    }
    for _ in 0..30 {
        harness.press(KeyCode::PageUp).await;
    }

    // the pane's rows, without the borders, the scrollbar being on the right-hand one
    let rows = |screen: String| -> Vec<String> {
        screen
            .lines()
            .skip(1)
            .take(20)
            .map(|line| {
                let mut chars = line.chars();
                chars.next_back();
                chars.as_str().to_owned()
            })
            .collect()
    };
    // at another width, where every block off the screen is an estimate
    let before = rows(harness.sized(80, 30));
    harness.press(KeyCode::PageUp).await;
    let after = rows(harness.sized(80, 30));
    let half = harness.app.viewport / 2;
    assert_eq!(
        after[half..],
        before[..after.len() - half],
        "the rows that were at the top are half a screen ({half}) down"
    );

    let screen = harness.sized(80, 30);
    assert!(
        screen
            .lines()
            .any(|line| line.contains(" line(s) below") && line.contains('~')),
        "a count resting on estimates says so: {screen}"
    );
}

/// The chat's rows, without the borders; the scrollbar is on the right-hand one.
fn chat_rows(harness: &mut Harness, width: u16, height: u16) -> Vec<String> {
    let screen = harness.sized(width, height);
    screen
        .lines()
        .skip(1)
        .take(harness.app.viewport)
        .map(|line| {
            let mut chars = line.chars();
            chars.next();
            chars.next_back();
            chars.as_str().trim_end().to_owned()
        })
        .collect()
}

/// What is being read stays where it is when the words around it change: an answer still being
/// written that ends as something else starts, and becomes an item after that.
///
/// note: each of those is a new block for the same words, and the view is held by a block. One it
/// could not find was counted afresh from an estimate, a row for each of these lines taken for a
/// tenth of one, and the view went from the middle of the answer to the end of the conversation.
#[tokio::test]
async fn an_answer_scrolled_back_stays_put_when_it_ends() {
    let mut harness = long_session(5);
    for n in 0..200 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    harness.sized(100, 30);
    for _ in 0..10 {
        harness.press(KeyCode::PageUp).await;
    }
    let before = chat_rows(&mut harness, 100, 30);
    assert!(before.iter().any(|row| row.starts_with("line ")));

    // a tool's output starts, which ends the answer above it
    harness.app.on_event(Event::ToolOutput {
        call: "call".into(),
        tool: "shell".to_owned(),
        chunk: "output\n".repeat(50),
    });
    assert_eq!(before, chat_rows(&mut harness, 100, 30));
}

/// A page is half a screen however many blocks that is, on the first frames of a session too.
///
/// note: a frame measures a few dozen blocks beyond the ones on it, and a page of a tall window
/// passes over more where they are short. Counted at their estimates, half their rows were
/// skipped.
#[tokio::test]
async fn a_page_over_blocks_no_frame_has_drawn_is_half_a_screen() {
    let mut harness = Harness::new([]);
    for n in 0..400 {
        let lines: String = (0..3).map(|line| format!("{n}.{line}\n")).collect();
        harness.app.kernel.push(ContextItem::user(lines));
    }
    harness.drain();

    let mut before = chat_rows(&mut harness, 100, 400);
    for _ in 0..4 {
        harness.press(KeyCode::PageUp).await;
        let after = chat_rows(&mut harness, 100, 400);
        let half = harness.app.viewport / 2;
        assert_eq!(after[half..], before[..after.len() - half]);
        before = after;
    }
}

/// A mouse wheel scrolls the conversation from an empty prompt, by a row for each arrow, and puts
/// nothing in the prompt.
///
/// note: the wheel is a run of arrow keys by the time it gets here. Taken one at a time, the first
/// brought the last message back and the rest moved the cursor through it.
#[tokio::test]
async fn a_run_of_arrows_scrolls_the_conversation_and_recalls_nothing() {
    let mut harness = Harness::new([ModelResponse::text("an answer\n\n".repeat(80))]);
    harness.send("the question").await;
    harness.settle().await;
    harness.screen();
    let bottom = harness.app.scroll;

    harness.run(KeyCode::Up, 3).await;
    harness.screen();
    assert_eq!(harness.app.input.lines(), [""]);
    assert_eq!(harness.app.scroll, bottom - 3);

    harness.run(KeyCode::Down, 3).await;
    harness.screen();
    assert_eq!(harness.app.input.lines(), [""]);
    assert!(harness.app.follow, "back at the end, it follows");
}

/// A run of arrows in a message being written moves the cursor, as the keys do one at a time.
#[tokio::test]
async fn a_run_of_arrows_moves_the_cursor_in_a_message_being_written() {
    let mut harness = Harness::new([ModelResponse::text("an answer\n\n".repeat(80))]);
    harness.send("the question").await;
    harness.settle().await;
    harness.app.paste("one\ntwo\nthree\nfour");
    harness.screen();

    harness.run(KeyCode::Up, 2).await;
    assert_eq!(harness.app.input.cursor().0, 1);
    assert!(harness.app.follow, "the conversation stays where it was");
}

/// A recalled message leaves the prompt once the conversation scrolls, stays away while it is
/// scrolled back, and is there again for `up` at the end.
#[tokio::test]
async fn a_recalled_line_goes_when_the_conversation_scrolls() {
    let mut harness = Harness::new([ModelResponse::text("an answer\n\n".repeat(80))]);
    let message = "a long question ".repeat(40).trim_end().to_owned();
    harness.app.paste(&message);
    harness.press(KeyCode::Enter).await;
    harness.settle().await;
    harness.screen();
    let tall = harness.app.viewport;

    harness.press(KeyCode::Up).await;
    harness.screen();
    assert_eq!(harness.app.input.lines(), [message.as_str()]);
    assert!(harness.app.viewport < tall, "it covers rows of the chat");

    harness.press(KeyCode::PageUp).await;
    harness.screen();
    assert_eq!(harness.app.input.lines(), [""]);
    assert_eq!(harness.app.viewport, tall);

    // and the arrows are the conversation's from here, one row each
    for _ in 0..5 {
        let was = harness.app.scroll;
        harness.press(KeyCode::Up).await;
        harness.screen();
        assert_eq!(harness.app.input.lines(), [""]);
        assert_eq!(harness.app.scroll, was - 1);
    }

    harness.chord(KeyCode::Char('e')).await;
    harness.screen();
    harness.press(KeyCode::Up).await;
    assert_eq!(harness.app.input.lines(), [message.as_str()]);
}

/// The arrow that scrolls past the top of a recalled message is the first of the ones that scroll,
/// rather than one that brings the message back.
///
/// note: the message going gives the chat its rows back, which brings the end of the conversation
/// up past where that arrow left the view. A view left past the end went back to following it on
/// the next arrow, and the one after that recalled the message again.
#[tokio::test]
async fn arrows_past_the_top_of_a_recalled_line_go_on_scrolling() {
    let mut harness = Harness::new([ModelResponse::text("an answer\n\n".repeat(80))]);
    harness.app.paste("a long question ".repeat(40).trim_end());
    harness.press(KeyCode::Enter).await;
    harness.settle().await;
    harness.screen();

    harness.press(KeyCode::Up).await;
    harness.screen();
    while harness.app.follow {
        harness.press(KeyCode::Up).await;
        harness.screen();
    }
    for _ in 0..4 {
        let was = harness.app.scroll;
        harness.press(KeyCode::Up).await;
        harness.screen();
        assert_eq!(harness.app.input.lines(), [""]);
        assert_eq!(harness.app.scroll, was - 1);
    }
}

/// A waiting message taken out of the queue stays in the prompt when the conversation scrolls, if
/// a later line was sent: `up` could not bring it back.
#[tokio::test]
async fn a_message_only_the_prompt_holds_stays_when_the_conversation_scrolls() {
    let mut harness = Harness::new([ModelResponse::text("an answer\n\n".repeat(80))]);
    harness.send("the question").await;
    harness.settle().await;
    harness.app.busy = true;
    harness.send("the first to wait").await;
    harness.send("the second to wait").await;

    harness.press(KeyCode::Up).await;
    harness.press(KeyCode::Down).await;
    harness.press(KeyCode::Up).await;
    assert_eq!(harness.app.input.lines(), ["the first to wait"]);
    harness.screen();

    harness.press(KeyCode::PageUp).await;
    assert!(!harness.app.follow);
    assert_eq!(harness.app.input.lines(), ["the first to wait"]);
}

#[tokio::test]
async fn a_message_of_your_own_takes_you_back_to_the_bottom() {
    let mut harness = Harness::new([]);
    for n in 0..80 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    harness.screen();
    harness.press(KeyCode::PageUp).await;
    harness.press(KeyCode::PageUp).await;
    assert!(!harness.screen().contains("line 79"));

    // typing something and sending it is somebody saying they are done reading back
    harness.send("what about this").await;
    let screen = harness.screen();
    assert!(screen.contains("> what about this"), "{screen}");
}

#[tokio::test]
async fn a_table_too_wide_for_the_window_keeps_its_shape() {
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "Here is a comparison:\n\n\
         | seam | you provide | the kernel provides |\n\
         | --- | --- | --- |\n\
         | `Provider` | a model | the request, verbatim |\n\
         | `Tool` | what it can do | the schema and the gating |\n\n\
         and some text after it.\n",
    );
    harness.tab(Tab::Chat);

    // wide enough: the box is drawn at the width its contents want, and the backticks are gone
    let roomy = harness.sized(90, 20);
    assert!(roomy.contains("│ seam     │ you provide    │"), "{roomy}");
    assert!(
        !roomy.contains('`'),
        "inline code is styled, not spelled: {roomy}"
    );

    // too narrow: the columns give, not the borders. Every line of the table is the same width
    // and has a border at each end - the markdown renderer's own table was wrapped like a
    // sentence, so half of a border arrived on the next line and the whole thing came apart
    let narrow = harness.sized(46, 24);
    // the window's own frame taken off, so that what is left is the table's
    let rows: Vec<String> = narrow
        .lines()
        .map(|line| {
            let mut cells: Vec<char> = line.chars().collect();
            cells.resize(46, ' ');

            cells[1..45]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect();
    let table: Vec<&String> = rows
        .iter()
        .filter(|line| line.starts_with(['┌', '│', '├', '└']))
        .collect();
    assert!(table.len() > 6, "the table is drawn: {narrow}");
    for line in &table {
        assert!(
            line.ends_with(['┐', '│', '┤', '┘']),
            "a row that does not close: {line:?} in {narrow}"
        );
        assert_eq!(
            line.chars().count(),
            table[0].chars().count(),
            "a row of a different width: {line:?} in {narrow}"
        );
    }
    // and nothing was lost to make it fit
    assert!(narrow.contains("verbatim"), "{narrow}");
    assert!(narrow.contains("gating"), "{narrow}");
}

/// A pipe inside a cell stays inside it, and an empty cell keeps its column.
///
/// note: the splitter took every pipe as a column boundary and trimmed every pipe off both ends,
/// so `\|` moved each value after it one column left - and the row was then cut to the header's
/// width, which dropped whatever fell off the end. A table drawn from the model's answer that
/// shows a different answer is worse than no table.
#[tokio::test]
async fn a_pipe_inside_a_cell_does_not_make_a_column() {
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "| pattern | means |\n\
         | --- | --- |\n\
         | a \\| b | either of them |\n\
         |  | the empty one |\n",
    );
    harness.tab(Tab::Chat);

    let screen = harness.sized(90, 20);
    assert!(
        screen.contains("a | b"),
        "an escaped pipe is a pipe in the cell: {screen}"
    );
    assert!(
        screen.contains("either of them"),
        "and what followed it is still in its own column: {screen}"
    );
    assert!(
        screen.contains("the empty one"),
        "a row that opens with an empty cell keeps the rest of them: {screen}"
    );
}

#[tokio::test]
async fn a_table_is_only_a_table_where_one_was_written() {
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "```md\n| not | a | table |\n| --- | --- | --- |\n| it is | in | a fence |\n```\n\n\
         | left | middle | right |\n| :--- | :----: | ----: |\n| a | b |\n| c | d | e | f |\n",
    );
    harness.tab(Tab::Chat);
    let screen = harness.sized(80, 24);

    // a table inside a fence is a code block, pipes and all
    assert!(screen.contains("| not | a | table |"), "{screen}");

    // the colons say which way a column reads, and a short row is squared up rather than left
    // ragged; a long one is cut to the columns the header declared
    assert!(screen.contains("│ a    │   b    │       │"), "{screen}");
    assert!(screen.contains("│ c    │   d    │     e │"), "{screen}");
}

/// A second line that is not a delimiter row leaves the two of them as prose.
///
/// note: the row under a header is what says which way each column reads, so it is the one line
/// that cannot be guessed at - and the three ways of getting it wrong each put a table on the
/// screen where the model wrote two lines of text: a row with no dashes in it at all, one with
/// something in front of the dashes, and every second line whatever it says. A table drawn where
/// there was prose reads as a claim about the shape of the answer that nobody made.
#[tokio::test]
async fn a_second_line_that_is_not_a_delimiter_row_is_prose() {
    let mut harness = Harness::new([]);
    harness.app.say(
        Speaker::Model,
        "| a | b |\n| : | : |\n| 1 | 2 |\n\n\
         | c | d |\nsee | --- | below\n| 3 | 4 |\n",
    );
    harness.tab(Tab::Chat);
    let screen = harness.sized(80, 24);

    // what the model wrote is what the screen holds, pipes and all
    assert!(screen.contains("| : | : |"), "{screen}");
    assert!(screen.contains("see | --- | below"), "{screen}");

    // and nothing was measured into columns. The joint between two columns is drawn by nothing
    // else, so it is the one character that says a table was drawn here
    assert!(
        !screen.contains('┬'),
        "a table where the answer wrote prose: {screen}"
    );
}

/// A long answer keeps its beginning.
///
/// note: a live session lost the top of one. The transcript bounded a *still arriving* entry at
/// eight thousand bytes and replaced whatever came before with `[...]`, which is right for a
/// `find /` and wrong for everything else - a model writing a long answer had its first paragraphs
/// eaten while it was still writing the last, and nothing ever put them back: the finished item is
/// read off the kernel only for a provider that did not stream.
#[tokio::test]
async fn a_long_answer_is_not_shortened_while_it_arrives() {
    let mut harness = Harness::new([]);
    for n in 0..400 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("this is sentence number {n} of a long answer.\n\n")),
        });
    }

    let said = &harness
        .app
        .loose
        .last()
        .expect("the model said something")
        .text;
    assert!(said.len() > 16_000, "the test is not testing anything");
    assert!(
        said.contains("sentence number 0 of"),
        "the beginning of the answer is gone"
    );
    assert!(said.contains("sentence number 399 of"), "and so is the end");
    assert!(!said.contains("[...]"), "nothing was cut: {}", &said[..80]);

    // ... and it is all there to be scrolled back through
    harness.screen();
    harness.chord(KeyCode::Home).await;
    let top = harness.screen();
    assert!(top.contains("sentence number 0 of"), "{top}");
}

/// The same for a person's own message, however long it is.
#[tokio::test]
async fn a_long_message_of_your_own_is_not_shortened_either() {
    let mut harness = Harness::new([]);
    let long = format!(
        "here is a question: {}",
        "and some more of it. ".repeat(600)
    );
    harness.app.say(kamchatka::app::Speaker::User, long.clone());

    let said = &harness.app.loose.last().expect("it is there").text;
    assert_eq!(said, &long);
}

/// `ctrl+home` and `ctrl+end` are the two ends of the conversation; `home` and `end` are the
/// prompt's own, as they are everywhere else.
#[tokio::test]
async fn the_two_ends_of_the_conversation_are_one_key_each() {
    let mut harness = Harness::new([]);
    for n in 0..120 {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(format!("line {n}\n\n")),
        });
    }
    let screen = harness.screen();
    assert!(screen.contains("line 119"), "{screen}");

    harness.chord(KeyCode::Home).await;
    let top = harness.screen();
    assert!(top.contains("line 0"), "{top}");
    assert!(!top.contains("line 119"), "{top}");
    // and it stays there while more arrives, like every other way of scrolling back
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("line 120\n\n".to_owned()),
    });
    let still = harness.screen();
    assert!(still.contains("line 0"), "{still}");

    harness.chord(KeyCode::End).await;
    let bottom = harness.screen();
    assert!(bottom.contains("line 120"), "{bottom}");
    // ... and follows from there, which is what `ctrl+e` does and what the bottom means
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("line 121\n\n".to_owned()),
    });
    assert!(harness.screen().contains("line 121"));

    // on their own they are the prompt's, and the conversation does not move
    harness.chord(KeyCode::Home).await;
    harness.screen();
    harness.type_in("a question").await;
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char('!')).await;
    let typed = harness.screen();
    assert!(
        typed.contains("line 0"),
        "home moved the conversation: {typed}"
    );
    assert!(
        typed.contains("!a question"),
        "home is the start of the line being typed: {typed}"
    );
    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Char('?')).await;
    let typed = harness.screen();
    assert!(
        typed.contains("line 0"),
        "end moved the conversation: {typed}"
    );
    assert!(
        typed.contains("!a question?"),
        "and end is the end of it: {typed}"
    );
}

/// What the model is no longer shown comes off the conversation, and is still on the record.
///
/// note: dropped rather than marked, which is the whole decision, and it is the opposite of the
/// one this file used to make. The argument for marking was that the chat is the record of what
/// happened - but there are two views here and the context tab is already that record: an
/// excluded turn is listed on it, holding everything it held, one keystroke from coming back.
/// What nothing showed was the conversation the model is actually in, and a transcript that
/// keeps every turn anybody ever took it out of is not that conversation. So the chat answers
/// "what is being sent" and the context tab answers "what happened", and neither has to answer
/// both badly.
#[tokio::test]
async fn the_chat_drops_what_the_model_is_no_longer_shown() {
    let mut harness = Harness::new([ModelResponse::text("crabs probably do not wonder about it")]);
    harness.send("do crabs think that fish can fly?").await;
    harness.settle().await;

    let before = harness.screen();
    assert!(before.contains("crabs probably do not wonder"), "{before}");

    // taken out of the request by hand, which is `space` on the context tab or `/exclude`
    let answered = harness.app.kernel.items()[1].id;
    harness
        .app
        .kernel
        .set_state([answered], ContextState::Excluded, Some("by hand".into()));

    let after = harness.screen();
    assert!(
        !after.contains("crabs probably do not wonder"),
        "an excluded turn is in no request, so it is in no conversation: {after}"
    );
    assert!(
        after.contains("do crabs think"),
        "and the question that is still going is still here: {after}"
    );

    // nothing was destroyed to do it: the turn is still a row on the context tab, still holding
    // what it holds - the row spends its last column on why it is out rather than on the words,
    // and `enter` on it is still the way to read them
    harness.tab(Tab::Context);
    let listed = harness.screen();
    assert!(
        listed.contains("assistant_message"),
        "the record keeps the row: {listed}"
    );
    assert!(listed.contains("excluded: by hand"), "and why: {listed}");
    assert_eq!(
        harness.app.kernel.item(answered).unwrap().content.to_text(),
        "crabs probably do not wonder about it",
        "and the item still holds every byte of it, which is what `enter` on the row reads"
    );

    // and putting it back puts it back, because the chat is a reading of the context and not a
    // second account of it
    harness
        .app
        .kernel
        .set_state([answered], ContextState::Active, None);
    harness.tab(Tab::Chat);
    let restored = harness.screen();
    assert!(
        restored.contains("crabs probably do not wonder"),
        "restored to the request is restored to the conversation: {restored}"
    );
}

/// An elided turn stays, and reads as the marker the model reads.
///
/// note: the line between the two states, and the reason the check is the item's state rather
/// than whether the projector emitted content for it. Excluded is gone from the request
/// entirely and goes; elided is in the request as a one-line marker, so the conversation keeps
/// its place and shows *that* - the projector's own sentence, in the brackets it put round it,
/// which is exactly the text the model has there.
///
/// note: it used to print the content behind a rule down the left, which read as the model
/// still having it. The one thing an elision means is that it does not.
#[tokio::test]
async fn an_elided_turn_reads_as_the_marker_the_model_reads() {
    let mut harness = Harness::new([ModelResponse::text("a long and detailed answer")]);
    harness.send("go on").await;
    harness.settle().await;

    let asked = harness.app.kernel.items()[0].id;
    let answered = harness.app.kernel.items()[1].id;
    harness.app.kernel.set_state(
        [asked, answered],
        ContextState::Elided,
        Some("compacted to make room".into()),
    );

    let screen = harness.screen();
    assert!(
        !screen.contains("a long and detailed answer"),
        "the model is not being shown it, so neither is anybody: {screen}"
    );
    assert!(
        screen.contains("[... compacted to make room ...]"),
        "the marker it is being shown instead, in the projector's own words: {screen}"
    );
    // and whose turn it was is still legible, because the marker takes the speaker's own
    // prefix rather than a rule of its own: the question reads as a question
    assert!(
        screen.contains("> [... compacted to make room ...]"),
        "the elided question should keep its `>`: {screen}"
    );
}

/// Both halves of a turn go, not just the one the walk reached first.
///
/// note: the regression a live run found and this file did not, and it outlived the change from
/// marking to dropping because its cause is the attribution rather than the drawing. A turn puts
/// what it thought and what it said on the screen as two entries; attributing the second stamped
/// it, and attributing the first then stopped at the stamp - so one of the two carried the
/// turn's identifier and the other carried none. Under marking that left the thinking reading as
/// live above a marked answer; under dropping it leaves the thinking on the screen with the
/// answer gone, which is worse. Same bug, same test, louder failure.
#[tokio::test]
async fn a_turn_drops_what_it_thought_as_well_as_what_it_said() {
    let mut harness = Harness::new([]);
    harness.app.kernel.push(ContextItem::user("go on then"));

    // what a streaming provider produces: thinking, then words, then the recorded item
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Reasoning("weighing it up".to_owned()),
    });
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("here is the answer".to_owned()),
    });
    let answered = harness
        .app
        .kernel
        .push(ContextItem::assistant("here is the answer", vec![]));
    harness.app.on_event(Event::ModelFinished {
        item: answered,
        tool_calls: vec![],
        stop: StopReason::EndTurn,
        usage: Some(Usage::default()),
    });

    harness
        .app
        .kernel
        .set_state([answered], ContextState::Excluded, Some("by hand".into()));

    let screen = harness.screen();
    // both halves go, the thinking included: half a turn on the screen is an account of a
    // conversation nobody had
    for line in ["weighing it up", "here is the answer"] {
        assert!(
            !screen.contains(line),
            "{line:?} is not in the request, so it should not be on the chat: {screen}"
        );
    }
    // and the reason it went is on the tab that keeps the record, not on this one
    harness.tab(Tab::Context);
    let listed = harness.screen();
    assert!(listed.contains("by hand"), "{listed}");
}

/// An edit reads where the turn was, and says what it used to be.
///
/// note: the alternative - saying the new words at the end of the transcript - describes an order
/// no request ever had, because an edit to a turn from twenty exchanges ago would land after
/// everything that followed it. What the model reads is the new words in the old place, so that
/// is what the conversation shows.
#[tokio::test]
async fn an_edited_turn_reads_where_it_was_and_says_what_it_used_to_be() {
    let mut harness = Harness::new([ModelResponse::text("nay")]);
    harness.send("do crabs think that fish can fly?").await;
    harness.settle().await;

    // `e` on the answer, three keys to clear it, then the words somebody puts in its mouth
    harness.tab(Tab::Context);
    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Char('e')).await;
    assert_eq!(harness.app.input.lines(), ["nay"]);
    for _ in 0..3 {
        harness.press(KeyCode::Backspace).await;
    }
    harness.send("of course they do").await;

    harness.tab(Tab::Chat);
    let screen = harness.screen();
    let row = |needle: &str| screen.lines().position(|line| line.contains(needle));

    // the edit is in the conversation, and what the turn used to say is not sitting beside it
    assert!(screen.contains("of course they do"), "{screen}");
    assert!(
        !screen.contains("nay"),
        "the words it used to say should not still be on the chat: {screen}"
    );
    // in the place the old turn had, rather than after everything
    let (question, edit) = (row("do crabs think"), row("of course they do"));
    assert!(question.is_some() && question < edit, "{screen}");
    // and nothing else: what it used to say, how many versions are kept and what it cost are
    // all on the context tab, and a conversation is easier to read without them
    assert!(!screen.contains("rewritten"), "{screen}");
    assert!(!screen.contains("earlier version"), "{screen}");
}

/// An edit that has been undone comes off the conversation with the item it named.
///
/// note: the chat's account of an edit is a reading of the context rather than a copy written into
/// the transcript, and this is the difference between the two. An `undo` of an edit puts the old
/// words back on the item and tells the screen nothing about the line that had been moved onto
/// it, so a transcript holding the new words went on showing them, against a context that had the
/// original answer back - and while `e` still superseded, it went on offering `enter on [3]` for
/// an item the undo had taken away. Showing somebody a conversation the model is not in is the
/// one thing this program exists not to do.
#[tokio::test]
async fn undoing_an_edit_takes_it_off_the_conversation_too() {
    let mut harness = Harness::new([ModelResponse::text("nay")]);
    harness.send("do crabs think that fish can fly?").await;
    harness.settle().await;

    harness.tab(Tab::Context);
    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Char('e')).await;
    for _ in 0..3 {
        harness.press(KeyCode::Backspace).await;
    }
    harness.send("of course they do").await;

    // `u` puts the answer back, and the conversation says what the context says
    harness.press(KeyCode::Char('u')).await;
    harness.tab(Tab::Chat);
    let undone = harness.screen();
    assert!(undone.contains("nay"), "the answer is back: {undone}");
    assert!(
        !undone.contains("of course they do"),
        "the edit is out of the context, so it is off the chat: {undone}"
    );
    assert!(
        undone.lines().filter(|row| row.contains("nay")).count() == 1,
        "and the answer is there once, not beside the edit it replaced: {undone}"
    );

    // and `U` is the way back, all the way back
    harness.tab(Tab::Context);
    harness.press(KeyCode::Char('U')).await;
    harness.tab(Tab::Chat);
    let redone = harness.screen();
    assert!(redone.contains("of course they do"), "{redone}");
    assert!(!redone.contains("nay"), "{redone}");
}

/// The blank lines a provider puts in front of a turn do not reach the screen.
///
/// note: `inception/mercury` opens every message with two of them and the recorded `gemini`
/// sessions have none, so this is the provider's habit rather than anything the runtime did. The
/// item keeps what arrived - a record of "what arrived, tidied up" cannot answer what arrived -
/// and the screen declines to spend rows on it.
///
/// note: the thinking rather than the answer, because the answer is rendered as markdown and the
/// renderer swallows them already. Everything else - the thinking, a tool's output, an item's
/// pages - is shown as the text it is, and that is where the padding was being read.
///
/// note: the padding is on the *item* as well as on the fragments, and it has to be, because the
/// item is what ends up drawn. A turn that streams thinking the recorded turn does not carry
/// loses it the moment the turn is recorded - which is right, since the chat shows what is being
/// sent and nothing unrecorded is - so this records it the way a provider that streams it does.
#[tokio::test]
async fn a_turn_that_arrives_padded_is_not_read_padded() {
    let mut harness = Harness::new([]);
    harness.app.say(Speaker::User, "say something");
    // the shape mercury sends: two newlines, then the words
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Reasoning("\n\nweighing it up".to_owned()),
    });
    let answered = harness.app.kernel.push(
        ContextItem::assistant("no, crabs do not", vec![])
            .with_reasoning(Some(nachalnik::Content::text("\n\nweighing it up"))),
    );
    harness.app.on_event(Event::ModelFinished {
        item: answered,
        tool_calls: vec![],
        stop: StopReason::EndTurn,
        usage: Some(Usage::default()),
    });

    let screen = harness.screen();
    let rows: Vec<&str> = screen.lines().collect();
    let at = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
    };

    // one blank row between them, which is the separator the chat puts there itself
    let gap = at("weighing it up") - at("say something");
    assert_eq!(
        gap,
        2,
        "expected one blank row between them, got {}",
        gap - 1
    );
}

/// A turn rewritten in place reads as it is now, not as it arrived.
///
/// note: the gap between the two ways content changes, and the one nothing covered. A terminal
/// edit used to *supersede*: a new item, a new identifier, and the transcript line re-pointed at
/// it. `context revise` **replaces**, in place, so the identifier never moves - and the chat went
/// on showing the words that had streamed in while the context tab, the `enter` overlay and the
/// request itself all showed the new ones. Nothing on the screen said which of the two the model
/// had actually read. Both hands replace now, so this is the only path there is.
///
/// note: so the entry's own text is what arrived and the item is what is being sent, and the
/// chat reads the item. Which also means an `undo` reaches the screen without anything here
/// keeping a second account of what to put back.
#[tokio::test]
async fn a_turn_rewritten_in_place_reads_as_it_is_now() {
    let mut harness = Harness::new([ModelResponse::text("the words that streamed in")]);
    harness.send("say something").await;
    harness.settle().await;
    assert!(harness.screen().contains("the words that streamed in"));

    // what `context revise` does: same item, different content, no new identifier
    let answered = harness.app.kernel.items()[1].id;
    harness
        .app
        .kernel
        .replace(answered, "the words somebody put in its mouth")
        .expect("the item is there");

    let after = harness.screen();
    assert!(
        after.contains("the words somebody put in its mouth"),
        "the chat should read the item, not the fragments: {after}"
    );
    assert!(
        !after.contains("the words that streamed in"),
        "and not both at once, which would be two accounts of one turn: {after}"
    );

    // and it is not a copy written into the transcript: undo takes it back and the screen agrees
    harness.app.kernel.undo().unwrap();
    let undone = harness.screen();
    assert!(
        undone.contains("the words that streamed in"),
        "undo puts the words back in the context, so it puts them back here: {undone}"
    );
    assert!(!undone.contains("put in its mouth"), "{undone}");
}

/// A message sent with `--message` is tied to its item like any other.
///
/// note: it was not, and the way that showed is the reason `App::ask` exists. Startup said the
/// line and pushed the item as two statements and never attributed them to each other, so the
/// first message of every `-m` session was a transcript line no context change could reach: it
/// could not be dropped when excluded and could not be updated when rewritten, for the whole
/// session. Three lines in a row, one of them forgotten in one of the three places.
#[tokio::test]
async fn a_message_from_the_command_line_is_tied_to_its_item() {
    let mut harness = Harness::new([]);

    let asked = harness.app.ask("what main does with -m");
    assert_eq!(
        harness.app.kernel.item(asked).unwrap().content.to_text(),
        "what main does with -m"
    );
    assert!(harness.screen().contains("what main does with -m"));

    harness
        .app
        .kernel
        .set_state([asked], ContextState::Excluded, Some("by hand".into()));
    let screen = harness.screen();
    assert!(
        !screen.contains("what main does with -m"),
        "an attributed line goes when its item does: {screen}"
    );
}

/// An edit to an old turn reads where that turn was, not at the end of the conversation.
///
/// note: the case a two-turn conversation cannot show, and the one somebody actually hits. It
/// is the reason `e` no longer supersedes: the new words were a new item, appended, so their
/// identifier was the highest in the context and a conversation read off the context in
/// identifier order put a correction to the first question after everything that followed it.
/// `App::in_order` was written to undo that, and a replacement never causes it. The property
/// is the same either way - the request has the new words in the old place, and this is the
/// screen agreeing with it - so the test stays, now over the path that actually runs.
#[tokio::test]
async fn an_edit_to_an_early_turn_stays_where_that_turn_was() {
    let mut harness = Harness::new([
        ModelResponse::text("the first answer"),
        ModelResponse::text("the second answer"),
    ]);
    harness.send("the first question").await;
    harness.settle().await;
    harness.send("the second question").await;
    harness.settle().await;

    // `e` on the *first* question, which is four items back
    harness.tab(Tab::Context);
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Char('e')).await;
    assert_eq!(harness.app.input.lines(), ["the first question"]);
    for _ in 0.."the first question".len() {
        harness.press(KeyCode::Backspace).await;
    }
    harness.send("the question as it should have been").await;

    harness.tab(Tab::Chat);
    let screen = harness.screen();
    let row = |needle: &str| {
        screen
            .lines()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
    };

    assert!(
        !screen.contains("the first question"),
        "the superseded turn is not in the request: {screen}"
    );
    // the edit is first, where the turn it replaced was - not last, where its identifier is
    assert!(
        row("the question as it should have been") < row("the first answer"),
        "the edit should read in the old turn's place: {screen}"
    );
    assert!(
        row("the first answer") < row("the second question"),
        "{screen}"
    );
    assert!(
        row("the second question") < row("the second answer"),
        "{screen}"
    );
}

/// A replacement reads where the words it replaces were, even when nothing else is between them.
///
/// note: the case the `e` test above cannot reach. A terminal edit replaces in place and keeps its
/// identifier, so it needs `in_order` to do nothing at all; the hint on `meta` is for a client
/// whose next round replaces the last - `Kernel::supersede`, which this crate's keys no longer
/// call but a resume from another client can still carry. The chat has to honour it, and one hop
/// is the whole of what is being asked: the item names the one it replaces, and the words go
/// where that one was rather than where their own identifier puts them.
#[tokio::test]
async fn a_replacement_reads_where_the_words_it_replaces_were() {
    let mut harness = Harness::new([]);

    let old = harness
        .app
        .kernel
        .push(ContextItem::user("the first round"));
    harness
        .app
        .kernel
        .push(ContextItem::assistant("the first answer", Vec::new()));
    let new = harness
        .app
        .kernel
        .push(ContextItem::user("the first round, said better"));
    harness
        .app
        .kernel
        .annotate(new, json!({ "replaces": old.0 }))
        .expect("the hint is written");

    let screen = harness.screen();
    let row = |needle: &str| {
        screen
            .lines()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
    };

    assert!(
        row("the first round, said better") < row("the first answer"),
        "the new words read in the old turn's place, not after what followed it: {screen}"
    );
}

/// A replacement is not moved for naming an item this session does not have.
///
/// note: the other half of the same guard. The hint names an identifier, and identifiers are
/// never reused and are not renumbered when an item is excluded or shed - so a context that
/// arrives with a hint pointing at something it does not hold is ordinary rather than broken,
/// and it is what a compacted session arrives as. Following it would put the item at the end of
/// the conversation, because an identifier nothing holds sorts after everything that does, and
/// its own place is the one it was appended at.
#[tokio::test]
async fn a_replacement_naming_an_item_that_is_not_here_stays_where_its_identifier_puts_it() {
    let mut harness = Harness::new([]);

    harness
        .app
        .kernel
        .push(ContextItem::user("a question that was asked"));
    // a hint for an identifier the context never handed out - what a client that shed the item it
    // replaced, or wrote a snapshot by hand, leaves behind
    let stranded = harness
        .app
        .kernel
        .push(ContextItem::user("a question asked against something else"));
    harness
        .app
        .kernel
        .annotate(stranded, json!({ "replaces": 9_999 }))
        .expect("the hint is written");
    harness
        .app
        .kernel
        .push(ContextItem::assistant("and the answer to it", Vec::new()));

    let screen = harness.screen();
    let row = |needle: &str| {
        screen
            .lines()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} should be on the screen: {screen}"))
    };

    assert!(
        row("a question asked against something else") < row("and the answer to it"),
        "an item that names something this session does not have keeps its own place, rather \
         than the end of the conversation: {screen}"
    );
}

/// The chat shows exactly the conversation the model is in, after any sequence of changes.
///
/// note: a property rather than a case. Three of this session's bugs were the chat and the
/// request disagreeing - an item drawn that was not being sent, a line drawn twice, a line drawn
/// as withheld that was mid-flight - and each was found by looking rather than by a test. What
/// holds after every one of them is the same sentence the redesign was for: what a person reads
/// is what the model reads.
///
/// note: the sequence is generated now, where it used to be six moves somebody chose. The six
/// were `excluded, restored, elided, edited, undone, redone` over three fixed items, which is one
/// path through a space that has pins and supersessions in it as well, and no
/// interleaving at all - and the interleavings are where this went wrong before: a line drawn
/// twice needs a state left and returned to, and the six could not do that. The shrinker is the
/// other half of the reason. The hand-written version failed immediately on its own fixture, with
/// two items ending in the same word, and it took reading to find out why; a generated one hands
/// back the shortest sequence that still breaks.
///
/// note: a `tokio` runtime driven from inside a synchronous property, because `proptest!` builds
/// a plain `#[test]` and the harness is async. One runtime for the whole run rather than one per
/// case: nothing here outlives its case, and a fresh harness per case is the part that matters.
#[test]
fn the_chat_is_the_conversation_the_model_is_in() {
    /// One thing somebody can do to an item, from the keys the context tab has.
    #[derive(Debug, Clone, Copy)]
    enum Move {
        Exclude(usize),
        Restore(usize),
        Elide(usize),
        Pin(usize),
        /// New words under the same identifier: what `e` does, and what `context revise` does.
        Edit(usize),
        /// New words beside it, with the old excluded. Nothing in this program does
        /// this any more - `e` replaces - but [`Kernel::supersede`] is the runtime's and a
        /// resumed context can arrive with one in it, so the chat has to draw it either way.
        Supersede(usize),
        Undo,
        Redo,
    }

    /// What a run reached, so that a property over eight moves cannot quietly become one over two.
    #[derive(Default, Debug)]
    struct Reached {
        withheld_an_item: usize,
        sent_an_item: usize,
        excluded: usize,
        elided: usize,
        pinned: usize,
        superseded: usize,
        edited: usize,
        undid_something: usize,
    }

    let runtime = tokio::runtime::Runtime::new().expect("a runtime to drive the harness");
    let reached = RefCell::new(Reached::default());
    let move_ = prop_oneof![
        3 => (0usize..8).prop_map(Move::Exclude),
        2 => (0usize..8).prop_map(Move::Restore),
        3 => (0usize..8).prop_map(Move::Elide),
        2 => (0usize..8).prop_map(Move::Pin),
        2 => (0usize..8).prop_map(Move::Edit),
        2 => (0usize..8).prop_map(Move::Supersede),
        2 => Just(Move::Undo),
        2 => Just(Move::Redo),
    ];

    proptest!(
        ProptestConfig {
            cases: 48,
            failure_persistence: None,
            ..ProptestConfig::default()
        },
        |(moves in prop::collection::vec(move_, 1..14))| {
            let outcome: Result<(), TestCaseError> = runtime.block_on(async {
                let mut harness = Harness::new([
                    ModelResponse::text("an answer of A00WORD"),
                    ModelResponse::text("an answer of A01WORD"),
                ]);
                harness.send("a question of Q00WORD").await;
                harness.settle().await;
                harness.send("a question of Q01WORD").await;
                harness.settle().await;

                // fixed width, so that no distinctive word is a substring of another one - which
                // is the mistake the hand-written version made and spent a debugging session on
                let mut edits = 0;
                for (n, move_) in moves.iter().enumerate() {
                    let ids: Vec<_> = harness.app.kernel.items().iter().map(|it| it.id).collect();
                    let at = |k: usize| ids[k % ids.len()];
                    let kernel = &harness.app.kernel;
                    let mut tally = reached.borrow_mut();
                    match *move_ {
                        Move::Undo => {
                            if kernel.undo().unwrap() {
                                tally.undid_something += 1;
                            }
                        }
                        Move::Redo => {
                            kernel.redo().unwrap();
                        }
                        // enough undos take back both questions and both answers, and then
                        // the context tab has no row to press a key on: a move aimed at an
                        // item does nothing, and the empty chat it leaves is checked like
                        // any other
                        _ if ids.is_empty() => {}
                        Move::Exclude(k) => {
                            kernel.set_state([at(k)], ContextState::Excluded, None);
                            tally.excluded += 1;
                        }
                        Move::Restore(k) => {
                            kernel.set_state([at(k)], ContextState::Active, None);
                        }
                        Move::Elide(k) => {
                            kernel.set_state([at(k)], ContextState::Elided, Some("taken".into()));
                            tally.elided += 1;
                        }
                        Move::Pin(k) => {
                            kernel.set_state([at(k)], ContextState::Pinned, None);
                            tally.pinned += 1;
                        }
                        Move::Edit(k) => {
                            let said = format!("a question of E{edits:02}WORD");
                            edits += 1;
                            let _ = kernel.replace(at(k), said);
                            tally.edited += 1;
                        }
                        Move::Supersede(k) => {
                            let said = format!("a question of S{edits:02}WORD");
                            edits += 1;
                            let _ = kernel.supersede(at(k), ContextItem::user(said));
                            tally.superseded += 1;
                        }
                    }
                    drop(tally);

                    harness.drain();
                    harness.tab(Tab::Chat);
                    let screen = harness.packed();
                    let going = harness.app.going();

                    for item in harness.app.kernel.items() {
                        // only the two kinds the chat draws as speech; a reference or a tool
                        // result reads as its own kind of line and is not what this is about
                        if !matches!(
                            item.kind,
                            ContextKind::UserMessage | ContextKind::AssistantMessage { .. }
                        ) {
                            continue;
                        }
                        // the one nonsense word each item carries, so that a match cannot be some
                        // other item's wording
                        let text = item.content.to_text();
                        let Some(distinctive) =
                            text.split_whitespace().find(|word| word.ends_with("WORD"))
                        else {
                            continue;
                        };

                        let sending = going.sends_content(&item);
                        match sending {
                            true => reached.borrow_mut().sent_an_item += 1,
                            false => reached.borrow_mut().withheld_an_item += 1,
                        }
                        prop_assert_eq!(
                            screen.contains(distinctive),
                            sending,
                            "after move {} of {:?}: [{}] sends_content={} and the chat {} \
                             {:?}",
                            n,
                            moves,
                            item.id,
                            sending,
                            match sending { true => "does not have", false => "has" },
                            distinctive
                        );
                    }
                }

                Ok(())
            });

            outcome?;
        }
    );

    // a property over eight moves that only ever reached two of them is one nobody should trust,
    // and the way that happens is a reweighted `prop_oneof!` rather than anybody's decision
    let reached = reached.into_inner();
    for (what, count) in [
        ("withheld_an_item", reached.withheld_an_item),
        ("sent_an_item", reached.sent_an_item),
        ("excluded", reached.excluded),
        ("elided", reached.elided),
        ("pinned", reached.pinned),
        ("superseded", reached.superseded),
        ("edited", reached.edited),
        ("undid_something", reached.undid_something),
    ] {
        assert!(count > 0, "nothing generated reached {what}: {reached:#?}");
    }
}

/// A tool exchange leaves the chat the same way it leaves the request: together.
///
/// note: the other half of the property above, and the one with a repair in it. Excluding a tool
/// result takes its *call* out too - the projector has no choice, a call with no result is a
/// request most providers reject - so a chat that kept drawing the call would be showing a
/// question the model is no longer being shown asking. Eliding is the opposite and deliberately
/// so: the call keeps its answer and only the content goes.
#[tokio::test]
async fn a_tool_exchange_leaves_the_chat_the_way_it_leaves_the_request() {
    let asked = call("c1", "peek", json!({}));
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![asked.clone()]),
        ModelResponse::text("so it says MODELSAID"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("peek", "the tool said TOOLSAID")));
    harness.send("have a look").await;
    harness.settle().await;

    let result = harness
        .app
        .kernel
        .items()
        .iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .map(|item| item.id)
        .expect("a tool result");

    // elided: the call stays, and what it answered is a marker rather than the words
    harness
        .app
        .kernel
        .set_state([result], ContextState::Elided, Some("taken".into()));
    harness.drain();
    let screen = harness.screen();
    assert!(
        screen.contains("peek("),
        "an elided result keeps its call, so the call is still what happened: {screen}"
    );
    assert!(
        !screen.contains("TOOLSAID"),
        "and the content is what went: {screen}"
    );
    // and the marker stands in for a result rather than for one of this program's own lines: the
    // rule down its left is the result's, where a note's would be a dot. A question or a turn that
    // is elided reads under its own prefix for the same reason
    assert!(
        screen.contains("│ [... taken ...]"),
        "an elided result should still read as a result: {screen}"
    );

    // excluded: the projector takes the call down with it, and so does the chat
    harness
        .app
        .kernel
        .set_state([result], ContextState::Excluded, None);
    harness.drain();
    let screen = harness.flat();
    let going = harness.app.going();
    let call_item = harness
        .app
        .kernel
        .items()
        .into_iter()
        .find(|item| item.calls().next().is_some())
        .expect("the turn that asked");
    assert!(
        !going.sends_content(&call_item),
        "the projector should have repaired the call away, or this tests nothing"
    );
    assert!(!screen.contains("TOOLSAID"), "the result is out: {screen}");
    // the call is still drawn, but as something that is not being sent - never as an ordinary
    // line, which would show the model asking a question it is not being shown asking
    assert!(
        !screen.contains("⟩ peek("),
        "a call that is not in the request must not read as one that is: {screen}"
    );
    assert!(
        screen.contains("╎ peek("),
        "and it is drawn all the same, marked as out: {screen}"
    );
}

/// A turn and the calls it asked for say once between them why they are not going.
///
/// note: the same item produces several lines on the chat - a turn that asked for two tools is a
/// line for the turn and one for each call - and the mark saying the item is out belongs to the
/// item rather than to any one of those lines. Printed on each it is the same sentence three
/// times over a rule and two calls, and the reader is left counting how many things went wrong.
/// Compared against the *last* marked item rather than reset, so the calls following a withheld
/// turn are the ones that get no second mark.
#[tokio::test]
async fn a_withheld_turn_and_the_calls_it_asked_for_say_once_that_they_are_not_going() {
    use nachalnik::ContextKind;

    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![
            call("c1", "peek", json!({})),
            call("c2", "stare", json!({})),
        ]),
        ModelResponse::text("so it says MODELSAID"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("peek", "the first thing")));
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("stare", "the second thing")));
    harness.send("have a look").await;
    harness.settle().await;

    // both answers taken out, which takes the turn that asked out with them
    let results: Vec<_> = harness
        .app
        .kernel
        .items()
        .iter()
        .filter(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .map(|item| item.id)
        .collect();
    assert_eq!(results.len(), 2, "both tools really ran");
    harness
        .app
        .kernel
        .set_state(results, ContextState::Excluded, Some("by hand".into()));
    harness.drain();
    harness.tab(Tab::Chat);

    let screen = harness.flat();
    // one turn and two calls are on the chat, so there are three lines to mark between them
    assert!(screen.contains("peek("), "{screen}");
    assert!(screen.contains("stare("), "{screen}");
    assert_eq!(
        screen.matches("no content and no answered calls").count(),
        1,
        "a turn and its calls are one thing not being sent, and say so once between them: {screen}"
    );
}

/// What a command exited with is visible without reading the line that says it.
///
/// note: the one line of a shell result somebody is actually waiting for, in a wall of output
/// that is drawn quiet on purpose. Three colours and not five: green says the command reported
/// success, red says it reported a failure, and yellow says it never got to report - stopped,
/// killed, or a status that could not be read. A `1` from `grep` meaning *no match* is not a
/// fourth, because telling that from a fault means knowing what the command was, and a guess
/// that paints a working pipeline red is worse than the number on its own.
///
/// note: the shapes are the ones `Shell` writes, which `tools::shell`'s own test ties to real
/// commands. This is the other half: that the line reads back as a colour on the screen, and
/// that the output under it is left alone.
#[tokio::test]
async fn what_a_command_exited_with_is_visible_without_reading_it() {
    for (said, expected) in [
        ("exit: 0", Color::Green),
        ("exit: 3 (the command reported a failure)", Color::Red),
        (
            "exit: stopped before it finished, when the turn was interrupted",
            Color::Yellow,
        ),
    ] {
        let mut harness = Harness::new([
            ModelResponse::tool_calls(vec![call("c1", "shell", json!({ "cmd": "go" }))]),
            ModelResponse::text("that is what happened"),
        ]);
        harness.app.kernel.add_tool(Arc::new(ConstTool::new(
            "shell",
            format!("{said}\n--- stderr ---\n\n--- stdout ---\nwhat it printed\n"),
        )));

        harness.send("run it").await;
        harness.settle().await;
        harness.drain();
        harness.tab(Tab::Chat);

        // the first seven characters are `exit: ` and whatever decides it: a number, or a word
        // that is not one
        let (colour, _) = harness.style_of(&said[..7]);
        assert_eq!(colour, expected, "{said:?} should say so in its colour");

        // and the output under it is left as quiet as it was: a line that stands out only works
        // while the ones around it do not
        let (under, _) = harness.style_of("what it printed");
        assert!(
            !matches!(under, Color::Green | Color::Red | Color::Yellow),
            "only the exit line is coloured: {said:?} drew the output {under:?}"
        );
    }
}

/// A conversation taller than a screen's row count can say still ends at its newest line.
///
/// note: the offset went to ratatui as a `u16`, which wraps: past 65,535 rows a chat following
/// the bottom showed rows from somewhere near its beginning instead.
#[tokio::test]
async fn a_conversation_past_sixty_five_thousand_rows_still_shows_its_end() {
    let mut harness = Harness::new([]);
    let mut long: String = (0..70_000).map(|n| format!("row {n}\n")).collect();
    long.push_str("the newest line");
    harness.app.kernel.push(ContextItem::user(long));

    let screen = harness.screen();
    assert!(harness.app.follow);
    assert!(screen.contains("the newest line"), "{screen}");
}

/// The prompt has the keys its help lines name and no others.
///
/// note: the text box's own keymap came along with it - `ctrl+u` undoing, `ctrl+k` cutting to the
/// end of the line, `ctrl+a` jumping to its start, `alt+backspace` taking out a word - and none of
/// it was on a help line. A chord pressed by mistake changed the message with nothing on the
/// screen to say why.
#[tokio::test]
async fn the_prompt_has_no_keys_the_help_does_not_name() {
    let mut harness = Harness::new([]);
    harness.type_in("one two").await;

    for chord in ['u', 'w', 'a', 'k', 'y', 'x', 'h', 'b', 'f'] {
        harness.chord(KeyCode::Char(chord)).await;
    }
    for chord in [KeyCode::Char('b'), KeyCode::Char('<'), KeyCode::Backspace] {
        harness.alt(chord).await;
    }
    // and the cursor did not move either, or this would not land on the end
    harness.press(KeyCode::Char('!')).await;
    assert_eq!(harness.app.input.lines(), ["one two!"]);

    // what the help does name still works
    harness.press(KeyCode::Home).await;
    harness.press(KeyCode::Delete).await;
    harness.press(KeyCode::End).await;
    harness.press(KeyCode::Backspace).await;
    harness.press(KeyCode::Left).await;
    harness.press(KeyCode::Left).await;
    harness.press(KeyCode::Backspace).await;
    harness.press(KeyCode::Right).await;
    harness.press(KeyCode::Char('?')).await;
    assert_eq!(harness.app.input.lines(), ["ne w?o"]);
}

/// `ctrl+left` and `ctrl+right` move the prompt's cursor a word at a time.
#[tokio::test]
async fn ctrl_and_an_arrow_move_the_prompt_cursor_by_a_word() {
    let mut harness = Harness::new([]);
    harness.type_in("one two three").await;

    harness.chord(KeyCode::Left).await;
    harness.press(KeyCode::Char('_')).await;
    assert_eq!(harness.app.input.lines(), ["one two _three"]);

    harness.chord(KeyCode::Left).await;
    harness.chord(KeyCode::Left).await;
    harness.press(KeyCode::Char('_')).await;
    assert_eq!(harness.app.input.lines(), ["one _two _three"]);

    harness.press(KeyCode::Home).await;
    harness.chord(KeyCode::Right).await;
    harness.press(KeyCode::Char('_')).await;
    assert_eq!(harness.app.input.lines(), ["one __two _three"]);
}

/// Thinking is on the chat while the turn is still arriving, beside the answer.
#[tokio::test]
async fn thinking_that_arrives_is_on_the_chat_while_the_turn_is_still_arriving() {
    let mut harness = Harness::new([]);

    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Reasoning("weighing it up".to_owned()),
    });
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("here is the answer".to_owned()),
    });

    let screen = harness.screen();
    assert!(screen.contains("weighing it up"), "{screen}");
    assert!(screen.contains("here is the answer"), "{screen}");
}

/// A thought that arrives after the answer has started is a line of its own.
///
/// note: the reason this asks about the *order* rather than about both words being on the screen.
/// `App::append` continues the line still arriving from the same speaker and starts one otherwise,
/// and a provider interleaves them freely - so a fragment that landed on the wrong line would
/// still put both words on the screen, in one row, with nothing wrong-looking about either.
#[tokio::test]
async fn a_thought_after_an_answer_is_a_line_of_its_own() {
    let mut harness = Harness::new([]);

    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Text("here is the answer".to_owned()),
    });
    harness.app.on_event(Event::ModelDelta {
        delta: Delta::Reasoning("and the thought behind it".to_owned()),
    });

    let said: Vec<_> = harness
        .app
        .loose
        .iter()
        .map(|entry| (entry.speaker, entry.text.as_str()))
        .collect();
    assert!(
        said.contains(&(Speaker::Model, "here is the answer")),
        "the answer is a line: {said:?}"
    );
    assert!(
        said.contains(&(Speaker::Reasoning, "and the thought behind it")),
        "and the thought that arrived after it is not written into that line: {said:?}"
    );
}

/// Saying over a line that was arriving ends it, keeps what it said, and tidies what the
/// provider left at the end of it.
///
/// note: the whole of what `App::close` is for, in the one shape a caller can see all three
/// halves of. It is reached by every path that ends a line - a note said over it, an interrupt, a
/// failure, the next request going out - and it is the only place an entry's `open` flag is ever
/// taken down, so a line that stayed open would go on joining the next fragment to it. A line
/// that was dropped instead would take the answer off the screen: it is the context item that
/// replaces it a moment later, and until then this is the only account of it there is.
#[tokio::test]
async fn saying_over_a_line_ends_it_and_keeps_what_it_said() {
    let mut harness = Harness::new([]);

    // a provider's fragments, with the whitespace it likes to end them on
    for fragment in ["the first half", " and ", "the second half\n\n"] {
        harness.app.on_event(Event::ModelDelta {
            delta: Delta::Text(fragment.to_owned()),
        });
    }
    assert!(
        harness.app.loose.iter().any(|entry| entry.open),
        "a line being written is still arriving"
    );

    harness.app.on_event(Event::Interrupted);

    let said: Vec<_> = harness
        .app
        .loose
        .iter()
        .map(|entry| (entry.speaker, entry.text.as_str(), entry.open))
        .collect();
    assert!(
        !said.iter().any(|(_, _, open)| *open),
        "nothing is still arriving once a line has been said over it: {said:?}"
    );
    assert!(
        said.contains(&(Speaker::Model, "the first half and the second half", false)),
        "what the fragments said is kept as one line, with what the provider left at the end of it \
         gone: {said:?}"
    );
    assert!(
        said.contains(&(Speaker::Note, "stopped", false)),
        "{said:?}"
    );
}

/// A call for a tool this session does not have is said out loud, by name, as an error rather
/// than as an answer.
///
/// note: the model is told about it too - the tool result carries the tools that are here - but
/// that is the half that goes back to the model and nothing on the screen said so. A person
/// watching a turn see nothing happen and no idea whether the model was refused or ignored is
/// left reading the trace.
#[tokio::test]
async fn a_call_for_a_tool_this_session_does_not_have_is_said_out_loud() {
    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "wibble", json!({}))]),
        ModelResponse::text("never mind"),
    ]);
    harness
        .app
        .kernel
        .add_tool(Arc::new(ConstTool::new("dig", "a bone")));

    harness.send("do the thing").await;
    harness.settle().await;

    let said = harness
        .app
        .loose
        .iter()
        .map(|entry| (entry.speaker, entry.text.as_str()))
        .collect::<Vec<_>>();
    let error = said
        .iter()
        .find(|(speaker, _)| *speaker == Speaker::Error)
        .unwrap_or_else(|| panic!("an error is said for a call that cannot run: {said:?}"));
    assert!(
        error.1.contains("wibble") && error.1.contains("not a tool here"),
        "and it names the tool: {}",
        error.1
    );
}
