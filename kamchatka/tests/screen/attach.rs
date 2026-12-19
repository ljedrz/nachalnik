//! `/attach`: what reaches the context, and what reaches the request.
//!
//! note: the point of these is the split. A file this program has a media type for goes in as
//! bytes and a file it does not goes in as text, and the two are worth different things to
//! everything downstream - one is countable, readable in the pane and compactable, the other is
//! none of those and has to say so. A test that only checked an item arrived would pass for the
//! version that base64'd a markdown file.

use nachalnik::ModelResponse;

use crate::{common::scratch, harness::Harness};

/// A PNG's first eight bytes, which are not valid UTF-8 and are not meant to be.
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Markdown goes in as text: counted, and readable where anybody looks for it.
#[tokio::test]
async fn a_markdown_file_is_attached_as_text() {
    let dir = scratch("attach-text");
    let path = dir.join("notes.md");
    std::fs::write(&path, "# what happened\n\nthe cache was cold.\n").expect("written");

    let mut harness = Harness::new([ModelResponse::text("read it")]);
    harness.send(&format!("/attach {}", path.display())).await;

    // the chat says what went in by reading the item, so there is one account of it and not two
    let screen = harness.flat();
    assert!(
        screen.contains("notes.md (file), 10 tokens"),
        "the derived line should name the file and what it costs: {screen}"
    );
    assert!(
        !screen.contains("nothing here can price"),
        "text is priced like anything else: {screen}"
    );
    // once, not twice: the event that announced a file and the line derived from the item were
    // both on the chat, one above the other, for every -f and every /attach
    assert_eq!(
        screen.matches("notes.md").count(),
        1,
        "one account of one item: {screen}"
    );

    let items = harness.app.kernel.items();
    let item = items.last().expect("the attachment");
    assert_eq!(
        item.content.as_text(),
        Some("# what happened\n\nthe cache was cold.\n"),
        "markdown is text and belongs in the context as text"
    );
    // and so it is priced like anything else, and says nothing is missing
    assert!(item.tokens > 0, "text is countable");
    assert_eq!(item.uncounted, 0);
}

/// A PDF goes in as bytes, and everything that reads a number afterwards says it could not.
///
/// note: the media type comes from the extension rather than from the content, which is the
/// decision this pins. An uncompressed PDF is valid UTF-8 for pages at a time, so a program that
/// asked "is this text?" would send the model PDF source - and the endpoint has a part that would
/// have carried the document.
#[tokio::test]
async fn a_pdf_is_attached_as_bytes_and_nothing_pretends_to_price_it() {
    let dir = scratch("attach-bytes");
    let path = dir.join("results.pdf");
    std::fs::write(
        &path,
        b"%PDF-1.4\nnot really a pdf, but it is not text either\n",
    )
    .expect("written");

    let mut harness = Harness::new([ModelResponse::text("read it")]);
    harness.send(&format!("/attach {}", path.display())).await;

    let screen = harness.flat();
    assert!(
        screen.contains("results.pdf (file) [application/pdf,"),
        "the line should name what went in: {screen}"
    );
    // the tokens on it are the path travelling beside the payload; the payload itself is the
    // piece nobody could put a number on, and the line says which is which
    assert!(
        screen.contains("tokens and 1 piece(s) nothing here can price"),
        "a `0` nobody explained is the one number here that reads as good news: {screen}"
    );

    let items = harness.app.kernel.items();
    let item = items.last().expect("the attachment");
    let blobs = item.content.blobs();
    let blob = blobs.first().expect("a blob");
    assert_eq!(&*blob.media_type, "application/pdf");
    // the name the producer knew, which is the one thing that can reach a `file` part's filename
    assert_eq!(
        blob.meta.get("name").and_then(|n| n.as_str()),
        Some("results.pdf")
    );
    assert_eq!(item.uncounted, 1, "one piece of it has no number on it");

    // and the whole budget says so, which is what `Shedder` reads to decide it should run at all
    assert!(!harness.app.kernel.budget().fully_counted());

    // not pinned: a file brought into a conversation gets old like anything else in it, and
    // `-f` is the one that means "this is part of the setup"
    assert_eq!(item.state, nachalnik::ContextState::Active);
}

