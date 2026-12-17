//! Undo and redo: one operation, one checkpoint.
//!
//! note: what counts as an operation is the subject. `push_all` over eight files is one, a
//! `set_state` over eight ids is one, a recorded turn is one - and an operation that changes
//! nothing takes no checkpoint at all, which is what stops a `u` spending itself on a command
//! that did nothing. The replacement test is here rather than with the items because an
//! overwritten text is the one thing an undo stack is the only way back to.

use std::sync::Arc;

use nachalnik::{
    BytesPerToken, Config, ContextId, ContextItem, ContextState, Event, Kernel, ModelResponse,
    test::{AllowAll, ConstTool, ScriptedProvider, call},
};
use serde_json::{Value, json};

use crate::{common::drain, kernel, select};

#[test]
fn undo_reverts_a_whole_operation() {
    let kernel = kernel();
    kernel.push(ContextItem::file("src/a.rs", "a"));
    kernel.push(ContextItem::file("src/b.rs", "b"));
    kernel.push(ContextItem::file("src/c.rs", "c"));

    let files = select(&kernel, "files");
    assert_eq!(
        kernel
            .set_state(files, ContextState::Excluded, None)
            .changed
            .len(),
        3
    );
    assert_eq!(kernel.with_context(|c| c.projected().count()), 0);

    assert!(kernel.undo().unwrap());
    assert_eq!(
        kernel.with_context(|c| c.projected().count()),
        3,
        "one undo puts all three back"
    );

    // undo walks back the additions, too
    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.items().len(), 2);
}

/// Moving items into several states at once is one operation, and one undo puts every one back.
#[test]
fn a_move_into_several_states_is_one_undo() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    let b = kernel.push(ContextItem::file("src/b.rs", "b"));
    let c = kernel.push(ContextItem::file("src/c.rs", "c"));
    kernel.set_state([c], ContextState::Excluded, None);
    let missing = ContextId(99);

    let change = kernel.set_states([
        (a, ContextState::Excluded, Some("not needed".to_owned())),
        (b, ContextState::Pinned, None),
        (c, ContextState::Excluded, None),
        (missing, ContextState::Active, None),
    ]);
    assert_eq!(change.changed, [a, b]);
    assert_eq!(change.unchanged, [c], "already where it was asked to go");
    assert_eq!(change.unknown, [missing]);
    assert_eq!(kernel.item(a).unwrap().state, ContextState::Excluded);
    assert_eq!(
        kernel.item(a).unwrap().note.as_deref(),
        Some("not needed"),
        "each item with its own note"
    );
    assert_eq!(kernel.item(b).unwrap().state, ContextState::Pinned);

    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.item(a).unwrap().state, ContextState::Active);
    assert_eq!(kernel.item(b).unwrap().state, ContextState::Active);
    assert_eq!(
        kernel.item(c).unwrap().state,
        ContextState::Excluded,
        "the one undo took back the move and nothing before it"
    );

    // and a move that changes nothing spends nothing
    assert!(
        kernel
            .set_states([(c, ContextState::Excluded, None)])
            .is_empty()
    );
    assert!(
        kernel.undo().unwrap(),
        "the exclusion of `c` is still the next undo"
    );
    assert_eq!(kernel.item(c).unwrap().state, ContextState::Active);
}

/// An item named twice in one move is moved twice, and ends where the second change puts it, even
/// when that is where it started.
#[test]
fn an_item_named_twice_ends_in_the_second_state() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));

    let change = kernel.set_states([
        (a, ContextState::Pinned, Some("for now".to_owned())),
        (a, ContextState::Active, None),
    ]);
    assert_eq!(change.changed, [a, a]);
    assert!(change.unchanged.is_empty(), "{:?}", change.unchanged);
    assert_eq!(kernel.item(a).unwrap().state, ContextState::Active);
    assert_eq!(kernel.item(a).unwrap().note, None);
}

