//! What the events the kernel broadcasts do to the screen: an `impl App` of its own, since
//! [`App::on_event`] is one `match` over every event there is.

use nachalnik::{Delta, Event, Grant, GrantSource, StopReason};

use super::{
    Anchor, App, Speaker,
    text::{self, moved, thousands, trace_line, unpriced},
};

impl App {
    /// Takes in one event from the runtime.
    pub fn on_event(&mut self, event: Event) {
        // before anything is made of the event, so that whatever else this does with it - and
        // whatever a screen does after - happens to a session already written down
        self.keep_record();
        self.charge_since();

        // a line per streamed fragment would push everything else out of the trace before it could
        // be read - a long `cat` would erase the whole of it, one `tool.output` at a time. The
        // fragments themselves are on the chat tab; the session log
        // has them if `record_progress` is on
        match &event {
            Event::ModelDelta { .. } => {}
            Event::ToolOutput { call, tool, chunk } => {
                let (so_far, line) = self.streamed_bytes.entry(call.clone()).or_default();
                *so_far += chunk.len();
                let detail = format!("{tool}, {} bytes so far", thousands(*so_far));
                // one line that counts up, rather than one line per chunk, and a line of its own
                // for a call running beside it. The line is found by its number, since another
                // call's may have come after it; one pushed out of the trace is begun again
                let back = line.map(|number| self.traced - number);
                let at = back
                    .filter(|back| *back <= self.trace.len() as u64)
                    .map(|back| self.trace.len() - back as usize);
                match at.and_then(|at| self.trace.get_mut(at)) {
                    Some(counting) => counting.detail = detail,
                    None => {
                        *line = Some(self.traced);
                        self.trace("tool.output", detail);
                    }
                }
            }
            _ => {
                let (name, detail) = trace_line(&event);
                self.trace(name, detail);
            }
        }

        match event {
            Event::ModelDelta { delta } => {
                self.time_fragment();
                match delta {
                    Delta::Text(fragment) => self.append(Speaker::Model, &fragment),
                    Delta::Reasoning(fragment) => self.append(Speaker::Reasoning, &fragment),
                    // the arguments are shown once they parse, as the call the model actually made
                    _ => {}
                }
            }
            Event::ModelRequested {
                repairs,
                skipped,
                items,
                ..
            } => {
                // the last batch's one-off answers, which nothing can still be waiting for: a
                // request is only built from `Idle`, so every call they were given for has run
                self.policy.forget_network_grants();
                self.close();
                self.time_request();
                // note: split here rather than when the response lands, because here the context
                // has just been projected into the request and has not moved yet. Asked later, an
                // elided item would look as though it had gone out as a marker
                let going = self.going();
                self.pending = items.iter().fold(Anchor::default(), |mut anchor, id| {
                    match self.kernel.item(id).filter(|it| going.sends_content(it)) {
                        Some(item) => {
                            anchor.sent.push(id);
                            // `None` where the projection cannot say which message is which
                            // item's, and counted as sent then, as every turn was before this
                            if item.thinking().next().is_some()
                                && going.sends_reasoning(&item) == Some(false)
                            {
                                anchor.thought_kept.insert(id);
                            }
                        }
                        None => anchor.markers += going.costs.get(&id).copied().unwrap_or(0),
                    }

                    anchor
                });

                // the kernel altering what the model is told is not a detail for the trace pane.
                // One compaction pass can orphan half a dozen calls at once, though, and six
                // notices in a row push the answer off the screen to say one thing - so the
                // conversation gets the fact and the request preview gets the list
                //
                // note: and only when they change. See `App::reported_repairs` - a repair lasts as
                // long as the state that caused it, so the projector re-does it for every request
                // and honestly reports it again
                //
                // note: the count is everything being repaired rather than what is newly so,
                // because it is the number the preview will show. And the wording says the repair
                // stands: in the past tense it reads as something that happened to this one
                // request, which is exactly what somebody then goes looking for the cause of,
                // and there is nothing about this turn to find
                //
                // note: `/request` and not `ctrl+p`, which is the same page and is the key for it
                // on a screen. Everything this program says goes out of a headless run too, where
                // there is no keyboard and the trace holding the list is not printed - so a run
                // driven down a pipe would be told to press a key that does not exist there, about
                // a list it has no other way to see. The command works in both
                if repairs != self.reported_repairs {
                    match repairs.len() {
                        0 => {}
                        1 => self.say(
                            Speaker::Note,
                            format!(
                                "the request is repaired, and will be while this stands: {}",
                                repairs[0]
                            ),
                        ),
                        many => self.say(
                            Speaker::Note,
                            format!(
                                "the request is repaired in {many} places, and will be while they \
                                 stand; `/request` says where"
                            ),
                        ),
                    }
                    self.reported_repairs = repairs.clone();
                }
                for repair in &repairs {
                    self.trace("", format!("repaired: {repair}"));
                }
                for left_out in skipped {
                    self.trace(
                        "",
                        format!("[{}] left out: {}", left_out.id, left_out.reason),
                    );
                }
            }
            Event::ModelFinished {
                item, usage, stop, ..
            } => {
                self.unanswered = None;
                // note: the tokens are real and the words are gone. Some endpoints bill for
                // reasoning and return none of it: `mercury-2.5`'s stream carries no reasoning
                // field. The context tab shows a turn with nothing where the thinking was;
                // `/budget` shows the only trace of where the money went. Said once, because this
                // is true of the endpoint, not of this turn
                if !self.thought_unseen
                    && usage.is_some_and(|it| it.reasoning_tokens.is_some_and(|n| n > 0))
                    && self
                        .kernel
                        .item(item)
                        .is_none_or(|turn| turn.thinking().next().is_none())
                {
                    self.thought_unseen = true;
                    self.say(
                        Speaker::Note,
                        "this model is charged for reasoning it does not send back, so its \
                         thinking is a number in /budget and nowhere else"
                            .to_owned(),
                    );
                }
                // the provider has just said what that request really cost, and what it was
                // made of is still here from the event that sent it. Paired, they are the one
                // exact figure in this program's accounting; see `Anchor`
                if let Some(reported) = usage.and_then(|usage| usage.input_tokens) {
                    self.anchor = Some(Anchor {
                        reported: reported as usize,
                        ..std::mem::take(&mut self.pending)
                    });
                }
                // the turn is recorded, so whatever streamed is now part of the item. This also
                // lets a non-streaming provider work on a screen without being detected: the screen
                // had nothing, and the item is drawn either way. A loop that prints fragments must
                // also print the item itself; see `Headless::say`
                self.caught_up(item);
                // note: said, because nothing else says it. The screen draws a turn cut short as a
                // turn, a pipe prints it and exits `0`, and the record's `stop` was the only place
                // it was written down
                let asked = self
                    .kernel
                    .item(item)
                    .is_some_and(|turn| turn.calls().next().is_some());
                if let Some(why) = text::stopped_short(&stop, asked) {
                    self.say(Speaker::Note, why);
                }
                // note: said every time, because every such turn is lost to the model: the
                // projector leaves out a turn with no content and no calls, reasoning and all. A
                // model that answers inside a thinking block it never closes is filed this way by
                // an endpoint's own parser, and the person sees answers drawn as thinking and a
                // model that never remembers them
                if stop == StopReason::EndTurn
                    && !asked
                    && self.kernel.item(item).is_some_and(|turn| {
                        turn.content.to_text().trim().is_empty()
                            && turn.thinking().any(|it| !it.to_text().trim().is_empty())
                    })
                {
                    self.say(
                        Speaker::Note,
                        "the whole reply arrived as reasoning, with no answer, so the model will \
                         not see it in the next request; the endpoint may be reading the answer as \
                         thinking (on llama-server, `--reasoning-format none` sends it as text)"
                            .to_owned(),
                    );
                }
                self.report_timing(usage);
            }
            // the same fact can come from two places, and the second line says which of the two it
            // was: one is a count, the other is a guess
            Event::ModelFailed { error, overrun } => {
                self.unanswered = Some(error.clone());
                self.forget_timing();
                self.close();
                self.say_error(error);
                self.overran(overrun, true);
            }
            Event::StepFailed { error, overrun } => {
                self.close();
                self.say_error(error);
                self.overran(overrun, false);
            }
            // note: the policy refused the call on its own; no one was asked, and the tool result
            // records it only as `the call was not permitted`. When the tool's own capability is
            // `allow` (`shell` usually is), that leaves a refused call with nothing on screen
            // accounting for it. The permissions tab exists to answer why the call was refused
            Event::PermissionDecided {
                call,
                tool,
                grant: Grant::Deny,
                source: GrantSource::Policy,
                ..
            } => {
                if let Some(reason) = self.policy.why(&call) {
                    self.say(Speaker::Note, format!("{tool}: {reason}"));
                }
            }
            // the only place the old text and reasoning exist once the undo window closes; the
            // viewer reads them back off `←` and `→`
            Event::ContextReplaced { id, was, .. } => self.remember(id, super::Was::Said(was)),
            Event::ReasoningReplaced { id, was, .. } => self.remember(id, super::Was::Thought(was)),
            Event::ToolStarted { call, .. } => {
                self.streamed_bytes.insert(call, (0, None));
            }
            // note: nothing. The calls a turn asked for are on the turn's own item and are drawn
            // from it, so they arrive with the answer instead of one event later. They go when the
            // item goes, so there is no need to track which turn proposed them
            Event::ToolRequested { .. } => {}
            Event::ToolOutput { call, chunk, .. } => self.append_output(&call, &chunk),
            Event::ToolFinished { call, item, .. } => {
                self.streamed_bytes.remove(&call);
                // whatever this call streamed in is dropped for the item, which holds what the
                // model was actually given - and the line about what it cost is read off the item
                // too, truncation included, so a resumed session says the same thing this one does.
                // Another call's, still running, stays
                self.caught_up_with(&call, item);
                // a fork is charged in a kernel of its own, and this is the first moment after
                // it that this session hears anything
                let forked = self.introspect.as_ref().map_or(0, |it| it.forked());
                if forked > 0 {
                    self.count(forked);
                }
            }
            Event::Compacted { report } => {
                let mut note = format!(
                    "compacted: {}, {} → {} tokens{} ({})",
                    moved(&report),
                    report.tokens_before,
                    report.tokens_after,
                    unpriced(&report),
                    report.reason
                );
                if !report.refused.is_empty() {
                    note.push_str(&format!(
                        "; {} refused, because pinned",
                        report.refused.len()
                    ));
                }
                self.say(Speaker::Note, note);
            }
            // note: said, because it is the one thing about compaction a person has to act on. The
            // compactor keeps its promise - `Shedder` takes neither what the model's latest step
            // was handed nor what is pinned - so once the rest is gone, only the person or the
            // model can say what of that may go. The model is told by the notice the wiring gave
            // the kernel, which it reads in the next request; see `wiring::full_notice`
            //
            // note: whether the model was told is not said here. The kernel leaves the notice out
            // where it would take the request over the limit, and the notice says itself when it
            // goes in, as every item does
            //
            // note: and where the tool definitions alone are over the limit, nothing excluded makes
            // room, so the line says what does. Against a model that takes a thousand tokens it
            // asked for `/exclude` one line above the overrun saying no exclusion covers it
            Event::ContextFull {
                full: true,
                limit: Some(limit),
                ..
            } if self.kernel.budget().tool_tokens >= limit => {
                let tools = self.kernel.budget().tool_tokens;
                self.say(
                    Speaker::Note,
                    format!(
                        "the context is full, and no exclusion makes room: the tool definitions \
                         alone come to ~{} of the {} the model takes. `/tools toggle ID` stops \
                         offering a tool, and `/tools` lists them",
                        thousands(tools),
                        thousands(limit),
                    ),
                )
            }
            Event::ContextFull { full: true, .. } => self.say(
                Speaker::Note,
                "the context is full, and the compactor has nothing more it may take: what is left \
                 is the latest work of the turn in progress and what is pinned. `/exclude` what \
                 is no longer needed",
            ),
            Event::ContextFull { full: false, .. } => {
                self.say(Speaker::Note, "the context has room again")
            }
            Event::Interrupted => self.say(Speaker::Note, "stopped"),
            Event::ToolUnknown { tool, .. } => self.say(
                Speaker::Error,
                format!("the model asked for `{tool}`, which is not a tool here"),
            ),
            // the window the output limits are held to moves with the model; see `Limits`
            Event::ModelChanged { .. } => super::held_to_window(&self.kernel, &self.limits),
            // note: a file added to the context is not announced here. The chat already draws a
            // line for it off the item, and a second line off this event would say it twice for
            // every `-f` and every `/attach`. The derived line cannot go out of date, so it stays.
            // See `App::as_conversation`
            _ => {}
        }
    }
}