/// An empty file attached as a picture goes in, and the person is told what it will cost and how
/// to take it back out.
///
/// note: attaching one is the person's call, so it is not refused - but the endpoint refuses every
/// request carrying it, in its own words and naming no item, and a session that answers nothing
/// after an `/attach` with no word about why is one nobody can get out of.
#[tokio::test]
async fn an_empty_picture_goes_in_and_says_what_it_will_cost() {
    let dir = scratch("attach-empty");
    let empty = dir.join("empty.png");
    std::fs::write(&empty, b"").expect("written");
    let whole = dir.join("whole.png");
    std::fs::write(&whole, PNG).expect("written");

    let mut harness = Harness::new([ModelResponse::text("read it")]);
    harness.send(&format!("/attach {}", empty.display())).await;
    harness.send(&format!("/attach {}", whole.display())).await;

    let items = harness.app.kernel.items();
    let attached: Vec<_> = items
        .iter()
        .filter(|item| !item.content.blobs().is_empty())
        .collect();
    assert_eq!(attached.len(), 2, "both went in");

    let screen = harness.flat();
    assert!(
        screen.contains("empty.png is empty"),
        "the empty one is named: {screen}"
    );
    assert!(
        screen.contains(&format!("`/exclude {}`", attached[0].id)),
        "with the way out: {screen}"
    );
    assert!(
        !screen.contains("whole.png is empty"),
        "and one with something in it is not: {screen}"
    );
}

/// The path travels with the payload, because the projector cannot label a reference that is not
/// text and the model would otherwise be handed a document with no name.
#[tokio::test]
async fn an_attachment_tells_the_model_which_file_it_was() {
    let dir = scratch("attach-named");
    let path = dir.join("diagram.png");
    std::fs::write(&path, PNG).expect("written");

    let mut harness = Harness::new([ModelResponse::text("looking")]);
    harness.send(&format!("/attach {}", path.display())).await;

    let request = harness
        .app
        .kernel
        .preview_request()
        .expect("a request with an attachment in it");
    let carried = request
        .messages
        .iter()
        .filter_map(|message| message.content.as_ref())
        .any(|content| content.to_text().contains("diagram.png"));

    assert!(
        carried,
        "the name is not in the request: {:?}",
        request.messages
    );
}

/// The context pane's busiest column says what the payload is, not what the label already said.
///
/// note: this is what decides the order of the two blocks. That column shows the *first line* of
/// `to_text()`, so with the path first every attachment reads back the label from two columns
/// over, clipped to fit, and what the payload actually is sits on a second line nothing displays.
#[tokio::test]
async fn the_context_pane_says_what_an_attachment_is() {
    use kamchatka::app::Tab;

    let dir = scratch("attach-pane");
    let path = dir.join("diagram.png");
    std::fs::write(&path, PNG).expect("written");

    let mut harness = Harness::new([ModelResponse::text("looking")]);
    harness.send(&format!("/attach {}", path.display())).await;
    harness.tab(Tab::Context);

    let screen = harness.flat();
    assert!(
        screen.contains("[image/png,"),
        "the row should say what it is carrying: {screen}"
    );
    // and the `+`, because the figure beside it is a floor
    assert!(
        screen.contains("+ "),
        "an unpriced row is marked as one: {screen}"
    );
}

