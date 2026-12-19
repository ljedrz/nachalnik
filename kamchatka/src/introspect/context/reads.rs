//! The half of `context` that only reads: the listing, the search, the budget and the request.

use std::{collections::BTreeSet, sync::Arc};

use nachalnik::{Block, Content, ContextId, ContextItem, ContextKind, Event, Kernel, ToolCall};
use serde_json::Value;

use crate::{
    app::{Going, text::thousands},
    introspect::{Mine, TAKE, protected},
    tools::Careful,
};

/// How much of an item's text the listing shows on its row.
const GLIMPSE: usize = 48;

/// How many matching lines a `search` was asked for, or what is wrong with the way it asked.
///
/// note: a `take` that cannot be read is refused, as `log` refuses its own, so `take` does not mean
/// one thing in `search` and another in `log`. With a bare `as_u64`, `take: 0` would print a
/// heading with a colon and no lines under it, a malformed answer rather than a wrong one.
/// `take: -3` and `take: "3"` would be `None`, the same result as leaving `take` out: the model
/// asked for lines, was given a count, and nothing said its argument had not been read.
pub(super) fn taken(args: &Value) -> Result<Option<usize>, String> {
    match crate::tools::number(args, "take") {
        // `take: 0` is not an error: it asks for the same answer as a call with no `take`, the
        // count and the price. Refusing it would spend a turn on a meaningful call
        Ok(take) => Ok(take.filter(|&take| take != 0).map(|take| take as usize)),
        Err(_) => Err(format!(
            "`take` is a whole number of lines and this one is `{}`. Nothing was read, rather \
             than nothing being found: leave it out for the number of matches and their token \
             cost, which is what `take: 0` asks for too.",
            crate::tools::quoted(&args["take"])
        )),
    }
}

/// The context, item by item, or the whole of the named ones.
///
/// note: the table has two named columns instead of one headed `tokens`, matching the two figures
/// in the person's own pane: what an item puts into the next request, and what it keeps out of the
/// request. One column could show only one of those, so it would be wrong about the rows that
/// matter: an elided item sends a marker and holds its content, and so does any turn whose thinking
/// the endpoint will not take back, which is every turn under an OpenAI-compatible one. Read as a
/// budget, the held figure invites giving up what the request was not carrying; read as an
/// inventory, the sending figure hides tens of thousands of tokens the agent is carrying. Both
/// columns are what `held` in the next line and the expensive list under `budget` are counted from.
pub(super) fn look(
    kernel: &Kernel,
    ids: &[ContextId],
    whole: bool,
    own: Option<ContextId>,
    mine: &Mine,
    policy: &Careful,
) -> String {
    let items = kernel.items();
    let going = Going::of(kernel);
    if !ids.is_empty() {
        return ids
            .iter()
            .map(|id| full(&items, *id, &going, whole, mine, own))
            .collect::<Vec<_>>()
            .join("\n");
    }

    let budget = kernel.budget();
    // note: the undo depth is reported and named as someone else's. It is the stack behind the
    // terminal's `u` key, holds everybody's latest changes to this context, and keeps as many as
    // `Config::context_undo_depth`. This tool's `undo` does not touch it. Left unlabelled beside an
    // operation called `undo`, the figure would invite someone to try to walk back the person's
    // work
    let theirs = kernel.with_context(|context| context.undo_len());
    let withheld: usize = items.iter().map(|item| going.held_back(item)).sum();

    let mut out = inherited(kernel, &items, policy);
    out.push_str(&format!(
        "{} items · {} of them go into the next request\n\
         ~{} tokens going{}, ~{} held back - what the request does not carry, whether because \
         you set a state, because the endpoint will not take it, or because a call of yours has \
         no result yet\n\
         {} change(s) in the person's own undo stack, which is theirs; `undo` walks back what \
         you did\n\n",
        items.len(),
        going_in(items.iter(), &going, own),
        thousands(budget.used()),
        known(budget.limit)
            .map(|limit| format!(
                " of {} ({}%)",
                thousands(limit),
                (budget.fraction_used().unwrap_or_default() * 100.0).round() as usize
            ))
            .unwrap_or_default(),
        thousands(withheld),
        theirs,
    ));

    let shown = listed(&items);
    out.push_str(&unlisted(&items, shown.len(), false));
    out.push_str(HEAD);
    for item in shown {
        out.push_str(&line(item, &going, &row(item, &going, own)));
    }
    // over the rows shown, as both are notes about the table: a `+` on a row not listed, or a
    // number missing before the first one listed, is nothing the reader can see
    out.push_str(floor(shown));
    out.push_str(gaps(shown));

    // note: the second sentence is there because the columns are easy to misread. When asked what
    // it could free, a model names the turn holding the most of its own thinking and offers to
    // elide it. That frees what the turn is *sending* and none of what it holds, because the
    // endpoint is never sent those tokens. `budget` says this under its own table, and `look` is
    // where an agent reads the figure
    out.push_str(
        "\n`look` with `ids` reads any of these back, including the reasoning recorded on an \
         assistant turn; a long one arrives as its start and its end unless you ask for the \
         `whole` of it. `sending` is what an item adds to the next request; `held` is what it \
         holds beyond that, which the request does not carry - reasoning the endpoint is not sent \
         back, or what is behind an elision marker. Giving an item up frees what it is `sending` \
         and none of what it is holding.\n",
    );

    out
}

