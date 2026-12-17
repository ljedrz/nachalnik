//! Turns what the runtime hands out into what a person reads.
//!
//! note: every function takes a value the kernel made and returns a `String`. None touch
//! [`super::App`], so they can be read without knowing what a tab is.
//!
//! note: none draw, so the *figures* functions are here rather than in `ui`. `thousands` is on
//! every line with a token count, and half of those lines are read by a model through `context`,
//! not by a person off a screen. A build with no screen needs them, so the drawing feature cannot
//! own them.

use std::borrow::Cow;

use nachalnik::{
    Block, Content, ContextItem, ContextKind, Event, GrantSource, Kernel, StopReason, Usage,
    Verdict,
};
// what one item says *as sent*, which is the one of the three item views that needs a projection
// to answer - and the one nothing but the screen asks for
#[cfg(feature = "tui")]
use nachalnik::{ContextId, Projection};
use serde_json::{Map, Value};

/// An event's name, and one line of whatever else it has to say.
///
/// note: `pub(crate)` because the trace pane reads these lines off a screen and the `log` tool
/// reads them to a model. Two accounts of one event in two places can disagree in the same session.
pub(crate) fn trace_line(event: &Event) -> (String, String) {
    let name = event.name();

    let detail = match event {
        Event::StateChanged { from, to } => format!("{from} → {to}"),
        Event::ContextAdded {
            id, label, tokens, ..
        } => format!("[{id}] {label}, {tokens} tokens"),
        Event::ContextChanged { id, from, to, .. } => format!("[{id}] {from} → {to}"),
        Event::ContextRecounted {
            tokens_before,
            tokens_after,
        } => format!("{tokens_before} → {tokens_after} tokens"),
        Event::ModelRequested {
            messages,
            tools,
            tokens,
            ..
        } => format!("{messages} messages, {tools} tools, ~{tokens} tokens"),
        Event::ModelFinished { stop, usage, .. } => match usage {
            Some(usage) => format!(
                "{stop:?}, {} in / {} (reported)",
                usage.input_tokens.unwrap_or(0),
                charged(usage)
            ),
            None => format!("{stop:?}"),
        },
        Event::ToolRequested { tool, .. }
        | Event::ToolStarted { tool, .. }
        | Event::ToolPanicked { tool, .. } => tool.clone(),
        Event::ToolFinished { tool, tokens, .. } => format!("{tool}, {tokens} tokens"),
        Event::PermissionRequested { request } => format!("{} ({})", request.tool, request.id),
        Event::PermissionDecided {
            tool,
            grant,
            source,
            ..
        } => format!(
            "{tool}: {grant}, {}",
            match source {
                GrantSource::Policy => "by the policy in force",
                GrantSource::User => "answered when it was asked about",
                GrantSource::Cancellation => "the calls were dropped",
                _ => "by something else",
            }
        ),
        Event::PolicyRuled {
            subject,
            verdict,
            answering,
            once,
        } => match (answering, once) {
            (Some(id), true) => format!("{subject}: {verdict}, for question {id}'s call alone"),
            (Some(id), false) => {
                format!("{subject}: {verdict} from now on, answering question {id}")
            }
            // note: a ruling for no question is a command answered at the network gate, which asks
            // about the command rather than a call. As a standing rule, it tells a model whose one
            // command was refused that every command after it will be refused too
            (None, true) => format!("{subject}: {verdict}, for one command alone"),
            (None, false) => format!("{subject}: {verdict} from now on"),
        },
        // note: the reason as well as the figures, because the report carries one. A pass announced
        // as `1 out, 4 elided, 8863 → 725 tokens` says what moved and not what moved it; the
        // compactor's own sentence - which threshold it crossed, and by how much - says whether the
        // pass was the system working or the limit being wrong. It is a field of the event, not a
        // gloss on one
        Event::Compacted { report } => format!(
            "{}, {} → {} tokens{}{}",
            moved(report),
            report.tokens_before,
            report.tokens_after,
            unpriced(report),
            match report.reason.is_empty() {
                true => String::new(),
                false => format!(": {}", one_line(&report.reason)),
            },
        ),
        Event::ContextFull { full, used, limit } => match (full, limit) {
            (true, Some(limit)) => format!(
                "{} of {} tokens, and nothing more the compactor may take",
                thousands(*used),
                thousands(*limit)
            ),
            (true, None) => "nothing more the compactor may take".to_owned(),
            (false, _) => "room again".to_owned(),
        },
        Event::ModelFailed { error, .. } | Event::StepFailed { error, .. } => one_line(error),
        // note: each event below here has its own arm instead of the catch-all, which prints a name
        // against an empty line. Each carries something worth reading; a log that names an event
        // and says nothing is one nobody opens
        Event::SessionStarted { session } => format!("session {session}"),
        Event::SessionResumed {
            session,
            items,
            tokens,
        } => format!(
            "session {session}: {}, ~{} tokens",
            plural(*items, "item"),
            thousands(*tokens)
        ),
        // note: not "nothing more will be recorded", which a resumed session's log contradicts on
        // the next line: the records carried on from it follow this one, and a model reading them
        // took the two for a contradiction
        Event::SessionFinished => {
            "the session ended; anything after this is a resume of it".to_owned()
        }
        Event::Interrupted => "stopped; whatever had arrived is kept".to_owned(),
        Event::TurnPaused { requests } => format!(
            "paused after {}; `/continue` carries on",
            plural(*requests, "request")
        ),
        Event::TurnUnfinished { calls } => format!(
            "the session ended before {} ran: {}",
            plural(calls.len(), "call"),
            calls
                .iter()
                .map(|call| call.0.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        // one of the two events that carry content, because a replacement overwrites something.
        // The first line of what went is worth the room
        Event::ContextReplaced {
            id,
            tokens_before,
            tokens_after,
            was,
        } => format!(
            "[{id}] {} → {} tokens; it said: {}",
            thousands(*tokens_before),
            thousands(*tokens_after),
            one_line(&was.to_text())
        ),
        Event::ReasoningReplaced {
            id,
            tokens_before,
            tokens_after,
            was,
        } => format!(
            "[{id}] {} → {} tokens; its reasoning was: {}",
            thousands(*tokens_before),
            thousands(*tokens_after),
            match was {
                Some(was) => one_line(&was.to_text()),
                None => "none".to_owned(),
            }
        ),
        Event::ContextUndone {
            items,
            removed,
            changed,
        } => format!(
            "{} now; {} taken back out, {} put back as they were",
            plural(*items, "item"),
            removed.len(),
            changed.len()
        ),
        Event::ContextRedone {
            items,
            restored,
            changed,
        } => format!(
            "{} now; {} back in, {} changed again",
            plural(*items, "item"),
            restored.len(),
            changed.len()
        ),
        Event::ContextAnnotated { id, meta, .. } => {
            format!("[{id}] {}", one_line(&meta.to_string()))
        }
        Event::ModelChanged { from, to } => {
            // the address beside each name where the two differ. It is the only way a switch that
            // kept the name reads as one at all
            let moved = from.as_ref().and_then(|i| i.endpoint.as_ref())
                != to.as_ref().and_then(|i| i.endpoint.as_ref());
            let named = |info: &Option<nachalnik::ModelInfo>| match info {
                None => "none".to_owned(),
                Some(info) => match (&info.endpoint, moved) {
                    (Some(endpoint), true) => format!("{} at {endpoint}", info.model),
                    _ => info.model.clone(),
                },
            };
            format!("{} → {}", named(from), named(to))
        }
        Event::ModelParamsChanged { params } => match params.is_empty() {
            true => "none; the provider's own defaults".to_owned(),
            false => one_line(&serde_json::to_string(params).unwrap_or_default()),
        },
        // not the payload: `/payload` prints the whole of it, and a log line that tried would
        // bury every other line in the pane
        Event::ModelPayload { payload } => format!(
            "{} bytes, rendered by the provider; /payload prints it",
            payload.to_string().len()
        ),
        Event::ToolUnknown { tool, .. } => {
            format!("`{tool}` was asked for and is not registered")
        }
        // the parser's sentence, not what was written, which can be as long as a file. The model
        // was answered with the part around the fault
        Event::ToolUnparsed { tool, error, .. } => {
            format!("`{tool}` was asked for with arguments that did not parse: {error}")
        }
        // a provider that does this is worth knowing about, which is why the kernel announces it
        Event::ToolCallRepaired { call, was, reason } => match was.is_empty() {
            true => format!("gave a call the identifier `{call}`: {reason}"),
            false => format!("`{was}` → `{call}`: {reason}"),
        },
        // this is the line that says where a repair further down got "earlier in the session"
        // from, in a session that read somebody else's
        Event::ToolCallsReserved { reserved } => {
            format!("{reserved} identifier(s) a loaded session had already used")
        }
        // the names, not the count: `4 tools` is a number somebody has to look up. The line exists
        // because what the model is offered changed
        Event::ToolsChanged { tools } => match tools.is_empty() {
            true => "none; the model is offered no tools at all".to_owned(),
            false => format!("{} offered: {}", tools.len(), tools.join(", ")),
        },
        // a swapped seam names what went out and what came in. The trace is where somebody reading
        // a session finds out that the projector changed mid-session
        Event::PolicyChanged { from, to }
        | Event::ProjectorChanged { from, to }
        | Event::CounterChanged { from, to } => format!("{} → {}", short(from), short(to)),
        Event::CompactorChanged { from, to } => format!(
            "{} → {}",
            from.as_deref()
                .map(short)
                .unwrap_or_else(|| "none".to_owned()),
            to.as_deref()
                .map(short)
                .unwrap_or_else(|| "none, so nothing is dropped".to_owned()),
        ),
        _ => String::new(),
    };

    (name.to_owned(), detail)
}

/// The request the kernel would send, or what stopped it building one.
pub(super) fn request_preview(kernel: &Kernel, keys: bool) -> String {
    // "why is that not in there?" is what somebody opens this to answer, and the JSON alone can
    // only say what is in there. The projection knows what it left out and what
    // it had to change to keep the request valid, so both go above it - and above the reason when
    // there is no request at all, which is where they are worth most
    let projection = kernel.project();
    let mut header = String::new();
    for left_out in &projection.skipped {
        header.push_str(&format!(
            "  [{}] left out: {}\n",
            left_out.id, left_out.reason
        ));
    }
    for repair in &projection.repairs {
        header.push_str(&format!("  repaired: {repair}\n"));
    }
    // note: the moves, under their own word. The conversation does not name them: nothing is lost
    // by a reorder, so a line about it in the chat reads like an alarm about the layout rule
    // working. They are worth the room here, where the question is why the order is not the
    // context's order
    for moved in &projection.reordered {
        header.push_str(&format!("  reordered: {moved}\n"));
    }

    let request = match kernel.preview_request() {
        // through `pretty`, so a picture in the context is named here rather than printed. This
        // view shows the shape of a request
        Ok(request) => match serde_json::to_value(&request) {
            Ok(value) => pretty(&value),
            Err(e) => format!("it will not serialize: {e}"),
        },
        Err(e) => nothing_to_send(kernel, &e.to_string(), keys),
    };
    if header.is_empty() {
        return request;
    }

    format!(
        "{} item(s) in, {} out:\n{header}\n{request}",
        projection.included.len(),
        projection.skipped.len()
    )
}

/// Why there is no request to show, in a sentence the reader can act on.
///
/// note: `the context projects to an empty request` is the runtime's own sentence, and it is
/// accurate: `step` refuses to send a request with no messages and says so in its own vocabulary.
/// It is the wrong answer to "what would go next?" in a session nobody has typed into yet, because
/// nothing has been said and the projector is working correctly. When the context is not empty, the
/// list of what was left out matters most, so `request_preview` builds that list before it asks for
/// the request and prints it above this sentence.
///
/// note: `keys` is [`super::App::keys`]. The way back is a context-tab key where one exists, and
/// `/reset_state` where the caller has no keys to press.
pub(super) fn nothing_to_send(kernel: &Kernel, why: &str, keys: bool) -> String {
    match kernel.items().len() {
        0 => "nothing yet: there is nothing in the context to send. Whatever you type next goes \
              in as an item, and this is where you will see what it turns into - as will \
              --system-prompt, --file, -r and /load, which put things in before you type anything."
            .to_owned(),
        items => format!(
            "{why}: not one of the {items} item(s) it holds is going. The list above says which \
             and why; {} puts one back.",
            match keys {
                true => "`space` on the context tab",
                false => "`/reset_state` with its number",
            }
        ),
    }
}

/// What a compaction pass moved, using the word for each mechanism.
///
/// note: removing and eliding are two mechanisms, and naming only the first misreports the
/// compactor that ships here. It never removes anything; it elides, so the call each result answers
/// keeps its answer. A count of removals would report every pass as `0 items out` in the line and
/// trace row, which are the only account a person gets of a context changing under them.
pub(super) fn moved(report: &nachalnik::CompactionReport) -> String {
    match (report.removed.len(), report.elided.len()) {
        (0, 0) => "nothing moved".to_owned(),
        (0, elided) => format!("{elided} elided"),
        (removed, 0) => format!("{removed} out"),
        (removed, elided) => format!("{removed} out, {elided} elided"),
    }
}

/// What of a compaction pass's two totals nobody priced, as a clause to go after them; nothing
/// where the counter priced it all.
///
/// note: said beside the figures, because without it `8863 → 725 tokens` over a pass that elided
/// a screenshot reads as a request that shrank by the difference, when the one before it was
/// larger than its figure by an amount nobody knows.
pub(super) fn unpriced(report: &nachalnik::CompactionReport) -> String {
    match (report.uncounted_before, report.uncounted_after) {
        (0, 0) => String::new(),
        (before, after) => format!(", {before} → {after} piece(s) unpriced"),
    }
}

/// A type's path with the modules taken off, which is the part somebody reads.
///
/// note: a seam names itself with `std::any::type_name`, so what arrives here is
/// `kamchatka::tools::Shedder` and the column it goes in is thirty characters wide.
///
/// note: every path in the string rather than the last segment of the whole of it, because a seam
/// can be generic and the counter this program ships is. `rsplit("::").next()` on
/// `nachalnik::tokens::Calibrating<nachalnik::tokens::BytesPerToken>` answers `BytesPerToken>`: the
/// wrong type, the outer one dropped, and a stray bracket. Shortening every path answers
/// `Calibrating<BytesPerToken>`.
pub(crate) fn short(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut segment = String::new();
    let flush = |segment: &mut String, out: &mut String| {
        out.push_str(segment.rsplit("::").next().unwrap_or(segment));
        segment.clear();
    };

    for ch in name.chars() {
        match ch.is_alphanumeric() || ch == '_' || ch == ':' {
            true => segment.push(ch),
            false => {
                flush(&mut segment, &mut out);
                out.push(ch);
            }
        }
    }
    flush(&mut segment, &mut out);

    out
}

/// JSON, indented.
pub(super) fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(&without_blobs(value))
        .unwrap_or_else(|e| format!("it will not serialize: {e}"))
}

/// The same JSON with its base64 payloads taken out and named.
///
/// note: `/request`, `/payload` and `/raw` all print JSON that can carry
/// [`nachalnik::Content::Blob`]. A blob on this screen is several megabytes of `AAAAAAAA` where
/// somebody was looking for the shape of a request. What is needed is what the context tab row
/// says: that it is there, and how much of it there is. This says them and drops the rest. The
/// record keeps the whole of it; this is a view.
///
/// note: by shape rather than by length, because a long tool result is something somebody opened
/// this to read and must not be cut. The three shapes below are the three this workspace produces:
/// the kernel's own `Content::Blob`, a `data:` URI in the conventional dialect, and Google's
/// `inline_data`. A dialect this workspace does not produce goes through unelided; showing too much
/// is better than hiding something.
fn without_blobs(value: &Value) -> Value {
    match value {
        // `data:image/png;base64,AAAA...`, wherever it sits
        Value::String(text) => match text.split_once(";base64,") {
            Some((head, payload)) if head.starts_with("data:") => Value::String(shown_instead(
                head.trim_start_matches("data:"),
                payload.len(),
            )),
            _ => value.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(without_blobs).collect()),
        // `{ media_type | mime_type, data }`, which is both the kernel's shape and Google's
        Value::Object(fields) => {
            let mut elided: Map<String, Value> = fields
                .iter()
                .map(|(key, value)| (key.clone(), without_blobs(value)))
                .collect();

            let media = fields.get("media_type").or_else(|| fields.get("mime_type"));
            if let (Some(Value::String(media)), Some(Value::String(payload))) =
                (media, fields.get("data"))
            {
                elided.insert(
                    "data".to_owned(),
                    Value::String(shown_instead(media, payload.len())),
                );
            }

            Value::Object(elided)
        }
        _ => value.clone(),
    }
}

/// What is shown where a payload was.
///
/// note: an exact count, not the `292.47kB` `Blob`'s own `Display` gives. This one stands inside
/// `/payload`, which is the request byte for byte with the base64 taken out, so the number is the
/// length of the string that was removed from the JSON being read, and rounding it would break the
/// one view that promises exactness.
fn shown_instead(media_type: &str, bytes: usize) -> String {
    format!("[ base64 blob, {media_type}, {bytes} bytes ]")
}

/// Exactly what one item puts into the next request, in the projector's own words.
///
/// note: the whole context is projected rather than the item on its own, because an item's message
/// is not always a function of the item. A tool result whose call is missing is repaired away, and
/// an item projected alone has no call anywhere, so a lone projection would report "the model gets
/// nothing" about a result the model is about to read.
///
/// note: `included` and `messages` line up one for one under a projector that makes one message per
/// item, which is the dialect this program speaks. One that merges them - and the `Projector`
/// documentation offers that as an example - has no per-item answer to give, and saying so is
/// better than pointing confidently at the wrong message.
#[cfg(feature = "tui")]
pub(super) fn projected(projection: &Projection, id: ContextId) -> String {
    if let Some(left_out) = projection.skipped.iter().find(|item| item.id == id) {
        return format!(
            "nothing: this item is not in the request.\n\n  {}",
            left_out.reason
        );
    }
    let Some(at) = projection.included.iter().position(|other| *other == id) else {
        return "nothing: the projector neither included this item nor said why.".to_owned();
    };
    if projection.included.len() != projection.messages.len() {
        return format!(
            "{} item(s) became {} message(s), so no one of them is this item's alone. \
             ctrl+p shows the whole request.",
            projection.included.len(),
            projection.messages.len()
        );
    }

    // what the projector had to change about this item to keep the request valid: a dropped call,
    // an ordered turn flattened into slots, a result put back behind the call it answers. It is
    // the answer to "why does this not look like what I am reading on the other page?", and it is
    // only ever visible on ctrl+p otherwise
    //
    // note: both lists, kept under their own words. A move is not a repair - nothing is lost by
    // one - and that is why the conversation does not mention them; this page is the
    // other half of that, where the question is about this item and the honest answer includes
    // where it ended up
    let named = |line: &&String| names_item(line, id);
    let header: String = (projection.repairs.iter().filter(named))
        .map(|repair| format!("repaired: {repair}\n\n"))
        .chain(
            (projection.reordered.iter().filter(named))
                .map(|moved| format!("reordered: {moved}\n\n")),
        )
        .collect();

    format!("{header}{}", as_sent(&projection.messages[at]))
}

/// Whether a projector's sentence names item `id`: `item 3`, and not the `item 3` at the start of
/// `item 30`.
#[cfg(feature = "tui")]
fn names_item(line: &str, id: ContextId) -> bool {
    let named = format!("item {id}");
    line.match_indices(&named).any(|(at, _)| {
        !line[at + named.len()..]
            .chars()
            .next()
            .is_some_and(|next| next.is_ascii_digit())
    })
}

/// A projected message, laid out for reading.
///
/// note: not `to_string_pretty`. The JSON of a message writes every newline in its content out as
/// `\n` on one enormous line, and the content is what this page is for, for the same reason a
/// permission question does not show somebody the JSON of what a tool is about to run. `ctrl+p` is
/// still the byte-for-byte view, of this and of everything around it.
#[cfg(feature = "tui")]
fn as_sent(message: &nachalnik::Message) -> String {
    let mut out = format!("role: {}", message.role);
    if let Some(name) = &message.name {
        out.push_str(&format!("\nanswers: {name}"));
    }
    out.push_str("\n\n");

    match &message.content {
        Some(content) => out.push_str(&whole(content)),
        None => out.push_str("(no content)"),
    }
    if let Some(reasoning) = &message.reasoning {
        out.push_str(&format!("\n\nreasoning:\n{}", whole(reasoning)));
    }
    for call in &message.tool_calls {
        out.push_str(&format!("\n\n{}({})", call.tool, call.args));
    }

    out
}

/// The whole of what an item holds, including what its kind carries beside its content.
///
/// note: a turn recorded in the conventional three slots keeps its calls and its reasoning in the
/// kind rather than in the content, so reading the content alone would show an empty box for a turn
/// that is nothing but tool calls, which is most of them. One recorded as ordered blocks has all
/// three in the content already, and `whole` lays those out in the order they were produced.
///
/// note: not behind `tui`, though the screen is the usual reader. Anything a *command* can reach
/// cannot live behind the feature that draws, and asking a session on the other end of a socket
/// what an item says is the same act as pressing enter on the context tab, so it has one answer.
/// See [`crate::remote`].
pub(crate) fn stored(item: &ContextItem) -> String {
    let mut out = whole(&item.content);
    // note: why the item is here at all, which outlives every state it passes through and is
    // therefore the only place a fact about what it holds can be kept. The kernel sets it on the
    // pair an output limit leaves behind, and `context`'s own item view prints it, so this is
    // where the person reads what the model reads there
    if let Some(because) = &item.included_because {
        out = format!("it is here because: {because}\n\n{out}");
    }
    if let ContextKind::AssistantMessage {
        tool_calls,
        reasoning,
    } = &item.kind
    {
        if let Some(reasoning) = reasoning {
            out = format!("reasoning:\n{}\n\n{out}", whole(reasoning));
        }
        for call in tool_calls {
            out.push_str(&format!("\n\n{}({})", call.tool, call.args));
        }
    }

    out.trim().to_owned()
}

/// The whole of what an item says, including the parts `to_text` leaves out.
///
/// note: for most items this is the content and nothing else. For a turn a provider recorded in the
/// order it was produced, `to_text` is only the *text* blocks: right on the wire, wrong on this
/// screen, which shows what the item really holds. The thinking and the calls are read out where
/// they happened, because the thinking that led to the second call belongs between the two calls.
pub(crate) fn whole(content: &Content) -> String {
    let Some(blocks) = content.as_blocks() else {
        return unpadded(&content.to_text()).to_owned();
    };

    blocks
        .iter()
        .map(|block| {
            let said = match block {
                Block::Call(call) => format!("{}({})", call.tool, call.args),
                _ => block
                    .part()
                    .map(|part| part.content.to_text().into_owned())
                    .unwrap_or_default(),
            };
            match block {
                Block::Text(_) => said,
                _ => format!("{}:\n{said}", block.name()),
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Why a prompt could not hold this item, if it could not, written for the person who pressed the
/// key.
///
/// note: not gated on `tui`, because the terminal's `e` is not the only way in. A client editing an
/// item over [`crate::remote`] reaches [`super::App::revise`], which asks this the same question
/// before it writes, and so does the model's own `context revise`, so the three shapes that cannot
/// be rewritten are refused wherever the edit came from, in one place rather than three that drift.
///
/// note: an editor shows `Content::to_text` and commits what comes back as `Content::text`, so it
/// is faithful where those two are the whole of the item. [`stored`] already knows where they are
/// not - reading the content alone shows an empty box for a turn that is nothing but tool calls -
/// and this is the same reading, answered as a reason rather than as a page.
///
/// note: what makes a turn's calls unreachable is that they are not its content. They are on the
/// kind, beside it, and `Kernel::replace` writes content; so a person who edits one changes the
/// sentence the turn opened with and not the call they were looking at, and a call-only turn offers
/// them an empty box to do it in. Refusing is not a policy about rewriting history - `e` exists to
/// rewrite it - it is that this key cannot reach the thing on the screen.
///
/// note: `Content::Json` is not in here. It flattens to the string that would go on the wire either
/// way, so the round trip changes the variant and not a byte the model reads; and a tool result
/// full of JSON somebody wants to correct is the case `e` is most useful for.
///
/// note: the whole sentence rather than a noun for somebody else to build one out of, because the
/// three shapes are refused for three different reasons and a shared sentence could only say the
/// vague part of any of them. The keys that *do* work are appended where this is shown, since those
/// are the same whichever shape it is.
pub(crate) fn beyond_a_prompt(item: &ContextItem) -> Option<&'static str> {
    if item.content.as_blob().is_some() {
        return Some(
            "This item is a file that is not text, such as a picture or a PDF, and editing \
             changes what an item says.\n\nThere is no text here to put back. What an editor \
             opens holding is the line that stands in for the file on a screen - \
             `[image/png, 12.05kB]` - and committing it would write that sentence over the file \
             itself.",
        );
    }
    if item.content.as_blocks().is_some() {
        return Some(
            "This turn was recorded in the order it was produced, and editing changes what an \
             item says.\n\nWhat it says is the text among its blocks; the thinking and the tool \
             calls between them are not said, and putting back only the text would write that \
             text over the whole of it.",
        );
    }

    match &item.kind {
        ContextKind::AssistantMessage { tool_calls, .. }
            if !tool_calls.is_empty() && item.content.to_text().trim().is_empty() =>
        {
            Some(
                "This turn is a tool call and nothing else, and editing changes what an item \
                 says.\n\nA call is not something a turn said: it is held beside the content, \
                 and editing writes content. So there is nothing here for an editor to hold, \
                 and committing into one would write a sentence onto a turn whose call it had \
                 not touched.",
            )
        }
        _ => None,
    }
}

/// Why the reasoning of this item cannot be rewritten, if it cannot.
///
/// note: the counterpart of [`beyond_a_prompt`] for the reasoning slot, asked by every path that
/// writes it - the terminal's editor, a client over [`crate::remote`] and the model's `context`
/// tool - so the three refuse the same items for the same reasons.
///
/// note: plain reasoning is what an OpenAI-compatible endpoint hands back, and nothing checks it
/// on the way back in, so rewriting it changes what a later request reads and nothing else. What
/// is refused is reasoning a provider may have signed or sealed. Anthropic's and Gemini's thinking,
/// and the Responses API's encrypted reasoning, arrive as ordered blocks with the provider's data
/// attached; an altered signed block gets the next request refused, and an altered summary of a
/// sealed one changes nothing the model reads. Those turns keep their thinking in their content,
/// so a turn recorded as blocks is refused, and so is a reasoning slot holding blocks or a file.
pub(crate) fn reasoning_beyond(item: &ContextItem) -> Option<&'static str> {
    let ContextKind::AssistantMessage { reasoning, .. } = &item.kind else {
        return Some("Only a reply of the model's has reasoning to rewrite.");
    };
    if item.content.as_blocks().is_some() {
        return Some(
            "This turn was recorded in the order it was produced, so its thinking is among its \
             blocks, where the provider may have signed or sealed it. A signed block that comes \
             back altered gets the next request refused, and a sealed one is not what the model \
             reads back, so neither is rewritten.",
        );
    }
    match reasoning {
        Some(reasoning) if reasoning.as_blocks().is_some() || reasoning.as_blob().is_some() => {
            Some(
                "This reasoning is not plain text: it is held as the provider handed it over, \
                 which may be signed, and a signed block that comes back altered gets the next \
                 request refused.",
            )
        }
        _ => None,
    }
}

/// The first line of something, shortened.
pub(crate) fn one_line(text: &str) -> String {
    let first = text.lines().next().unwrap_or_default();
    match first.chars().count() > 96 {
        true => format!("{}…", first.chars().take(95).collect::<String>()),
        false => first.to_owned(),
    }
}

/// The same text without leading blank lines.
///
/// note: a presentation fix, not a correction to the record. The newlines are the provider's:
/// `inception/mercury` opens every message with two. The item keeps what arrived, because a runtime
/// whose record is "what arrived, tidied up" cannot answer what arrived, but the newlines must not
/// cost rows of a screen.
///
/// note: leading blank lines, not leading whitespace. Trimming whitespace takes the indentation off
/// the first line of a message that opens with a code block.
pub(super) fn unpadded(text: &str) -> &str {
    let mut rest = text;
    loop {
        let Some((line, tail)) = rest.split_once('\n') else {
            return rest;
        };
        if !line.trim().is_empty() {
            return rest;
        }
        rest = tail;
    }
}

/// How many characters of one line [`head`] keeps.
///
/// note: three or four rows of an ordinary terminal. A line is not a row: an MCP server's result is
/// JSON written on one line, and a web search's came to forty thousand characters, which the chat
/// tab drew in full under a limit of six lines.
pub(super) const HEAD_LINE: usize = 240;

/// The first few lines of something, each cut at [`HEAD_LINE`] characters, with a mark wherever
/// there was more.
pub(super) fn head(text: &str, lines: usize) -> String {
    // Strip blank lines first, or a provider that opens every message with two of them spends two
    // of a tool result's rows and truncates two lines early
    let text = unpadded(text);
    // note: one line past the kept ones is all the mark needs. This runs for every tool result on
    // the chat tab every frame; counting to the end walked the whole of each one
    let mut all = text.lines();
    let mut kept: Vec<Cow<'_, str>> = all
        .by_ref()
        .take(lines)
        .map(|line| match line.char_indices().nth(HEAD_LINE) {
            Some((cut, _)) => Cow::Owned(format!("{}…", &line[..cut])),
            None => Cow::Borrowed(line),
        })
        .collect();
    if all.next().is_some() {
        kept.push(Cow::Borrowed("…"));
    }

    kept.join("\n")
}

/// As much of a tool result's text as [`head`] could show, without writing out the rest.
///
/// note: [`Content::to_text`] writes a JSON result out whole, and the chat tab asks for every tool
/// result on every frame. JSON comes out on one line, of which `head` keeps [`HEAD_LINE`]
/// characters, so the writing stops at as many bytes as that many characters can take, and a
/// result cut short is still long enough for `head` to mark.
pub(super) fn excerpt(content: &Content) -> Cow<'_, str> {
    /// Takes bytes until it has `room` of them, and refuses after that.
    struct Capped {
        out: Vec<u8>,
        room: usize,
    }

    impl std::io::Write for Capped {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.room == 0 {
                return Err(std::io::ErrorKind::WriteZero.into());
            }
            let taken = buf.len().min(self.room);
            self.out.extend_from_slice(&buf[..taken]);
            self.room -= taken;
            Ok(taken)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    match content {
        Content::Json(value) => {
            let mut capped = Capped {
                out: Vec::new(),
                room: 4 * HEAD_LINE + 4,
            };
            // the error is the cap, and what was written before it is the point
            let _ = serde_json::to_writer(&mut capped, value.as_ref());
            // a cut can land inside a character, which comes out as a replacement at the very end,
            // past where `head` cuts
            Cow::Owned(String::from_utf8_lossy(&capped.out).into_owned())
        }
        other => other.to_text(),
    }
}

// ----------------------------------------------------------------------------------- figures

/// What one response cost, as `30 out` or `1,412 out, 1,139 of it reasoning`.
///
/// note: one renderer for the trace, `/budget`, and the `context budget` a model reads about
/// itself, so there is one sentence about the same two numbers to get right rather than three. It
/// must never add the two: [`Usage::reasoning_tokens`] is part of [`Usage::output_tokens`], so they
/// are shown as a whole and a share of it.
///
/// note: a reasoning model that returns none of its reasoning, such as `mercury-2.5`, can still
/// spend most of a turn on it, and without this nothing shows it on tokens somebody paid for.
/// `None` is silence, not zero: a provider that does not report reasoning is not one reporting none
/// of it.
///
/// note: a zero is said as `none of it reasoning` rather than left out like the silence. The
/// endpoint is saying the model did not think - asked not to, or one that does not - which is worth
/// knowing for somebody who may not know which kind of model they picked.
pub(crate) fn charged(usage: &Usage) -> String {
    let Some(out) = usage.output_tokens else {
        return "nothing reported".to_owned();
    };
    match usage.reasoning_tokens {
        None => format!("{} out", thousands(out as usize)),
        Some(0) => format!("{} out, none of it reasoning", thousands(out as usize)),
        Some(thinking) => format!(
            "{} out, {} of it reasoning",
            thousands(out as usize),
            thousands(thinking as usize)
        ),
    }
}

/// What a loop with no chat prints for a reference that went into the context, read off the event
/// that says so.
///
/// note: the chat draws a line for every reference from the item itself, the only thing `/attach`
/// and `/note` say for themselves, so with no chat they once said nothing. A `--connect` client has
/// only the event, and `--headless` says the same words so the two remain drop-ins for each other.
///
/// note: no count, unlike the chat's line. The event carries the counter's figure and not how much
/// of the item it could not price, and `0 tokens` for an attached picture reads as good news when
/// it is the opposite.
pub(crate) fn went_in(event: &Event) -> Option<String> {
    match event {
        Event::ContextAdded {
            id,
            kind,
            source,
            label,
            ..
        } if kind == "reference" => {
            Some(format!("[{id}] {label} ({source}) went into the context"))
        }
        _ => None,
    }
}

/// Why a model stopped before finishing, in a line; `None` where it finished or where something
/// else says why.
///
/// note: `interrupted` is the person's own act and says nothing where it worked; `cut off` is a
/// stream the provider saw break, reported by its own notice; `unreported` names no reason, so a
/// line after every turn would say nothing.
pub(crate) fn stopped_short(stop: &StopReason, asked: bool) -> Option<String> {
    match stop {
        StopReason::Length if asked => Some(
            "the model reached its length limit while asking for a tool, so the last call may be \
             cut short"
                .to_owned(),
        ),
        StopReason::Length => Some(
            "the answer stopped at the model's length limit; /continue asks for the rest"
                .to_owned(),
        ),
        StopReason::Refusal => {
            Some("the model declined: the endpoint reported a refusal or a filter".to_owned())
        }
        // the record has it, as an empty list of calls beside the stop, and a screen showed a
        // turn that simply ended
        StopReason::ToolUse if !asked => Some(
            "the model said it stopped to call a tool, and named none; the turn is over".to_owned(),
        ),
        StopReason::Other(why)
            if !matches!(why.as_str(), "interrupted" | "cut off" | "unreported") =>
        {
            Some(format!(
                "the model stopped for a reason this program does not know: `{why}`"
            ))
        }
        _ => None,
    }
}

/// What a command that changes the context says when a turn is running or waiting on an answer.
pub(super) const MID_TURN: &str = "not while a turn is running or a call is waiting to be answered";

/// What the policy's tab says where there is nothing to list, before [`guarded`]; `/permissions`
/// prints it then. See `App::nothing_decided`.
///
/// note: here rather than in the drawing pane, because `/permissions` is answered in a build with
/// no screen. The tab reads this same string, so the two cannot disagree about what an empty policy
/// means.
pub(crate) const NOTHING_DECIDED: &str = "nothing has been decided yet, so everything is asked \
     about - an empty list does not mean anything is allowed.\n\nAnswer a question with `a` to add \
     a rule here, where it can be changed later; `y` and `n` answer only that one call.";

/// What the file tools do about paths that usually hold credentials, and that the shell is held by
/// the sandbox instead, for a session offering the file tools and, or not, the shell; nothing
/// where it offers no file tools.
///
/// note: said only for the tools there are. A session with neither was told about the file tools
/// and "the sandbox below", and there was no sandbox below.
pub(crate) fn guarded(files: bool, shell: bool) -> Option<&'static str> {
    match (files, shell) {
        (true, true) => Some(
            "A few paths that usually hold credentials are always asked about by the file tools, \
             even once their capability is allowed. Those don't apply to shell commands, which the \
             sandbox below limits instead.",
        ),
        (true, false) => Some(
            "A few paths that usually hold credentials are always asked about by the file tools, \
             even once their capability is allowed.",
        ),
        (false, _) => None,
    }
}

/// The word a verdict is read back in, for a line a person reads.
///
/// note: one place, because it is one word per mechanism and there are two places that say it: the
/// permissions tab, which colours the answer, and `/permissions`, which prints the same rows for a
/// caller with no tab. A second spelling of `allow` beside the first would be a rule and a
/// paragraph disagreeing, unnoticed until the two were side by side.
pub(crate) fn verdict_word(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Allow => "allow",
        Verdict::Ask => "ask",
        Verdict::Deny => "deny",
    }
}

/// `1 item`, `12 items`: a count and the thing counted, agreeing.
///
/// note: the `item(s)` spelling everywhere else in this program is for text a *model* reads, where
/// the parenthesis costs a token and nothing else. This is for a line a person reads: `1 items` in
/// the corner of a screen is a small error that makes somebody wonder what else is approximate.
/// Only `s` plurals, because every noun on that line is one.
pub(crate) fn plural(n: usize, thing: &str) -> String {
    match n {
        1 => format!("1 {thing}"),
        n => format!("{} {thing}s", thousands(n)),
    }
}

/// Formats a number with `,` as the thousands separator.
pub(crate) fn thousands(n: usize) -> String {
    let digits = n.to_string();

    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }

    out
}

