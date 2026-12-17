//! What a session may spend: the ceiling, and what is charged against it and when.

use nachalnik::{Event, StopReason, Usage};

use super::{App, Speaker, text::thousands};

impl App {
    /// Adds what a response cost to the session's total, and stops the session if that was the last
    /// of what it was given.
    ///
    /// note: from the event rather than [`nachalnik::Budget`], the kernel's estimate of the request
    /// it is about to build. What is added is what the provider charged for the ones already sent -
    /// `input + output`, which [`Usage`] defines as the whole of a request's bill whichever dialect
    /// answered it - so this is a measurement rather than a conversion. Tokens rather than money
    /// because nothing here carries a price list; a money figure would need a table per model per
    /// endpoint, kept up to date by somebody, and silently wrong.
    ///
    /// note: a response the provider reported no figures for adds nothing, and the first time that
    /// happens it is said out loud. This cannot see over an endpoint that reports no usage, and a
    /// limit silently never reached is worse than no limit: whoever set it reads the session as
    /// bounded when nothing is bounding it.
    ///
    /// note: except for a response whose stream never finished. It never reaches the chunk the
    /// figures ride on, so its silence is about the stream rather than the endpoint, and saying
    /// otherwise after a ctrl+c, a `--max-run-seconds` or a dropped connection would tell whoever
    /// set the ceiling it has stopped meaning anything when it has not. `interrupted` and `cut off`
    /// are the stop reasons both of `nachalnik-providers`' dialects give a stream they were told to
    /// stop and one that ended mid-answer.
    ///
    /// note: a usage with neither figure in it is no usage, and one with only one of them is said
    /// once as well: what is added up is then a floor, and a ceiling counted against a floor is
    /// reached late.
    ///
    /// note: it stops after the response that crosses the line, because that is the first moment
    /// anybody knows what the response cost. A ceiling is a stopping rule, not a cap: the session
    /// ends having spent a little more than it, and the line says how much.
    ///
    /// note: a `fork`'s request is counted too, when the call that made it finishes: it is money
    /// the session spent, and a model drafting over and over would otherwise spend without limit
    /// under a ceiling that says there is one.
    pub(super) fn charge(&mut self, usage: Option<Usage>, stop: &StopReason) {
        let usage = usage.filter(|it| it.input_tokens.is_some() || it.output_tokens.is_some());
        // said only where it changes something: with no ceiling, being short by one response is not
        // news
        let telling = self.spend.is_some() && !self.unreported;
        let Some(usage) = usage else {
            let unfinished = matches!(
                stop,
                StopReason::Other(why) if why == "interrupted" || why == "cut off"
            );
            if telling && !unfinished {
                self.unreported = true;
                self.say(
                    Speaker::Note,
                    "this endpoint reports no usage, so nothing is counted against the ceiling; \
                     only a deadline can stop this session",
                );
            }

            return;
        };
        if telling && (usage.input_tokens.is_none() || usage.output_tokens.is_none()) {
            self.unreported = true;
            self.say(
                Speaker::Note,
                "this endpoint reports only half of what a response cost, so the ceiling is \
                 counted against less than was spent",
            );
        }

        self.count(
            usage
                .input_tokens
                .unwrap_or(0)
                .saturating_add(usage.output_tokens.unwrap_or(0)),
        );
    }

    /// Charges every response the log has recorded since the last one charged.
    ///
    /// note: called on every event rather than `model.finished` alone, because the event after a
    /// lag is the first moment anybody can know one was lost. That is always before another request
    /// goes out: a lag keeps the latest events and drops the oldest, so whatever follows the lost
    /// response is still on its way.
    pub(super) fn charge_since(&mut self) {
        // the cursor is moved in the same read, or a response recorded between two would be
        // passed over by both
        let (responses, last): (Vec<_>, _) = self.kernel.with_history(|log| {
            let responses = log
                .since(self.charged)
                .filter_map(|record| match &record.event {
                    Event::ModelFinished { usage, stop, .. } => Some((*usage, stop.clone())),
                    _ => None,
                })
                .collect();
            (responses, log.last_seq())
        });
        self.charged = last;
        for (usage, stop) in responses {
            self.charge(usage, &stop);
        }
        self.charge_advice();
    }

    /// Charges what the advisor has reported spending since the last look.
    ///
    /// note: on every event, for the same reason as responses: an advisor is asked while a call
    /// waits for its permission, and the question it was asked about is an event, so what it cost
    /// is charged before that call can run and before the next request goes out.
    ///
    /// note: counted whichever key paid for it. Borrowed, it is the session's own account; with a
    /// key of its own it is a second bill, and still tokens this session spent. `/spend` says how
    /// much of the figure was the advisor's, so neither reading is hidden inside the other.
    #[cfg(feature = "shell-advisor")]
    fn charge_advice(&mut self) {
        let Some((now, unreported)) = self
            .advisor
            .as_ref()
            .map(|advised| (advised.spent(), advised.unreported()))
        else {
            return;
        };
        // said once, as an endpoint that reports no usage is, and only where a ceiling is counting
        if unreported && self.spend.is_some() && !self.advice_unreported {
            self.advice_unreported = true;
            self.say(
                Speaker::Note,
                "the shell advisor reports less than its answers cost, so the ceiling is counted \
                 against less than was spent",
            );
        }
        // an `App` keeps one advisor for its life - `/restart` builds both again - so the figure
        // only grows
        let new = now.saturating_sub(self.advised);
        self.advised = now;
        if new > 0 {
            self.count(new);
        }
    }