/// What a kernel is built with is where its undo history starts, and is announced all the same.
#[test]
fn a_kernel_built_with_items_has_nothing_to_undo() {
    let kernel = Kernel::with_items(
        Config::default(),
        [
            ContextItem::system("be brief").pinned(),
            ContextItem::file("src/a.rs", "a"),
        ],
    );

    assert_eq!(kernel.items().len(), 2);
    assert_eq!(kernel.items()[0].state, ContextState::Pinned);
    assert!(
        !kernel.undo().unwrap(),
        "the setup is not an operation to take back"
    );
    assert_eq!(kernel.items().len(), 2);

    let said: Vec<&str> = kernel
        .history()
        .iter()
        .map(|record| record.event.name())
        .collect();
    assert_eq!(
        said,
        [
            "session.started",
            "context.added",
            "context.changed",
            "context.added"
        ],
        "announced as pushes would be, the pin included"
    );

    // and what comes after is undone as ever
    kernel.push(ContextItem::user("hello"));
    assert!(kernel.undo().unwrap());
    assert!(!kernel.undo().unwrap());
}

#[test]
fn undo_depth_is_configurable() {
    let kernel = Kernel::new(Config {
        context_undo_depth: 0,
        ..Default::default()
    });
    kernel.push(ContextItem::user("hi"));

    assert!(!kernel.undo().unwrap());
}

/// The undo history keeps the last `context_undo_depth` operations and lets older ones go, and
/// undoing all of them and redoing all of them comes back to where it started.
#[test]
fn undo_keeps_as_many_operations_as_its_depth() {
    let kernel = Kernel::new(Config {
        context_undo_depth: 2,
        ..Default::default()
    });
    for said in ["one", "two", "three", "four"] {
        kernel.push(ContextItem::user(said));
    }

    assert_eq!(kernel.with_context(|c| c.undo_len()), 2);
    assert!(kernel.undo().unwrap());
    assert!(kernel.undo().unwrap());
    assert!(
        !kernel.undo().unwrap(),
        "only the last two operations are kept"
    );
    assert_eq!(kernel.items().len(), 2);

    assert!(kernel.redo().unwrap());
    assert!(kernel.redo().unwrap());
    assert!(!kernel.redo().unwrap());
    assert_eq!(kernel.items().len(), 4);
}

#[test]
fn an_operation_that_does_nothing_does_not_spend_an_undo() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    kernel.set_state([a], ContextState::Excluded, Some("too big".into()));

    let depth = kernel.with_context(|c| c.undo_len());

    // a replace of something that is not there, a replace with what the item already says, and a
    // state change that is already true
    assert!(kernel.replace(ContextId(999), "nope").is_err());
    assert!(kernel.replace(a, "a").is_ok());
    assert!(
        kernel
            .set_state([a], ContextState::Excluded, Some("too big".into()))
            .is_empty()
    );
    assert!(
        kernel
            .set_state([ContextId(999)], ContextState::Active, None)
            .is_empty()
    );
    assert_eq!(
        kernel.with_context(|c| c.undo_len()),
        depth,
        "a failed operation that spends an undo makes the next one walk back somebody else's work"
    );

    // so the one undo available still reverts the exclusion, as the user would expect
    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.item(a).unwrap().state, ContextState::Active);
}

/// A recount that moves no figure leaves the items as they were, to an undo as much as anybody.
///
/// note: `kamchatka` recounts after every turn, so an item a recount copied without changing
/// read as changed on every undo after it: undoing one push named the whole context.
#[test]
fn a_recount_that_moves_no_figure_changes_nothing_an_undo_reports() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    let b = kernel.push(ContextItem::file("src/b.rs", "b"));
    kernel.recount();

    let mut events = kernel.subscribe();
    assert!(kernel.undo().unwrap());
    let Some(Event::ContextUndone {
        removed, changed, ..
    }) = events.try_recv().ok()
    else {
        panic!("an undo is a context change like any other")
    };
    assert_eq!(removed, vec![b]);
    assert!(
        changed.is_empty(),
        "{a} was recounted to the figure it had, which is not a change: {changed:?}"
    );
}