/// What a panic said, where it said it as text.
pub(crate) fn panicked(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|said| (*said).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "it said nothing about why".to_owned())
}

#[cfg(test)]
mod tests {
    use nachalnik::{ContextId, ContextState, Params, PermissionId, PermissionRequest, ToolCallId};

    use super::*;

    /// A projector's sentence about item 30 is not one about item 3.
    #[cfg(feature = "tui")]
    #[test]
    fn a_sentence_names_an_item_by_its_whole_number() {
        let three = ContextId(3);
        assert!(names_item("dropped item 3 (a result of `fs`): gone", three));
        assert!(names_item(
            "dropped the call `x` (c1) from item 3: its result",
            three
        ));
        assert!(names_item("moved item 3", three));
        assert!(!names_item(
            "dropped item 30 (a result of `fs`): gone",
            three
        ));
        assert!(!names_item("moved item 31 up behind item 300", three));
        assert!(names_item("moved item 31 up behind item 3", three));
    }

    /// A rule is said to stand from now on only where it does, and an answer for one call or one
    /// command is said to be that.
    #[test]
    fn a_ruling_says_how_long_it_holds() {
        let ruled = |answering: Option<u64>, once| {
            trace_line(&Event::PolicyRuled {
                subject: "net:reach".to_owned(),
                verdict: nachalnik::Verdict::Deny,
                answering: answering.map(nachalnik::PermissionId),
                once,
            })
            .1
        };

        assert_eq!(ruled(None, false), "net:reach: deny from now on");
        assert_eq!(ruled(None, true), "net:reach: deny, for one command alone");
        assert_eq!(
            ruled(Some(3), false),
            "net:reach: deny from now on, answering question 3"
        );
        assert_eq!(
            ruled(Some(3), true),
            "net:reach: deny, for question 3's call alone"
        );
    }

