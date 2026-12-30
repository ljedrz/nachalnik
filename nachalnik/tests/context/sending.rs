//! What the context projects to, and what that costs.
//!
//! note: the budget quotes for the request that would actually be sent rather than for what the
//! context is holding, and the difference is the whole point: an elided item is a marker the size
//! of a line standing in front of ten thousand tokens. The repair tests are the other half - a
//! projector may drop a message to keep a request valid, and what it dropped and why is reported
//! rather than quietly done.

use std::sync::Arc;

use nachalnik::{
    BytesPerToken, ContextItem, ContextState, Projector, TokenCounter,
    test::{ConstTool, EchoTool},
};
use serde_json::json;

use crate::{kernel, select};

#[test]
fn what_a_client_needs_to_render_a_breakdown_is_all_there() {
    let kernel = kernel();
    kernel.add_tool(Arc::new(EchoTool::new("echo", [])));
    kernel.push(ContextItem::system("be terse"));
    let big = kernel.push(ContextItem::file("src/big.rs", "x".repeat(8_000)));
    kernel.set_state([big], ContextState::Excluded, Some("garbage".into()));

    let budget = kernel.budget();
    assert!(budget.tool_tokens > 0, "tool definitions cost tokens too");
    assert_eq!(budget.used(), budget.context_tokens + budget.tool_tokens);
    assert_eq!(budget.limit, None, "no provider, no limit to know");
    assert_eq!(kernel.with_context(|c| c.tokens_withheld()), 2_000);

    // ... per item: an identity, a label, a size, a state and a reason
    let item = kernel.item(big).unwrap();
    assert_eq!(
        (
            item.id,
            item.label.as_str(),
            item.tokens,
            item.state,
            item.note.as_deref()
        ),
        (
            big,
            "src/big.rs",
            2_000,
            ContextState::Excluded,
            Some("garbage")
        ),
    );
    assert_eq!(item.source, "file");
    assert_eq!(item.kind.name(), "reference");
}

#[test]
fn counting_is_replaceable() {
    struct OneEach;

    impl TokenCounter for OneEach {
        fn count(&self, _content: &nachalnik::Content) -> usize {
            1
        }
    }

    let kernel = kernel();
    kernel.push(ContextItem::file("src/a.rs", "a".repeat(400)));
    // 400 bytes of content plus the `src/a.rs:\n` the projector labels a reference with, which
    // is what the request will actually carry
    let projected = "src/a.rs:\n".len() + 400;
    assert_eq!(kernel.budget().context_tokens, projected.div_ceil(4));

    kernel.set_counter(Arc::new(OneEach));
    assert_eq!(kernel.budget().context_tokens, 1);

    kernel.set_counter(Arc::new(BytesPerToken { bytes_per_token: 2 }));
    assert_eq!(kernel.budget().context_tokens, projected.div_ceil(2));
}

/// A tool definition is charged for its schema as well as for its name and description.
///
/// note: the schema is most of what a tool costs to send, and a counter that has no opinion
/// about JSON prices it as content. Left out, the tool half of the budget is a line of text per
/// tool.
#[test]
fn a_tool_is_charged_for_its_schema() {
    let schema = json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "a file to read" },
            "line": { "type": "integer", "description": "the line to start at" },
        },
        "required": ["path"],
    });
    let kernel = kernel();
    kernel.add_tool(Arc::new(
        ConstTool::new("read", "ok").with_schema(schema.clone()),
    ));

    let schema_alone = kernel.counter().count(&nachalnik::Content::json(schema));
    assert!(
        kernel.budget().tool_tokens > schema_alone,
        "{} for the tool, {schema_alone} for its schema alone",
        kernel.budget().tool_tokens
    );
}

