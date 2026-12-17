//! `fork`: standing up a copy of this session and asking it something.
//!
//! note: its own tool rather than two more actions on the context, because it is the one thing in
//! here that neither reads nor changes a context - it makes a second session and pays a provider
//! for an answer. Letting something read its own items should not let it buy another request, which
//! allowing `context` would if these were actions of it. The subject says so too: `fork:ask` is a
//! domain of its own, and a tool that declares two domains is a tool that is two things.
//!
//! note: nothing in the runtime knows what a fork is. It is `snapshot` and `resume`, which the
//! runtime documents as the way to carry a session on somewhere else, pointed at a copy that is
//! thrown away, with the provider and the projector of the session it came from, no tools, no
//! compactor and one request.

use nachalnik::{
    Block, BoxError, Config, Content, ContextId, ContextItem, ContextKind, ContextState, Delta,
    Event, Kernel, OutputSink, Tool, ToolCall, ToolCallId, ToolOutput, ToolSpec, async_trait,
};
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use crate::{
    app::text::thousands,
    tools::{
        Limits, domains,
        ops::{Arg, Layout, Op, actions, inner, schema, shape},
    },
};

use super::{Reach, action, ids, if_reachable, unknown};

/// How long a fork may think before this looks up to see whether somebody has pressed escape.
const HEARTBEAT: Duration = Duration::from_millis(120);

/// The two ways to ask a copy something: carry on, or put a question.
fn ops() -> Vec<Op> {
    vec![
        Op::new(
            "draft",
            "answers the conversation as it stands, so you can read what you would say *before* \
             you say it and fix either the answer or the context. It sees the whole context; \
             `ask` with `without` is the one that leaves items out",
            vec![],
        ),
        Op::new(
            "ask",
            "puts a question of your own to the copy, rather than letting it answer the \
             conversation - for a second opinion on an approach, or, with `without`, for finding \
             out whether a piece of your context is what is leading you astray",
            vec![
                Arg::text("question", "the question to ask the copy").needed(),
                Arg::list(
                    "without",
                    "integer",
                    "item numbers the copy does not see. To test whether those items change the \
                     answer, ask the same question with and without them and compare the two \
                     answers",
                ),
            ],
        ),
    ]
}

/// What the last fork of a turn read, and which turn that was.
///
/// note: one entry rather than a per-turn map, because a turn ends before the next starts and the
/// next overwrites it. A fork asked alone is always the first of its turn; a fork beside another
/// call knows whether the call before it read the same items.
#[derive(Default)]
struct Read {
    /// The assistant turn whose calls these are.
    turn: Option<ContextId>,
    /// The caller's item identifiers the last fork of that turn actually read.
    items: Vec<ContextId>,
}

/// Asks a throwaway copy of this session a question, or lets it answer the conversation.
pub struct Fork {
    reach: Reach,
    limits: Limits,
    forked: Arc<AtomicU64>,
    read: Arc<std::sync::Mutex<Read>>,
    ops: Vec<Op>,
    schema: Arc<Value>,
}

impl Fork {
    /// Builds one; see [`super::build`], which is the only caller, and which holds `forked`.
    pub(super) fn new(
        reach: Reach,
        limits: Limits,
        forked: Arc<AtomicU64>,
        layout: Layout,
    ) -> Self {
        let ops = ops();
        Self {
            reach,
            limits,
            forked,
            read: Arc::default(),
            schema: Arc::new(schema(&ops, layout)),
            ops,
        }
    }
}

