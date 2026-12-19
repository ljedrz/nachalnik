//! What the next request does with each context item, read off the projection rather than off the
//! states.
//!
//! note: its own file because four modules read it and only one of them is the screen -
//! `introspect::context` answers the model's `look` and `budget` out of it, `remote::protocol` puts
//! the same figures on a wire, and `app::views` and `app::transcript` draw them. It is not in
//! `app/mod.rs`, which is this terminal's own state, because it is a reading of the kernel, and the
//! model's account of its own budget and the person's are meant to be one piece of arithmetic.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use nachalnik::{Block, ContextId, ContextItem, ContextState, Kernel, Message};

/// What the next request does with each context item.
///
/// note: the two halves are one answer, taken from one projection, because they have to agree:
/// every item is either in the request for some number of tokens or out of it for a reason, and a
/// screen that worked the two out separately would have rows that are neither.
///
/// note: `#[non_exhaustive]`, because a struct of public fields that anybody may build with a
/// literal cannot gain one without breaking them. Nothing should build one - it is an answer rather
/// than a request, and [`Going::of`] is where it comes from - so it costs the caller nothing and
/// makes the next field a patch instead of a major.
#[non_exhaustive]
pub struct Going {
    /// What each item in the request costs it.
    pub costs: BTreeMap<ContextId, usize>,
    /// What each item holds, counted at the same moment as [`Going::costs`] with the same counter.
    ///
    /// note: not [`ContextItem::tokens`], which is the figure taken when the item arrived. A
    /// `Calibrating` counter learns a new scale from every response, and items already in the
    /// context keep their figure until `App` recounts them at the end of a *turn*. A reading inside
    /// a turn would set a stored figure on one scale against a freshly projected message on
    /// another, and the few percent between them would appear in the `held` column as tokens held
    /// back that nothing is holding, even under a projector that holds nothing back. The `context`
    /// tool is only ever called from inside a turn, so it would always see this.
    pub holds: BTreeMap<ContextId, usize>,
    /// Why each item that is not in the request was left out, in the projector's own words.
    pub left_out: BTreeMap<ContextId, String>,
    /// What the model reads in place of an item whose content is not going but is still in the
    /// request - that is, an elided one.
    ///
    /// note: taken from the projection rather than assembled from the item's state and note, for
    /// the same reason [`Going::left_out`] is. The brackets are the projector's and the words
    /// inside them are from whoever elided it. A screen that adds its own version next to the one
    /// the model reads would show a third thing that is neither.
    pub marker: BTreeMap<ContextId, String>,
    /// The turns whose reasoning the next request carries; `None` where the projection cannot say
    /// which message is which item's.
    ///
    /// note: read off the messages, for the reason [`Going::marker`] is. Whether reasoning goes
    /// back is the projector's decision, made from the provider's dialect and `--send-reasoning`,
    /// and it decides for an elided turn too. Somebody rewriting a turn's reasoning is told from
    /// here whether a later request will read what they wrote.
    ///
    /// note: an elided turn is never in it. With reasoning sent back flat, its message has the
    /// elision marker in the reasoning field, not the thinking, so a rewrite of that thinking is
    /// not read until the turn is put back.
    pub reasoning: Option<BTreeSet<ContextId>>,
}

impl Going {
    /// What the next request does with each item: what it costs, or why it is not in it.
    ///
    /// note: not [`ContextItem::tokens`], which is what an item *holds*. An elided one holds a
    /// thousand tokens and costs the dozen its marker takes; an excluded one holds whatever it
    /// holds and costs nothing. A pane showing the held figure under a column headed `tokens` would
    /// answer the wrong question, and would disagree with the status line beside it by exactly the
    /// elided items.
    ///
    /// note: read out of the projection rather than worked out here, because what an elided item
    /// costs is the marker the *projector* writes, in the brackets the projector chooses. A client
    /// that computed it would be keeping a second copy of a decision that is not its own.
    ///
    /// note: `left_out` comes from the projection because whether an item is going cannot be read
    /// off its *state*. A projector repairs a request to keep it valid, and an item it repairs away
    /// is `Active`, holding everything it holds, and not in the request. Restoring the whole of a
    /// truncated output beside the copy the model was shown makes one - the pair answer one call,
    /// so the whole takes the call and the short copy is dropped. A pane keyed on the state would
    /// have that row claiming to send its content, showing `0` for it, and accounting for none of
    /// what it holds.
    pub fn of(kernel: &Kernel) -> Going {
        let projection = kernel.project();
        let counter = kernel.counter();
        // `included` and `messages` line up one for one when a projector makes one message per
        // item. A merging projector has no per-item answer; the item's own figure is better than a
        // number from the wrong message
        let paired = projection.included.len() == projection.messages.len();

        Going {
            reasoning: paired.then(|| {
                projection
                    .included
                    .iter()
                    .zip(&projection.messages)
                    .filter(|(_, message)| carries_reasoning(message))
                    .filter(|(id, _)| {
                        kernel
                            .item(**id)
                            .is_some_and(|item| !item.state.is_elided())
                    })
                    .map(|(id, _)| *id)
                    .collect()
            }),
            // what the model reads where an elided item's content was. Only a paired projection can
            // answer it: the message that came out, not anything the item holds
            marker: match paired {
                false => BTreeMap::new(),
                true => projection
                    .included
                    .iter()
                    .enumerate()
                    .filter(|(_, id)| kernel.item(**id).is_some_and(|item| item.state.is_elided()))
                    .filter_map(|(at, id)| {
                        let said = projection.messages[at].content.as_ref()?;
                        Some((*id, said.to_text().into_owned()))
                    })
                    .collect(),
            },
            // every item, counted now, so that a subtraction against `costs` is one ruler at one
            // moment - see the note on the field
            holds: kernel
                .items()
                .iter()
                .map(|item| (item.id, counter.count_item(item)))
                .collect(),
            costs: projection
                .included
                .iter()
                .enumerate()
                .map(|(at, id)| {
                    let cost = match paired {
                        true => counter.count_message(&projection.messages[at]),
                        false => kernel.item(*id).map(|item| item.tokens).unwrap_or(0),
                    };

                    (*id, cost)
                })
                .collect(),
            // the projector's own words, not a second copy assembled here from the state and the
            // note, which would have no answer for an item the projector repaired away
            left_out: projection
                .skipped
                .into_iter()
                .map(|skipped| (skipped.id, skipped.reason))
                .collect(),
        }
    }

