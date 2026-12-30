# changelog

All notable changes to this crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[semantic versioning](https://semver.org/spec/v2.0.0.html) - with the usual pre-1.0 caveat that a
minor bump may break you.

## [0.14.0] - 2026-12-30

### changed

- Requires `nachalnik` 0.13, which is released beside it. Nothing here uses what changed in it, but
  the tools a server offers are the runtime's `Tool`, so this release cannot be mixed with a
  0.12-series runtime.

### fixed

- **A call given up on at its `answering_within` limit, or interrupted, returns even when its
  server has stopped reading.** Telling the server to stop waits for the notice to be written, and
  with the pipe to a server that reads nothing more full, that wait never ended, so the call was
  held past the limit meant to end it. The notice now gets two seconds, and the call's error says
  the server could not be told to stop.
- **The reason a spawned server gives after a progress bar redrawn with `\r` reaches the error.**
  The frames ran into the line after them, and a line of standard error is kept to its first
  thousand bytes, so the reason was cut off behind them. A `\r` now starts the line again, as a
  terminal shows it.
- **A call written as text under `_unparsed`, sent beside other parameters, is refused with the
  right reason.** The text parsed to a proper JSON object, but the answer said it was not one, and
  asked for the call again as one JSON object. The answer now says the other parameters are what
  stopped it, and asks for one object with the parameters at the top level.

## [0.13.0] - 2026-11-26

### changed

- Requires `nachalnik` 0.12, which is released beside it. Nothing here uses what changed in it,
  but `Server::tools` hands out the runtime's `Tool`, so this release cannot be mixed with a
  0.11-series runtime.

## [0.12.1] - 2026-11-11

### changed

- Requires `nachalnik` 0.11.1, which is released beside it. Nothing here uses what changed in it;
  it is the runtime this release was tested with.

### fixed

- **A call given up on names its limit as it was set.** The message said the limit in whole
  seconds, so a second and a half read as `1s` and anything under a second as `0s`.

### security

- **`rmcp` is required at 3.9 or later**, the first whose HTTP client limits the size of a response
  body it reads (RUSTSEC-2026-0462). Before it, a server reached with the `http` feature could
  answer with a body that never ends, and the client kept reading it until the process ran out of
  memory. Servers run as child processes were not affected.

## [0.12.0] - 2026-11-05

### changed

- Requires `nachalnik` 0.11, which is released beside it. Nothing here uses what changed in it,
  but `Server::tools` hands out the runtime's `Tool`, so this release cannot be mixed with a
  0.10-series runtime.

## [0.11.0] - 2026-10-21

### changed

- Requires `nachalnik` 0.10.1, which is released beside it. Nothing here uses what changed in it;
  it is the runtime this release was tested with.
- **`Trust::Annotations` gives a tool that is not read-only `fs:write` alone.** It gave `fs:write`
  and `fs:edit`, the names `kamchatka` used for its two ways of changing a file, and `kamchatka`
  judges both as `fs:write` now. A rule about `fs:write` judges such a tool as before; a rule about
  `fs:edit` no longer matches it.

### fixed

- **An answer that arrives as an interrupt or a timeout lands is kept.** A call waits on the
  server's answer and on a heartbeat that checks for both, and where the two were ready at once
  the heartbeat could win, so a finished result was thrown away and the call reported as not
  known. The answer is taken first now.

## [0.10.0] - 2026-10-14

### added

- **`Server::answering_within`** gives up on a call to one of the server's tools once it has
  waited that long, tells the server to stop as an interrupt does, and answers the call with an
  error naming the server and the limit. No limit unless one is given. A server that hangs, or a
  response `rmcp` drops because it carries neither a result nor an error, held the turn until it
  was interrupted.

- **`LARGEST_IMAGE`**, the most an image is carried into the context at, is public, for a host to
  hand to `Kernel::set_picture_limit`.

### changed

- **Built against `nachalnik` 0.10.** The runtime's minor moved, and the bridge's tools and servers
  are that runtime's types, so a caller on 0.9 and a bridge on 0.10 are two runtimes in one build.
  A call whose arguments did not parse is answered by that runtime before it reaches a server's
  tool, and `Kernel::set_picture_limit` is what `LARGEST_IMAGE` is for.

### fixed

- **Arguments a provider could not parse are not sent to the server as the arguments.** A provider
  keeps such text under `_unparsed`, and the bridge sent that object on, so the server answered
  about a missing parameter in a call whose text held it and the model fixed the wrong thing. The
  call is refused now, saying the arguments arrived as text and quoting them, and nothing is sent;
  a whole call a model wrapped in the same key is read as the call, as `kamchatka` reads its own.
  Text there that parses to something other than one object - a list, which a provider keeps this
  way when the arguments arrived as one - or the key beside others is refused the same way.

## [0.9.1] - 2026-10-08

### changed

- Requires `nachalnik` 0.9.1, which is released beside it. Nothing here uses what changed in it;
  it is the runtime this release was tested with.

- **An image a tool returns is carried into the context**, as a `Content::Blob` beside the text it
  came with - a result of text and pictures is `Content::Blocks`, in order - rather than named. Each
  provider sends it as its API allows: Anthropic's and OpenAI's Responses inside the tool result,
  Gemini in the `functionResponse`'s own parts, Chat Completions as a line naming it. One larger
  than 5MB of base64 - Anthropic's limit for an image, past which every request would be refused
  while it stayed in the context - is named as before. A result with no image is the text it always
  was.
- **A tool's name starts with a letter or `_`**, so one from a server whose name, or whose tool's
  name, starts with a digit or a `-` is sent with a `_` in front: `7zip__list` is `_7zip__list`.
  Google's API refuses a declaration starting any other way, with a 400 on every request the tool
  is offered in.

## [0.9.0] - 2026-10-06

### changed

- **Built against `nachalnik` 0.9.** The runtime's minor moved, and the bridge's tools and servers
  are that runtime's types, so a caller on 0.8 and a bridge on 0.9 are two runtimes in one build.
- **The dependency requirements are raised to what the whole workspace resolves to:** `tokio` 1.47.
  Each was lower than a version another dependency already asks for, so no build could have had
  it; CI now builds every crate here with each direct dependency at its floor at once, on the MSRV.
- **The MSRV is 1.95**, from 1.88. Edition 2024 already needed 1.85, and the resolver an
  edition-2024 project gets picks, for somebody on an older toolchain, the last version that still
  builds on it.

## [0.8.1] - 2026-10-05

### changed

- **The dependency requirements name the lowest versions this crate builds against**, rather than
  the first of each major, which it did not: `serde_json` 1.0.127 and `tokio` 1.40. The versions it
  is built and released with are unchanged, and cargo still picks the newest compatible ones; what
  changes is that a lockfile holding an older one is updated rather than failing to compile.

### fixed

- **A call to a server whose connection has closed says every tool it offers fails the same way.**
  It said only that the call could not be sent, `Transport closed`, and a model went on to call the
  server's other tools one at a time.

## [0.8.0] - 2026-10-02

### changed

- **Built against `nachalnik` 0.8.** The runtime's minor moved, and the bridge's tools and servers
  are that runtime's types, so a caller on 0.7 and a bridge on 0.8 are two runtimes in one build.

### fixed

- **A spawned server is killed when it is dropped.** `rmcp` kills a child it drops from a task
  it spawns, and a runtime shutting down need not run that task, so a server busy with a call -
  which never reads the end of its input - outlived the program that started it. `Server::spawn`
  now starts the process itself, with `kill_on_drop`, and hands `rmcp` its two pipes, so the
  process goes in the `Server`'s own drop. `Server::shutdown` still gives it three seconds to
  leave of its own accord first, as `rmcp` did. The `child-process` feature builds `rmcp`'s
  `transport-async-rw` rather than `transport-child-process`.

## [0.7.2] - 2026-09-29

### fixed

- **A server that fails the handshake and says why keeps the failure underneath.** What it wrote
  to standard error was joined to the handshake's error as one string, so `Error::source` reached
  a string with nothing under it, where both kinds of `Error` promise the failure underneath. The
  message reads as before, and the handshake's own error is its source.

- **A resource with no text is named by the type it was read with.** `Server::resources` gave
  the media type from the server's listing, so a resource listed without one and read as a
  picture was "no media type given", where a part beside some text already said what the part
  said. The listing's type is now used only where no part gave one.

## [0.7.1] - 2026-09-24

### fixed

- **A resource's non-text parts are named beside its text.** A resource with no text at all was
  named, and one with a caption and a picture came back as the caption, the picture dropped
  without a word - where a tool result names every block it cannot carry.

- **A listing of resources that never ends gives up, as a listing of tools does.** `Server::tools`
  follows the server's cursor for a bounded number of pages, and `Server::resources` went through
  the SDK's `list_all_resources`, which follows it for ever: a server always handing back another
  cursor held the call until somebody killed it.

- **Under `Trust::Annotations`, a tool that does not say it is closed to the world gets
  `net:reach`.** An absent `openWorldHint` was read as `false`, where the specification's default
  for it is `true` - the same reading an absent `readOnlyHint` already got the other way, for the
  reason given there: an absent hint is not a reassurance. A policy refusing the network let
  every unannotated tool through.

### changed

- **An embedded resource with no text names its media type**, as a resource read on its own
  already did: "[an embedded resource (application/pdf), not carried into the context]". The two
  read a resource's parts through one function now, by type rather than through its JSON, which
  copied the whole of a blob to find it had no text.
- **What a failed call says is what happened.** A call that could not be sent - the connection
  gone - said the server "refused" it, which sends a model looking for what it did wrong; it
  says the call could not be sent. An interrupted call said the server "was told to stop" whether
  or not the cancellation went out; it says which. `Error::Connect` covers a refused handshake
  as well as an unreachable server, and says "could not connect" rather than "could not be
  reached".

## [0.7.0] - 2026-09-23

### changed

- **Built against `nachalnik` 0.7.** The runtime's minor moved, and the bridge's tools and servers
  are that runtime's types, so a caller on 0.6 and a bridge on 0.7 are two runtimes in one build.

### fixed

- **A server's standard error is held a line's worth at a time.** The tail kept twenty lines and
  no bound on one, so a server writing without newlines - a progress bar redrawn with `\r`, or one
  that means harm - grew it for as long as it ran. The start of each line is kept, to 1 KiB, and
  the rest read and let go.

- **A call the server never answers can be stopped.** The interrupt was read before a call went
  out and not while it was with the server, so a server that took a call and never answered held
  the turn for as long as it liked: escape, a deadline and a first `ctrl+c` did nothing. The call
  watches the interrupt while it waits now, and on one sends MCP's `notifications/cancelled` and
  tells the model the call was stopped part-way, since what the server did by then is not known.
  `tokio`'s `time` and `macros` are features of every build for it, which `rmcp` builds anyway.

- **A listing that never ends gives up.** `Server::tools` followed `nextCursor` for as long as a
  server handed one back, at startup, where nothing interrupts it; it reads a hundred pages and then
  refuses.

- **A spawned server's standard error is held rather than inherited.** `Server::spawn` handed the
  command to a transport whose default is to inherit it, and which sets all three streams over
  whatever the `Command` said - so a server logging a line per request wrote across the caller's
  terminal, `kamchatka`'s drawn screen included, and no caller could stop it. It is read in the
  background now, and the last lines of it ride on the error when the handshake fails, which is
  the one moment what a server says is the reason.

- The crate docs no longer say a server's progress reaches an `OutputSink` - no progress token is
  sent, so no notification arrives - and `Server::install` says that running it again leaves a
  tool the server stopped offering in place. They say a stop is read before a call goes out and a
  call already with the server is let finish, and that a picture in a result is named because
  neither dialect takes one inside a tool result.

## [0.6.1] - 2026-09-19

### fixed

- The crate-level example and `tests/foreign.rs` are behind the feature they need. Both call
  `Server::spawn`, which is what brings `tokio::process` in, so
  `cargo test -p nachalnik-mcp --no-default-features` did not build - and the configuration that
  could not be run is the one this crate documents as the real case, a bridge to a server somebody
  else opened the transport to. The suite is `required-features = ["child-process"]` like
  `kamchatka`'s gated suites, and the example is under a `cfg_attr` on the same feature and renders
  where it did. CI checks this crate rather than testing it, so neither was visible there.

## [0.6.0] - 2026-09-17

### changed

- One fewer direct dependency: `async-trait` is the runtime's, and every `#[async_trait]` here is
  already written against `nachalnik`'s re-export. Depending on it twice let the two drift.
- `tokio` belongs to the `child-process` feature rather than to the crate, and asks for `process`
  rather than for `rt` and `sync`. `Server::spawn` names a `tokio::process::Command` and nothing
  else here touches the runtime, so the two features it did ask for were never used and the one it
  needs was arriving through `rmcp/transport-child-process` - true today and not this crate's to
  rely on. A `--no-default-features` build now has no `tokio` of its own at all.
- The `rmcp` dev-dependency asks for 3.4, which is where `model::ServerConfig` arrived; the bench
  server in `tests/bridge.rs` has named it that since the 3.4 bump, so `3.1` was a requirement the
  tests could not be built under. The library's own floor stays at 3.1, because every name in
  `src/` is there.
- `foreign.rs`'s live test defaults to a model the default endpoint serves. It was `mercury-2.5`,
  which is Inception's spelling, and against OpenRouter that is a 404 - swallowed by the same skip
  that exists for a rate-limited free tier, so the suite passed and the one claim the test makes
  went untested with nothing saying so. The variable itself is `nachalnik_utils::test_model` now,
  in one place rather than five.
- The readme's tests section described one of the two suites. The second stands up a server written
  in Python, over the child-process transport most servers actually arrive on, and hands its tools
  to a real model.

## [0.5.0] - 2026-09-11

### added

- Property tests for the identifier rewriting (`sanitize`, `tool_id`), in `src/tool.rs` because both
  are `pub(crate)`: a tool's own name survives truncation whole, the result is always something a
  provider will accept, a character in is a character out up to the cap, rewriting an acceptable
  name changes nothing, and a server asking for no prefix gets none. The generators state their
  lengths - proptest's `.*` tops out near thirty characters, short of the sixty-four-character limit
  where every bug here has been.
- A written-out case showing a rewrite can still collide: two tools on one server under one
  identifier. Not a bug - 0.3.1 made the tool's name survive, not identifiers unique, and
  `Installed::replaced` reports it.

### changed

- Requires `nachalnik` 0.5.0, whose `PermissionPolicy::why` takes a `PermissionRequest` rather than
  a `ToolCallId`. Nothing in this crate's API moved, but it names runtime types in its public
  interface, so this release cannot be mixed with a 0.4-series runtime.

## [0.4.0] - 2026-09-10

### added

- A live test: a real model, offered a real server's tools, calls one and reads the result. Skips
  without an API key, as the rest of the file skips without `python3`.

### changed

- Requires `nachalnik` 0.4.0, which added `Budget::uncounted`, `ContextItem::uncounted` and
  `Blob::meta` - public fields on structs that are not `#[non_exhaustive]` - and dropped `Eq` from
  `Blob`. Nothing in this crate's API moved.

## [0.3.1] - 2026-09-08

### added

- `rmcp` is re-exported. `Server::connect` is generic over its transports and `Server::info` returns
  an `Arc<rmcp::model::ServerPeerInfo>`, so a caller has to be able to name those types at the
  version this crate holds.

### fixed

- A tool's own name is no longer what gets cut when a prefixed identifier exceeds sixty-four
  characters. A server with a sixty-two-character name had every tool arrive under one identifier,
  each quietly replacing the last. The prefix gives way instead, and is dropped rather than
  shortened to nothing when there is no room.
- A resource with no text is named rather than dropped from `Server::resources`, as
  `[a resource with no text (image/png), not carried into the context]`.

## [0.3.0] - 2026-09-05

Nothing changed in this crate. It tracks `nachalnik` 0.3.0, whose `ModelInfo` grew a field.

## [0.2.0] - 2026-08-30

Nothing changed in this crate. It tracks `nachalnik` 0.2.0, whose `LinearProjector` grew a field.

## [0.1.0] - 2026-08-29

The first release: MCP servers as `nachalnik` tools.

### added

- `Server`, a connection to one MCP server: over a child process (`spawn`) or any transport you have
  opened (`connect`).
- `Server::tools` returns `Arc<dyn Tool>`s; `Server::install` puts them in a `Kernel` and reports
  what it displaced, since a kernel holds one tool per name and two servers may both offer `read`.
- `Trust`, which decides what a server's tools may do. It believes nothing by default: MCP
  annotations are hints, and taking the word of the thing being gated is not a permission model.
  Every tool declares `Capability::Custom("mcp:<server>")`.
- `Server::resources` reads a server's resources as `ContextItem`s, handed back rather than pushed.
- Results map with nothing lost quietly: structured content stays `Content::Json`, `isError` becomes
  an error result the model can read, and content that cannot be text is named rather than dropped.