/// A recount that does move a figure is not something an undo reverts either, and what an undo
/// or a redo brings back is counted by the counter in force rather than the one it was
/// checkpointed under.
///
/// note: `kamchatka` recalibrates after every turn, which moves every figure, and the copies the
/// recount made read as changed to every undo after it - undoing one answer named most of the
/// context - while the items put back carried figures on a scale no longer in force.
#[test]
fn a_recount_that_moves_figures_is_not_what_an_undo_reverts() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a".repeat(400)));
    let b = kernel.push(ContextItem::file("src/b.rs", "b".repeat(400)));
    let was = kernel.item(a).unwrap().tokens;
    kernel.set_counter(Arc::new(BytesPerToken { bytes_per_token: 1 }));
    let counted = kernel.item(a).unwrap().tokens;
    assert_ne!(
        was, counted,
        "the recount has to move a figure for this to test anything"
    );

    let mut events = kernel.subscribe();
    assert!(kernel.undo().unwrap());
    let Some(Event::ContextUndone {
        removed, changed, ..
    }) = events.try_recv().ok()
    else {
        panic!("an undo is a context change like any other")
    };
    assert_eq!(removed, vec![b]);
    assert!(
        changed.is_empty(),
        "{a} was only recounted, which is not a change an undo reverts: {changed:?}"
    );
    assert_eq!(
        kernel.item(a).unwrap().tokens,
        counted,
        "what came back is counted by the counter in force"
    );

    kernel.set_counter(Arc::new(BytesPerToken { bytes_per_token: 2 }));
    let counted = kernel.item(a).unwrap().tokens;
    let mut events = kernel.subscribe();
    assert!(kernel.redo().unwrap());
    let Some(Event::ContextRedone {
        restored, changed, ..
    }) = events.try_recv().ok()
    else {
        panic!("a redo is a context change like any other")
    };
    assert_eq!(restored, vec![b]);
    assert!(changed.is_empty(), "{changed:?}");
    assert_eq!(kernel.item(a).unwrap().tokens, counted);
    assert_eq!(
        kernel.item(b).unwrap().tokens,
        counted,
        "and so is what a redo puts back"
    );
}

/// What an undo or a redo counts is said out loud, and only when the count moved.
///
/// note: the items a checkpoint holds were counted by the counter in force when they were pushed,
/// and a session that recalibrates counts them on a scale that has moved since - so what comes
/// back is a different figure, written to the items without a word about it. The two halves go
/// together: a recount that moved nothing is silence, because a client told the figures had
/// changed when they had not learns to ignore the event.
#[test]
fn an_undo_says_it_recounted_only_when_a_figure_moved() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a".repeat(400)));
    kernel.push(ContextItem::file("src/b.rs", "b".repeat(400)));
    let was = kernel.item(a).unwrap().tokens;
    kernel.set_counter(Arc::new(BytesPerToken { bytes_per_token: 1 }));
    let counted = kernel.item(a).unwrap().tokens;
    assert_ne!(
        was, counted,
        "the recount has to move a figure for this to test anything"
    );

    // what came back carries the figure it was checkpointed under, and the figure it is counted at
    // now - and a client reading the log has to be told the two differ rather than left holding
    // the first without knowing about the second. The undo leaves one item, so the two figures
    // are that item's: the one on the checkpoint `set_counter` did not reach, and the one the
    // counter in force puts there instead.
    let mut events = kernel.subscribe();
    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.items().len(), 1);
    let said = drain(&mut events);
    let recount = said
        .iter()
        .find_map(|event| match event {
            Event::ContextRecounted {
                tokens_before,
                tokens_after,
            } => Some((*tokens_before, *tokens_after)),
            _ => None,
        })
        .expect("an undo that recounted says so");
    assert_eq!(recount.0, was, "the items as they were checkpointed");
    assert_eq!(recount.1, counted, "and counted on the scale in force");

    // and one that moved no figure is not announced, so an undo restoring what is already there
    // does not spend a recount saying the figures did not change
    kernel.push(ContextItem::file("src/c.rs", "c".repeat(400)));
    let mut events = kernel.subscribe();
    assert!(kernel.undo().unwrap());
    assert!(
        !drain(&mut events)
            .iter()
            .any(|event| matches!(event, Event::ContextRecounted { .. })),
        "a recount that moved nothing is not something to say out loud"
    );
}