#[async_trait]
impl Tool for Fork {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "fork",
            format!(
                "asks a copy of you, on a copy of your context, and costs one more model \
                 request. The `action` is `draft` or `ask`. The copy has your system \
                 instructions and your items but no tools: it can think, not act, and it answers \
                 once. Its answer comes back to you alone, \
                 followed by its reasoning where it produced any, to use or drop; nothing it does \
                 reaches your context. A fork sees your context as it was when you made the \
                 call. Forks called in the same reply do not see each other's answers, or the \
                 results of your other calls in that reply. The one exception: a `context` call \
                 earlier in the same reply that adds or rewrites an item, such as a `note`. Forks \
                 called after it do see that item. When that happens, the later fork's answer \
                 says which items the earlier forks did not see.{}",
                shape(
                    Layout::of(&self.schema),
                    r#"{"action": "ask", "question": "is the bug in the parser?", "without": [12]}"#
                )
            ),
        )
        .with_schema(self.schema.clone())
        // note: one subject for both, because both do the same to the session: spend a request on
        // a copy that sees this context. What the copy is asked is the model's to choose; whether
        // it may ask one is the person's
        .with_capabilities([domains::fork("ask")])
    }

    fn limit(&self, call: &ToolCall) -> Option<usize> {
        self.limits.for_call(&self.needs(call))
    }

    fn unparsed(&self, written: &str) -> Option<String> {
        crate::tools::ops::advice(written, Layout::of(&self.schema))
    }

    fn malformed(&self, call: &ToolCall) -> Option<String> {
        super::malformed(call, &self.schema, &self.ops)
    }

    async fn invoke(&self, call: &ToolCall, output: OutputSink) -> Result<ToolOutput, BoxError> {
        let kernel = self.reach.kernel()?;

        if let Some(refusal) = self.malformed(call) {
            return Ok(ToolOutput::error(refusal));
        }
        let args = inner(&call.args).map_err(|misread| misread.said(Layout::of(&self.schema)))?;
        let args = &*args;
        match action(args)? {
            "draft" => {
                branch(
                    &kernel,
                    Asked {
                        call: &call.id,
                        question: None,
                        without: &[],
                    },
                    &output,
                    &self.forked,
                    &self.read,
                    || {},
                )
                .await
            }
            "ask" => {
                let Some(question) = args["question"].as_str() else {
                    return Ok(ToolOutput::error(
                        "`ask` needs a `question` to put to the copy; `draft` is the one that \
                         just carries on the conversation",
                    ));
                };
                let without = match ids(args, "without") {
                    Ok(without) => without,
                    Err(why) => return Ok(ToolOutput::error(why)),
                };
                // before the request rather than after it: a copy asked without an item that is
                // not there is the whole context answering again, paid for as an ablation
                if let Some(missing) = without.iter().find(|id| kernel.item(**id).is_none()) {
                    let numbers =
                        if_reachable(&kernel, self.reach.policy(), "context:read", || {
                            " `context` prints".to_owned()
                        });
                    return Ok(ToolOutput::error(format!(
                        "there is no item {missing} to leave out, so the copy was not asked. \
                         `without` takes the numbers{numbers}."
                    )));
                }
                branch(
                    &kernel,
                    Asked {
                        call: &call.id,
                        question: Some(question),
                        without: &without,
                    },
                    &output,
                    &self.forked,
                    &self.read,
                    || {},
                )
                .await
            }
            other => Ok(ToolOutput::error(unknown(other, &actions(&self.ops)))),
        }
    }
}

/// What one call asked a fork: which call it was, the question if it put one, and what to leave out.
struct Asked<'a> {
    call: &'a ToolCallId,
    question: Option<&'a str>,
    without: &'a [ContextId],
}