#[tokio::test]
async fn the_projection_says_what_is_being_sent_and_what_is_not() {
    let kernel = kernel();
    kernel.add_tool(Arc::new(ConstTool::new("grep", "hits")));
    kernel.push(ContextItem::system("be terse"));
    kernel.push(ContextItem::user("look for foo"));
    let file = kernel.push(ContextItem::file("src/a.rs", "fn main() {}"));

    let projection = kernel.project();
    assert_eq!(projection.messages.len(), 3);
    assert_eq!(projection.included, select(&kernel, "all"));
    assert_eq!(
        projection.messages[2].content.as_ref().unwrap().to_text(),
        "src/a.rs:\nfn main() {}",
        "references are labelled, so the model knows what it is looking at"
    );

    kernel.set_state([file], ContextState::Excluded, Some("not relevant".into()));
    let projection = kernel.project();
    assert_eq!(projection.messages.len(), 2);
    assert_eq!(projection.skipped.len(), 1);
    assert_eq!(projection.skipped[0].id, file);
    assert_eq!(projection.skipped[0].reason, "excluded: not relevant");
}

#[test]
fn the_budget_quotes_for_the_request_that_would_actually_be_sent() {
    let kernel = kernel();
    kernel.push(ContextItem::user("hi"));

    // a tool result with no turn asking for it is one the projector drops, so it is not part of
    // what the next request costs - a budget that counted it would be quoting for a request that
    // is never going to exist
    let orphan = kernel.push(ContextItem::tool_result(
        "nobody-asked".into(),
        "grep",
        "x".repeat(4_000),
        false,
    ));
    assert!(kernel.item(orphan).unwrap().is_projected());
    assert_eq!(kernel.project().skipped.len(), 1);

    let budget = kernel.budget();
    let request = kernel.preview_request().unwrap();
    assert_eq!(request.messages.len(), 1);
    assert_eq!(
        budget.context_tokens,
        kernel.item(kernel.items()[0].id).unwrap().tokens,
        "the orphan is listed and inspectable, but it is not part of the quote"
    );

    // and once the turn that asked for it is there, it counts
    kernel.push(ContextItem::assistant(
        "",
        vec![nachalnik::ToolCall::new("nobody-asked", "grep", json!({}))],
    ));
    assert!(kernel.budget().context_tokens > budget.context_tokens + 900);
}

/// With `send_finished_reasoning` off, only the turns after the person's last message go back with
/// their thinking, a round of tool calls included; a turn before it goes without. A message the
/// model is not sent does not start a turn.
#[test]
fn only_the_turn_in_progress_keeps_its_thinking_when_finished_turns_lose_theirs() {
    let thought = |said: &str, calls: Vec<nachalnik::ToolCall>| {
        ContextItem::assistant(said, calls)
            .with_reasoning(Some(nachalnik::Content::text(format!("thinking {said}"))))
    };
    let mut excluded = ContextItem::user("never mind");
    excluded.state = ContextState::Excluded;
    let items: Vec<Arc<ContextItem>> = [
        ContextItem::user("first"),
        thought("a", vec![nachalnik::ToolCall::new("c1", "grep", json!({}))]),
        ContextItem::tool_result("c1".into(), "grep", "x", false),
        thought("b", Vec::new()),
        ContextItem::user("second"),
        thought("c", vec![nachalnik::ToolCall::new("c2", "grep", json!({}))]),
        excluded,
        ContextItem::tool_result("c2".into(), "grep", "y", false),
        thought("d", Vec::new()),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, mut item)| {
        item.id = nachalnik::ContextId(index as u64 + 1);
        Arc::new(item)
    })
    .collect();
    let thinking = |projector: nachalnik::LinearProjector| -> Vec<Option<String>> {
        projector
            .project(&items)
            .messages
            .iter()
            .filter(|message| message.role.as_str() == "assistant")
            .map(|message| {
                message
                    .reasoning
                    .as_ref()
                    .map(|it| it.to_text().into_owned())
            })
            .collect()
    };

    let turn = nachalnik::LinearProjector {
        send_finished_reasoning: false,
        ..Default::default()
    };
    assert_eq!(
        thinking(turn),
        [
            None,
            None,
            Some("thinking c".into()),
            Some("thinking d".into())
        ]
    );
    assert!(
        turn.name()
            .ends_with("(reasoning of the turn in progress only)")
    );

    // and every turn keeps it by default, or none when none is sent
    assert!(
        thinking(nachalnik::LinearProjector::default())
            .iter()
            .all(Option::is_some)
    );
    let none = nachalnik::LinearProjector {
        send_reasoning: false,
        send_finished_reasoning: false,
        ..Default::default()
    };
    assert!(thinking(none).iter().all(Option::is_none));
    assert!(none.name().ends_with("(reasoning not sent back)"));
}