/// A file and a question about it are one thing to type, and go out as one request.
///
/// note: which is the ordinary way to want this. Attaching and then asking works too - the file
/// is in the context either way - but it is two lines and two enters for what a person doing it
/// in any other chat does once.
#[tokio::test]
async fn a_file_and_the_question_about_it_go_in_together() {
    let dir = scratch("attach-and-ask");
    let path = dir.join("notes.md");
    std::fs::write(&path, "the cache was cold.").expect("written");

    let mut harness = Harness::new([ModelResponse::text("it says the cache was cold")]);
    harness
        .send(&format!("/attach {} what happened?", path.display()))
        .await;
    harness.settle().await;

    let items = harness.app.kernel.items();
    assert_eq!(
        items[0].content.as_text(),
        Some("the cache was cold."),
        "the file goes in first, so the question is asked about something already there"
    );
    assert_eq!(items[1].content.as_text(), Some("what happened?"));

    // one turn, and the file was in the request that started it
    let screen = harness.flat();
    assert!(
        screen.contains("it says the cache was cold"),
        "the question should have been sent: {screen}"
    );
    let requests = harness
        .app
        .kernel
        .history()
        .iter()
        .filter(|record| record.event.name() == "model.requested")
        .count();
    assert_eq!(requests, 1, "one request, not one for each: {screen}");
}

/// A path with a space in it is a path, not a path and a question.
#[tokio::test]
async fn a_path_with_a_space_is_still_a_path() {
    let dir = scratch("attach-spaces");
    let path = dir.join("my notes.md");
    std::fs::write(&path, "written down").expect("written");

    let mut harness = Harness::new([ModelResponse::text("unreached")]);
    harness.send(&format!("/attach {}", path.display())).await;

    let items = harness.app.kernel.items();
    assert_eq!(
        items.last().expect("the attachment").content.as_text(),
        Some("written down"),
        "splitting on the first space would have looked for a file called `my`"
    );
    assert!(!harness.app.busy, "nothing was asked, so nothing was sent");
}

/// And a path with a space in it, followed by a question, is that path and that question.
#[tokio::test]
async fn a_path_with_a_space_and_a_question_is_both() {
    let dir = scratch("attach-spaces-asked");
    let path = dir.join("my notes.md");
    std::fs::write(&path, "written down").expect("written");

    let mut harness = Harness::new([ModelResponse::text("it says written down")]);
    harness
        .send(&format!("/attach {} what does it say?", path.display()))
        .await;
    harness.settle().await;

    let items = harness.app.kernel.items();
    assert_eq!(
        items[0].content.as_text(),
        Some("written down"),
        "the first word alone is a file called `my`: {}",
        harness.screen()
    );
    assert_eq!(items[1].content.as_text(), Some("what does it say?"));
}

/// A file this program has no media type for and cannot read as text is refused, rather than
/// guessed at.
///
/// note: the refusal is the feature. A media type is a claim about what the bytes are, and one
/// invented here would build a request the model cannot read and an error message from the
/// endpoint about a shape rather than about a file.
#[tokio::test]
async fn bytes_with_no_media_type_are_refused_and_the_context_is_unchanged() {
    let dir = scratch("attach-unknown");
    let path = dir.join("core.dump");
    std::fs::write(&path, PNG).expect("written");

    let mut harness = Harness::new([ModelResponse::text("unreached")]);
    let before = harness.app.kernel.items().len();
    harness.send(&format!("/attach {}", path.display())).await;

    let screen = harness.flat();
    assert!(
        screen.contains("could not read") && screen.contains("core.dump"),
        "the refusal should name the file and what went wrong: {screen}"
    );
    assert_eq!(
        harness.app.kernel.items().len(),
        before,
        "a refused attachment must not leave half of itself in the context"
    );
}

/// Only a file is attached; a device, a pipe or a link to one is refused before it is read.
///
/// note: a length of nothing is what every one of them reports, so the size check passed them
/// and the read went on until they ended - forever for a pipe nobody writes to, and until memory
/// ran out for `/dev/zero`, on the thread the session runs on. `/dev/null` is the one of them a
/// test can read without either, and it is refused by the same question.
#[tokio::test]
async fn a_device_is_refused_rather_than_read() {
    let dir = scratch("attach-device");
    let linked = dir.join("empty.md");
    std::os::unix::fs::symlink("/dev/null", &linked).expect("a link");

    let mut harness = Harness::new([ModelResponse::text("unreached")]);
    for path in [std::path::Path::new("/dev/null"), &linked] {
        harness.send(&format!("/attach {}", path.display())).await;

        let screen = harness.flat();
        assert!(
            screen.contains(&format!("{} is not a file", path.display())),
            "{screen}"
        );
    }
    assert!(harness.app.kernel.items().is_empty(), "nothing went in");
}