/// Answers on a copy of the context, and hands back only what was said.
///
/// note: the copy is a whole second [`Kernel`] resumed from a [`Snapshot`](nachalnik::Snapshot) of
/// this one; forking is what `snapshot` and `resume` already are, so nothing was added to the
/// runtime. It gets this session's provider and projector, answering the same model in the same
/// dialect, and gets **no tools**, no compactor and a limit of one request. A fork can think; it
/// cannot act, and it cannot go on thinking after it has answered once.
///
/// note: an item named in `without` is left out together with what wrote it, where a call wrote it:
/// see [`wrote`].
///
/// note: nothing the fork does reaches this session's context or event log; it has a log of its own
/// that goes when it does. It is visible as the text it streams, relayed into this tool's own
/// [`OutputSink`], so a person watching the terminal sees a fork thinking rather than a tool that
/// has gone quiet.
///
/// note: the copy is taken as the context stood when the turn asked for it, not as it stands when
/// this call runs. A turn's calls run one after another, so two forks asked together would
/// otherwise differ by the first one's answer: the second would be handed what the first said,
/// spoiling the comparison, and `without` cannot keep out a result that does not exist yet. So the
/// results of the other calls in the same turn are left out - excluded rather than deleted like a
/// `without` - and not counted among the items asked about.
///
/// note: a call that writes to the context rather than answering one is not covered by that: a note
/// is not a result, and a snapshot does not say which call put an item there. The copy is taken as
/// the context stands and compared with the copy the fork beside it was given, so two forks of a
/// turn are either alike or the reply says how they are not.
///
/// note: `looked` is called once the copy is taken, and is only a place for a test to stand between
/// the copy and what is made of it.
///
/// note: what it was charged is added to `forked` for the session's ceiling, read off the fork's
/// own log once its turn is over rather than off the stream the relay reads: the relay is stopped
/// as soon as the turn ends, and a figure it had not reached yet would be spent and never counted.
async fn branch(
    kernel: &Kernel,
    asked: Asked<'_>,
    output: &OutputSink,
    forked: &AtomicU64,
    last_read: &std::sync::Mutex<Read>,
    looked: impl FnOnce(),
) -> Result<ToolOutput, BoxError> {
    let Asked {
        call: asking,
        question,
        without,
    } = asked;
    let Some(provider) = kernel.provider() else {
        return Ok(ToolOutput::error("there is no provider to ask"));
    };

    // note: held from before the copy is taken until what it read is written down, so that two
    // forks of a turn compare their copies in the order they took them. Taken only to compare, two
    // forks under `--parallel-tool-calls` could copy the context either side of a call writing to
    // it and then lock the other way round - the later copy first, finding nobody before it, and
    // the earlier one second, finding nothing the later did not have - and both said they were
    // the same context. Held in a block of its own, because nothing in it awaits and the future
    // that held it across an await could not be sent between threads
    let (fork, items, left_out, unanswered, extra) = {
        // a panic here - the projector is somebody else's code - leaves what was read last as it
        // was, since that is written only at the end, so the lock is taken back rather than every
        // later fork failing on it
        let mut last = last_read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut snapshot = kernel.snapshot();
        looked();
        let asking_in = snapshot
            .items
            .iter()
            .find(|item| item.calls().any(|call| &call.id == asking))
            .map(|turn| {
                (
                    turn.id,
                    turn.calls().map(|call| call.id.clone()).collect::<Vec<_>>(),
                )
            });
        let siblings: std::collections::HashSet<ToolCallId> = asking_in
            .as_ref()
            .map(|(_, calls)| {
                calls
                    .iter()
                    .filter(|call| *call != asking)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let mut left_out = Vec::new();
        let mut unanswered = Vec::new();
        for item in &mut snapshot.items {
            // named first: a sibling's result the caller also named is one it asked to leave out
            if without.contains(&item.id) {
                // excluded rather than deleted, so the fork can still name the item by the number
                // this session knows it by
                item.state = ContextState::Excluded;
                item.note = Some("left out of this fork".into());
                left_out.push(item.id);
            } else if let ContextKind::ToolResult { call, .. } = &item.kind
                && siblings.contains(call)
            {
                item.state = ContextState::Excluded;
                item.note = Some("answered in the same turn this fork was asked in".into());
                unanswered.push(item.id);
            }
        }
        // and what wrote an item named in `without` loses what it wrote. A note is written by a
        // `context` call whose `content` is the note, and a revision by one whose `content` is the
        // new text, so leaving out the item alone left the copy reading it in the call's arguments
        // - and a model that asked "without my note" was answered by a copy that quoted the note
        let left: Vec<(ContextId, String)> = snapshot
            .items
            .iter()
            .filter(|item| without.contains(&item.id))
            .map(|item| (item.id, item.content.to_text().into_owned()))
            .collect();
        if !left.is_empty() {
            for item in &mut snapshot.items {
                if let ContextKind::AssistantMessage { tool_calls, .. } = &mut item.kind {
                    for call in tool_calls.iter_mut() {
                        unwritten(call, &left);
                    }
                }
                if let Some(blocks) = item.content.as_blocks()
                    && blocks
                        .iter()
                        .any(|block| matches!(block, Block::Call(call) if wrote(call, &left)))
                {
                    let blocks: Vec<Block> = blocks
                        .iter()
                        .cloned()
                        .map(|block| match block {
                            Block::Call(mut call) => {
                                unwritten(&mut call, &left);
                                Block::Call(call)
                            }
                            other => other,
                        })
                        .collect();
                    item.content = Content::Blocks(blocks.into());
                }
            }
        }
        let fork = Kernel::resume(
            Config {
                session_name: Some(format!("{}#fork", kernel.session_name())),
                // it answers once and is thrown away: there is nothing for an undo stack to be for,
                // and nothing after the first request for a second one to build on
                context_undo_depth: 0,
                max_requests_per_turn: Some(1),
                // the session's word on what is too large to send, since a fork has no compactor to
                // make room and asks the endpoint the session already chose to let answer
                refuse_oversized_requests: kernel.config().refuse_oversized_requests,
                ..Config::default()
            },
            snapshot,
        );
        fork.set_provider(provider);
        fork.set_projector(kernel.projector());
        // The count is about the fork's items. What follows adds a system instruction of this
        // tool's own, and `ask` adds the question; neither is the caller's, so neither is counted.
        // A fork is worth having because two runs are comparable, and a count that moved with
        // which of the two operations asked for it would not be
        let theirs: std::collections::BTreeSet<ContextId> =
            fork.items().iter().map(|item| item.id).collect();
        // note: stated explicitly because the copy cannot work it out. It inherits tool calls and
        // their results but no tool definitions, so a model that asks for a tool gets a call back
        // and no words - nothing here can run one. Without being told, a model does this as a rule,
        // not a corner case
        fork.push(
            ContextItem::system(
                "You are a copy of this session, made to think and not to act. You have no tools \
                 here, and nothing you ask for can be run: answer in words, from what is already \
                 in front of you.",
            )
            .pinned(),
        );
        if let Some(question) = question {
            fork.push(ContextItem::user(question).because("put to a fork of this context"));
        }
        // what the fork will actually read, not what it was handed: the projector must repair the
        // call this tool is answering out of the copy first, so a count taken before that would be
        // one the fork never saw
        let read: Vec<ContextId> = fork
            .project()
            .included
            .iter()
            .filter(|id| theirs.contains(id))
            .copied()
            .collect();
        let items = read.len();
        // note: what the previous fork read, where it was another fork of this turn. Two forks in a
        // turn are the comparison `fork` exists for. A call that writes to the context, such as
        // `context` with a `note`, adds an item the previous fork did not have, so the two copies
        // differ even when siblings are excluded. Nothing in the snapshot says which call wrote an
        // item, so this compares the two rather than guessing, and the sentence below is weakened
        // by what it finds
        let extra: Vec<ContextId> = match asking_in.as_ref().map(|(turn, _)| *turn) {
            Some(turn) => {
                let earlier = (last.turn == Some(turn)).then(|| last.items.clone());
                last.turn = Some(turn);
                last.items = read.clone();
                // in the order the copy has them, so the sentence reads like a context
                earlier.map_or_else(Vec::new, |earlier| {
                    let earlier: std::collections::BTreeSet<ContextId> =
                        earlier.into_iter().collect();
                    read.into_iter()
                        .filter(|id| !earlier.contains(id))
                        .collect()
                })
            }
            None => Vec::new(),
        };

        (fork, items, left_out, unanswered, extra)
    };

    let mut events = fork.subscribe();
    let sink = output.clone();
    let relay = tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            if let Event::ModelDelta {
                delta: Delta::Text(text),
            } = event
            {
                sink.push(text);
            }
        }
    });

    // It uses the same heartbeat as the `shell` tool, for the same reason: the fork is a whole
    // request that could take a minute, and escape has to reach it
    let outcome = {
        let turn = fork.turn();
        tokio::pin!(turn);
        loop {
            tokio::select! {
                outcome = &mut turn => break outcome,
                _ = tokio::time::sleep(HEARTBEAT) => {
                    if output.is_interrupted() {
                        fork.interrupt();
                    }
                }
            }
        }
    };
    relay.abort();
    let charged: u64 = fork
        .history()
        .iter()
        .filter_map(|record| match &record.event {
            Event::ModelFinished {
                usage: Some(usage), ..
            } => Some(usage.input_tokens.unwrap_or(0) + usage.output_tokens.unwrap_or(0)),
            _ => None,
        })
        .sum();
    forked.fetch_add(charged, Ordering::Relaxed);

    if let Err(e) = outcome {
        return Ok(ToolOutput::error(format!("the fork got no answer: {e}")));
    }
    let Some(response) = fork.last_response() else {
        return Ok(ToolOutput::error("the fork got no answer at all"));
    };

    let mut out = match question {
        Some(question) => format!("a copy of you, asked `{question}`, on {items} of your items"),
        None => format!("what you would say if you answered now, drafted on {items} of your items"),
    };
    // note: said either way, because "on 9 of your items" does not say whether that is all of them.
    // A fork's worth is which items the copy did not get. A model can ask a copy to disregard
    // something rather than take it away with `without`, and report the matching answer as an
    // ablation: the copy was asked to pretend, and nothing in the reply distinguishes the two.
    // Where the copy really did see everything, the reply says so.
    //
    // note: weakened to what was named, because something else may have been kept away. Two forks
    // in one turn, or a fork beside another call whose result already landed, leaves the copy an
    // item short of the caller's context. "Nothing of yours was taken away" beside a count that
    // came up short is read as "these two runs saw the same context", which is the inference two
    // forks in a turn exist to support. What the other call kept out is a clause of its own below.
    //
    // note: the sentence stands or falls on the copy being the caller's context when the turn
    // began. A call that writes to the context makes that untrue for every fork after it. Siblings
    // above are excluded by the tool that answered them, and a note is nobody's result, so the two
    // copies are compared rather than the items attributed. Where they differ, the reply says what
    // the later copy has that the earlier one did not.
    match (left_out.is_empty(), extra.is_empty()) {
        // note: the claim compares this copy to the caller's context and is true only if no earlier
        // call in the turn added to the context. A sibling that writes to the context (`context`
        // with a `note`) does add to it, so the copy holds something the fork beside it did not;
        // the claim says nothing about that
        (true, false) => {
            out.push_str(". Nothing you named with `without` was taken away.");
            out.push_str(&written_beside(&extra));
        }
        (true, true) => out.push_str(
            ". Nothing you named with `without` was taken away, so this is the same context \
             answering again rather than a test of what any of it was doing. `without` takes items \
             away from the copy, and a question that asks it to disregard something is not the \
             same thing - it is still reading it.",
        ),
        (false, _) => {
            let numbers: Vec<String> = left_out.iter().map(|id| id.to_string()).collect();
            out.push_str(&format!(
                ", without {}, which the copy could not read at all.",
                numbers.join(", ")
            ));
            // The two copies differ by what a sibling wrote as well as by what was named; taking
            // items away does not make that any less true
            if !extra.is_empty() {
                out.push_str(&written_beside(&extra));
            }
        }
    }
    // The calls beside this one kept items out of the copy; that is a fact about the context it was
    // asked on, not about the question it was asked
    if !unanswered.is_empty() {
        let numbers: Vec<String> = unanswered.iter().map(|id| id.to_string()).collect();
        out.push_str(&match numbers.as_slice() {
            // note: answered by the time the copy was taken, or there would be no item to leave
            // out - what keeps it out is that it came after the question
            [one] => format!(
                " Your other call in this turn was answered after you asked, so its result \
                 ({one}) is left out of this copy."
            ),
            _ => format!(
                " Your other calls in this turn were answered after you asked, so their results \
                 ({}) are left out of this copy.",
                numbers.join(", ")
            ),
        });
    }
    out.push_str(
        " None of this is in your context and nobody has read it; it is yours to use or drop.\n",
    );
    if let Some(usage) = response.usage {
        out.push_str(&format!(
            "it cost {} in / {}.\n",
            thousands(usage.input_tokens.unwrap_or_default() as usize),
            crate::app::text::charged(&usage),
        ));
    }
    let said = response
        .content
        .as_ref()
        .map(|content| content.to_text())
        .unwrap_or_default();
    match said.trim().is_empty() {
        // it asked for a tool instead of answering, and a fork has nothing to run one. Saying so
        // beats a blank: a caller reading an empty draft cannot tell a copy that had nothing to say
        // from one that tried to do something
        true => out.push_str(&format!(
            "\n--- it said nothing ({:?}) ---\nit asked for {} instead of answering, and a fork \
             has no tools; ask it something it can answer from what it already has.\n",
            response.stop,
            match response.calls().next() {
                Some(call) => format!("`{}`", call.tool),
                None => "nothing at all".to_owned(),
            },
        )),
        false => out.push_str(&format!(
            "\n--- what it said ({:?}) ---\n{said}\n",
            response.stop
        )),
    }

    // note: the answer comes before the thinking, the opposite of the order it was produced in. An
    // output limit cuts from the end, and on a reasoning model the thinking is the bulk of a fork,
    // so thinking first would make the limit eat the answer and leave the deliberation about how to
    // answer. This order is not a claim about what the copy did; the sections are labelled, and the
    // reasoning says it is reasoning
    if let Some(reasoning) = &response.reasoning {
        out.push_str(&format!(
            "\n--- its reasoning, which it produced before the answer above ---\n{}\n",
            reasoning.to_text()
        ));
    }

    Ok(ToolOutput::new(out))
}