#[test]
fn an_undo_says_what_it_did() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    let b = kernel.push(ContextItem::file("src/b.rs", "b"));
    kernel.set_state([a, b], ContextState::Excluded, Some("too big".into()));

    let mut events = kernel.subscribe();

    // undoing the exclusion reverts two items and removes none
    assert!(kernel.undo().unwrap());
    let Some(Event::ContextUndone {
        items,
        removed,
        changed,
    }) = events.try_recv().ok()
    else {
        panic!("an undo is a context change like any other")
    };
    assert_eq!(items, 2);
    assert!(removed.is_empty());
    assert_eq!(
        changed,
        vec![a, b],
        "a client can render exactly what came back"
    );

    // undoing the addition takes an item back out of existence, and says so
    assert!(kernel.undo().unwrap());
    let Some(Event::ContextUndone {
        items,
        removed,
        changed,
    }) = events.try_recv().ok()
    else {
        panic!()
    };
    assert_eq!(items, 1);
    assert_eq!(removed, vec![b]);
    assert!(changed.is_empty());

    // and an undo with nothing to undo is not an event
    while kernel.undo().unwrap() {
        let _ = events.try_recv();
    }
    assert!(events.try_recv().is_err());
}

/// An item whose metadata an undo put back is one it changed, though nothing else about it moved.
///
/// note: `annotate` takes no checkpoint of its own, so the annotation rides with the operation
/// before it, and one undo takes back both. Only `meta` differs on the item it was on, so this
/// holds every field of the comparison an undo makes to say what it changed, not only the state.
#[test]
fn an_undo_names_an_item_whose_metadata_it_put_back() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    kernel.push(ContextItem::file("src/b.rs", "b"));
    kernel.annotate(a, json!({ "expendable": true })).unwrap();

    let mut events = kernel.subscribe();
    assert!(kernel.undo().unwrap());
    let Some(Event::ContextUndone {
        removed, changed, ..
    }) = events.try_recv().ok()
    else {
        panic!("an undo is a context change like any other")
    };
    assert_eq!(removed, vec![ContextId(2)], "b was never annotated");
    assert_eq!(
        changed,
        vec![a],
        "the metadata came back to what it was, so the item did change"
    );
    assert_eq!(kernel.item(a).unwrap().meta, Value::Null);
}

#[test]
fn naming_nothing_is_not_the_same_as_changing_nothing() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));

    let done = kernel.set_state([a, ContextId(999)], ContextState::Excluded, None);
    assert_eq!(done.changed, vec![a]);
    assert_eq!(done.unknown, vec![ContextId(999)], "so a client can say so");
    assert!(done.unchanged.is_empty());

    // asking again: the item is where it was asked to be, and 999 still does not exist
    let again = kernel.set_state([a, ContextId(999)], ContextState::Excluded, None);
    assert!(again.changed.is_empty());
    assert_eq!(again.unchanged, vec![a]);
    assert_eq!(again.unknown, vec![ContextId(999)]);

    // and `is_empty` is about what moved, not about how much else the answer has to say
    assert!(!done.is_empty());
    assert!(again.is_empty());
}

#[test]
fn a_redo_puts_back_what_an_undo_took() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    let b = kernel.push(ContextItem::file("src/b.rs", "b"));
    kernel.set_state([a, b], ContextState::Excluded, Some("too big".into()));

    let mut events = kernel.subscribe();

    assert!(kernel.undo().unwrap());
    assert!(
        kernel.item(a).unwrap().is_projected(),
        "the exclusion is off"
    );
    let _ = events.try_recv();

    assert!(
        kernel.redo().unwrap(),
        "and losing work to a mis-click is not control"
    );
    let Some(Event::ContextRedone {
        items,
        restored,
        changed,
    }) = events.try_recv().ok()
    else {
        panic!("a redo is announced like anything else")
    };
    assert_eq!(items, 2);
    assert!(restored.is_empty());
    assert_eq!(changed, vec![a, b]);
    assert_eq!(kernel.item(a).unwrap().state, ContextState::Excluded);
    assert_eq!(kernel.item(a).unwrap().note.as_deref(), Some("too big"));

    // undoing the addition and redoing it brings the item itself back
    assert!(kernel.undo().unwrap());
    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.items().len(), 1);
    let _ = drain(&mut events);

    assert!(kernel.redo().unwrap());
    let Some(Event::ContextRedone { restored, .. }) = events.try_recv().ok() else {
        panic!()
    };
    assert_eq!(restored, vec![b]);
    assert_eq!(kernel.items().len(), 2);

    // and a redo hands its snapshot back to the undo history without spending any of it: walking
    // back still reaches the empty context the first push was made to
    while kernel.undo().unwrap() {}
    assert!(
        kernel.items().is_empty(),
        "a redo cost the context its oldest operation"
    );
}