/// A context that starts with the model's turn and has no message of the person's is all the turn in
/// progress, so that turn keeps its thinking with `send_finished_reasoning` off.
#[test]
fn a_context_with_no_message_from_the_person_has_no_finished_turn() {
    let mut turn = ContextItem::assistant("an answer", Vec::new())
        .with_reasoning(Some(nachalnik::Content::text("a thought")));
    turn.id = nachalnik::ContextId(1);

    let projection = nachalnik::LinearProjector {
        send_finished_reasoning: false,
        ..Default::default()
    }
    .project(&[Arc::new(turn)]);

    assert!(projection.messages[0].reasoning.is_some());
}

#[test]
fn a_result_nothing_asks_for_keeps_the_place_it_had() {
    let items: Vec<Arc<ContextItem>> = [
        ContextItem::user("hi"),
        ContextItem::tool_result("nobody-asked".into(), "grep", "x", false),
        ContextItem::user("still here?"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, mut item)| {
        item.id = nachalnik::ContextId(index as u64 + 1);
        Arc::new(item)
    })
    .collect();

    // a caller who turned the repair off keeps the orphan, and where it keeps it is where it was:
    // deferring it would send it to the end of the request, past turns it came before, and the
    // move would not be in `reordered` either
    let projection = nachalnik::LinearProjector {
        repair_orphans: false,
        ..Default::default()
    }
    .project(&items);

    assert_eq!(projection.included, [1, 2, 3].map(nachalnik::ContextId));
    assert_eq!(
        projection
            .messages
            .iter()
            .map(|message| message.role.as_str())
            .collect::<Vec<_>>(),
        ["user", "tool", "user"]
    );
    assert!(projection.reordered.is_empty(), "nothing had to move");
}

/// A second result for a call already answered, kept because the repair is off, is said to have
/// moved when it goes to the end of the request.
///
/// note: every other move the projector makes is in `reordered`, and this one was not, so the
/// request went out with a result past turns it came before and nothing said so.
#[test]
fn a_second_result_moved_to_the_end_is_said_to_have_moved() {
    let call = nachalnik::ToolCall::new("c1", "grep", serde_json::json!({}));
    let items: Vec<Arc<ContextItem>> = [
        ContextItem::user("look"),
        ContextItem::assistant("", vec![call.clone()]),
        ContextItem::tool_result("c1".into(), "grep", "first", false),
        ContextItem::tool_result("c1".into(), "grep", "second", false),
        ContextItem::user("and?"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, mut item)| {
        item.id = nachalnik::ContextId(index as u64 + 1);
        Arc::new(item)
    })
    .collect();

    let projection = nachalnik::LinearProjector {
        repair_orphans: false,
        ..Default::default()
    }
    .project(&items);

    assert_eq!(projection.included.last(), Some(&nachalnik::ContextId(4)));
    assert!(
        projection
            .reordered
            .iter()
            .any(|line| line.contains("moved item 4 to the end")),
        "{:?}",
        projection.reordered
    );
}

/// A second result for a call already answered that is the last item already is where it goes, so
/// nothing is said to have moved.
#[test]
fn a_second_result_already_at_the_end_is_not_said_to_have_moved() {
    let call = nachalnik::ToolCall::new("c1", "grep", serde_json::json!({}));
    let items: Vec<Arc<ContextItem>> = [
        ContextItem::user("look"),
        ContextItem::assistant("", vec![call]),
        ContextItem::tool_result("c1".into(), "grep", "first", false),
        ContextItem::tool_result("c1".into(), "grep", "second", false),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, mut item)| {
        item.id = nachalnik::ContextId(index as u64 + 1);
        Arc::new(item)
    })
    .collect();

    let projection = nachalnik::LinearProjector {
        repair_orphans: false,
        ..Default::default()
    }
    .project(&items);

    assert_eq!(projection.included, [1, 2, 3, 4].map(nachalnik::ContextId));
    assert!(
        projection.reordered.is_empty(),
        "{:?}",
        projection.reordered
    );
}