    /// Whether this item's own content is going into the request.
    ///
    /// note: two conditions rather than [`nachalnik::ContextState::sends_content`]; the second is
    /// the one that matters. An item may send content by state and still not be in the request,
    /// because a projector repairs a request to keep it valid: a second result for a call that
    /// already has one is dropped, as when a truncated output is restored beside the short copy.
    /// Everything asking whether this item's content is going asks here, so the columns, the reason
    /// beside them and `/budget` cannot drift apart.
    pub fn sends_content(&self, item: &ContextItem) -> bool {
        item.state.sends_content() && self.costs.contains_key(&item.id)
    }

    /// What this item holds that the next request will not carry - which is what sending the
    /// whole of it would add.
    ///
    /// note: the difference between the two counts rather than the whole of an item that is not
    /// going, because an item is not simply in or out. Those are the same number for an
    /// excluded or repaired-away item, whose message costs nothing; they are not for
    /// the two that are partly there. An elided one holds its content and sends a marker. And an
    /// assistant turn under an endpoint that will not take reasoning back - which is every
    /// OpenAI-compatible one - sends what it said and holds what it thought, which on a reasoning
    /// model is most of the session and would otherwise be reported nowhere.
    ///
    /// note: `count_item` and `count_message` count an assistant turn's reasoning and calls the
    /// same way, so the two figures are like for like and the difference is a number rather than
    /// an artefact. Where the projection adds something of its own - a label in front of a tool
    /// result - the message is the larger of the two and this is nought, which is the right
    /// answer: nothing is being held back.
    ///
    /// note: and [`Going::holds`] rather than [`ContextItem::tokens`], because like for like is
    /// also about *when*. The field's own note says what goes wrong otherwise.
    pub fn held_back(&self, item: &ContextItem) -> usize {
        self.holds(item)
            .saturating_sub(self.costs.get(&item.id).copied().unwrap_or(0))
    }

    /// What eliding each of these items would take off the next request.
    ///
    /// note: not what each one costs. An elided turn keeps its calls, which still answer their
    /// results, so a turn that is mostly a long call (a file written whole) frees almost nothing.
    /// Measured by projecting the context with these items elided, so the answer is the
    /// projector's and not a second copy of its rules here. The marker is the projector's own
    /// default, since the note a real elision gives it is not known yet.
    ///
    /// note: where the projection cannot say which message is which item's, the item's cost is
    /// the best figure there is.
    pub fn freed_by_eliding(
        &self,
        kernel: &Kernel,
        items: &[Arc<ContextItem>],
    ) -> BTreeMap<ContextId, usize> {
        let cost = |id: &ContextId| self.costs.get(id).copied().unwrap_or(0);
        let chosen: BTreeSet<ContextId> = items.iter().map(|item| item.id).collect();
        let elided: Vec<Arc<ContextItem>> = kernel
            .items()
            .into_iter()
            .map(|item| match chosen.contains(&item.id) {
                true => {
                    let mut item = (*item).clone();
                    item.state = ContextState::Elided;
                    item.note = None;
                    Arc::new(item)
                }
                false => item,
            })
            .collect();
        let projection = kernel.projector().project(&elided);
        if projection.included.len() != projection.messages.len() {
            return chosen.iter().map(|id| (*id, cost(id))).collect();
        }

        let counter = kernel.counter();
        let mut freed: BTreeMap<ContextId, usize> =
            chosen.iter().map(|id| (*id, cost(id))).collect();
        for (id, message) in projection.included.iter().zip(&projection.messages) {
            if let Some(frees) = freed.get_mut(id) {
                *frees = cost(id).saturating_sub(counter.count_message(message));
            }
        }

        freed
    }

    /// Whether the next request carries this turn's reasoning; `None` where that cannot be told.
    pub fn sends_reasoning(&self, item: &ContextItem) -> Option<bool> {
        Some(self.reasoning.as_ref()?.contains(&item.id))
    }

    /// What this item holds, on the same scale as everything else here.
    pub fn holds(&self, item: &ContextItem) -> usize {
        self.holds
            .get(&item.id)
            .copied()
            // an item added since this was taken; its own figure is the best there is
            .unwrap_or(item.tokens)
    }
}

/// Whether a projected message carries reasoning, in its own slot or among its blocks.
fn carries_reasoning(message: &Message) -> bool {
    message.reasoning.is_some()
        || message
            .content
            .as_ref()
            .and_then(|content| content.as_blocks())
            .is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|block| matches!(block, Block::Reasoning(_)))
            })
}