#[test]
fn doing_something_new_makes_the_undone_future_unreachable() {
    let kernel = kernel();
    kernel.push(ContextItem::file("src/a.rs", "a"));
    kernel.push(ContextItem::file("src/b.rs", "b"));

    assert!(kernel.undo().unwrap());
    assert_eq!(kernel.with_context(|c| c.redo_len()), 1);

    // a redo that reached across this would be overwriting it, not restoring anything
    kernel.push(ContextItem::file("src/c.rs", "c"));
    assert_eq!(kernel.with_context(|c| c.redo_len()), 0);
    assert!(!kernel.redo().unwrap());
}

#[test]
fn a_set_of_files_is_one_thing_the_user_did() {
    let kernel = kernel();
    let ids = kernel.push_all([
        ContextItem::file("src/a.rs", "a"),
        ContextItem::file("src/b.rs", "b"),
        ContextItem::file("src/c.rs", "c"),
    ]);

    assert_eq!(ids.len(), 3);
    assert_eq!(
        kernel.with_context(|c| c.undo_len()),
        1,
        "three pushes would have spent three of the sixteen the user has"
    );
    assert!(kernel.undo().unwrap());
    assert!(kernel.items().is_empty());

    assert!(kernel.push_all([]).is_empty());
}

/// And so is dropping a turn's calls. The model asked for three tools and somebody said no, which
/// is one thing that happened: a checkpoint each would make a single `undo` take back one refusal
/// and leave the other two, so the model would be looking at a turn where two of its calls were
/// answered and one was never mentioned. It is also what the depth is measured against - a model
/// asking for sixteen tools would otherwise spend the whole undo history on one keystroke.
#[tokio::test]
async fn cancelling_a_turn_s_calls_is_one_thing_the_user_did() {
    let kernel = kernel();
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![
            call("c1", "shell", json!({ "cmd": "a" })),
            call("c2", "shell", json!({ "cmd": "b" })),
            call("c3", "shell", json!({ "cmd": "c" })),
        ]),
    ])));
    kernel.add_tool(Arc::new(ConstTool::new("shell", "it ran!")));
    kernel.push(ContextItem::user("do three things"));

    // one step: the calls are prepared and nothing has run
    kernel.step().await.unwrap();
    let depth = kernel.with_context(|c| c.undo_len());

    assert_eq!(kernel.cancel_pending_calls("changed my mind"), 3);
    assert_eq!(
        kernel.with_context(|c| c.undo_len()),
        depth + 1,
        "three refusals would have spent three of the sixteen the user has"
    );

    assert!(kernel.undo().unwrap());
    assert!(
        !kernel
            .items()
            .iter()
            .any(|item| item.content.to_text().contains("changed my mind")),
        "one undo left part of the cancellation behind"
    );
}

