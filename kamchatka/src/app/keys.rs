//! What the keys do.
//!
//! note: one handler per tab because the same key means different things on different tabs.
//! [`super::App::on_key`] is the dispatcher.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use nachalnik::{ContextId, ContextItem, ContextState, Grant, Verdict};
use ratatui_textarea::CursorMove;

use super::{
    App, Focus, Overlay, Page, Search, Speaker, Tab,
    text::{self, beyond_a_prompt, projected, reasoning_beyond, stored, whole},
};

/// How many lines `pgup` and `pgdn` move an overlay.
const PAGE: usize = 20;

impl App {
    /// The tab after the open one, wrapping round.
    pub(super) fn next_tab(&self) -> Tab {
        let at = Tab::ALL
            .iter()
            .position(|tab| *tab == self.tab)
            .unwrap_or(0);

        Tab::ALL[(at + 1) % Tab::ALL.len()]
    }

    /// Moves the keys between the prompt and whatever else is asking for them.
    pub(super) fn flip_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Input => Focus::Body,
            Focus::Body => Focus::Input,
        };
    }

    /// Keys that belong to the prompt.
    pub(super) async fn input_key(&mut self, key: KeyEvent) {
        // shift+enter is the one people reach for, and alt+enter the one every terminal can send
        let newline = key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);

        match key.code {
            // the prompt is editing an item rather than composing a message; enter commits it and
            // escape puts it back the way it was
            KeyCode::Enter if !newline && self.editing.is_some() => {
                let text = self.input.lines().join("\n");
                self.clear_input();
                self.commit_edit(&text);
            }
            KeyCode::Esc if self.editing.is_some() => {
                self.clear_input();
                self.editing = None;
                self.editing_reasoning = false;
                self.focus = Focus::Body;
            }
            // what `/stop` does there, which is the promise its help line makes: in `ready`
            // nothing is running, and the calls waiting to run are what stopping takes
            KeyCode::Esc if self.ready() => self.drop_decided(),
            // enter sends, because that is what a prompt is for
            KeyCode::Enter if !newline => {
                let line = self.input.lines().join("\n").trim().to_owned();
                if line.is_empty() {
                    return;
                }
                self.clear_input();
                self.submit(&line).await;
            }
            KeyCode::Enter => {
                self.input.insert_newline();
            }
            // an empty prompt has nothing to move a cursor around in and nothing to lose, so
            // `up` there puts the last line back rather than scrolling the conversation by one.
            // With nothing to put back it falls through and scrolls, as at the top of any prompt,
            // rather than being a key that does nothing
            //
            // note: only from the end of the conversation. Somebody who has scrolled back is
            // reading. A message put in the box would cover part of what they are reading, and the
            // next arrows would move the cursor in it instead of scrolling
            KeyCode::Up if self.follow && self.blank() && self.recallable() => self.put_back(),
            // `down` undoes `up` while the prompt still holds what `up` put there. Typed over, it
            // is a new message, not a recall, so `down` moves the cursor
            KeyCode::Down if self.holds_recalled() => self.clear_input(),
            // at the edges of the prompt, the arrows go on to the conversation
            //
            // note: an edge is where the cursor stops moving, not the first or last line typed.
            // A paste is often one line wrapped over every row of the box, and asking which line
            // the cursor is on sent `up` to the conversation from anywhere in it
            KeyCode::Up | KeyCode::Down => {
                let was = self.input.cursor();
                self.edit(key);
                if self.input.cursor() == was {
                    self.scroll_by(match key.code {
                        KeyCode::Up => -1,
                        _ => 1,
                    });
                }
            }
            KeyCode::PageUp => self.scroll_by(-(self.viewport as isize / 2)),
            KeyCode::PageDown => self.scroll_by(self.viewport as isize / 2),
            _ => self.edit(key),
        }
    }

    /// Takes in a key that arrived `times` times at once.
    ///
    /// note: this is how a mouse wheel arrives. Most terminals send it to a full-screen program as
    /// arrow keys, several for each notch, faster than anybody presses a key. So several arrows at
    /// once scroll the conversation. Handled one at a time, the first would bring back the last
    /// message and the rest would move the cursor through it. In a message being written they
    /// still move the cursor, because a key held down over a slow connection can look the same.
    ///
    /// note: the mouse itself is not asked for, because a terminal that reports it to the program
    /// no longer selects text with it.
    pub async fn on_key_run(&mut self, key: KeyEvent, times: usize) {
        let lines = match key.code {
            KeyCode::Up => -(times as isize),
            KeyCode::Down => times as isize,
            _ => 0,
        };
        let wheel = times > 1
            && lines != 0
            && key.kind == KeyEventKind::Press
            && key.modifiers.is_empty()
            && self.tab == Tab::Chat
            && self.focus == Focus::Input
            && self.overlay.is_none()
            && self.search.is_none()
            && self.editing.is_none()
            && (self.blank() || self.holds_recalled());
        if wheel {
            self.put_away();
            self.scroll_by(lines);
            return;
        }

        for _ in 0..times {
            self.on_key(key).await;
        }
    }

    /// What the prompt does with a key nothing above took: types it, or moves the cursor with it.
    ///
    /// note: these keys and no others, because a key the help does not name should do nothing.
    /// `TextArea::input` brings an emacs keymap with it - `ctrl+u` undoing, `ctrl+k` cutting to the
    /// end of the line, `alt+<` jumping to the top, a shift-arrow selection only its own `ctrl+x`
    /// could use - none of it on a help line, so a chord pressed by mistake once changed the
    /// message in a way nothing on the screen could account for. A chord is dropped, as it is on
    /// the tabs, except `ctrl+left` and `ctrl+right`, which move by a word as they do in most text
    /// fields.
    fn edit(&mut self, key: KeyEvent) {
        if key.modifiers == KeyModifiers::CONTROL
            && let Some(moved) = match key.code {
                KeyCode::Left => Some(CursorMove::WordBack),
                KeyCode::Right => Some(CursorMove::WordForward),
                _ => None,
            }
        {
            self.input.move_cursor(moved);
            return;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return;
        }
        let moved = match key.code {
            KeyCode::Left => CursorMove::Back,
            KeyCode::Right => CursorMove::Forward,
            KeyCode::Up => CursorMove::Up,
            KeyCode::Down => CursorMove::Down,
            KeyCode::Home => CursorMove::Head,
            KeyCode::End => CursorMove::End,
            // a character, backspace and delete, and nothing that is a shortcut
            _ => {
                self.input.input_without_shortcuts(key);
                return;
            }
        };
        self.input.move_cursor(moved);
    }

    /// Puts the last line back in the prompt: the message still waiting, or a copy of the last line
    /// sent.
    ///
    /// note: one key reaches two things because they are one thing to the person pressing it. A
    /// waiting message is taken out of the queue, since leaving it there would mean editing a copy
    /// of something still to be sent; a message already sent is copied, to read it back or send it
    /// again.
    ///
    /// note: the context tab already holds every message, so the prompt recalls only the last one.
    ///
    /// note: a copy is silent; a take is announced, because only a take changes what the session is
    /// about to do. A taken message stops being drawn at the end of the conversation, and a row
    /// never vanishes without an account of why.
    pub(super) fn put_back(&mut self) {
        let waiting = self.typed_ahead.pop_back();
        let Some(line) = waiting.clone().or_else(|| self.last_sent.clone()) else {
            return;
        };

        self.clear_input();
        self.input.insert_str(line.clone());
        self.input.move_cursor(CursorMove::End);
        // what `down` undoes, and only while the prompt still says exactly this
        self.recalled = Some(line);
        if waiting.is_some() {
            self.say(
                Speaker::Note,
                match self.typed_ahead.len() {
                    0 => {
                        "taken back out of the queue; nothing is waiting now, and `enter` sends it \
                          again"
                            .to_owned()
                    }
                    left => format!(
                        "taken back out of the queue; {} still waiting, and `enter` sends this \
                         one again",
                        text::plural(left, "message")
                    ),
                },
            );
        }
    }

    /// Whether there is a line for `up` to put back.
    fn recallable(&self) -> bool {
        !self.typed_ahead.is_empty() || self.last_sent.is_some()
    }

    /// Whether the prompt has nothing in it.
    fn blank(&self) -> bool {
        self.input.lines().iter().all(|line| line.is_empty())
    }

    /// Whether the prompt still says exactly what [`App::put_back`] put there.
    fn holds_recalled(&self) -> bool {
        self.recalled.as_deref() == Some(self.draft().as_str())
    }

    /// Takes a recalled line out of the prompt, where `up` would bring it back.
    ///
    /// note: a message taken out of the queue stays if it is not the last line sent here. `up`
    /// could not bring it back, so the prompt holds the only copy.
    fn put_away(&mut self) {
        if self.holds_recalled() && self.recalled == self.last_sent {
            self.clear_input();
        }
    }

    /// Empties the prompt, wherever what was in it has just gone.
    pub(super) fn clear_input(&mut self) {
        self.input.select_all();
        self.input.cut();
        self.input.move_cursor(CursorMove::End);
        // an empty prompt is not holding a recall, whatever it was holding a moment ago
        self.recalled = None;
    }

    /// Puts an edited item into the context in place of the one it came from.
    ///
    /// note: [`Kernel::replace`](nachalnik::Kernel::replace) rather than
    /// [`Kernel::supersede`](nachalnik::Kernel::supersede), so the item keeps its identifier, its
    /// kind, its state and its place in the conversation, and what it said before becomes a version
    /// page like every other rewrite. Superseding would leave a second, excluded row saying what
    /// the `v1` page already says, and would need three things kept right. A state carried over by
    /// hand, because a new item starts Active: an edit to an excluded one would silently come back
    /// into the request, and an edit to the excluded whole of a shortened output would put all of
    /// an oversized output into it. A kind rebuilt whole, because an assistant turn carries its
    /// tool calls inside it and rebuilding it without them orphans their results. And a `replaces`
    /// hint, so the conversation could read the new words back into the old place. Replacing needs
    /// none of those, because nothing moved.
    ///
    /// note: [`Kernel::supersede`](nachalnik::Kernel::supersede) is the right shape for a caller
    /// whose next round replaces the last while the earlier ones stay readable -
    /// `examples/panel.rs` in the runtime is that - which is why [`super::App::in_order`] still
    /// places an item that carries the hint, and why a session saved by an older build that
    /// superseded still draws in the order the request has. It is not the shape of a person fixing
    /// a sentence.
    ///
    /// note: the whole of the act is [`App::revise`], which a client over [`crate::remote`] also
    /// commits through. What is left here is the half that belongs to the keys: taking the item out
    /// of `editing`, giving the focus back, and saying what happened on the chat, because a person
    /// who pressed `enter` is owed a sentence and a protocol is owed a return value.
    fn commit_edit(&mut self, text: &str) {
        let Some(id) = self.editing.take() else {
            return;
        };
        self.focus = Focus::Body;
        let revised = match std::mem::take(&mut self.editing_reasoning) {
            true => self.revise_reasoning(id, text, "edited at the terminal"),
            false => self.revise(id, text, "edited at the terminal"),
        };

        match revised {
            Ok(true) => {}
            Ok(false) => self.say(Speaker::Note, format!("[{id}] is unchanged")),
            Err(e) => self.say(Speaker::Error, e),
        }
    }

    /// Keys that belong to the context pane.
    pub(super) fn context_key(
        &mut self,
        key: KeyEvent,
        count: &str,
        drawn: Option<Vec<ContextId>>,
    ) {
        // what is on the screen, not what is in the context. With `f` on, rows between items are
        // gone, so moving by one row means the next visible row
        let items = drawn.unwrap_or_else(|| self.listed().iter().map(|item| item.id).collect());
        if items.is_empty() {
            // there is nothing to pick, and the keys that are not about a row still have to work.
            // `f` puts the rows back; `u` and `U` are the way back from whatever emptied the pane,
            // which with `f` on is one keystroke away - hide the last row being sent and the row
            // goes, and without these arms the key that would undo it goes with it
            match key.code {
                KeyCode::Char('f') => self.sending_only = false,
                KeyCode::Char('u') => self.undo(false),
                KeyCode::Char('U') => self.undo(true),
                _ => {}
            }

            return;
        }
        self.selected = self.selected.min(items.len() - 1);
        // the item is fetched as it is now, because a running turn may have changed it since it was
        // drawn. If the context no longer holds it, it is not on the next frame
        let Some(picked) = self.kernel.item(items[self.selected]) else {
            return;
        };

        match key.code {
            KeyCode::Char('/') => self.search = Some(Search::new()),
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = (self.selected + 1).min(items.len() - 1)
            }
            KeyCode::PageUp => {
                self.selected = self.selected.saturating_sub(self.viewport.max(2) / 2)
            }
            KeyCode::PageDown => {
                self.selected = (self.selected + self.viewport.max(2) / 2).min(items.len() - 1)
            }
            KeyCode::Home | KeyCode::Char('g') => self.selected = 0,
            // `23G` goes to the item numbered 23, not the twenty-third row, because the first
            // column number is the one `/exclude` takes and every note names. Bare `G` goes to the
            // last item
            KeyCode::End | KeyCode::Char('G') => {
                self.selected = match count.parse::<u64>() {
                    Ok(id) => match items.iter().position(|item| item.0 == id) {
                        Some(at) => at,
                        // there is a difference between an item that does not exist and one this
                        // tab is not currently showing, and only one of them is somebody's typo
                        None => {
                            let note = match self.kernel.items().iter().any(|i| i.id.0 == id) {
                                true => {
                                    format!("item [{id}] is not being sent; `f` lists it again")
                                }
                                false => format!("there is no item [{id}]"),
                            };
                            self.say(Speaker::Note, note);
                            self.selected
                        }
                    },
                    Err(_) => items.len() - 1,
                }
            }
            KeyCode::Char(digit) if digit.is_ascii_digit() => {
                self.count = format!("{count}{digit}");
            }
            KeyCode::Esc => self.cancel_edit(),
            // changes what an item says. `space` and `p` decide whether the model reads it; this
            // decides what it reads.
            //
            // note: what it reads, and only that. An item whose substance the prompt cannot hold is
            // refused here rather than opened. A tool call is on the item's kind and not in its
            // content, so a turn that is nothing but calls would open an empty box over a row
            // visibly holding one, and committing anything into it would write a sentence beside a
            // call it had not touched. `beyond_a_prompt` decides; `enter` is still the way to read
            // every face of an item this cannot rewrite
            KeyCode::Char('e') => match beyond_a_prompt(&picked) {
                // note: a panel over this tab rather than a line on the chat. Other notes from the
                // pane go to the conversation, which suits something worth finding later but not
                // the answer to a key just pressed: the chat is not the tab being looked at, so a
                // refused `e` would read as an `e` that did nothing. This one is about the row
                // under it and is gone on the next key
                // note: a reply that is only calls can still have reasoning, and that is a part
                // of it `r` rewrites, so the refusal says so rather than leaving it to be found
                Some(why) => {
                    let thought =
                        match picked.reasoning().is_some() && reasoning_beyond(&picked).is_none() {
                            true => "`r` edits its reasoning · ",
                            false => "",
                        };
                    self.preview(
                        format!("[{}] cannot be edited", picked.id),
                        format!(
                            "{why}\n\n{thought}`enter` reads every face of it · `space` takes it \
                             out of view"
                        ),
                    )
                }
                None => {
                    self.clear_input();
                    self.input.insert_str(picked.content.to_text());
                    self.input.move_cursor(CursorMove::End);
                    self.editing = Some(picked.id);
                    self.editing_reasoning = false;
                    self.focus = Focus::Input;
                }
            },
            // changes what a reply thought, in the same prompt `e` uses. Emptying it and
            // committing takes the reasoning away
            //
            // note: refused the way `e` is, before the box opens, and for the reasons
            // `reasoning_beyond` gives, which are the ones the model's `revise_reasoning` is
            // refused for
            KeyCode::Char('r') => match reasoning_beyond(&picked) {
                Some(why) => self.preview(
                    format!("[{}]'s reasoning cannot be edited", picked.id),
                    format!("{why}\n\n`enter` reads every face of it"),
                ),
                None => {
                    self.clear_input();
                    if let Some(reasoning) = picked.reasoning() {
                        self.input.insert_str(reasoning.to_text());
                    }
                    self.input.move_cursor(CursorMove::End);
                    self.editing = Some(picked.id);
                    self.editing_reasoning = true;
                    self.focus = Focus::Input;
                }
            },
            // how much of an item the model gets, in three steps out and one back: all of it, then
            // a marker where it was, then nothing at all
            //
            // note: the ring itself, and why its middle step earns a key, is [`super::App::cycle`],
            // because the page in `web/browser.html` puts a button on every row that does this and
            // the notes it writes are read by the model. Two callers writing their own words for
            // one act would put two accounts of it in the context
            KeyCode::Char(' ') => {
                if let Err(e) = self.cycle(picked.id) {
                    self.say(Speaker::Error, e);
                }
            }
            KeyCode::Char('p') => {
                let to = match picked.state {
                    ContextState::Pinned => ContextState::Active,
                    _ => ContextState::Pinned,
                };
                self.kernel.set_state([picked.id], to, None);
            }
            // Copies the row's own text to the clipboard. A mouse over the chat pane takes the
            // frame with it, and `y` is the key a pager binds this to
            KeyCode::Char('y') => self.copy(picked.id),
            // a view, not a change: nothing is touched and nothing is logged. After a compaction
            // most of the list is items the model will never read again; this tab is for reading
            // past them to the conversation.
            //
            // note: the selection follows the item rather than the row number, because the rows
            // under it have just moved. If the picked item is now hidden, the nearest remaining row
            // gets it
            KeyCode::Char('f') => {
                let was = picked.id;
                self.sending_only = !self.sending_only;
                let now = self.listed();
                self.selected = match now.iter().position(|item| item.id == was) {
                    Some(at) => at,
                    None => self.selected.min(now.len().saturating_sub(1)),
                };
            }
            KeyCode::Char('u') => self.undo(false),
            KeyCode::Char('U') => self.undo(true),
            KeyCode::Enter => {
                let title = format!(
                    "[{}] {} · {} · {} · {} tokens",
                    picked.id,
                    picked.label,
                    picked.kind.name(),
                    picked.state,
                    picked.tokens
                );
                let (pages, at) = self.faces(&picked);
                self.preview_pages(title, pages, at);
            }
            _ => {}
        }
    }

    /// Every face of a context item worth reading, and which of them to open on.
    ///
    /// note: the default is what the item says, except when that is not what the model reads. An
    /// elided item goes into the request as a marker; an excluded one does not go at all; a tool
    /// result whose call has been taken out is repaired away though nothing on its row says so. All
    /// three are rows where the screen and the request disagree, and that disagreement is what
    /// somebody pressed enter to find. The projection decides this, not the state.
    fn faces(&self, item: &ContextItem) -> (Vec<Page>, usize) {
        let projection = self.kernel.project();
        let reads_it = projection.included.contains(&item.id) && item.state.sends_content();
        let mut pages = vec![
            Page {
                name: "to the model".into(),
                body: projected(&projection, item.id),
            },
            Page {
                name: "as stored".into(),
                // who rewrote it and why, which `context` records on the item itself; the trace
                // has the rest, and this is the line that sends somebody to it
                body: [
                    ("revised", "rewritten"),
                    ("reasoning_revised", "reasoning rewritten"),
                ]
                .into_iter()
                .filter_map(|(key, what)| {
                    let revised = item.meta.get(key)?;
                    Some(format!(
                        "{what} by `{}`: {}\n\n",
                        revised["by"].as_str().unwrap_or("something"),
                        revised["reason"].as_str().unwrap_or("no reason given"),
                    ))
                })
                .chain([stored(item)])
                .collect(),
            },
        ];

        // note: asked rather than worked out again. An undo puts an old content back, and the
        // restored version becomes current too, so the last is dropped. A browser button counting
        // these must match the number in the strip
        let earlier = self.earlier_versions(item.id);
        let total = earlier.len() + 1;
        for (n, was) in earlier.iter().enumerate().rev() {
            // the reasoning first, as `stored` puts it, since a version is the whole reply as it
            // was and either part may be the one that changed
            let thought = match &was.reasoning {
                Some(reasoning) => format!("reasoning:\n{}\n\n", whole(reasoning)),
                None => String::new(),
            };
            pages.push(Page {
                name: format!("v{}", n + 1),
                body: format!(
                    "version {} of {total}, before it was rewritten\n\n{thought}{}",
                    n + 1,
                    whole(&was.content)
                ),
            });
        }

        (pages, usize::from(reads_it))
    }

    /// Keys that belong to the permissions tab.
    ///
    /// note: the rules take the keys that change them, and the sandbox under them only the keys
    /// that open and close a part's list. The sandbox is what the rules and the flags come to,
    /// read rather than set: a line that changed the rule behind it beside lines that changed
    /// nothing was a list of two kinds of line that looked alike. A part decided by a rule names
    /// it, and the rule's own row is where it is changed.
    pub(super) fn permissions_key(&mut self, key: KeyEvent) {
        use super::Listed;

        // the subjects it asks about, listed or not, before anything about rows: with nothing
        // decided and nothing confined there may be none until this lists some
        if key.code == KeyCode::Char('s') {
            self.asks_shown = !self.asks_shown;
            return;
        }

        let rows = self.permission_lines();
        if rows.is_empty() {
            return;
        }
        self.chosen = self.chosen.min(rows.len() - 1);

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.chosen = self.chosen.saturating_sub(1);
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.chosen = (self.chosen + 1).min(rows.len() - 1);
                return;
            }
            KeyCode::Home | KeyCode::Char('g') => {
                self.chosen = 0;
                return;
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.chosen = rows.len() - 1;
                return;
            }
            _ => {}
        }

        let (subject, was) = match &rows[self.chosen] {
            Listed::Rule(row) => (row.subject.clone(), row.verdict),
            // closing from anywhere inside a part goes back to its line, so the keys are not left
            // on whatever comes to stand where the path was
            Listed::Path(name, _) => {
                if matches!(
                    key.code,
                    KeyCode::Left | KeyCode::Char('h') | KeyCode::Enter
                ) {
                    let name = *name;
                    self.opened.remove(name);
                    self.chosen = rows
                        .iter()
                        .position(|row| matches!(row, Listed::Group(part, _) if part.name == name))
                        .unwrap_or(0);
                }
                return;
            }
            Listed::Group(part, open) => {
                if !part.paths.is_empty() {
                    match (key.code, open) {
                        (KeyCode::Enter | KeyCode::Char(' '), true)
                        | (KeyCode::Left | KeyCode::Char('h'), _) => {
                            self.opened.remove(part.name);
                        }
                        (KeyCode::Enter | KeyCode::Char(' '), false)
                        | (KeyCode::Right | KeyCode::Char('l'), _) => {
                            self.opened.insert(part.name);
                        }
                        _ => {}
                    }
                }
                return;
            }
        };

        let decided = match key.code {
            KeyCode::Char(' ') => self.policy.cycle(&subject),
            KeyCode::Char('a' | 'n' | 'r') | KeyCode::Backspace => {
                let verdict = match key.code {
                    KeyCode::Char('a') => Verdict::Allow,
                    KeyCode::Char('n') => Verdict::Deny,
                    _ => Verdict::Ask,
                };
                // an answer that changes nothing is not a rule: `r` on a row `s` listed, which is
                // already a question, would put a rule in the record and a line in the chat for no
                // change at all
                if verdict == was {
                    return;
                }
                self.policy.set(&subject, verdict);
                verdict
            }
            _ => return,
        };

        self.ruled(&subject, decided);
    }

    /// Keys the search box wants while open; `false` lets the pane underneath have it.
    ///
    /// note: `up`, `down` and paging are *not* taken. Filtering eight hundred events to nine is to
    /// read the nine; swallowing scroll keys would close the search, losing the filter, just to
    /// look at what it found.
    ///
    /// note: `left`, `right`, `home` and `end` *are* taken because, in a box being typed into, they
    /// are the box's, as in the prompt. The cost is the ends of the list while the box is open: `g`
    /// and `G` are letters there too, so rows are reached by `up`, `down` and paging until it is
    /// closed. With a modifier, `home` and `end` work everywhere and go past it.
    pub(super) fn search_key(&mut self, key: KeyEvent) -> bool {
        let Some(search) = &mut self.search else {
            return false;
        };

        match key.code {
            KeyCode::Esc => {
                self.search = None;
                true
            }
            KeyCode::Backspace => {
                search.backspace();
                true
            }
            KeyCode::Delete => {
                search.delete();
                true
            }
            KeyCode::Left => {
                search.left();
                true
            }
            KeyCode::Right => {
                search.right();
                true
            }
            KeyCode::Home | KeyCode::End
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                match key.code {
                    KeyCode::Home => search.home(),
                    _ => search.end(),
                }
                true
            }
            // a modifier means reaching past the box for a key that works everywhere, not typing a
            // character. `alt` counts as well as `ctrl`: `/help` promises `alt+1` to `alt+4`
            // everywhere, and without it `alt+2` would type a `2` into the query instead of opening
            // the context tab
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                search.push(c);
                true
            }
            _ => false,
        }
    }

    /// Keys that belong to the trace tab, which is a log and therefore worth reading backwards.
    pub(super) fn trace_key(&mut self, key: KeyEvent) {
        // the pane draws the tail, so scrolling counts up from the newest line and the frame clamps
        // it to what exists. Saturating up too, because `g` parks it at the top of the range and a
        // key read before the next frame would otherwise go past it
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.trace_scroll = self.trace_scroll.saturating_add(1)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.trace_scroll = self.trace_scroll.saturating_sub(1)
            }
            KeyCode::PageUp => {
                self.trace_scroll = self.trace_scroll.saturating_add(self.viewport.max(1))
            }
            KeyCode::PageDown => {
                self.trace_scroll = self.trace_scroll.saturating_sub(self.viewport.max(1))
            }
            KeyCode::End | KeyCode::Char('G') => self.trace_scroll = 0,
            KeyCode::Home | KeyCode::Char('g') => self.trace_scroll = usize::MAX,
            KeyCode::Char('/') => self.search = Some(Search::new()),
            _ => {}
        }
    }

    /// Keys that belong to whatever is on top.
    pub(super) async fn overlay_key(&mut self, key: KeyEvent) {
        let Some(overlay) = &mut self.overlay else {
            return;
        };

        match overlay {
            Overlay::Text {
                pages,
                page,
                scroll,
                ..
            } => match key.code {
                KeyCode::Up => *scroll = scroll.saturating_sub(1),
                KeyCode::Down => *scroll += 1,
                KeyCode::PageUp => *scroll = scroll.saturating_sub(PAGE),
                KeyCode::PageDown => *scroll += PAGE,
                // reading another face of the same item is not leaving it. Wrap around rather than
                // stop, so two pages are one key apart in either direction
                KeyCode::Left | KeyCode::Right if pages.len() > 1 => {
                    let step = match key.code {
                        KeyCode::Left => pages.len() - 1,
                        _ => 1,
                    };
                    *page = (*page + step) % pages.len();
                    *scroll = 0;
                }
                // note: every other key closes it. A question is pinned in the prompt's place
                // rather than being an overlay, so there is nothing underneath to go back to
                _ => self.overlay = None,
            },
        }
    }

    /// The keys while a question is on the screen and has not been given them.
    ///
    /// note: this is the guard, rather than a consequence of the layout. The question has the
    /// prompt's place, so there is nothing to type into and nothing for `enter` to send, and both
    /// matter. The answers are bare letters: a question that took the keys on arrival would read
    /// the `a` of a word being typed as `always` and keep it for the rest of the session, and an
    /// `enter` that reached the prompt would send the half-written message the question
    /// interrupted, starting a turn nobody asked for. `tab` gets past this, and the panel's title
    /// says so.
    ///
    /// note: what stays working moves the conversation, because reading is not answering. The
    /// question is pinned rather than modal so somebody can look at what it is about before
    /// deciding; a guard that also froze the transcript would undo that.
    pub(super) fn locked_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.scroll_by(-1),
            KeyCode::Down => self.scroll_by(1),
            KeyCode::PageUp => self.scroll_by(-(self.viewport as isize / 2)),
            KeyCode::PageDown => self.scroll_by(self.viewport as isize / 2),
            _ => {}
        }
    }

    /// Answers the question a tool is waiting on.
    ///
    /// note: reached only with keys deliberately moved to it, not after a settling timer, which
    /// moves only when a stray letter lands. See the note on [`App::locked_key`] for what that is
    /// protecting against.
    pub(super) async fn question_key(&mut self, key: KeyEvent) {
        // a running command that reached for the network. Three answers and no more: `esc` stops
        // the running turn, taking the command and its question with it. There is nothing to drop
        // or look closer at; the command is on the panel whole
        if self.asked().is_none()
            && let Some(reached) = self.reached()
        {
            let (grant, remembered) = match key.code {
                KeyCode::Char('y') => (Grant::Allow, false),
                KeyCode::Char('a') => (Grant::Allow, true),
                KeyCode::Char('n') => (Grant::Deny, false),
                KeyCode::Char('v') => (Grant::Deny, true),
                // stops the turn the command runs in, as `esc` does; `s` is the key that stops at a
                // tool's question too
                KeyCode::Char('s') => {
                    self.interrupt();
                    return;
                }
                _ => return,
            };
            if let Err(e) = self.decide_reach(reached.id, grant, remembered) {
                self.say(Speaker::Error, e);
            }
            if !self.asking() {
                self.back_to_prompt();
            }

            return;
        }
        // the compaction's own answers. It scrolls with the same keys, because it is the same panel
        // showing a longer list than it has room for
        if self.asked().is_none() && self.proposed.is_some() {
            if self.scroll_question(key.code) {
                return;
            }
            match key.code {
                KeyCode::Char('y') => self.take_proposal(true),
                // `esc` as well as `n`, because a panel somebody opened and thought better of is
                // what they try `esc` on. There is no turn to interrupt here: `esc` stops a run,
                // and a question is the loop resting
                KeyCode::Char('n') | KeyCode::Esc => self.take_proposal(false),
                _ => {}
            }

            return;
        }

        let Some(request) = self.asked() else {
            // the question went away rather than being answered - the turn was stopped, or the
            // calls were dropped - so the prompt is back, and this key belongs to it instead of
            // being swallowed by a panel that is no longer there
            self.focus = Focus::Input;
            self.input_key(key).await;
            return;
        };

        // the arguments can be longer than the panel has room for - a `revise` carrying a rewritten
        // tool result is as long as the result - so the keys that scroll everything else scroll
        // them here too
        if self.scroll_question(key.code) {
            return;
        }

        let mut remembered = false;
        let grant = match key.code {
            KeyCode::Char('y') => Grant::Allow,
            KeyCode::Char('a') => {
                remembered = true;
                Grant::Allow
            }
            KeyCode::Char('i') => {
                let spec = self
                    .kernel
                    .tool(&request.tool)
                    .map(|tool| serde_json::to_string_pretty(&tool.spec()).unwrap_or_default())
                    .unwrap_or_else(|| "this tool is not registered".into());
                let args = serde_json::to_string_pretty(&*request.args).unwrap_or_default();
                self.preview(
                    format!("{} · what it was asked to do", request.tool),
                    format!("{args}\n\n--- the tool ---\n{spec}"),
                );

                return;
            }
            KeyCode::Char('n') | KeyCode::Esc => Grant::Deny,
            // `never`. Not `N`: a question takes no capitals, so caps lock answers nothing
            KeyCode::Char('v') => {
                remembered = true;
                Grant::Deny
            }
            KeyCode::Char('d') => {
                self.drop_pending("dropped at the terminal");
                return;
            }
            KeyCode::Char('s') => {
                self.stop_pending();
                self.back_to_prompt();
                return;
            }
            // a key that is not one of the answers does nothing. Letting a stray one type into a
            // message would put the answers back into the middle of a sentence
            _ => return,
        };

        // note: everything an answer *is* - telling the sandbox about a granted `curl`, honouring
        // `always` over what the policy really consulted rather than over what the tool declared,
        // sweeping the questions already queued behind this one, and driving the turn on once none
        // are left - is [`App::decide`]. It is there rather than here because the keys are one of
        // three ways to answer, and each of the three needs all four
        if let Err(e) = self.decide(request.id, grant, remembered) {
            self.say(Speaker::Error, e);
        }
        // the keys stay on the panel while there are more questions, so three answers are three
        // keystrokes rather than three rounds of `tab`
        if self.kernel.pending_permissions().is_empty() {
            self.back_to_prompt();
        }
    }

    /// Scrolls the question panel, where `code` is one of the keys that scroll it.
    fn scroll_question(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::PageUp => self.question_scroll = self.question_scroll.saturating_sub(PAGE),
            KeyCode::PageDown => self.question_scroll += PAGE,
            KeyCode::Up => self.question_scroll = self.question_scroll.saturating_sub(1),
            KeyCode::Down => self.question_scroll += 1,
            _ => return false,
        }

        true
    }

    /// Gives the keys back to the prompt once there is no question left to answer.
    fn back_to_prompt(&mut self) {
        self.focus = Focus::Input;
        self.question_scroll = 0;
    }

    /// Moves the transcript, and stops following the bottom if it moved up.
    ///
    /// note: this also puts a recalled line away, because a long one covers part of what somebody
    /// is scrolling to read. `up` at the end of the conversation brings it back.
    fn scroll_by(&mut self, lines: isize) {
        let bottom = self.rendered.saturating_sub(self.viewport);
        let at = (self.scroll as isize + lines).clamp(0, bottom as isize) as usize;
        if at != self.scroll {
            self.put_away();
        }

        self.scroll = at;
        self.follow = at >= bottom;
    }
}
