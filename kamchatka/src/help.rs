//! The reference text shown to a person, kept where screen and commands can both reach it.
//!
//! note: not in `ui`: none of it draws. `/help` and `/exclude` print it, and `context` hands the
//! selector list to a model. A build with no screen still answers both, so command-owned text
//! cannot live behind the drawing feature.
//!
//! note: the keys are [`SECTIONS`], not one string. `app` decides which is shown first, beside the
//! tab that decides it. This module holds the words; where they apply is a program fact. `help`
//! does not know that `G` is a trace key, and the trace does not hold a sentence about `G`.

/// One page of the key reference: what it is called on the strip, and what it lists.
///
/// note: a page rather than a heading in one long panel, because most keys do not apply wherever
/// the panel is opened from. Most sections cover one tab each. A person on the trace looking for
/// `g` should not have to read past screens of keys that do nothing there. Nothing is lost:
/// sections that do not apply are still one `←` away.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Section {
    /// What to call it on the strip along the top, in the tab strip's own words where it has one.
    pub name: &'static str,
    /// The keys themselves.
    pub body: &'static str,
    /// Whether this section is about keys, and so about a screen.
    ///
    /// note: stored per section, not derived from the name, because the reader's question is "have
    /// I got keys to press". A later section must answer that itself instead of inheriting it from
    /// its name.
    pub keys: bool,
}

/// Every section, in the order they are offered, which is the order the strip draws them in.
///
/// note: the four tabs come first, in the tab strip's own order, so the two strips agree about
/// where things are, with `question` beside the chat tab it appears on; then the two that belong to
/// no tab. `question` is a section rather than folded into `chat` because it is only true while a
/// tool is waiting, and [`Section::applies`] leaves it out when nothing is.
pub const SECTIONS: &[Section] = &[
    Section {
        name: "chat",
        body: CHAT,
        keys: true,
    },
    Section {
        name: "question",
        body: QUESTION,
        keys: true,
    },
    Section {
        name: "context",
        body: CONTEXT,
        keys: true,
    },
    Section {
        name: "trace",
        body: TRACE,
        keys: true,
    },
    Section {
        name: "permissions",
        body: PERMISSIONS,
        keys: true,
    },
    Section {
        name: "commands",
        body: COMMANDS,
        // the one page that is not about a screen: a slash command is typed, and every caller this
        // program has can type
        keys: false,
    },
    Section {
        name: "everywhere",
        body: EVERYWHERE,
        keys: true,
    },
];

impl Section {
    /// Whether this section is worth offering at all, to this reader, right now.
    ///
    /// note: two questions about different things. `asked` is about the session: only `question`
    /// turns on it, because its keys do not exist until a tool asks for something. `keys` is about
    /// the reader: a session driven by a pipe or browser has no keys of this program to press, and
    /// six pages of them would describe a program it is not using. What is left for such a reader
    /// is the commands, which everybody can type.
    ///
    /// note: everything else is offered from everywhere. A page somebody has to go to is not the
    /// same as a page that is missing, and a reference that rearranged itself under them would be
    /// one nobody could learn the shape of. The rule above is not an exception: a caller with no
    /// keys is not elsewhere in the program, it is somewhere the keys are not.
    pub fn applies(&self, asked: bool, keys: bool) -> bool {
        if self.keys && !keys {
            return false;
        }

        self.name != "question" || asked
    }
}

