//! The commands about what the model may do and what it costs: `/tools`, `/permissions` and
//! `/spend`.

use crate::app::{
    App, Speaker, Tab,
    text::{plural, thousands, verdict_word},
};

impl App {
    /// Stops offering one of the tools, or offers it again.
    ///
    /// note: covers every tool, including ones an MCP server brought, in both directions; see
    /// [`App::toggle`]. A command that could only drop a tool would have no way back: a session
    /// that dropped `fs` would have dropped it.
    ///
    /// note: the message names what it did in terms of the next request, because that is when it
    /// takes effect. Nothing about the session as it stands changes.
    pub(super) fn toggle_tool(&mut self, id: &str) {
        if id.is_empty() {
            self.say(
                Speaker::Error,
                "`/tools toggle ID` stops offering a tool, or offers it again; `/tools` lists \
                 them and marks the ones that are off",
            );
            return;
        }

        match self.toggle(id) {
            Some(true) => self.say(
                Speaker::Note,
                format!("`{id}` is offered again, from the next request"),
            ),
            Some(false) => self.say(
                Speaker::Note,
                format!("`{id}` is no longer offered; the next request will not mention it"),
            ),
            None => self.say(Speaker::Error, format!("there is no tool called `{id}`")),
        }
    }

    /// What the model is offered, and what this session is holding back.
    ///
    /// note: both, since `toggle` goes both ways. A list of what is on tells somebody how to turn a
    /// tool off but not how to get it back; the name of a tool that is off is what they would have
    /// to remember. One list with a mark rather than two, because the question is one - what can
    /// this model do - and a second list is a second place to look for a name.
    pub(super) fn tools(&mut self) {
        let offered = self
            .kernel
            .tool_specs()
            .into_iter()
            .map(|spec| (true, spec));
        let shelved = self
            .shelved
            .values()
            .map(|tool| (false, tool.spec()))
            .collect::<Vec<_>>();
        let mut all: Vec<_> = offered.chain(shelved).collect();
        all.sort_by(|(_, one), (_, two)| one.id.cmp(&two.id));

        let body = all
            .into_iter()
            .map(|(on, spec)| {
                let capabilities: Vec<_> =
                    spec.capabilities.iter().map(|c| c.to_string()).collect();
                let mark = match on {
                    true => "▸",
                    false => "·",
                };
                format!(
                    "{mark} {:<22}{}\n{:<24}[{}]\n",
                    spec.id,
                    spec.description,
                    "",
                    capabilities.join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        self.preview(
            "what the model is offered · /tools toggle ID turns one off",
            body,
        );
    }

    /// What the policy will answer about, and where the tab is to change any of it.
    ///
    /// note: the same rows the permissions tab draws, out of the same [`App::permissions`], and the
    /// same [`App::nothing_decided`] where there are none. A headless run gets this page rather
    /// than the tab: a tab is where somebody changes a rule, and a caller with no keys changes
    /// nothing, but it may ask what the rules are, and silence answers like a policy that allows
    /// nothing.
    ///
    /// note: the tab is opened as well as the page. A person at a desk sent `/permissions` to
    /// change a rule; a page printed down a pipe of somebody else's session changes nothing there.
    ///
    /// note: no clip and no column widths, because there is no window to fit. A rule's subject,
    /// answer and coverage are all said in full; a row cut at a script's terminal width reads as
    /// covering less than it does.
    pub(super) fn permissions_page(&mut self) {
        self.show(Tab::Permissions);
        // note: the page only where there is no tab to read it off, the same line `/help` draws. A
        // person at a desk sent this to be on the tab and change a rule there; a floating panel
        // over the tab would be the opposite. A caller with no screen is sent a page or silence
        if self.keys {
            return;
        }

        let rows = self.permissions();
        let undecided = self.undecided();
        let mut body = vec![format!(
            "{} · anything it has not been told about: {}",
            self.policy_name(),
            verdict_word(crate::tools::Careful::untold()),
        )];
        body.push(String::new());
        body.push("the rules:".to_owned());
        if rows.is_empty() {
            body.push(self.nothing_decided());
        } else {
            for row in rows {
                body.push(format!(
                    "  {}  {}  {}",
                    row.subject,
                    verdict_word(row.verdict),
                    row.covers()
                ));
            }
            let together = self.together();
            if !together.is_empty() {
                body.push(String::new());
                body.extend(together);
            }
        }
        // note: counted here as well as on the tab because the tab's count is drawn along its
        // bottom edge and a page has no bottom edge. This is the one figure that stops a short
        // table from reading as a whole policy: these are the subjects a call will stop and ask
        // about, and a table of two decisions standing for sixteen answers misleads
        body.push(String::new());
        body.push(format!(
            "and {} it will ask about, which are not listed above",
            plural(undecided, "subject"),
        ));

        // the sandbox, every part listed in full, since a page has nothing to open; and where
        // there is none to list, the line the tab draws along its bottom instead, since a session
        // under `--no-sandbox` read as one whose tools were held to something
        let view = self.sandbox_view();
        if view.is_none()
            && let Some(line) = self.confinement()
        {
            body.push(String::new());
            body.push(line);
        }
        if let Some(view) = view {
            body.push(String::new());
            body.push(format!("the sandbox: {} - {}", view.status.0, view.says));
            body.extend(view.note.map(|note| format!("  {note}")));
            let mut kind = None;
            for part in view.parts {
                if kind != Some(part.kind) {
                    kind = Some(part.kind);
                    body.push(format!("  {}", part.kind.name()));
                }
                let access = part
                    .access
                    .map(|(word, _)| format!("{word}, "))
                    .unwrap_or_default();
                let by = part
                    .rule
                    .map(|subject| format!(" (set by {subject})"))
                    .unwrap_or_default();
                body.push(format!("    {}: {access}{}{by}", part.name, part.says));
                body.extend(part.paths.iter().map(|path| format!("      {path}")));
            }
        }

        self.preview("the policy", body.join("\n"));
    }

    /// Says what the session has been charged, and changes the ceiling that stops it.
    ///
    /// note: named `spend_command` because `App::spend` is the ceiling itself and a method may not
    /// be both. The command is `/spend`, which is the word on the command line too.
    ///
    /// note: it exists because a ceiling a session cannot see is a session that stops for no reason
    /// anybody at it can read, and because somebody who set one and meant to set a larger one
    /// should not have to start again. `0` takes it away, the way `--max-requests-per-turn 0`
    /// does - the same spelling for the same idea, rather than a second word for "none".
    ///
    /// note: every sentence here says the figure is *this run's*, because a total starts at
    /// nothing in every process and reads as the session's to anybody carried on with `-r` - and
    /// `0` on a resumed run is the case that misleads, being right and answering a question
    /// nobody asked. `/budget`'s count of what the counter learned is a different figure on a
    /// different basis, and the note beside that one says which is which.
    pub(super) fn spend_command(&mut self, rest: &str) {
        let spent = thousands(self.spent() as usize);
        if !rest.trim().is_empty() {
            let Ok(tokens) = rest.trim().parse::<u64>() else {
                self.say(
                    Speaker::Error,
                    format!("`{}` is not a number of tokens", rest.trim()),
                );
                return;
            };
            self.set_spend((tokens > 0).then_some(tokens));
            let said = match self.spend() {
                // a ceiling under what has already gone is a session that stops here, and saying
                // only the new number would leave somebody to find that out by being
                // refused. It is a legitimate thing to want - one way to stop a session is to tell
                // it that it has spent enough - so it is answered rather than argued with
                Some(limit) if self.overspent() => format!(
                    "the ceiling is {} and this session has spent {spent} since it was started or \
                     resumed, so nothing more will be sent",
                    plural(limit as usize, "token")
                ),
                Some(limit) => format!(
                    "the ceiling is {}; this session has spent {spent} since it was started or \
                     resumed",
                    plural(limit as usize, "token")
                ),
                None => format!(
                    "no ceiling; this session has spent {spent} tokens since it was started or \
                     resumed"
                ),
            };
            self.say(Speaker::Note, said);
            self.say_advice_spent();

            return;
        }

        let said = match self.spend() {
            Some(limit) => format!(
                "this session has spent {spent} tokens of {} since it was started or resumed, as \
                 the provider has reported them. `/spend N` changes the ceiling and `/spend 0` \
                 takes it away",
                thousands(limit as usize)
            ),
            None => format!(
                "this session has spent {spent} tokens since it was started or resumed, as the \
                 provider has reported them. There is no ceiling; `/spend N` sets one, and the \
                 session stops when it is reached"
            ),
        };
        self.say(Speaker::Note, said);
        self.say_advice_spent();
    }

    /// Shows or changes how many requests one turn sends before it pauses; `0` takes the limit
    /// away, as `--max-requests-per-turn 0` does.
    ///
    /// note: the kernel's own setting, changed in place, so it holds from the next request, the
    /// running turn included, and no restart is needed to change `--max-requests-per-turn`. Not
    /// carried into a snapshot: a resumed session, and a `/restart`, starts from
    /// `--max-requests-per-turn` again.
    pub(super) fn requests_command(&mut self, rest: &str) {
        let rest = rest.trim();
        if rest.is_empty() {
            let said = match self.kernel.max_requests_per_turn() {
                Some(max) => format!(
                    "a turn sends at most {} before it pauses. `/requests N` changes it and \
                     `/requests 0` takes the limit away",
                    plural(max, "request")
                ),
                None => "a turn sends as many requests as the model asks for; `/requests N` sets \
                         how many it sends before it pauses"
                    .to_owned(),
            };
            self.say(Speaker::Note, said);
            return;
        }

        let Ok(max) = rest.parse::<usize>() else {
            self.say(
                Speaker::Error,
                format!("`{rest}` is not a number of requests; `/requests 0` takes the limit away"),
            );
            return;
        };
        self.kernel
            .set_max_requests_per_turn((max > 0).then_some(max));
        let limit = match max {
            0 => "a turn now sends as many requests as the model asks for".to_owned(),
            max => format!(
                "a turn now sends at most {} before it pauses",
                plural(max, "request")
            ),
        };
        // the running turn is held to it from its next request, and a paused one is still paused
        let after = match (self.busy, self.paused) {
            (true, _) => ", the running one included",
            (false, true) => "; `/continue` carries on the paused one",
            (false, false) => "",
        };
        self.say(Speaker::Note, format!("{limit}{after}"));
    }

    /// Says how much of what `/spend` just reported was the advisor's, where any was.
    ///
    /// note: a line of its own, only when there is something to say. The figure is in the total
    /// whichever key paid for it, and a person whose advisor has a key of its own is owed the
    /// split: what the model spent is otherwise not a number they can read off this.
    pub(super) fn say_advice_spent(&mut self) {
        let advice = self.spent_on_advice();
        if advice > 0 {
            self.say(
                Speaker::Note,
                format!(
                    "{} of it the advisor's, for rating commands",
                    plural(advice as usize, "token")
                ),
            );
        }
    }
}