/// How many rows one `look` lists, with a selector or without one.
///
/// note: a cap, as `glob` has one, because the listing grows with the session and nothing else
/// bounds it: a long session's listing can outrun the output limit, and every request after it
/// carries it again. The header still counts and prices every item, so a capped listing is true about the whole context
/// and short only of the rows.
///
/// note: the most recent rather than the first, as `log` shows its most recent records. The items
/// a model is deciding about are mostly the ones it has just been handed, and the oldest are the
/// ones a range reaches in one selector: the line above the table names it.
pub(super) const ROWS: usize = 100;

/// How many of these items go into the next request: what the projection carries, and the turn
/// this call is in, which it will carry once this call has an answer.
fn going_in(
    items: impl IntoIterator<Item = impl AsRef<ContextItem>>,
    going: &Going,
    own: Option<ContextId>,
) -> usize {
    items
        .into_iter()
        .filter(|item| {
            let id = item.as_ref().id;
            going.costs.contains_key(&id) || Some(id) == own
        })
        .count()
}

/// The rows a listing shows: the last [`ROWS`] of them.
fn listed(items: &[Arc<ContextItem>]) -> &[Arc<ContextItem>] {
    &items[items.len().saturating_sub(ROWS)..]
}

/// The line above a listing that left rows out: how many, and what reaches them.
///
/// note: above the table rather than under it, because an output limit cuts from the end, and the
/// line that says rows are missing is the one a model needs to see whole.
///
/// note: a range is offered for the whole context and not for a class. A range lists every item
/// numbered in it, so the numbers of a class's earlier members can span many more items than the
/// class has, and a range suggested from them would be cut in turn.
fn unlisted(items: &[Arc<ContextItem>], shown: usize, class: bool) -> String {
    let left = items.len() - shown;
    if left == 0 {
        return String::new();
    }

    let reach = match class {
        true => format!(
            "they are numbered {} to {}, and a narrower `select` lists them",
            items[0].id,
            items[left - 1].id,
        ),
        // the rows just before the ones shown, and no more of them than one listing holds, so the
        // range it suggests is not cut in turn
        false => format!(
            "`select` a range such as `{}-{}` to list them",
            items[left.saturating_sub(ROWS)].id,
            items[left - 1].id,
        ),
    };

    format!(
        "showing the {shown} most recent, which is as many as this lists; the {left} before them \
         are not here: {reach}\n\n"
    )
}

/// The head of the table `look` lists items in, with a selector or without one.
const HEAD: &str = "  id  state       kind                 sending      held  what it is\n";

/// One row of that table, ending in what the item is.
fn line(item: &ContextItem, going: &Going, said: &str) -> String {
    format!(
        "{:>4}  {:<10}  {:<18}  {:>8}  {:>8}  {said}\n",
        item.id.0,
        item.state.to_string(),
        item.kind.name(),
        figure(item, going),
        match going.held_back(item) {
            0 => String::new(),
            held => thousands(held),
        },
    )
}

/// What one row says an item is sending: its figure, with a `+` where part of it is unpriced.
///
/// note: the `+` matches the context tab's mark, so the two things `0` can mean are not shown as
/// one figure. One function serves both tables: a `look` narrowed by a selector is the same
/// listing, and a picture in it is no cheaper there.
fn figure(item: &ContextItem, going: &Going) -> String {
    let figure = thousands(going.costs.get(&item.id).copied().unwrap_or(0));
    match item.uncounted {
        0 => figure,
        _ => format!("{figure}+"),
    }
}

/// The line under a full listing that accounts for the numbers it skips.
///
/// note: the listing contains every item and no identifier appears twice, so a missing number
/// belongs to an item no longer in the context: removed by an `undo` of its addition, or absent
/// from the snapshot this session resumed from. It never belongs to an item the listing left off.
/// Without the line, a model reading `24, 26` cannot tell which. The line appears only when there
/// is a gap, so an unbroken listing costs nothing.
fn gaps(items: &[Arc<ContextItem>]) -> &'static str {
    let ids: Vec<u64> = items.iter().map(|item| item.id.0).collect();
    let gapped = match (ids.iter().min(), ids.iter().max()) {
        (Some(low), Some(high)) => (high - low + 1) as usize != ids.len(),
        _ => false,
    };
    match gapped {
        true => {
            "\nthe numbers skip where an item was removed: a number is never given twice, so one \
             missing here is no longer in the context, not left off this list\n"
        }
        false => "",
    }
}

/// The line under a table that says what its `+` means, where any row carries one.
fn floor(items: &[Arc<ContextItem>]) -> &'static str {
    match items.iter().any(|item| item.uncounted != 0) {
        true => {
            "\na `+` is a floor: part of that item is content nothing here can put a number on, \
             so it and the total going cost more than they say\n"
        }
        false => "",
    }
}