    #[cfg(not(feature = "shell-advisor"))]
    fn charge_advice(&mut self) {}

    /// How many of the tokens spent were the advisor's.
    pub fn spent_on_advice(&self) -> u64 {
        #[cfg(feature = "shell-advisor")]
        return self.advised;
        #[cfg(not(feature = "shell-advisor"))]
        0
    }

    /// Adds what a provider charged to what this session has spent, and stops the turn once that
    /// reaches the ceiling; see [`App::charge`].
    pub(super) fn count(&mut self, tokens: u64) {
        // counted whether or not anything is watching the figure. Added up only under a ceiling,
        // a session that set one half way through would begin from zero, and `/spend` would
        // answer `0 tokens spent` after a turn that plainly cost some
        self.spent = self.spent.saturating_add(tokens);
        let Some(limit) = self.spend else {
            return;
        };
        if self.spent < limit || self.overspent {
            return;
        }
        self.overspent = true;
        self.interrupt();
        self.say(
            Speaker::Note,
            format!(
                "spent {} tokens of {}; stopping. `/spend N` raises the ceiling",
                thousands(self.spent as usize),
                thousands(limit as usize)
            ),
        );
    }

    /// What the provider has charged for this session, as the responses have reported it.
    pub fn spent(&self) -> u64 {
        self.spent
    }

    /// The ceiling that stops it, if anything has set one.
    pub fn spend(&self) -> Option<u64> {
        self.spend
    }

    /// Whether the ceiling has been reached, so nothing more will be sent.
    ///
    /// note: what a loop reads to decide whether to go on handing lines in. The refusal itself is
    /// [`App::start_turn`]'s, so a caller that does not ask still cannot spend anything; this is
    /// for the caller that would rather stop reading than be told `no` once a line.
    pub fn overspent(&self) -> bool {
        self.overspent
    }

    /// Whether the last turn stopped at `--max-requests-per-turn` with the model not done, waiting
    /// for `/continue`.
    ///
    /// note: the last turn's, and cleared by the next one: a pause somebody carried on from is not
    /// where the session stopped. What a headless run reads for its exit status: the records of a
    /// paused turn read exactly as those of one the model ended in as many requests.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Whether the last turn was refused for a request longer than the model takes, and the next
    /// one would be too.
    ///
    /// note: both halves. The refusal alone stays true after `/exclude` or `/limit` has made room,
    /// and the size alone is true before the compactor has had its go - which runs before every
    /// request and may bring it under. A refusal that still stands is the one a message cannot get
    /// past.
    ///
    /// note: the size is measured against the limit the endpoint published, and where it published
    /// none, against the context the refusal was for: no smaller than that, the next request is
    /// refused as well. Without it every line after the refusal was sent and refused in turn.
    ///
    /// note: a limit of `0` is no limit, as the kernel reads it: it is what an endpoint that does
    /// not know says, and taken literally every request after one refusal would be too large.
    pub fn oversized(&self) -> bool {
        self.oversized.is_some_and(|refused| {
            let budget = self.kernel.budget();
            still_too_large(budget.used(), budget.limit, refused)
        })
    }

    /// Whether a turn is being asked for after the session has spent what it was given, and says so
    /// if it is.
    ///
    /// note: it speaks, because the alternative is a message that goes into the context and is
    /// never sent with nothing on the screen accounting for it - the failure the whole program is
    /// against. Said on each attempt rather than once: every line somebody hands in gets an answer,
    /// and the answer is the same one.
    pub(super) fn broke(&mut self) -> bool {
        if !self.overspent {
            return false;
        }
        let spent = thousands(self.spent as usize);
        let limit = thousands(self.spend.unwrap_or_default() as usize);
        self.say(
            Speaker::Note,
            format!(
                "nothing more is being sent: {spent} tokens spent of {limit}. `/spend N` \
                     raises the ceiling, and `/spend 0` takes it away"
            ),
        );

        true
    }

    /// Sets the ceiling, or takes it away, and lets a stopped session carry on under the new one.
    pub fn set_spend(&mut self, limit: Option<u64>) {
        self.spend = limit;
        self.overspent = limit.is_some_and(|limit| self.spent >= limit);
        if self.overspent {
            self.interrupt();
        }
    }
}

/// Whether a request of `used` tokens would be refused again after one of `refused` was: over the
/// limit where there is one, and otherwise no smaller than the refused one.
fn still_too_large(used: usize, limit: Option<usize>, refused: usize) -> bool {
    match limit.filter(|limit| *limit != 0) {
        Some(limit) => used > limit,
        None => used >= refused,
    }
}

#[cfg(test)]
mod tests {
    use super::still_too_large;

    /// After a refusal, a request is too large again by the limit where the endpoint gave one, by
    /// the refused size where it gave none, and a limit of `0` is none.
    #[test]
    fn a_limit_of_nothing_does_not_hold_every_request_back() {
        assert!(still_too_large(1_001, Some(1_000), 5_000));
        assert!(!still_too_large(999, Some(1_000), 5_000));
        assert!(still_too_large(5_000, None, 5_000));
        assert!(!still_too_large(4_999, None, 5_000));
        assert!(!still_too_large(4_999, Some(0), 5_000));
        assert!(still_too_large(5_000, Some(0), 5_000));
    }
}