#[test]
fn a_request_does_not_copy_the_context_to_build_itself() {
    let kernel = kernel();
    let id = kernel.push(ContextItem::user("x".repeat(1 << 20)));

    let item = kernel.item(id).unwrap();
    let projected = kernel.project();
    let sent = projected.messages[0].content.clone().unwrap();

    let (nachalnik::Content::Text(held), nachalnik::Content::Text(going)) = (&item.content, &sent)
    else {
        unreachable!()
    };
    assert!(
        Arc::ptr_eq(held, going),
        "every request re-projects the whole context; copying it each time would make a large \
         context cost more to look at than to think about"
    );

    // the same holds across the state changes an undo snapshot pins the old version for
    kernel.set_state([id], ContextState::Excluded, Some("too big".into()));
    let after = kernel.item(id).unwrap();
    let (nachalnik::Content::Text(before), nachalnik::Content::Text(after)) =
        (&item.content, &after.content)
    else {
        unreachable!()
    };
    assert!(
        Arc::ptr_eq(before, after),
        "pruning moved a pointer, not a megabyte"
    );
}

#[test]
fn a_result_follows_the_call_it_answers_whatever_lands_between_them() {
    // the failure this closes: a tool that writes something into the context - `context note`, in
    // kamchatka - pushes its item while the turn that called it is still collecting results. The
    // item lands between the assistant message and the results, and every OpenAI-compatible API
    // refuses the request: "an assistant message with 'tool_calls' must be followed by tool
    // messages responding to each 'tool_call_id'". Five of seven live runs died this way, each
    // one immediately after the model had written down all ten of its correct findings
    let kernel = kernel();
    kernel.push(ContextItem::user("go"));
    kernel.push(ContextItem::assistant(
        "",
        vec![
            nachalnik::ToolCall::new("c1", "amend", json!({})),
            nachalnik::ToolCall::new("c2", "shell", json!({})),
        ],
    ));
    // what the tool wrote, pushed the moment it ran and so before the second result exists
    kernel.push(ContextItem::memory("q1", "Cargo.lock is 3593 lines"));
    kernel.push(ContextItem::tool_result(
        "c1".into(),
        "amend",
        "written down",
        false,
    ));
    kernel.push(ContextItem::tool_result(
        "c2".into(),
        "shell",
        "3593",
        false,
    ));

    let roles: Vec<&str> = kernel
        .project()
        .messages
        .iter()
        .map(|message| message.role.as_str())
        .collect();
    assert_eq!(
        roles,
        vec!["user", "assistant", "tool", "tool", "user"],
        "the results have to reach the wire before anything else the turn produced"
    );

    // moving somebody's item is not something to do quietly, and it is not a repair either: the
    // request carries every byte it would have. `reordered` is the list a client can show on a
    // page about the request; `repairs` is the one it puts in front of somebody, and this belongs
    // in neither's other half
    let projection = kernel.project();
    assert_eq!(
        projection.included.len(),
        5,
        "nothing was dropped to achieve it"
    );
    assert!(
        projection
            .reordered
            .iter()
            .any(|said| said.contains("moved item")),
        "the move is on the record: {:?}",
        projection.reordered
    );
    assert!(
        projection.repairs.is_empty(),
        "and nothing was taken out to achieve it: {:?}",
        projection.repairs
    );
}