/// And so is running them. The calls that run are one checkpoint, taken by the first result and
/// joined by the rest; the kernel's answer to a call nobody can run joins the turn it answers,
/// which is recorded in the same step. A checkpoint a result would let one `undo` leave some of a
/// turn's calls answered and one never mentioned - the shape the test above is about.
#[tokio::test]
async fn running_a_turn_s_calls_is_one_thing_that_happened() {
    let kernel = kernel();
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![
            call("c1", "shell", json!({ "cmd": "a" })),
            call("c2", "nothing", json!({})),
            call("c3", "shell", json!({ "cmd": "c" })),
        ]),
    ])));
    kernel.add_tool(Arc::new(ConstTool::new("shell", "it ran!")));
    kernel.push(ContextItem::user("do three things"));
    let depth = kernel.with_context(|c| c.undo_len());
    let results = |kernel: &nachalnik::Kernel| {
        kernel
            .items()
            .iter()
            .filter(|item| item.kind.name() == "tool_result")
            .count()
    };

    kernel.step().await.unwrap();
    assert_eq!(
        kernel.with_context(|c| c.undo_len()),
        depth + 1,
        "the turn and the answer to the call nobody can run are one checkpoint"
    );
    kernel.step().await.unwrap();
    assert_eq!(results(&kernel), 3);
    assert_eq!(
        kernel.with_context(|c| c.undo_len()),
        depth + 2,
        "two results would have spent two of the sixteen the user has"
    );

    assert!(kernel.undo().unwrap());
    assert_eq!(
        results(&kernel),
        1,
        "one undo left part of the batch behind"
    );
    assert!(kernel.undo().unwrap());
    assert_eq!(
        kernel.items().len(),
        1,
        "the turn went without the answer to its unknown call"
    );
}

/// Metadata rides with the operation it describes and takes no checkpoint of its own, but it is
/// new work: a redo that reached across it would put the old metadata back.
#[test]
fn an_annotation_is_not_overwritten_by_a_redo() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "a"));
    kernel.push(ContextItem::file("src/b.rs", "b"));
    assert!(kernel.undo().unwrap());

    kernel.annotate(a, json!({ "expendable": true })).unwrap();
    assert!(
        !kernel.redo().unwrap(),
        "the redone future outlived an annotation"
    );
    assert_eq!(kernel.item(a).unwrap().meta, json!({ "expendable": true }));
}

#[test]
fn a_replacement_is_the_one_thing_that_would_otherwise_be_lost() {
    let kernel = kernel();
    let a = kernel.push(ContextItem::file("src/a.rs", "fn a() -> u8 { 1 }"));

    let mut events = kernel.subscribe();
    kernel.replace(a, "fn a() -> u8 { 2 }").unwrap();

    // every other event names its item and lets the context hold the contents; this one carries
    // them, because after a replacement they are nowhere else
    let Some(Event::ContextReplaced { was, id, .. }) = events.try_recv().ok() else {
        panic!("a replacement is announced like anything else")
    };
    assert_eq!(id, a);
    assert_eq!(was.to_text(), "fn a() -> u8 { 1 }");

    // which is what keeps `model.requested` worth anything: it names the items a request was
    // built from rather than copying them, and a name is only as good as what it points at
    let log = serde_json::to_string(&kernel.history()).unwrap();
    assert!(
        log.contains("fn a() -> u8 { 1 }"),
        "a request replayed from its item ids would reconstruct the wrong bytes"
    );

    // and it costs a pointer rather than a copy
    let item = kernel.item(a).unwrap();
    let (nachalnik::Content::Text(now), nachalnik::Content::Text(before)) = (&item.content, &was)
    else {
        unreachable!()
    };
    assert!(!Arc::ptr_eq(now, before));
    assert_eq!(before.len(), 18);
}

/// An undo is refused while a turn holds calls, and the calls run against the turn that asked.
///
/// note: the undo took the turn back and left the calls: the tool ran anyway, its result was
/// recorded against a turn no longer there - so the projector dropped it and the model never
/// learned the command had run - and recording it took a checkpoint, so `redo` could not bring
/// the turn back either. Deciding and ready are the resting states that hold calls, and the
/// refusal covers both.
#[tokio::test]
async fn an_undo_is_refused_while_a_turn_holds_calls() {
    let kernel = kernel();
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("c1", "peek", json!({}))]),
        ModelResponse::text("done"),
    ])));
    kernel.add_tool(Arc::new(ConstTool::new("peek", "ok")));
    kernel.push(ContextItem::user("look"));

    let asking = kernel.step().await.unwrap();
    assert!(
        matches!(asking, nachalnik::State::Deciding { .. }),
        "{asking:?}"
    );
    let before = kernel.items();
    assert!(matches!(kernel.undo(), Err(nachalnik::Error::Busy)));
    assert!(matches!(kernel.redo(), Err(nachalnik::Error::Busy)));
    assert_eq!(kernel.items(), before, "nothing was undone");

    let request = kernel.pending_permissions()[0].id;
    let ready = kernel.decide(request, nachalnik::Grant::Allow).unwrap();
    assert!(matches!(ready, nachalnik::State::Ready { .. }), "{ready:?}");
    assert!(matches!(kernel.undo(), Err(nachalnik::Error::Busy)));

    kernel.step().await.unwrap();
    let projected = kernel.project();
    assert!(
        projected.skipped.is_empty(),
        "the result went out with the turn that asked for it: {:?}",
        projected.skipped
    );
    assert!(
        kernel.undo().unwrap(),
        "and at rest an undo is an undo again"
    );
}