/// The rows of the items a class comes to, which is the set a change naming the same class takes.
///
/// note: a selector is resolved against the context at the moment it is used, and without this the
/// only way to use one is to move something: `elide` with `select: "tool:shell"` says what it has
/// taken *after* taking it. Undoing that is one call, and knowing first is none.
///
/// note: the figures are the matched items' own rather than the session's, because that is the
/// number the decision turns on - what giving this class up would free - and the context's total is
/// on the line beside it to read them against. The rest of the accounting is `budget`'s.
///
/// note: the context's total and not the request's. The two figures are sums over the matched
/// items, and the request's total is a sum over every item plus the tool definitions, which have no
/// row in the table under it. Beside the request's total, a model budgeting against the line reads
/// the definitions as part of a context it cannot act on, and what it could give up as a smaller
/// share than it is, which makes giving things up look futile. The definitions are named on the
/// request's own line below.
///
/// note: the items a change would refuse are marked here rather than left to be discovered by the
/// change. A preview that named four items where a move takes three would be confidently wrong, and
/// [`protected`] is the same function the move itself consults, so the two cannot come apart.
pub(super) fn matched(
    kernel: &Kernel,
    select: &str,
    ids: &[ContextId],
    mine: &Mine,
    own: Option<ContextId>,
    policy: &Careful,
) -> String {
    let items = kernel.items();
    let going = Going::of(kernel);
    let wanted: BTreeSet<ContextId> = ids.iter().copied().collect();
    let picked: Vec<&Arc<ContextItem>> =
        items.iter().filter(|it| wanted.contains(&it.id)).collect();
    if picked.is_empty() {
        return format!(
            "`{select}` is a selector, and nothing in your context matches it. `look` with no \
             `select` lists what there is.{}\n",
            crate::introspect::unmatched(kernel, select)
        );
    }

    let sending: usize = (picked.iter())
        .map(|item| going.costs.get(&item.id).copied().unwrap_or(0))
        .sum();
    let withheld: usize = picked.iter().map(|item| going.held_back(item)).sum();
    let carried: Vec<Arc<ContextItem>> = picked.iter().map(|item| Arc::clone(item)).collect();
    let budget = kernel.budget();

    let mut out = inherited(kernel, &carried, policy);
    out.push_str(&format!(
        "`{select}` matches {} of {} items · {} of them go into the next request\n\
         ~{} of the ~{} tokens in the context are those items, and ~{} more of what they hold is \
         not going into the request\n\
         the next request is ~{}, of which ~{} is the tool definitions\n\n",
        picked.len(),
        items.len(),
        going_in(picked.iter(), &going, own),
        thousands(sending),
        thousands(budget.context_tokens),
        thousands(withheld),
        thousands(budget.used()),
        thousands(budget.tool_tokens),
    ));

    // the refusals are counted over every item the selector matched, listed or not, because the
    // sentence under the table is about what a change would take, and a change takes all of them
    let refused = picked
        .iter()
        .filter(|item| protected(item, mine, own).is_some())
        .count();
    let shown = listed(&carried);
    out.push_str(&unlisted(&carried, shown.len(), true));
    out.push_str(HEAD);
    for item in shown {
        let mut said = row(item, &going, own);
        if let Some(why) = protected(item, mine, own) {
            said.push_str(&format!(" · not yours to change: {why}"));
        }
        out.push_str(&line(item, &going, &said));
    }

    out.push_str(floor(shown));
    out.push_str(&format!(
        "\na change naming the same `select` takes {}{}. Giving them up frees what they are \
         `sending` and none of what they are holding; `look` with `ids` reads any of them back in \
         full.\n",
        match shown.len() == carried.len() {
            true => "these".to_owned(),
            false => format!("all {} of them, listed here or not", carried.len()),
        },
        match (refused, shown.len() == carried.len()) {
            (0, _) => String::new(),
            (n, true) => format!(", less the {n} marked as not yours"),
            (n, false) => format!(", less the {n} of them not yours"),
        }
    ));

    out
}