/// Two calls that share an identifier are two calls, and the second one is not answered by the
/// first one's result. `LinearProjector::repair_orphans` says the pairing is "one for one, in
/// order, rather than by set membership", and names this input as the reason it counts: the kernel
/// keeps provider-produced identifiers unique, but a context assembled by hand or restored from
/// elsewhere can repeat one.
///
/// note: the ordering pass keyed results by identifier, so both results went behind the *first*
/// call and the second call reached the wire with nothing answering it - two `tool` messages in a
/// row and a trailing unanswered call, which is the pair of shapes the dialect refuses a whole
/// request over. Nothing was reported, because nothing had been dropped. The property suite cannot
/// reach it either: its generator mints a fresh identifier for every call, so the shape it would
/// fail on is one it never builds.
#[test]
fn two_calls_sharing_an_identifier_each_keep_their_own_result() {
    let kernel = kernel();
    let shared = nachalnik::test::call("c5", "grep", json!({}));
    kernel.push(ContextItem::assistant("first", vec![shared.clone()]));
    kernel.push(ContextItem::assistant("second", vec![shared.clone()]));
    kernel.push(ContextItem::tool_result(
        shared.id.clone(),
        "grep",
        "the first answer",
        false,
    ));
    kernel.push(ContextItem::tool_result(
        shared.id.clone(),
        "grep",
        "the second answer",
        false,
    ));

    let sent = kernel.project();
    assert_eq!(
        sent.messages.len(),
        4,
        "nothing is dropped: the counts match"
    );

    // every result reaches the wire immediately after a call that is still waiting for one
    let mut waiting = 0;
    for message in &sent.messages {
        match message.tool_call_id.is_some() {
            true => {
                assert!(
                    waiting > 0,
                    "a result answering `c5` that no call before it was waiting for: {:?}",
                    sent.messages
                        .iter()
                        .map(|m| (m.role, m.tool_call_id.is_some(), m.tool_calls.len()))
                        .collect::<Vec<_>>()
                );
                waiting -= 1;
            }
            false => waiting += message.tool_calls.len(),
        }
    }
    assert_eq!(
        waiting, 0,
        "a call reached the wire with nothing answering it"
    );
}

/// Restoring the whole of a truncated output beside the copy the model was shown is one keystroke,
/// and the projector is what makes it safe: the pair is one call's answer, so the whole claims the
/// call and the shortened copy is dropped. What it says about that has to be true, though.
///
/// note: the two ways to fail to claim a call read the same and are not the same thing. A call
/// this projection does not carry is an orphan; a call it carries that is already answered is a
/// second result for it. Telling somebody who has just restored the whole of one that the call "is
/// not in the projection" sends them looking for a call that is on their screen.
#[tokio::test]
async fn a_second_result_for_one_call_is_not_reported_as_a_missing_call() {
    let kernel = kernel();
    let asked = nachalnik::test::call("c1", "read", json!({}));
    kernel.push(ContextItem::user("read it"));
    kernel.push(ContextItem::assistant("reading", vec![asked.clone()]));

    // the shape `Config::keep_truncated_output` leaves behind: the whole, excluded, and the
    // shortened copy the model was handed, both answering the one call
    let whole = kernel.push(ContextItem::tool_result(
        asked.id.clone(),
        "read",
        "the whole file".repeat(50),
        false,
    ));
    kernel.set_state([whole], ContextState::Excluded, None);
    kernel.push(ContextItem::tool_result(
        asked.id.clone(),
        "read",
        "the whole file[... truncated ...]",
        false,
    ));

    let sent = kernel.project();
    assert!(sent.repairs.is_empty(), "as it stands: {:?}", sent.repairs);

    // "send the whole one instead", which is `space` on the context tab
    kernel.set_state([whole], ContextState::Active, None);
    let sent = kernel.project();
    assert_eq!(
        sent.messages
            .iter()
            .filter(|m| m.tool_call_id.is_some())
            .count(),
        1,
        "one call still has exactly one answer"
    );
    assert_eq!(sent.repairs.len(), 1, "{:?}", sent.repairs);
    assert!(
        sent.repairs[0].contains("already has a result"),
        "the call is right there, and the repair has to say so: {}",
        sent.repairs[0]
    );
    assert!(
        !sent.repairs[0].contains("not in the projection"),
        "{}",
        sent.repairs[0]
    );

    // and a result nobody ever asked for still reads the other way
    kernel.push(ContextItem::tool_result(
        "nobody-asked".into(),
        "grep",
        "x",
        false,
    ));
    let sent = kernel.project();
    assert!(
        sent.repairs
            .iter()
            .any(|r| r.contains("`nobody-asked` is not in the projection")),
        "{:?}",
        sent.repairs
    );
}