/// A file sitting exactly on the ceiling is attached whole, because that is what the ceiling is.
///
/// note: `MOST` is the figure the refusal quotes, so a file of exactly that many bytes is where a
/// mistake in either of the three comparisons shows: `>=` where the cap is `>` refuses the last
/// file that fits, and a read capped below `MOST + 1` hands back a file with its tail missing,
/// which is a payload the model is asked to read as if it were all of it.
#[tokio::test]
async fn a_file_at_the_ceiling_goes_in_whole() {
    const MOST: usize = 16 * 1024 * 1024;

    let dir = scratch("attach-ceiling");
    let path = dir.join("wall-of-text.md");
    std::fs::write(&path, "a".repeat(MOST)).expect("written");

    let mut harness = Harness::new([ModelResponse::text("unreached")]);
    harness.send(&format!("/attach {}", path.display())).await;

    let items = harness.app.kernel.items();
    let item = items.last().expect("the attachment went in");
    assert_eq!(
        item.content.as_text().map(str::len),
        Some(MOST),
        "the cap is the most a file may be, not the most but one, and the whole of it arrives"
    );
}

/// A file over the ceiling is refused, and the sentence quotes the file that was named.
///
/// note: the size in that sentence is what somebody reads to decide whether to reach for a
/// splitter, so it is the length of the file they named rather than of what was read of it - which
/// is what the second check has, and the first is here because of that.
#[tokio::test]
async fn a_file_over_the_ceiling_is_refused_and_says_how_large_it_is() {
    let dir = scratch("attach-over-ceiling");
    let path = dir.join("a-talk.mp4");
    std::fs::write(&path, vec![0_u8; 20 * 1024 * 1024]).expect("written");

    let mut harness = Harness::new([ModelResponse::text("unreached")]);
    harness.send(&format!("/attach {}", path.display())).await;

    let screen = harness.flat();
    assert!(
        screen.contains("is 20 MB"),
        "the refusal should quote the file that was named: {screen}"
    );
    assert!(
        harness.app.kernel.items().is_empty(),
        "nothing of a refused file goes in: {screen}"
    );
}

/// `/note` is the same act with a message instead of a file: it goes in, and nothing is sent.
///
/// note: what is checked is the *absence* of a turn as much as the presence of an item. The
/// harness holds one scripted answer, and a `/note` that started a turn would spend it - so the
/// question asked afterwards would be answered by a session with nothing left to say.
#[tokio::test]
async fn a_note_goes_into_the_context_without_asking_for_an_answer() {
    let mut harness = Harness::new([ModelResponse::text("understood")]);
    harness.send("/note the CI runner has no network").await;

    let items = harness.app.kernel.items();
    let item = items.last().expect("the note");
    assert_eq!(item.content.as_text(), Some("the CI runner has no network"));
    assert_eq!(
        item.kind.name(),
        "reference",
        "not a turn of the conversation"
    );
    assert_eq!(
        item.source, "memory",
        "which is what `/exclude memories` names"
    );
    assert_eq!(
        item.label, "note",
        "and what the model reads in front of it"
    );
    assert_eq!(
        item.state,
        nachalnik::ContextState::Active,
        "not pinned - `p` is how that is said, as for an attachment"
    );

    // nothing was sent: the scripted answer is still waiting for the question that comes next
    assert!(!harness.app.busy, "a note does not start a turn");
    assert_eq!(
        harness.app.kernel.items().len(),
        1,
        "one item, and no turn under it"
    );

    // and the chat says what went in by reading the item, once, as an attachment does
    let screen = harness.flat();
    assert!(screen.contains("note (memory)"), "{screen}");
}