/// The whole of it, every section in order, for a reader with no way to turn a page.
///
/// note: every section, `keys` or not. Nothing outside the tests reads it: what a caller with no
/// keys sees for `/help` is decided by [`Section::applies`]. It is kept because a test that checks
/// the words checks all of them.
pub fn everything() -> String {
    SECTIONS
        .iter()
        .map(|section| section.body)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The keys that work wherever the prompt is, shown by F1 on the chat tab.
///
/// note: no `\` continuation after the opening quote: it would eat the newline and the two spaces
/// indenting the heading, leaving it flush against the border while entries stay indented.
pub const CHAT: &str =
    "  THE PROMPT, which is on the chat tab, and wherever an item is being edited
    enter               send; with an item being edited, put it in
    esc                 with an item being edited, leave it as it was
    shift+enter         a new line; alt+enter where the terminal cannot tell
                        shift+enter from enter
    up                  in an empty prompt, the last message back: the one
                        still waiting, if one is, and otherwise a copy of the
                        last one sent. With anything typed it moves the cursor.
                        While the conversation is scrolled back, it scrolls
    down                puts a recalled line away again, while the prompt still
                        says exactly what `up` put there
                        (on the first line typed and the last, up and down go
                         on to scroll the conversation. The mouse wheel scrolls
                         it too. Scrolling it puts a recalled line away)
    pgup / pgdn         scroll the conversation; where you leave it is where
                        it stays, however much arrives underneath
    ctrl+home           the beginning of the conversation
    ctrl+end            the end of it, and following the newest again
    ctrl+e              follow the newest again, from wherever you are
    left / right        move the cursor
    ctrl+left / right   move the cursor a word back / forward
    home / end          the start / the end of the line
    backspace / delete  take out the character before / after the cursor
    (a message sent while a turn is running waits for the end of it, and
     then gets a turn of its own; `up` is how it is changed or dropped while
     it waits. A turn that stops to ask about a tool has to be answered
     first, because the question is in the prompt's place)";

/// The context tab's own keys.
pub const CONTEXT: &str = "  THE CONTEXT TAB, which has the keys whenever it is open
    up / down, j / k    pick an item
    pgup / pgdn         half a screenful at a time
    g / G, home / end   the first item / the last
    23G                 the item numbered 23
    space               cycle how much of it the model gets: all of it, then
                        a … marker where it was, then nothing, then all of it
    p                   pin it, so that compaction cannot touch it
                        (on the excluded whole of a shortened output, either
                         of those sends it in place of the truncated copy)
    e                   change what it says; what it said before is kept
                        (what a turn *did* is not something it says, so a
                         turn that is only a tool call declines the key;
                         esc here leaves it as it was, as it does in the
                         prompt)
    r                   change what a reply thought, its reasoning, in the same
                        prompt; emptying it takes the reasoning away
                        (reasoning a provider may have signed declines the key)
    f                   list only what the next request sends whole, or everything
    y                   hand the whole of what it says to the terminal, for the
                        clipboard - unwrapped, and with no frame down the sides
                        of it, which is what dragging a mouse over the pane gets
    enter               read the whole of it: what the model gets, what it
                        says, and what it said before it was rewritten
    left / right        move between those, while one is open
    u / U               undo / redo the last change to the context
    /                   filter the rows: fuzzy, over the label, the kind and the
                        whole of what an item holds - so `tool_result` or
                        `assistant` narrows the pane to those - and not only
                        over the line the row has room to show. While the box
                        is open, left / right and home / end move within what
                        you have typed, and delete takes out the character in
                        front of the cursor; up / down and pgup / pgdn still
                        move between rows
    esc                 clear the filter and close the box";

/// The trace tab's own keys.
pub const TRACE: &str = "  THE TRACE TAB, which has the keys whenever it is open
    up / down, j / k    read back through it
    pgup / pgdn         a screenful at a time
    g / G, home / end   the oldest it still holds / the newest
    /                   filter the rows: fuzzy, over the name, the detail and
                        the clock, so an hour or a date finds what happened in
                        it. up / down and pgup / pgdn still read while the box
                        is open, and left / right and home / end move within
                        the query, so a mistake in the middle of one is a
                        mistake you can go back to
    esc                 clear the filter and close the box";

/// The permissions tab's own keys.
pub const PERMISSIONS: &str = "  THE PERMISSIONS TAB, which has the keys whenever it is open
    up / down, j / k    pick a capability, one of the path rules under them,
                        or a part of the sandbox under those
    g / G, home / end   the first / the last
    space               cycle it: ask, then allow, then deny
    a / n / r           allow it / never allow it / ask about it again
                        (backspace does what r does). The sandbox is
                        read, not set: a part a rule decides names the
                        rule, and that rule's row is where it changes
    enter, space        list the paths in a part of the sandbox, or close
                        the list again
    right / l, left / h open / close that list
    s                   show / hide the subjects it asks about, which
                        nobody has decided, among the rules
    (the line along the top says which policy is in force and what it answers
     about anything not listed; the one along the bottom says how many subjects
     it asks about, the keys the picked line takes, and whether a shell command
     is confined where no sandbox is listed to say it)";

/// The keys that answer a waiting tool, offered only while one is waiting.
pub const QUESTION: &str =
    "  SOMETHING IS WAITING FOR AN ANSWER - in the prompt's place, on the chat
  tab, which goes red on the tab strip while one is there. A tool asking to
  run, a running command that reached for the network, or the compaction
  `/compact` proposed
    tab                 put the keys on it. None of the answers below does
                        anything until you have, and nor does enter
    y / n               once / no
    esc                 no
    up / down, pgup / pgdn   scroll arguments too long for the panel
    a                   always: yes, and allow what the question asks about from
                        now on. Calls already waiting that this allows go
                        through too
    v                   never: no, and refuse what the question asks about from
                        now on. Calls already waiting that this refuses are
                        refused too
    (a and v set a rule only for what the question asks about, which the panel
     names after them. Anything already allowed stays as it was)
    i                   the exact JSON, and the tool's own definition
    d                   drop every call it is waiting on, and tell it why
    s                   the same, and end the turn there, as /stop does: the
                        model reads why with the next message
    (a command reaching for the network takes y, a, n and v, and the answer
     holds for the rest of that command; a is net:reach allowed from then
     on, and v is net:reach refused. esc or s stops the turn it is running
     in, which takes the question too)
    (a compaction takes y, n, esc and the scrolling keys, and nothing else.
     It is holding nothing up: alt+2 to the context tab, p on what should
     stay, back, and answer - the pass is worked out again, so what you kept
     is not in it)
    (it never takes the keys by itself. The answers are bare letters, and a
     question that arrived while somebody was typing once read the `a` of
     `what` as `always, for shell` and kept it for the rest of the session -
     so until you press tab the only keys that do anything are the ones that
     scroll the conversation, which is how you read what the question is
     about before answering it. Whatever was in the prompt is still there
     when the question has gone, with the keys back on it and no second tab
     to press. Coming back to the chat tab from another one also puts them on
     the question, because that is what you came for)";

/// Keys that work on every tab, and moving between tabs.
///
/// note: one section rather than two, because the reader does not distinguish the tab strip from
/// the rest: both answer "what works no matter where I am", and two headings answering that make
/// the panel look longer.
pub const EVERYWHERE: &str = "  WHEREVER YOU ARE
    ctrl+t / alt+tab    the next tab
    alt+1 / 2 / 3 / 4   chat / context / trace / permissions
    tab                 move the keys between the prompt and whatever else on
                        the screen wants them; from a tab that has no prompt,
                        back to the conversation
    ctrl+p              the exact request that would be sent next
    ctrl+r              run the rest of the turn, as /continue does
    ctrl+l              take this program's own lines off the chat - what it
                        said about what it did, and what it answered a key
                        with. The conversation stays, because it is the
                        context; the trace keeps what happened either way
    f1                  this, opened at whichever tab you are on; also ? on any
                        tab but the chat one
    esc                 stop what is running; in ready, drop the calls waiting
                        to run
    ctrl+c              stop what is running, or leave when nothing is
    ctrl+d              leave
    (over the screen - this, the request, an item read whole - up / down and
     pgup / pgdn scroll, left / right turn to its other pages where it has
     them, and any other key closes it)";

/// Everything that can be typed at the prompt with a `/` in front of it.
pub const COMMANDS: &str = "  COMMANDS, typed at the prompt on the chat tab
    /help               this; also /?
    /cleanup            take this program's own lines off the chat - what it
                        said about what it did, and what it answered a command
                        with. The conversation stays, because it is the
                        context; the record keeps what happened either way.
                        ctrl+l where there are keys to press
    /step [MESSAGE]     one transition of the state machine, and stop
    /continue           run the rest of the turn; ctrl+r where there are keys to
                        press
    /stop               stop what is running, keeping whatever arrived; in
                        ready, drop the calls waiting to run; at a question,
                        drop the calls waiting on it and end the turn. esc
                        where there are keys to press, and ctrl+c for a
                        running turn; typing it is how a client with no keys
                        - a browser - reaches the same act
    /drop               at a question, drop every call waiting on it and tell
                        the model why, letting it try something else; d where
                        there are keys to press
    /request            the request that would go next
    /payload            the provider's own rendering of it, field for field
    /raw                the provider's own last answer
    /attach PATH [TEXT] put a file in the context and ask about it in the same
                        breath. Source and markdown go in as text; a PDF, an
                        image or a recording goes in as itself, which nothing
                        here can price. With no question it just goes in. Not
                        pinned - p does that - where -f at startup is
    /note TEXT          the same with a message instead of a file: something
                        the model should know and does not have to answer.
                        It goes in with the next request rather than starting
                        one, and the model reads it as `note: ...`
    /exclude SELECTOR   take items out of the request. With no selector, the
                        whole selector language
    /pin SELECTOR       protect them from compaction
    /reset_state SELECTOR
                        make them active again: undoes /exclude, /pin and
                        elision
    /undo              take the last change to the context back, whatever put
                        it there, and /redo puts it back again. u and U on
                        the context tab are the same two acts
    /budget             the estimate, what the last request really cost, and the
                        correction the counter has worked out from the difference
    /copy [N]           put the last thing the model said on the clipboard, or
                        item N: the terminal's, or the browser's when typed in
                        the web page. `y` on the context tab is the same act on
                        the row it is standing on
    /download PATH      send a file on the session's machine to the web page or
                        --connect client this is typed in, to save there: what
                        the model made, a report or a picture. Up to 16 MB
    /compact            what the compactor would take, listed, and then `y` or
                        `n`. It takes what the last turn read, and while the
                        request is over the limit, what it never read too. The
                        list waits, so `p` on the context tab keeps something
                        out of it and the pass is worked out again
    /spend [TOKENS]     what the provider has charged for this session, and the
                        ceiling it stops at; 0 takes the ceiling away
    /requests [N]       how many requests a turn sends before it pauses, or
                        change it from the next request on; 0 is no limit
    /seams              what is plugged into each of the runtime's six parts
    /web                the address of the page `--web` serves, and a QR code of
                        it for a phone's camera
    /tools              what the model is offered, and what is turned off
    /tools toggle ID    stop offering one of them, or offer it again.
                        `context`, which reads and changes this session's
                        context, is a tool like any other
    /limit              how much of a call's output the model is shown, by
                        subject, numbered, and the number is one the next
                        line takes
    /limit SUBJECT BYTES
                        change one, from its next call onwards. A subject is
                        what a permission is: fs:read, exec:run
    /permissions        open the permissions tab
    /model [ID]         show or switch the model, and say where it is
    /models [FILTER]    what this endpoint serves, which is what /model takes
    /endpoint [URL [ID]] show or switch the address the requests go to, and
                        the model with it. The key is the one this started
                        with
    /params [KEY JSON]  show or set a model parameter, and what else this model
                        takes, with any default or maximum it publishes. One
                        it does not take is sent and ignored, and KEY null
                        takes one away
    /save [PATH]        the session log, and a snapshot to resume from
    /load [PATH]        that snapshot's context, into the session you are in.
                        What is here is excluded unless it is pinned, and u
                        twice puts it back (kamchatka -r PATH is the other
                        answer to the same file: a fresh session from it)
    /restart            write this session out and start a fresh one, as if the
                        program had just been run: a new log, an empty context,
                        and the flags back the way they were. Stops a running
                        turn to do it
    /quit               also /exit, /q";

/// The selector language, shown by `/exclude` with nothing to exclude.
///
/// note: kept beside the help rather than derived from the crate, because `Selector` is a parser
/// and cannot tell you what it would have accepted. It lists the forms the type's own documentation
/// does, and the tests check that a few of these really do parse.
///
/// note: the forms and nothing else. Whoever shows this says how to take a change back: `/exclude`
/// at a terminal, `/exclude` down a pipe and the model's own `context` each have a different way
/// back.
pub(crate) const SELECTORS: &str = "  17                      the item with that number
  10-15                   every item from 10 to 15, both included
  all                     every item, whatever state it is in

  tool_results            every item from that source; also: files, diagnostics,
                          selections, memories, instructions, system, user, model,
                          compaction
  all:tool_results        the same, spelled out
  source:helix            every item from a source with that name

  kind:assistant_message  every item of that kind
  state:excluded          every item in that state

  file:src/parser.rs      the file attached by that path; one read with a tool is
                          that tool's result, as below
  tool:fs                 every result the `fs` tool produced
  tool:fs:latest          the most recent one
  tool_result:1842        the item numbered 1842, the same as `1842`
  label:cargo test        every item with exactly that label
  src/parser.rs           anything else is taken as a label";