/// Which of these items this session did not produce, shown before the listing rather than after.
///
/// note: a session resumed under a second model can be asked whether it wrote an inherited turn,
/// and the model reaches for `look`. Without this line `look` has nothing to say: an item restored
/// from a snapshot is an ordinary item with no field marking it as inherited. The model can read
/// the turn, recognise its own voice, and confabulate a first-person account of writing another
/// model's sentence.
///
/// note: `setup` with `model` reports this too, but a model asking the question does not call
/// `setup`, and a fact reachable only through a tool nobody calls is not available, so it belongs
/// where the question is asked. It is a count in a listing that already counts items, not a
/// warning, and says nothing about the turns' worth.
///
/// note: this depends on `session.resumed` appearing in the log, not on the absence of
/// `context.added` alone, because `Kernel::drain_history` also removes those records. Without that
/// record, an item with no beginning here means the log was shortened, and reporting it as
/// inherited would be false.
fn inherited(kernel: &Kernel, items: &[Arc<ContextItem>], policy: &Careful) -> String {
    // the common case, a session never resumed, answered without gathering anything
    if !resumed(kernel) {
        return String::new();
    }
    let added: BTreeSet<_> = kernel.with_history(|session| {
        session
            .records()
            .filter_map(|record| match &record.event {
                Event::ContextAdded { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    });

    let carried: Vec<String> = items
        .iter()
        .filter(|item| !added.contains(&item.id))
        .map(|item| item.id.0.to_string())
        .collect();
    if carried.is_empty() {
        return String::new();
    }

    format!(
        "this session was resumed from a snapshot, and {} of the items below were already in it: \
         {}. They were not produced here. A turn among them reads in the first person and was \
         written by whatever model that session ran, which nothing in the turn records{}.\n\n",
        carried.len(),
        carried.join(", "),
        crate::introspect::if_reachable(kernel, policy, "setup:read", || {
            " - `setup` with `model` says what this one is".to_owned()
        }),
    )
}

/// Whether this session was resumed from a snapshot, which `session.resumed` in its log says.
pub(super) fn resumed(kernel: &Kernel) -> bool {
    kernel.with_history(|session| {
        session
            .records()
            .any(|record| matches!(record.event, Event::SessionResumed { .. }))
    })
}

/// One item's row: its label, then whatever else is worth knowing on one line.
fn row(item: &ContextItem, going: &Going, own: Option<ContextId>) -> String {
    let glimpsed = glimpse(&item.content.to_text());
    let mut said = match glimpsed.is_empty() {
        true => item.label.clone(),
        false => format!("{}: {glimpsed}", item.label),
    };
    if matches!(item.kind, ContextKind::AssistantMessage { .. }) {
        // `calls()` and `thinking()` are used rather than the kind's own slots. A provider can
        // record a turn in production order with both inside its content; reading the slots would
        // report a reasoning model as having thought nothing and asked for nothing
        let calls = item.calls().count();
        if calls != 0 {
            said.push_str(&format!(" [{calls} call(s)]"));
        }
        if item.thinking().next().is_some() {
            said.push_str(" [+reasoning]");
        }
        if let Some(blocks) = item.content.as_blocks() {
            said.push_str(&format!(" [{} ordered block(s)]", blocks.len()));
        }
    }
    if let Some(note) = &item.note {
        said.push_str(&format!(" · {note}"));
    }
    // and why it is not in the request, where the state column cannot say. An item the projector
    // dropped is `active` and not going, so the row reads `0` under `sending` with nothing to
    // account for it. The turn carrying the call being answered has no result yet, so it is out of
    // the projection for as long as the tool runs. The pane says this on the row in the projector's
    // own words, and this is the same sentence from the same place
    //
    // note: the turn this call is in says so instead. The projector's reason - no content and no
    // answered calls - is true of it and is only how things stand while its calls run, and a model
    // reading it about its own turn took it for something gone wrong
    match going.left_out.get(&item.id) {
        Some(_) if Some(item.id) == own => said.push_str(
            " · not going yet: this is the turn you are in, and it goes in once its calls have \
             their results",
        ),
        Some(why) => said.push_str(&format!(" · not going: {why}")),
        None => {}
    }

    said
}

/// How much of an item's content `look` shows either side of the gap before it is asked for the
/// whole thing.
///
/// note: reading an item copies it into the context. Asking to see a 9,000-token tool result to
/// decide whether to keep it costs nearly what keeping it costs, and cleaning up that way can
/// finish heavier than it started. A head and tail are enough to tell build noise from something
/// worth keeping; the whole thing is one argument away.
pub(super) const SAMPLE: usize = 1_500;

/// An item's content: whole if it is small or if it was asked for, a head and a tail otherwise.
fn sampled(text: &str, whole: bool) -> String {
    if whole || text.len() <= SAMPLE * 2 {
        return text.to_owned();
    }

    // on a character boundary, so that a cut through a multi-byte character does not panic
    let head = text.floor_char_boundary(SAMPLE);
    let tail = text.ceil_char_boundary(text.len() - SAMPLE);

    format!(
        "{}\n[... {} bytes not shown. Asking for an item copies it into your context, so reading \
         all of this costs about what carrying it costs; `whole: true` if you need it anyway ...]\n{}",
        &text[..head],
        thousands(tail - head),
        &text[tail..],
    )
}

/// The whole of one item, or the fact that there is no such item.
fn full(
    items: &[Arc<ContextItem>],
    id: ContextId,
    going: &Going,
    whole: bool,
    mine: &Mine,
    own: Option<ContextId>,
) -> String {
    let Some(item) = items.iter().find(|item| item.id == id) else {
        return format!("[{id}] there is no such item\n");
    };

    // note: what it holds, and then how much of that the request does not carry, because this view
    // reads a turn's thinking back and under most endpoints the thinking is the part that is not
    // carried. One figure would tell the agent that the page it is reading costs what it weighs, in
    // the one place that is most likely to be wrong.
    //
    // note: `Going::holds` rather than `ContextItem::tokens`, so both figures are counted on one
    // scale; `Going::holds` says why it is not the same figure as `tokens`
    let mut out = format!(
        "[{}] {} · {} · from {} · {} · {} tokens{}{}\n",
        item.id,
        item.label,
        item.kind.name(),
        item.source,
        item.state,
        thousands(going.holds(item)),
        match item.uncounted {
            0 => String::new(),
            n => format!(" and {n} piece(s) nothing here can price"),
        },
        match going.held_back(item) {
            0 => String::new(),
            held => format!(
                ", {} of them held back from the next request",
                thousands(held)
            ),
        },
    );
    if let Some(because) = &item.included_because {
        out.push_str(&format!("  it is here because: {because}\n"));
    }
    if let Some(note) = &item.note {
        out.push_str(&format!("  it is {} because: {note}\n", item.state));
    }
    if !item.meta.is_null() {
        out.push_str(&format!("  attached: {}\n", item.meta));
    }
    // note: what the moves will say about it, beside whatever its own metadata says. The metadata
    // records what was written when it was written - a pin this tool made, still reading
    // `by: context` on an item the person has since pinned again. A model reading it that way keeps
    // believing the pin is its own and keeps being refused. The refusal says whose it is, and this
    // is the same [`protected`] a state change consults, so the two cannot come apart. The metadata
    // stays, because somebody may be asking for that record
    if let Some(why) = protected(item, mine, own) {
        out.push_str(&format!("  not yours to change: {why}\n"));
    }
    // a turn that was recorded as an order is read back as one, block by block. This is what
    // `context` exists for and the one view of it that is not available anywhere else: the request
    // the model will be sent has the same parts in the same order, but by then the thinking looks
    // like a field rather than something that happened between two calls
    if let Some(blocks) = item.content.as_blocks() {
        out.push_str(&format!("  --- {} block(s), in order ---\n", blocks.len()));
        for (at, block) in blocks.iter().enumerate() {
            let said = match block {
                Block::Call(call) => {
                    format!("{}({})", call.tool, sampled(&call.args.to_string(), whole))
                }
                _ => block
                    .part()
                    .map(|part| sampled(&part.content.to_text(), whole))
                    .unwrap_or_default(),
            };
            let signed = match block.extra().is_null() {
                true => "",
                false => " (signed)",
            };
            out.push_str(&format!("  [{at}] {}{signed}: {said}\n", block.name()));
        }

        return out;
    }

    // the reasoning goes first, because on the turn that carries it, it explains the rest, and
    // because it is the one thing here the model cannot see in the request itself
    if let Some(reasoning) = item.reasoning() {
        out.push_str(&format!(
            "  --- reasoning ---\n{}\n",
            sampled(&reasoning.to_text(), whole)
        ));
    }
    out.push_str(&format!(
        "  --- content ---\n{}\n",
        sampled(&item.content.to_text(), whole)
    ));
    // note: the calls too, and which items answered them. A turn kept in the kind's own slots
    // holds its calls beside its text rather than in it, so without this a turn that only asked
    // for something read back as an empty content line under a row that said `[1 call(s)]`. A
    // model asked what one of those turns did read it again, three times over, and was shown the
    // same nothing each time
    let calls: Vec<&ToolCall> = item.calls().collect();
    if !calls.is_empty() {
        out.push_str(&format!("  --- {} call(s) ---\n", calls.len()));
        for call in calls {
            let results: Vec<String> = (items.iter())
                .filter(|it| {
                    matches!(&it.kind, ContextKind::ToolResult { call: answered, .. } if *answered == call.id)
                })
                .map(|it| it.id.to_string())
                .collect();
            out.push_str(&format!(
                "  {}({}) - {}\n",
                call.tool,
                sampled(&call.args.to_string(), whole),
                match results.is_empty() {
                    true => "no result yet".to_owned(),
                    false => format!("answered in [{}]", results.join(", ")),
                }
            ));
        }
    }

    out
}

/// The tools whose answers are about this session rather than anything outside it.
///
/// note: the four this program installs to let a model look at itself. An answer from one of them
/// is a reading of the context, the record, or the setup, so in the turn that asked for it, it can
/// say back what the turn said, which is why a search leaves it out of that turn.
const ABOUT_THE_SESSION: [&str; 4] = ["context", "fork", "log", "setup"];

/// Whether this is what a tool said about something other than the session.
fn told_by_the_world(item: &ContextItem) -> bool {
    matches!(&item.kind, ContextKind::ToolResult { tool, .. } if !ABOUT_THE_SESSION.contains(&tool.as_str()))
}

/// Where a piece of text is in the context, and what reading it costs - the count first.
///
/// note: excluded items are kept in full and never sent. The only other way to see inside one is to
/// read it back, which copies it into the context and undoes the saving. That would make excluded
/// items write-only from the model's side, which is not what "nothing is destroyed" means.
///
/// note: the rule is `log`'s rule: the count and its price first, the lines on request, and never
/// the item. A search that answered with what it found would be a second way to pay for an item
/// without meaning to, which this action exists to undo.
///
/// note: case is ignored. Searching for `landlock` in a context full of `Landlock` would silently
/// report no matches, which is false, and a silent false "nothing" is the one wrong answer a search
/// must not give.
pub(super) fn search(
    kernel: &Kernel,
    text: &str,
    only: &[ContextId],
    take: Option<usize>,
    own: &BTreeSet<ContextId>,
) -> String {
    let needle = text.to_lowercase();
    let items = kernel.items();

    // (item, matching lines), in context order
    let mut found: Vec<(&Arc<ContextItem>, Vec<String>)> = Vec::new();
    // counted rather than assumed from `only`, because they differ where it matters: an id naming
    // nothing is looked at zero times. Reporting it as one looked at says an item exists and lacks
    // the text. `look` answers `[99] there is no such item`; a search that quietly counted it would
    // be less honest
    let mut read = 0;
    // The items of the turn asking are passed over rather than read, so a nil result can say so.
    // The message that started the turn is one of them; a word only it holds would otherwise read
    // "no line of your context" while every item counts as looked at
    let mut passed = 0;
    for item in &items {
        if !only.is_empty() && !only.contains(&item.id) {
            continue;
        }
        // The turn asking is not read. Its calls carry the text being searched for, and so does
        // whatever it said and thought on the way to making them, and so does the message that
        // started the turn, which is a context item of its own. A search that read the rest of the
        // turn would find the text in the question the model is asking and report a match it made
        // itself.
        //
        // note: except what a tool answered in it, which nobody in the turn wrote. A model that
        // read a file and then searched it for a function the file defines was told no line of its
        // context said the name, because the read was in the turn asking - the false "nothing" the
        // doc comment above calls the one wrong answer. What still goes unread is a report on the
        // session itself, which quotes the turn back: a search's own answer names the text it
        // looked for, `log` reads out the calls, a fork's answer may repeat what it was asked, and
        // none of those is the context holding the text
        if own.contains(&item.id) && !told_by_the_world(item) {
            passed += 1;
            continue;
        }
        read += 1;
        let mut hay = item.content.to_text().into_owned();
        if let Some(reasoning) = item.reasoning() {
            hay.push('\n');
            hay.push_str(&reasoning.to_text());
        }
        for asked in item.calls() {
            hay.push_str(&format!("\n{} {}", asked.tool, asked.args));
        }
        let lines: Vec<String> = hay
            .lines()
            .filter(|line| line.to_lowercase().contains(&needle))
            .map(around(&needle))
            .collect();
        if !lines.is_empty() {
            found.push((item, lines));
        }
    }

    let matches: usize = found.iter().map(|(_, lines)| lines.len()).sum();
    let where_ = match only.is_empty() {
        true => String::new(),
        false => format!(
            " (looking only in {})",
            only.iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    // Ids that name nothing are reported rather than passed over. A search narrowed to a missing
    // item has not searched anything, and "nothing matched" leaves the model believing the item
    // exists
    let missing: Vec<String> = only
        .iter()
        .filter(|id| !items.iter().any(|item| item.id == **id))
        .map(|id| id.to_string())
        .collect();
    let unknown = match missing.as_slice() {
        [] => String::new(),
        [one] => format!(" There is no item {one}, so it was not among them."),
        _ => format!(
            " There are no items {}, so they were not among them.",
            missing.join(", ")
        ),
    };
    if matches == 0 {
        let passed = match passed {
            0 => String::new(),
            n => format!(
                " Not counted among them, the turn you asked from was not read - {n} item(s), the \
                 message that started it included - since what you said in it would have matched \
                 itself."
            ),
        };
        return format!(
            "no line of your context says `{text}`{where_}. Case was ignored, excluded items were \
             searched, and {read} item(s) were looked at.{passed}{unknown}\n",
        );
    }

    // rendered before it is priced, because the price is of this and not of an estimate of it
    let rendered: Vec<String> = found
        .iter()
        .flat_map(|(item, lines)| {
            lines
                .iter()
                .map(move |line| format!("  [{}] {}: {line}\n", item.id, item.label))
        })
        .collect();
    let counter = kernel.counter();
    let cost = counter.count(&nachalnik::Content::text(rendered.concat()));

    // and said on an answer that found something too, for the same reason: an id that named
    // nothing is a fact about the call, and a result that only reports what it found lets it pass
    // unnoticed
    let mut out = format!(
        "{} line(s) say `{text}`{where_}, ~{} tokens if you take them all, in {} item(s):{}\n",
        thousands(matches),
        thousands(cost),
        found.len(),
        match unknown.is_empty() {
            true => String::new(),
            false => format!("{unknown}\n"),
        },
    );
    for (item, lines) in &found {
        out.push_str(&format!(
            "{:>4}  {:<10}  {:<18}  {:>4} line(s)  {}\n",
            item.id.0,
            item.state.to_string(),
            item.kind.name(),
            lines.len(),
            glimpse(&item.label),
        ));
    }

    let Some(take) = take else {
        out.push_str(
            "\n`take` shows that many of the lines. None of this puts an item into your request: \
             an excluded one is still excluded, and searching it changed nothing.\n",
        );

        return out;
    };

    // note: the number is clamped, and the sentence says so. A model that writes a "big enough"
    // number would get the entire match set in one result, which the compactor elided on the way
    // in, so the tool paid for the answer and the model was left holding a marker. There is no way
    // to page further, so the sentence says what to narrow instead of inviting a second call that
    // returns the same first page
    let capped = take.min(TAKE);
    let shown = capped.min(rendered.len());
    match rendered.len() - shown {
        0 => out.push_str(&format!("\nall {} of them:\n", thousands(shown))),
        more => out.push_str(&format!(
            "\nthe first {}; {} more match and are not here:\n",
            thousands(shown),
            thousands(more)
        )),
    }
    if capped < take && shown < rendered.len() {
        out.push_str(&format!(
            "\n`take` is at most {}, so a wider one will not show the rest: a narrower `text`, or \
             `ids`, for the lines you did not get.\n",
            thousands(TAKE)
        ));
    }
    out.push_str(&rendered[..shown].concat());

    out
}

/// A matching line, trimmed to the part with the match in it.
///
/// note: around the match rather than from the start of the line, because the line is likely
/// minified or a log line, and its first eighty characters are not the part asked about.
fn around(needle: &str) -> impl Fn(&str) -> String + '_ {
    /// How much of a matching line comes back.
    const WINDOW: usize = 100;
    /// How much of it sits before the match, when there is room.
    const LEAD: usize = 30;

    move |line: &str| {
        let line = line.trim();
        if line.chars().count() <= WINDOW {
            return line.to_owned();
        }
        // note: counted in the lowercased line, where the offset came from. Lowercasing can change
        // a character's length: the Kelvin sign is three bytes and its `k` is one. The same offset
        // into the line as written can land inside a character, which panics
        let lower = line.to_lowercase();
        let at = lower
            .find(needle)
            .map(|byte| lower[..byte].chars().count())
            .unwrap_or_default();
        let from = at.saturating_sub(LEAD);
        let said: String = line.chars().skip(from).take(WINDOW).collect();

        format!(
            "{}{said}{}",
            if from > 0 { "…" } else { "" },
            if from + WINDOW < line.chars().count() {
                "…"
            } else {
                ""
            },
        )
    }
}

/// What the next request costs, what there is, and what giving something up would buy.
///
/// note: the action a compaction decision is made from, which `look` was being asked to be and is
/// not: a table of every item in insertion order answers "what am I carrying?" and not "what is it
/// costing me and what should go?". The expensive items decide that, so they are sorted and
/// totalled here rather than left to be found by reading.
///
/// note: it reports the estimate beside what the provider charged for the last request, and the
/// correction the counter has worked out from the difference, because the estimate is made without
/// the model's tokenizer and is usually low. An agent should not be budgeting silently against a
/// number nobody has checked.
///
/// note: the four ways of being held back are named and then divided in place, rather than counted
/// off by an ordinal. Every other number on this screen is an item id and the table under it opens
/// with a column of them, so "the first three" of four causes reads as *items 1, 2 and 3*, and a
/// model hunting for what those items are hiding spends calls, and carries what they fetch.
pub(super) fn budget(kernel: &Kernel, mine: &Mine, own: Option<ContextId>) -> String {
    let budget = kernel.budget();
    let going = Going::of(kernel);
    let withheld: usize = kernel
        .items()
        .iter()
        .map(|item| going.held_back(item))
        .sum();

    let room = match known(budget.limit) {
        Some(limit) => format!(
            " of {} ({}% full, ~{} left)",
            thousands(limit),
            (budget.fraction_used().unwrap_or_default() * 100.0).round() as usize,
            thousands(limit.saturating_sub(budget.used())),
        ),
        None => ", against a limit this provider does not report".to_owned(),
    };

    let mut out = format!(
        "the next request is ~{} tokens{room}\n  {} in the context, {} in the tool definitions\n\
         ~{} tokens are being held back: excluded or elided to a marker, which you set - and the \
         program excludes too: a note you walked back, and the whole of a shortened answer; \
         thinking this endpoint will not take back, which is not yours to change; and calls of \
         yours with no result yet, this one among them, which go in once their results are back. \
         `reset_state` puts an excluded or elided item back\n",
        thousands(budget.used()),
        thousands(budget.context_tokens),
        thousands(budget.tool_tokens),
        thousands(withheld),
    );
    // straight after the figures it qualifies, as `/budget` puts it for the person: a picture reads
    // as nothing, so a context carrying one looks small when it is not
    if !budget.fully_counted() {
        out.push_str(&format!(
            "{} piece(s) of content nothing here can put a number on, so every figure above is a \
             floor and the real request is larger\n",
            budget.uncounted
        ));
    }

    match budget.reported {
        Some(usage) => out.push_str(&format!(
            "the last request really cost {} in / {}, as the provider counted it\n",
            thousands(usage.input_tokens.unwrap_or_default() as usize),
            crate::app::text::charged(&usage),
        )),
        None => out.push_str(
            "nothing has been charged for yet, so the figures above are only an estimate\n",
        ),
    }
    if let Some(learned) = kernel.counter().calibration() {
        out.push_str(&match learned.observations {
            0 => "the estimate has not been checked against a real request yet; treat it as a floor\n"
                .to_owned(),
            seen => format!(
                "the estimate is corrected by x{:.2}, learned from {seen} request(s)\n",
                learned.scale
            ),
        });
    }

    // the expensive ones, biggest first: what a decision about compaction is made from.
    //
    // note: what the *projection* included, not what the states say. They are not the same list: a
    // tool result whose call is not in the request is repaired out of it by the projector, and is
    // costing nothing however active it looks. Offering it as something to save tokens by eliding
    // would be advice that buys nothing
    //
    // note: and sorted by what each one *costs the request*, not by what it holds. Those are the
    // same figure for most rows and not for a turn that thought at length, which can hold tens of
    // thousands of tokens and put a thousand into the request. Ranked by what it held, it would top
    // a list headed "the most expensive items actually going into it", offering the agent tens of
    // thousands of tokens for an elision that frees a thousand.
    let mut costly: Vec<_> = kernel
        .items()
        .into_iter()
        .filter(|item| going.sends_content(item))
        .collect();
    costly.sort_by_key(|item| std::cmp::Reverse(going.costs.get(&item.id).copied().unwrap_or(0)));
    costly.truncate(10);

    if costly.is_empty() {
        return out;
    }

    out.push_str(&format!(
        "\nthe {} most expensive item(s) actually going into it:\n{:>4}  {:<10}  {:<18}  {:>8}  {:>8}  what it is\n",
        costly.len(),
        "id",
        "state",
        "kind",
        "sending",
        "if all go",
    ));
    let freed = going.freed_by_eliding(kernel, &costly);
    let mut running = 0;
    for item in &costly {
        let cost = going.costs.get(&item.id).copied().unwrap_or(0);
        running += freed.get(&item.id).copied().unwrap_or(cost);
        // saying `not yours` saves a call that would only be refused: the item is not the model's
        // to move, the same reason a move gives
        let whose = match protected(item, mine, own) {
            Some(_) => " · not yours",
            None => "",
        };
        // what is held back beyond the request, when anything is. This row is where an agent
        // decides what to give up; the difference is what giving it up will not free. A turn's
        // thinking is already gone from the request
        let holding = match going.held_back(item) {
            0 => String::new(),
            held => format!(" · holding {} the request does not carry", thousands(held)),
        };
        out.push_str(&format!(
            "{:>4}  {:<10}  {:<18}  {:>8}  {:>8}  {}{whose}{holding}\n",
            item.id.0,
            item.state.to_string(),
            item.kind.name(),
            thousands(cost),
            thousands(running),
            glimpse(&format!("{}: {}", item.label, item.content.to_text())),
        ));
    }
    out.push_str(
        "\nthe fifth column is what eliding everything down to that row would save. Eliding a \
         reply keeps its tool calls, so a reply that is mostly a long call saves little. A row \
         that says it is holding something is holding it out of the request already - giving \
         that row up frees at most the fourth column and not the rest.\n",
    );

    out
}

/// The context limit, where the provider knows it.
///
/// note: a limit of `0` is what an endpoint that does not know says, and the budget reads it as no
/// limit; said as a number, it told the model its context was full with nothing left.
fn known(limit: Option<usize>) -> Option<usize> {
    limit.filter(|limit| *limit != 0)
}

/// The request that would go next, as a shape rather than as its bytes.
///
/// note: a summary and not the request itself, which must not be printed: the request *is* the
/// context, so answering with it would double every token the agent was asking about. Roles, sizes
/// and first lines are what "what am I about to send?" wants, and `/request` in the terminal has
/// the verbatim JSON for whoever wants that.
pub(super) fn request(kernel: &Kernel) -> String {
    let request = match kernel.preview_request() {
        Ok(request) => request,
        Err(e) => return format!("there is no request to preview: {e}\n"),
    };
    let projection = kernel.project();
    let budget = kernel.budget();

    let mut out = format!(
        "{} message(s), {} tool(s), ~{} tokens{}\n\n{:>4}  {:<10}  {:>8}  first line\n",
        request.messages.len(),
        request.tools.len(),
        thousands(budget.used()),
        known(budget.limit)
            .map(|limit| format!(" of {}", thousands(limit)))
            .unwrap_or_default(),
        "#",
        "role",
        "bytes",
    );

    for (index, message) in request.messages.iter().enumerate() {
        let said = message
            .content
            .as_ref()
            .map(|c| c.to_text())
            .unwrap_or_default();
        // note: this counts what goes out, not what was said, which is what `to_text` answers. A
        // turn that only calls a tool says nothing and sends its arguments. A picture's text is its
        // name. A turn carried as blocks holds its calls and thinking in its content
        let bytes = message.content.as_ref().map_or(0, Content::byte_len)
            + message
                .tool_calls
                .iter()
                .map(ToolCall::byte_len)
                .sum::<usize>()
            + message.reasoning.as_ref().map_or(0, Content::byte_len);
        out.push_str(&format!(
            "{:>4}  {:<10}  {:>8}  {}\n",
            index + 1,
            message.role.as_str(),
            thousands(bytes),
            glimpse(&said),
        ));
    }

    // note: split by what dropped it, because the two halves are answered differently and one list
    // could not say which was which. An item left out by its own state is one `reset_state` puts
    // straight back. An item the projector dropped is a consequence of something else in the
    // context; resetting its state does nothing, so change the cause. A model reading one
    // undifferentiated list would guess `reset_state`, which changes nothing and costs a call.
    let (by_state, by_projector): (Vec<_>, Vec<_>) =
        projection
            .skipped
            .iter()
            .partition(|left_out| match kernel.item(left_out.id) {
                Some(item) => !item.is_projected(),
                // an id the context no longer has is nothing a state change can reach either
                None => false,
            });

    if !by_state.is_empty() {
        out.push_str("\nleft out by its own state, which `reset_state` puts back:\n");
        for left_out in &by_state {
            out.push_str(&format!("  [{}] {}\n", left_out.id, left_out.reason));
        }
    }
    if !by_projector.is_empty() {
        out.push_str(&format!(
            "\nleft out by the projector (`{}`), the rule that turns your context into messages. \
             Resetting their state changes nothing - each is a consequence of something else, \
             and the cause is what there is to change:\n",
            kernel.projector().name(),
        ));
        for left_out in &by_projector {
            out.push_str(&format!("  [{}] {}\n", left_out.id, left_out.reason));
        }
    }
    if !projection.repairs.is_empty() {
        // note: a call with no result anywhere in the context is one still running or waiting to
        // run, and this call is always one of them. The projector cannot tell that from a result
        // that was taken away, so its line says only that the result is not there; a model reading
        // it about its own call could not tell what had been lost
        let items = kernel.items();
        let answered: BTreeSet<&nachalnik::ToolCallId> = items
            .iter()
            .filter_map(|item| match &item.kind {
                ContextKind::ToolResult { call, .. } => Some(call),
                _ => None,
            })
            .collect();
        let waiting: Vec<String> = items
            .iter()
            .flat_map(|item| item.calls())
            .filter(|call| !answered.contains(&call.id))
            .map(|call| format!("`{}`", call.id))
            .collect();

        out.push_str("\nand what that same projector rewrote, to keep the request valid:\n");
        for repair in &projection.repairs {
            match waiting.iter().any(|id| repair.contains(id.as_str())) {
                true => out.push_str(&format!(
                    "  {repair} - it has no result yet: it is this call, or one still waiting \
                     to run, and goes in once its result is back\n"
                )),
                false => out.push_str(&format!("  {repair}\n")),
            }
        }
    }
    // note: under a heading of its own, and one that says nothing was lost. This tool is read by a
    // model deciding what to do next, and "rewrote, to keep the request valid" over a line about a
    // tool result changing places invites it to fix something that is not broken, and a `note`
    // produces that line every time it is written
    if !projection.reordered.is_empty() {
        out.push_str(
            "\nand what it put in a different order than your context holds it, which costs \
             nothing and is nothing to act on:\n",
        );
        for moved in &projection.reordered {
            out.push_str(&format!("  {moved}\n"));
        }
    }

    out
}

/// The first line of something, shortened to fit a column.
fn glimpse(text: &str) -> String {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    match first.chars().count() > GLIMPSE {
        true => format!("{}…", first.chars().take(GLIMPSE - 1).collect::<String>()),
        false => first.to_owned(),
    }
}