/// A note with nothing in it says what the command is for rather than pushing an empty item.
#[tokio::test]
async fn an_empty_note_is_an_explanation_rather_than_an_item() {
    let mut harness = Harness::new([]);
    harness.send("/note").await;

    assert!(harness.app.kernel.items().is_empty(), "nothing went in");
    let screen = harness.flat();
    assert!(
        screen.contains("without being asked to answer it"),
        "{screen}"
    );
}

/// A note is refused while a turn is *waiting on an answer*, which is not the same as a turn
/// running.
///
/// note: the state in which the turn has stopped to ask but has not ended, and the half of the
/// guard it is easy to lose. `/attach` and `/note` both refuse a push into a running turn because
/// an item that lands there sits between a call and the result that has to follow it, which is a
/// shape most APIs reject outright - and a turn parked on a question is in the middle of exactly
/// such a pair. It is the second half of the condition, checked here on its own: the turn is
/// resting, so `busy` is false, and only the pending call says no.
#[tokio::test]
async fn a_note_waits_for_a_question_to_be_answered() {
    use crossterm::event::KeyCode;
    use nachalnik::{Capability, test::call};
    use serde_json::json;
    use std::sync::Arc;

    let mut harness = Harness::new([
        ModelResponse::tool_calls(vec![call("c1", "dig", json!({ "where": "here" }))]),
        ModelResponse::text("a bone"),
    ]);
    harness.app.kernel.add_tool(Arc::new(
        nachalnik::test::ConstTool::new("dig", "a bone")
            .with_capabilities([Capability::exec("run")]),
    ));

    harness.send("dig somewhere").await;
    harness.settle().await;

    // the turn is parked on the question rather than running: this is the half of the guard that
    // has to hold on its own
    assert!(!harness.app.busy, "the turn is waiting, not running");
    assert_eq!(
        harness.app.kernel.pending_permissions().len(),
        1,
        "and a call is still unanswered"
    );

    // the same line handed straight in, which is what a client down a pipe does and what the
    // keys cannot do here: a question takes them
    let reply = harness
        .app
        .submit("/note something the model should have")
        .await;
    let said = reply
        .said
        .iter()
        .map(|entry| entry.text.to_string())
        .collect::<Vec<_>>();
    assert!(
        said.iter()
            .any(|line| line.contains("not while a turn is running")),
        "the note was refused: {said:?}"
    );
    assert!(
        !harness
            .app
            .kernel
            .items()
            .iter()
            .any(|item| item.label == "note"),
        "and nothing went in beside a call waiting for its result"
    );

    // the same line once the question is answered, which is the other half of the command's job
    harness.answer(KeyCode::Char('n')).await;
    harness.settle().await;
    harness.send("/note something the model should have").await;
    assert!(
        harness
            .app
            .kernel
            .items()
            .iter()
            .any(|item| item.label == "note"),
        "once the turn is over it goes in"
    );
}

/// Nothing is attached in the middle of a turn, for the reason a message is not sent into one.
#[tokio::test]
async fn an_attachment_waits_for_the_turn_to_end() {
    let dir = scratch("attach-busy");
    let path = dir.join("notes.md");
    std::fs::write(&path, "nothing much").expect("written");

    let mut harness = Harness::new([ModelResponse::text("thinking")]);
    harness.send("go").await;
    // mid-turn: the answer has not been recorded yet
    harness.send(&format!("/attach {}", path.display())).await;

    let screen = harness.screen();
    assert!(
        screen.contains("not while a turn is running"),
        "an item pushed now lands between a call and its result: {screen}"
    );
}

/// `/download` typed at the session's own screen sends nothing anywhere: the file is already on
/// this machine, so it says where, and that the command is for the web page and `--connect`.
#[tokio::test]
async fn a_download_at_the_sessions_own_screen_says_where_the_file_is() {
    let dir = scratch("download-here");
    let path = dir.join("report.pdf");
    std::fs::write(&path, PNG).expect("written");

    let mut harness = Harness::new([]);
    harness.send(&format!("/download {}", path.display())).await;

    let screen = harness.flat();
    assert!(screen.contains("on this machine already"), "{screen}");
    assert!(
        harness.app.offered.is_none(),
        "nothing is waiting to be sent"
    );
}