/// What a copy has that the fork beside it in the turn did not, because another call wrote to the
/// context between the two; a sentence to follow the rest of the reply.
fn written_beside(extra: &[ContextId]) -> String {
    let numbers: Vec<String> = extra.iter().map(|id| id.to_string()).collect();
    format!(
        " Another call in this turn wrote to your context while this copy was being taken, so the \
         copy also has {} that the fork beside it in this turn did not - the two are not the same \
         context and their answers are not a comparison.",
        numbers.join(", ")
    )
}

/// Whether this call is the `context` call that wrote one of the `left` items: a `note` whose
/// `content` is the item's text, or a `revise` naming the item.
///
/// note: read off the call, because nothing records which call put an item where it is. A note
/// whose text another note repeats word for word is left out with it, which is the side to err on
/// in a copy meant to answer without it.
fn wrote(call: &ToolCall, left: &[(ContextId, String)]) -> bool {
    if call.tool != "context" {
        return false;
    }
    let Ok(args) = inner(&call.args) else {
        return false;
    };
    match args.get("action").and_then(Value::as_str) {
        Some("note") => args
            .get("content")
            .and_then(Value::as_str)
            .is_some_and(|content| left.iter().any(|(_, text)| text == content)),
        Some("revise") => args
            .get("ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| {
                ids.iter()
                    .filter_map(Value::as_u64)
                    .any(|id| left.iter().any(|(left, _)| left.0 == id))
            }),
        _ => false,
    }
}