/// A tool that writes into the context while it runs, the way `kamchatka`'s `context` tool does.
struct Notes(std::sync::OnceLock<Kernel>);

#[nachalnik::async_trait]
impl nachalnik::Tool for Notes {
    fn spec(&self) -> nachalnik::ToolSpec {
        nachalnik::ToolSpec::new("note", "writes a note into the context")
    }

    async fn invoke(
        &self,
        _call: &nachalnik::ToolCall,
        _output: nachalnik::OutputSink,
    ) -> Result<nachalnik::ToolOutput, nachalnik::BoxError> {
        self.0
            .get()
            .expect("the kernel was handed over")
            .push(ContextItem::file("notes.md", "noted"));

        Ok(nachalnik::ToolOutput::new("noted"))
    }
}

/// A batch of results is one undo even when something changed the context between two of them.
///
/// note: each result joined the checkpoint the first took, which assumed nothing else took one in
/// between - and a tool that edits the context while it runs does exactly that. One undo then took
/// back the note and the results recorded after it, and kept the one before: a turn with one call
/// answered and two not, repaired out of the next request.
#[tokio::test]
async fn a_batch_is_one_undo_whatever_happened_between_its_results() {
    let kernel = kernel();
    kernel.set_policy(Arc::new(AllowAll));
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![
            call("c1", "echo", json!({})),
            call("c2", "note", json!({})),
            call("c3", "echo", json!({})),
        ]),
        ModelResponse::text("done"),
    ])));
    kernel.add_tool(Arc::new(ConstTool::new("echo", "said")));
    let notes = Arc::new(Notes(std::sync::OnceLock::new()));
    let _ = notes.0.set(kernel.clone());
    kernel.add_tool(notes);
    kernel.push(ContextItem::user("go"));
    kernel.turn().await.unwrap();

    // the closing answer, and then the batch
    assert!(kernel.undo().unwrap());
    assert!(kernel.undo().unwrap());
    let left: Vec<_> = kernel.items().iter().map(|item| item.kind.name()).collect();
    assert_eq!(
        left,
        ["user_message", "assistant_message"],
        "the batch went whole, the note it wrote included"
    );
    // and it comes back whole
    assert!(kernel.redo().unwrap());
    let results = kernel
        .items()
        .iter()
        .filter(|item| item.kind.name() == "tool_result")
        .count();
    assert_eq!(results, 3);
}

/// Undoing the answer a finished turn names leaves the machine resting on nothing, not on it.
///
/// note: `Finished` carries the item the turn ended on, and an undo is allowed from it. Walking
/// that answer back left the state naming an item `Kernel::item` no longer has - and a client that
/// reads the state to decide what `/continue` means refused, over an answer that was gone.
#[tokio::test]
async fn undoing_the_answer_a_turn_ended_on_leaves_the_machine_idle() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new([ModelResponse::text(
        "an answer",
    )])));
    kernel.push(ContextItem::user("a question"));
    let nachalnik::State::Finished { item, .. } = kernel.turn().await.expect("the turn ran") else {
        panic!("a text answer finishes the turn")
    };

    assert!(kernel.undo().unwrap());
    assert!(
        kernel.item(item).is_none(),
        "the answer was what the undo took"
    );
    assert_eq!(kernel.state(), nachalnik::State::Idle);
}