    /// A tool result's first lines carry a mark when there were more, and none when there were not.
    #[test]
    fn the_head_of_something_says_when_there_was_more() {
        assert_eq!(head("a\nb\nc", 3), "a\nb\nc");
        assert_eq!(head("a\nb\nc\nd", 3), "a\nb\nc\n…");
        // the blank lines a provider opens with are not counted against the ones kept
        assert_eq!(head("\n\na\nb", 2), "a\nb");
    }

    /// One long line is cut at its characters, not its bytes, and says it was cut; a line at the
    /// limit is left whole.
    #[test]
    fn the_head_of_something_cuts_a_line_longer_than_a_few_rows() {
        let whole = "é".repeat(HEAD_LINE);
        assert_eq!(head(&whole, 6), whole);

        let long = format!("{whole}and more\nnext");
        assert_eq!(head(&long, 6), format!("{whole}…\nnext"));
    }

    /// A JSON result is written only as far as `head` would show it, and what is cut short is
    /// still marked as cut once `head` has it; a small one is written whole.
    #[test]
    fn an_excerpt_of_a_large_json_result_is_marked_as_cut() {
        let small = Content::Json(std::sync::Arc::new(serde_json::json!({ "a": 1 })));
        assert_eq!(excerpt(&small), r#"{"a":1}"#);

        // four-byte characters, so the byte cap lands inside one
        let big = serde_json::json!({ "text": "🌶".repeat(100_000) });
        let big = Content::Json(std::sync::Arc::new(big));
        let excerpt = excerpt(&big);
        assert!(excerpt.len() <= 4 * HEAD_LINE + 4 + 3, "{}", excerpt.len());
        let shown = head(&excerpt, 6);
        assert!(shown.starts_with(r#"{"text":"🌶🌶"#), "{shown}");
        assert!(shown.ends_with('…'), "{shown}");
        assert_eq!(shown.chars().count(), HEAD_LINE + 1);

        // note: the closest a cut comes to too short: four-byte characters from the second byte
        // on, so the cap holds the fewest characters it can, and it still holds more than `head`
        // shows
        let tightest = serde_json::Value::String("🌶".repeat(100_000));
        let tightest = Content::Json(std::sync::Arc::new(tightest));
        let shown = head(&super::excerpt(&tightest), 6);
        assert!(shown.ends_with('…'), "{shown}");
    }

    /// What one event says, as the trace pane and the `log` tool both read it.
    fn said(event: &Event) -> String {
        trace_line(event).1
    }

    /// An item's state change names the item and what it became; nothing else on the trace answers
    /// that.
    #[test]
    fn an_item_that_changed_says_which_one_and_what_it_became() {
        assert_eq!(
            said(&Event::ContextChanged {
                id: ContextId(3),
                from: ContextState::Active,
                to: ContextState::Pinned,
                note: None,
            }),
            "[3] active → pinned"
        );
    }

    /// A question names the tool and the question number, because the answer is typed against that
    /// number and nothing else on the trace carries it.
    #[test]
    fn a_question_names_the_tool_and_the_question() {
        assert_eq!(
            said(&Event::PermissionRequested {
                request: PermissionRequest {
                    id: PermissionId(7),
                    call: ToolCallId("c1".to_owned()),
                    tool: "shell".to_owned(),
                    capabilities: Vec::new(),
                    args: std::sync::Arc::new(serde_json::json!({})),
                },
            }),
            "shell (7)"
        );
    }

    /// A context that has run out says the two figures it was measured against, and one that has
    /// room again says so. The event is announced on the change, so this line is the only account
    /// of it.
    #[test]
    fn a_full_context_says_what_it_was_measured_against_and_one_that_has_room_says_so() {
        assert_eq!(
            said(&Event::ContextFull {
                full: true,
                used: 8863,
                limit: Some(9000),
            }),
            "8,863 of 9,000 tokens, and nothing more the compactor may take"
        );
        // and the two shapes a limit does not cover: nothing to measure against, and room again
        assert_eq!(
            said(&Event::ContextFull {
                full: true,
                used: 12_345,
                limit: None,
            }),
            "nothing more the compactor may take"
        );
        assert_eq!(
            said(&Event::ContextFull {
                full: false,
                used: 12_345,
                limit: Some(9000),
            }),
            "room again"
        );
    }

    /// A failure says what it said, in one line: the model's failure and the step's are the same
    /// sentence to whoever reads them.
    #[test]
    fn a_failure_says_what_went_wrong() {
        assert_eq!(
            said(&Event::ModelFailed {
                error: "the endpoint said 429\nand then nothing".to_owned(),
                overrun: None,
            }),
            "the endpoint said 429"
        );
        assert_eq!(
            said(&Event::StepFailed {
                error: "the projection left no messages".to_owned(),
                overrun: None,
            }),
            "the projection left no messages"
        );
    }

    /// The three empty-payload events each carry a sentence of their own; a name against an empty
    /// line is a row nobody can read.
    #[test]
    fn the_events_with_nothing_in_them_say_what_they_were() {
        assert_eq!(
            said(&Event::SessionStarted {
                session: "session-1".to_owned(),
            }),
            "session session-1"
        );
        assert_eq!(
            said(&Event::SessionFinished),
            "the session ended; anything after this is a resume of it"
        );
        assert_eq!(
            said(&Event::Interrupted),
            "stopped; whatever had arrived is kept"
        );
    }

    #[test]
    fn a_turn_that_stopped_short_says_how() {
        assert_eq!(
            said(&Event::TurnPaused { requests: 1 }),
            "paused after 1 request; `/continue` carries on"
        );
        assert_eq!(
            said(&Event::TurnUnfinished {
                calls: vec![ToolCallId("c1".into()), ToolCallId("c2".into())],
            }),
            "the session ended before 2 calls ran: c1, c2"
        );
    }

    #[test]
    fn a_redo_says_what_came_back_and_what_it_changed() {
        assert_eq!(
            said(&Event::ContextRedone {
                items: 3,
                restored: vec![ContextId(1), ContextId(2)],
                changed: vec![ContextId(3)],
            }),
            "3 items now; 2 back in, 1 changed again"
        );
    }

    #[test]
    fn an_annotation_says_the_item_and_what_it_now_says() {
        assert_eq!(
            said(&Event::ContextAnnotated {
                id: ContextId(7),
                meta: serde_json::json!({ "worth": "a look" }),
                was: Value::Null,
            }),
            "[7] {\"worth\":\"a look\"}"
        );
    }

    #[test]
    fn the_parameters_say_what_is_being_sent_or_that_there_are_none() {
        // the provider's own defaults are in force, which is a different thing from every
        // parameter having been set to nothing
        assert_eq!(
            said(&Event::ModelParamsChanged {
                params: Params::new()
            }),
            "none; the provider's own defaults"
        );
        assert_eq!(
            said(&Event::ModelParamsChanged {
                params: [("temperature".to_owned(), Value::from(0.2))]
                    .into_iter()
                    .collect(),
            }),
            "{\"temperature\":0.2}"
        );
    }

    #[test]
    fn a_payload_says_how_big_it_is_and_where_to_read_it() {
        assert_eq!(
            said(&Event::ModelPayload {
                payload: serde_json::json!({ "model": "one" }),
            }),
            "15 bytes, rendered by the provider; /payload prints it"
        );
    }

    #[test]
    fn a_tool_that_is_not_registered_is_named() {
        assert_eq!(
            said(&Event::ToolUnknown {
                call: nachalnik::ToolCallId("c1".to_owned()),
                tool: "dig".to_owned(),
            }),
            "`dig` was asked for and is not registered"
        );
    }

    #[test]
    fn a_call_that_did_not_parse_says_what_the_parser_said() {
        assert_eq!(
            said(&Event::ToolUnparsed {
                call: nachalnik::ToolCallId("c1".to_owned()),
                tool: "fs".to_owned(),
                written: "{\"path\": ".to_owned(),
                error: "EOF while parsing a value at line 1 column 9".to_owned(),
            }),
            "`fs` was asked for with arguments that did not parse: EOF while parsing a value at \
             line 1 column 9"
        );
    }

    #[test]
    fn a_repaired_call_says_the_identifier_it_has_now_and_why() {
        // the provider gave no identifier at all, so there is nothing to arrow from
        assert_eq!(
            said(&Event::ToolCallRepaired {
                call: nachalnik::ToolCallId("call_0".to_owned()),
                was: String::new(),
                reason: "the provider left the identifier empty".to_owned(),
            }),
            "gave a call the identifier `call_0`: the provider left the identifier empty"
        );
        assert_eq!(
            said(&Event::ToolCallRepaired {
                call: nachalnik::ToolCallId("call_1".to_owned()),
                was: "1".to_owned(),
                reason: "the provider reused an identifier from earlier in the session".to_owned(),
            }),
            "`1` → `call_1`: the provider reused an identifier from earlier in the session"
        );
    }

    #[test]
    fn reserved_identifiers_say_how_many_a_loaded_session_had_used() {
        assert_eq!(
            said(&Event::ToolCallsReserved { reserved: 5 }),
            "5 identifier(s) a loaded session had already used"
        );
    }

    #[test]
    fn a_changed_compactor_says_what_went_out_and_what_makes_room_now() {
        assert_eq!(
            said(&Event::CompactorChanged {
                from: Some("kamchatka::tools::Shedder".to_owned()),
                to: Some("kamchatka::tools::KeepFirst".to_owned()),
            }),
            "Shedder → KeepFirst"
        );
        // and that nothing will ever be dropped is worth as much as the name of what will be
        assert_eq!(
            said(&Event::CompactorChanged {
                from: Some("kamchatka::tools::Shedder".to_owned()),
                to: None,
            }),
            "Shedder → none, so nothing is dropped"
        );
        assert_eq!(
            said(&Event::CompactorChanged {
                from: None,
                to: Some("kamchatka::tools::Shedder".to_owned()),
            }),
            "none → Shedder"
        );
    }

    /// A rewritten reasoning says how its size moved and what it said before, or that there was
    /// none.
    #[test]
    fn a_rewritten_reasoning_says_what_it_was() {
        let replaced = |was: Option<&str>| {
            said(&Event::ReasoningReplaced {
                id: ContextId(4),
                tokens_before: 1200,
                tokens_after: 30,
                was: was.map(Into::into),
            })
        };

        assert_eq!(
            replaced(Some("it said parser.rs")),
            "[4] 1,200 → 30 tokens; its reasoning was: it said parser.rs"
        );
        assert_eq!(
            replaced(None),
            "[4] 1,200 → 30 tokens; its reasoning was: none"
        );
    }

    /// Plain reasoning can be rewritten; reasoning held as blocks or as a file cannot, each alone.
    #[test]
    fn only_plain_reasoning_can_be_rewritten() {
        let reply = |reasoning: Option<nachalnik::Content>| {
            ContextItem::assistant("an answer", Vec::new()).with_reasoning(reasoning)
        };

        assert_eq!(reasoning_beyond(&reply(None)), None);
        assert_eq!(reasoning_beyond(&reply(Some("a thought".into()))), None);
        let blocks = nachalnik::Content::blocks([nachalnik::Block::reasoning("a signed thought")]);
        assert!(reasoning_beyond(&reply(Some(blocks))).is_some());
        let blob = nachalnik::Content::blob("application/octet-stream", "c2VhbGVk");
        assert!(reasoning_beyond(&reply(Some(blob))).is_some());
    }
}