/// Takes what [`wrote`] found out of the call's arguments, leaving the call itself in place so its
/// result still answers it.
///
/// note: the arguments are read through [`inner`], as [`wrote`] reads them, and the copy gets them
/// in the flat shape that reading gives. Taken out of only the flat shape or a `call` object, a
/// call written as JSON text inside `call` kept its content, and the copy quoted a note it was
/// said to be without.
fn unwritten(call: &mut ToolCall, left: &[(ContextId, String)]) {
    if !wrote(call, left) {
        return;
    }
    let Ok(args) = inner(&call.args) else {
        return;
    };
    let mut args = args.into_owned();
    if let Some(content) = args.get_mut("content") {
        *content = Value::from("(left out of this fork)");
    }
    call.args = Arc::new(args);
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex, atomic::AtomicU64, mpsc},
        time::Duration,
    };

    use nachalnik::{
        Config, ContextItem, Kernel, ModelResponse, OutputSink, ToolCallId,
        test::{ScriptedProvider, call},
    };
    use serde_json::json;

    use super::{Asked, Read, branch, unwritten};

    /// A note left out of a copy is taken out of the call that wrote it, whatever shape the call's
    /// arguments came in.
    #[test]
    fn a_note_left_out_is_taken_out_of_its_call_in_every_shape() {
        let note = json!({ "action": "note", "content": "the secret plan" });
        let left = [(nachalnik::ContextId(12), "the secret plan".to_owned())];
        for args in [
            note.clone(),
            json!({ "call": note.clone() }),
            json!({ "call": note.to_string() }),
        ] {
            let mut written = nachalnik::ToolCall::new("c1", "context", args.clone());
            unwritten(&mut written, &left);
            assert!(
                !written.args.to_string().contains("the secret plan"),
                "{args} kept the note: {}",
                written.args
            );
        }
    }

    /// Two forks of a turn compare their copies in the order they took them, whichever reaches the
    /// comparison first.
    ///
    /// note: the order the kernel runs a turn's calls in under `--parallel-tool-calls` is a
    /// `JoinSet`'s, which no test can choose, so this stands between the first fork's copy and its
    /// comparison and runs the second there: something is written to the context, and the second
    /// fork is let go for as long as it takes to copy it. Compared in the order they reached the
    /// lock, the second fork found nobody before it and the first found nothing the second did not
    /// have, and both said they were the same context.
    #[test]
    fn forks_compare_their_copies_in_the_order_they_took_them() {
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(Arc::new(ScriptedProvider::new([
            ModelResponse::text("one way"),
            ModelResponse::text("the other way"),
        ])));
        kernel.push(ContextItem::user("go"));
        kernel.push(ContextItem::assistant(
            "",
            vec![
                call("c1", "fork", json!({ "action": "ask" })),
                call("c2", "fork", json!({ "action": "ask" })),
            ],
        ));
        let last_read = Arc::new(Mutex::new(Read::default()));
        let forked = Arc::new(AtomicU64::new(0));
        let ask = |kernel: Kernel,
                   last_read: Arc<Mutex<Read>>,
                   forked: Arc<AtomicU64>,
                   asking: &'static str,
                   looked: Box<dyn FnOnce() + Send>| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            let output = runtime.block_on(branch(
                &kernel,
                Asked {
                    call: &ToolCallId::from(asking),
                    question: Some("which way?"),
                    without: &[],
                },
                &OutputSink::disconnected(),
                &forked,
                &last_read,
                looked,
            ));
            output
                .expect("the fork answered")
                .content
                .to_text()
                .into_owned()
        };

        let (copied, taken) = mpsc::channel();
        let second = {
            let (kernel, last_read, forked) = (kernel.clone(), last_read.clone(), forked.clone());
            move || {
                ask(
                    kernel,
                    last_read,
                    forked,
                    "c2",
                    Box::new(move || {
                        let _ = copied.send(());
                    }),
                )
            }
        };
        let (written, running) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(None)));
        let first = ask(
            kernel.clone(),
            last_read,
            forked,
            "c1",
            Box::new({
                let (kernel, written, running) = (kernel.clone(), written.clone(), running.clone());
                move || {
                    *written.lock().unwrap() =
                        Some(kernel.push(ContextItem::user("written between the two copies")));
                    *running.lock().unwrap() = Some(std::thread::spawn(second));
                    // the second fork takes a copy before this fork compares if it can. It cannot
                    // when the lock is held from before the copy, so this waits
                    let _ = taken.recv_timeout(Duration::from_millis(300));
                }
            }),
        );
        let second = running
            .lock()
            .unwrap()
            .take()
            .expect("the second fork was started")
            .join()
            .expect("the second fork answered");
        let written = written.lock().unwrap().expect("the item was written");

        assert!(
            first.contains("the same context answering again"),
            "the first copy has nobody before it: {first}"
        );
        assert!(
            second.contains("wrote to your context") && second.contains(&written.to_string()),
            "the second copy has an item the first did not, and says which: {second}"
        );
    }
}
