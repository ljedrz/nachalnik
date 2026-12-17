---
name: repo-sweep
description: Run a full code sweep of this workspace - audit, performance and code quality, test quality and documentation, and the friction the tools cost a model using them - with headless kamchatka sessions driven by a given model, verify every finding with agents in scratch worktrees, commit the valid fixes on a dedicated branch and write what needs a person's decision into POSTPONED.md. Also drives tests for the mutants `cargo mutants` finds surviving. Use when asked for "a full repo sweep using kamchatka and model X", for sweeps, audits or reviews driven by kamchatka, or for a mutants sweep.
---

# a kamchatka-driven sweep

What the person gives: a **model id** and an **endpoint**, with a **key** where the endpoint checks
one; a local server needs none. Everything else has a default below. Report progress as batches finish; do not stop to
ask about anything this file decides.

## rules that do not bend

- **The key never goes in the repository**, a commit, a patch or an agent prompt. It lives in
  `$SWEEPS/key.env`, mode 600, and is `source`d by the commands that need it.
- **Commits go on a dedicated branch** - the one the person names, or `sweeps/<model-slug>` made off
  the current branch. Never master, never pushed, no PR unless asked.
- **Only verified findings are committed.** A sweep's claims are leads, not facts: in earlier rounds
  most "high" findings were wrong, and a third to a half of the rest were overstated.
- **Agents never touch the main working tree.** Each works in its own `git worktree` with its own
  `CARGO_TARGET_DIR`, and leaves patches. Stage commits by file name, never a directory.
- The repository's conventions are the standard for every commit: read AGENTS.md first.

## 1. set up

```sh
SKILL=<repo>/.claude/skills/repo-sweep
export SWEEPS=$TMPDIR/sweeps; mkdir -p $SWEEPS/patches
( umask 077; cat > $SWEEPS/key.env <<EOF
export KAMCHATKA_BASE_URL=<endpoint>      # e.g. http://127.0.0.1:8080/v1 for a local llama-server
export KAMCHATKA_API_KEY=<key>            # where the endpoint checks one
export NACHALNIK_BASE_URL=<endpoint>      # for nachalnik's examples and live tests
export KAMCHATKA_TEST_MODEL=<model>       # for kamchatka's live suite
EOF
)
source $SWEEPS/key.env
python3 $SKILL/configure.py <model>       # writes one settings file per KIND, and limit and ceiling
cargo build --release -p kamchatka        # run.py copies it, once, for the whole run
```

- `configure.py` reads the model's context length from the endpoint's listing (or take
  `--limit N`), and sets by kind where a sweep's turns are cut (`CUTS`: half the window or 100k,
  whichever is smaller, twice that for audit, half as much again for tests and quality, never
  past three fifths of the window) and how many cuts it gets. A sweep has `fs` alone: the
  `context` tool's schema is a few thousand tokens on every request, and most models keep notes
  or a budget with it badly. The model states each finding as it verifies it, on one terse
  `FINDING:` line in its reply text (`FORMAT` in `configure.py`), and the replies are its record, since
  kamchatka elides tool results between messages and not replies. The window goes to
  `$SWEEPS/limit` and from there to kamchatka, so both measure against it.
- **A listing can claim more than the endpoint serves**, and then `configure.py --limit` under
  it fixes it. But a lone 400 is not proof: once, a sweep's largest request so far came back
  `400 Bad Request`, which looked like the window's edge, and another sweep's next request was
  larger still and was answered. Look at the largest request that went through (`status.py`'s
  `max`) before concluding. Either way kamchatka compacts after a failed request and the sweep goes
  on, and a turn failed part-way does not make it incomplete (`sweeps.py`).
- **Look at the model's API page** for its supported parameters. Where reasoning or its effort is a
  parameter and not already at its highest by default, put it in `$SWEEPS/params.txt`, one
  `KEY JSON` per line (for example `reasoning {"effort":"high"}`); `sweep.sh` sends each as
  `/params` before the prompt. A null `reasoning_tokens` in usage does not mean no reasoning.
- **A model that writes nothing between tool calls loses what it verified at every cut.** The
  `FINDING:` lines are a sweep's record only if the model writes them as replies; one that keeps
  its conclusions in its thinking, as Qwen does, has nothing left once a cut takes the tool
  results, and one such sweep ended 157 requests with nothing to report. After the first sweeps
  end, `read.py NAME` shows whether replies before the last have any text. If not, configure with
  `--send-reasoning` where the endpoint takes the thinking back (see `configure.py`).
- **Another endpoint** is `KAMCHATKA_BASE_URL` set to its base (`https://host/v1`, without
  `/chat/completions`). Check it answers before starting anything: a key that lists models can
  still be refused completions (`Insufficient balance` on a free tier not yet enabled).
- **Know what it costs before anything is sent.** A run is hundreds of millions of tokens, so a
  model that is not free costs hundreds of dollars. Read the model's price in the listing, and
  ask the person before running anything that is not free, or before switching to another model
  id. A key of the run's own with a spending limit on it is the cap that cannot be missed: on
  OpenRouter, `curl -s $KAMCHATKA_BASE_URL/key -H "Authorization: Bearer $KAMCHATKA_API_KEY"`
  gives its `limit_remaining`, and what it fell by since the start is what the run has cost. For
  a run that is meant to be free, start `price.py MODEL` beside `run.py`: it stops the run when
  the listing gives the model a price or drops it. It cannot see a promotion that ends without
  the listing changing. Once, a free offer's model began failing new requests while the
  sweeps already connected were billed at full price for five hours. **A free endpoint that
  suddenly fails is a reason to stop the run and ask the person to check their balance**, not an
  outage to wait out.
- `CARGO_TARGET_DIR` may point at the repository's `target`; the scripts honour it.

## 2. sweep

Scopes are in `scopes/`: `audit/` (correctness against INVARIANTS.md), `tests/` (test code only),
`quality/` (performance and code quality), `docs/` (prose against the code it describes),
`maintain/` (what makes the code or the prose harder to change than it needs to be - a file too
large to read at once, logic patched over time, duplication that has drifted; verify a proposed
split by checking that the moved lines are the same lines) and `compact/` (what can go or be
merged with nothing lost). Each is one module or one concern and lists concrete failure classes -
narrow scopes are what made the findings real. Its first line is `files: PATH...`, the tracked
files and directories it is about (`!PATH` leaves one out), and **no file is in two scopes of one
kind** unless the scopes read different parts of it or look in it for different classes (the
audit's security scopes and its module scopes share files that way): a file read twice by one kind is paid for
twice and found twice. `run.py` splits a scope whose files pass a third of its kind's cut into
parts by file, each a sweep of its own (`NAME-p1`, ...), because a sweep costs about its requests
times its context and both grow with the scope: one compact scope cost 4.6M tokens in 83 requests
whole and 1.7M in 44 as two parts, with more found. A second line `split: no` keeps whole a scope
that works from the lists below rather than reading every file. `candidates.py --check` says
whether every `files:` line still names something.

**The searching is done before the model starts.** `sweep.sh` appends what `candidates.py` finds
in the scope's files to the first message: each file and its length, the POSTPONED.md entries that
name them, and by kind the matches of every class's pattern, items nothing else names, passages
repeated nearly word for word elsewhere, functions defined twice, the largest files and functions,
names in backticks no code contains. The model judges that list rather than finding it: a sweep
told to grep for every public item's callers spent 107 requests on it, each with a few thousand
tokens of thinking. What a word-level search cannot see is still the model's to read for.

A scope names its module's own classes. The classes any Rust code can have whatever its module -
a panic on input the program does not control, a failure dropped where the work mattered, a path
checked and used apart, a process or file left behind on an error path, and the like - are
`CLASSES` in `configure.py`, by kind, and every sweep of that kind is given them. Most come with a
pattern `candidates.py` searches the scope for (one without is read for), so that the first message holds what it matches
and a class with no match is cleared for nothing; a pattern that matches most of the workspace is
no help, so check a new one's count with `rg -c` before adding it. A class that only one module can have
belongs in that module's scope instead.

**Each failure class belongs to one kind**, because sweeps of several kinds read the same files
and a class two kinds look for comes back twice. `OWNS` in `configure.py` says what each kind
looks for, and every system prompt tells the model to leave the others' to them: duplicated
production code is maintain's, duplicated test code compact's, prose that is wrong is docs'
wherever it is, prose that repeats and dead code are compact's. A scope lists only its own kind's
classes; keep to that when writing one.

A sweep is one session given two messages: its scope, which asks for the whole scope in that one
turn, and then the FINDINGS. Every message after the first starts with what was read before it
elided, so a message that only says "continue" buys a round of reading the same files again.
`run.py` runs them all, and decides what this section used to leave to whoever was watching:

```sh
nohup python3 $SKILL/run.py > /dev/null 2>&1 &          # every KIND, in order; or name some
nohup python3 $SKILL/price.py <model> > $SWEEPS/price.log 2>&1 &   # a run meant to be free
python3 $SKILL/status.py                               # where each sweep stands
python3 $SKILL/status.py --watch 15                    # in the background; wakes you on news
```

- **No time limit.** Models differ by ten times in how long an answer takes - a reasoning model
  on a free tier answered once every two and a half minutes - and a sweep cut off by a deadline
  had not got past its first message. A sweep is run until it has answered its last; one whose
  records stop growing for `--stall` minutes is stopped and resumed.
- **A turn at a time.** `sweep.sh` hands the session to `drive.py`, which sends each message only
  once the turn before it has ended in an answer, read off the records. A turn the endpoint failed
  on, or cut off, gets `/continue` after a wait (a minute, doubling to ten), so a 429 storm costs
  time and not the message's work; ten failed turns in a row with nothing answered close the
  session, and `run.py` resumes it later. Its decisions are the `drive:` lines in `NAME.err`.
- **A turn too large is cut, not stopped.** A turn pauses every four requests, and one paused
  past its kind's size is sent a message of `drive.py`'s own saying so, which elides every tool
  result before it as any message does; the model's replies stay, so a lead in progress costs one
  file read again rather than the lead.
  A request already over the window gets `/exclude tool_results` first. After its kind's number
  of cuts a sweep is wrapped up: sent its last message, which asks for its `FINDING:` lines and
  for `LEAD:` lines, what it suspected and did not verify. A stop loses what the model had not
  written down, so a sweep is stopped only for money.
- **Never throw a session away.** Every session is a log and a snapshot, rewritten each time it
  comes to rest, and every sweep cut short is carried on from it rather than run again.
- **Done means done**, read off the records (`sweeps.py`): ended on its own, every message sent,
  and the last one answered with a turn that ended (stop `end_turn` or `refusal`). One that is not, but was
  answered at least once, is **resumed** from the session it saved: `/continue` where its last
  turn did not end in an answer, then the messages it never got. The part before goes to
  `old/parts/` and is not a try. One still not done after eight parts is given up with its parts
  kept, never run again from nothing. Only a sweep with nothing to resume is run again from the
  start, up to `--tries` times; what is still not done is listed as given up. The one exception
  is a resume that got no answer at all while the endpoint answered fifty for the others: the
  endpoint will not take that conversation, so it runs again from the start, as a try, with its
  parts kept in `old/stuck/NAME.N/`.
- **As many at once as the endpoint takes, with no ceiling.** kamchatka is not the limit: a
  session takes tens of megabytes, and hundreds can run at once. The runner starts at `--width`
  (8) and climbs by the answers a minute the endpoint gives: it adds a quarter again, keeps the
  wider width only if the answers a minute rose by a tenth, and otherwise goes back and holds,
  from half an hour doubling up to two hours, before trying again. A 429 kamchatka waits out is
  not the measure: many of them at a width that answers more is still the faster run. A turn that
  fails on one waits before it is carried on, but one is as likely chance as load: three failed
  turns in ten minutes step the width back. A sweep that ends on a failure pauses new
  starts while the endpoint recovers, and counts towards those three. Don't hold it lower by hand:
  what an endpoint took on another day is no guide to today. Restart it at the number running, so
  that it measures that width rather than waiting for sweeps to end.
- **A run reads one commit.** It makes a worktree at HEAD in `$SWEEPS/tree` and a copy of the
  binary in `$SWEEPS/kamchatka`, and every sweep reads and runs those, so fixes committed and files
  reverted for mutation checks meanwhile are nothing a sweep half-way through sees. The findings
  are about that commit: verify each against HEAD. Remove both once the run is read
  (`git worktree remove $SWEEPS/tree`); the next run makes them again. The skill's scripts are
  that worktree's too, `$SWEEPS/tree/.claude/skills/repo-sweep`: run `read.py` and `dedupe.py`
  from there, the copy the run was made with, whatever is checked out in the repository.
- Run again, it skips what is complete and adopts what is still running. It leaves a sweep's
  earlier tries in `$SWEEPS/old/`.
- **Don't kill sweeps by hand to change course.** A stopped sweep is resumed from its last rest,
  but the turn it was in is lost. To change how many run, stop `run.py` alone (its pid is in
  `$SWEEPS/run.pid`) and start it again with other options: the sweeps carry on and are adopted.
  Money is the exception: when a run may be costing something it should not, stop all of it as
  `price.py` does, `run.py` first and then each `NAME.pid` with SIGTERM, which makes a sweep write
  its session so it can be resumed.

**Watch it, every fifteen minutes or so, with `status.py --watch`.** It returns early when a
sweep ends or something needs looking at:
- **refused**: a sweep whose calls keep being refused is spending its turns on nothing (once, a
  model nested its tool arguments one level too deep and every call was refused). Read its
  `NAME.err`; if it is the model's habit rather than the scope, every sweep will do it, and that
  is a finding about the tools before it is anything else.
- **past the ceiling**: a running sweep whose requests are over twice the size its turns are cut
  at. The cuts have not held it; read its `drive:` lines to see why before anything else.
- **a sweep that drifted off its scope** (a tests scope that decided to report production code)
  shows only in what it found: read the findings of the first sweeps to end before trusting the
  rest.
- **given up**, or `run.py` not running with work left.

A failed turn is not on the list: `drive.py` carries it on, and the `retries` and `failed turns`
columns say what the endpoint costs.

## 3. read what a sweep found

`python3 $SKILL/read.py NAME -f` - its `FINDING:` lines, each once, which is what to verify, and
then its `LEAD:` lines, what it suspected and did not get to verify. **Every lead is verified as a
finding is**, to a verdict with the lines that settle it, and fixed when real: leads are what a
sweep ran out of room for, not weaker findings. In one run a third of the fixes came from leads,
and a lead given only a glance had been a real defect left behind. A lead naming code that does
not exist is wrong, said so; one that needs what the machine lacks, such as a live endpoint, goes
to POSTPONED.md.
`-c` gives what it covered: a `CLEARED:` line for each class it searched and found nothing in, with
what it searched, and an `UNSEARCHED:` line for each it did not get to. A sweep with no findings
is only clean where it says CLEARED; its UNSEARCHED classes, and any the scope names that appear in
neither, are what a narrower scope of the same files is for (write it in `scopes/` with only those
classes, and run it).
Without `-f`, its replies and any `context` notes, for the reasoning around a line; `-r` adds the
model's reasoning. It reads the snapshot, so a sweep still running is read as of the end of its
last turn, and a resumed one with everything before the resume; `-f` falls back to the prose in
`NAME.err` where no part has a snapshot.

## 4. verify, in waves

Start as the first sweeps complete, with the run going on beside it; `status.py --watch` says
when one has. Where agents are not to be used (the person's own instructions decide), verify the
same way yourself, one sweep at a time.

**A verified defect is fixed, however narrow its window**, whether it came as a finding or a lead.
Reject only what is wrong or contradicts
a documented decision, and send what needs a person's choice to POSTPONED.md. "Real, but only within
ten bytes of the limit" or "only if two calls fail in a row" is not a third outcome: an image of
exactly the size one crate carries being named by another was such a gap, and it was a bug.

One agent per finished sweep (two small ones may share), **at most about four at a time**: a debug
target is 2-3 GB and a per-session disk quota once ran out and killed every running sweep. Start
the next agent as one finishes.

The prompt is `agent_prompt.md` with REPO, BRANCH, SKILL, SWEEPS, NAME and SWEEP filled in, plus
three lists that make or break the result:
- **given to another agent** - what `python3 $SKILL/dedupe.py --give SWEEP` prints: the places
  this sweep's findings name that a sweep given out before it names too, with that sweep's line,
  so that a defect two sweeps found is verified once. Run it as each agent is started, since it
  records the sweep as given; `dedupe.py` alone lists every place more than one sweep names;
- **already fixed at HEAD** - the commits on this branch that touch the scope, one line each, so
  the agent does not re-find them;
- **known decisions** - what POSTPONED.md and the documented `note:`s already settle.

A read-only question (is this still true?) needs no worktree: say so and forbid builds.

## 5. commit

For each patch an agent leaves, in the main tree:
1. Read the diff. Reject or narrow anything that contradicts a documented decision, widens the
   public API without need, or changes behaviour a person should choose (that is a decision: step 6).
2. `git apply` it (`--3way` if HEAD moved), then `cargo fmt --all --check`,
   `cargo clippy -p <crate> --all-features --all-targets -- -D warnings` (and
   `--no-default-features` where the crate has features), the crate's tests.
3. **Redo the mutation check yourself**: `git show HEAD:<file> > <file>` for the source only, run
   the new test and see it fail, restore. An agent's check can lie (a shared target dir once handed
   agents binaries built from each other's sources). It must fail on its assertion: a test that
   no longer builds without the fix has shown nothing, so where the fix adds what the test calls,
   revert only the lines that change the behaviour.
4. A changelog bullet per crate under `## [unreleased]`, in the style there. Docs-, comment-,
   test- and example-only changes take none and say so in the message.
5. `git add <files by name>`, commit `crate: what changed, in one lowercase line` + prose, ending
   with the attribution line the session gives.

Fix trivial and clearly right things yourself; one fix per commit. An agent looks for variants of
each real finding across the workspace, so two agents can patch the same variant: apply the first
and drop the other's hunk for it.

## 6. decisions

A finding that needs a person - an API break, a behaviour choice, a core change for a client's
sake - goes into **POSTPONED.md** as an entry in its form: what it is, why it waits, what would
settle it; plain prose, no souvenir numbers. Before adding, check the existing entries are still
true (the code moves on; an entry that was wrong says so rather than being quietly corrected).

**Everything actionable that is not fixed goes there too**, as it is found: a test that could not
be checked on this machine, a refactor worth doing with the next change, a follow-up for this
skill. A scratch report outside the repository is for what was rejected and why, and nothing that
someone still has to do may live only in it - it is uncommitted, and it is forgotten.

## 7. finish

The CI-equivalent pass, with `RUSTFLAGS=-D warnings`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --all-features --no-deps --locked
cargo build --workspace --locked
for c in nachalnik nachalnik-mcp nachalnik-providers kamchatka; do cargo check -p $c --no-default-features --locked; done
cargo test --workspace --all-features --locked
cargo test -p kamchatka --no-default-features --locked
scripts/references.sh
cargo +1.95.0 check --workspace --all-features --all-targets --locked
cargo +1.95.0 minimal-versions check --workspace --all-features --direct
cargo run -p nachalnik --example transparency --features selectors --locked
cargo run -p nachalnik --example compaction --locked
cargo run -p nachalnik --example pricing_a_picture --locked
```

`scripts/windows.sh` needs `cargo-xwin` and Microsoft's licence accepted - the person's call.
Then report: commits, what was rejected and why, the new POSTPONED entries. Live testing with the
model (the kamchatka live suite, the networked examples) comes after the sweeps, not during.

## friction: what the tools cost a model

A different sweep: not a model reading code, but a model *using* the program, and the question is
where the tools cost it a call. The answers are in the records rather than in anything it says.

```sh
python3 $SKILL/friction.py $TMPDIR/kamchatka/<the run's date>T*.json   # every snapshot a sweep left
```

`sweep.sh` leaves `TMPDIR` as it is, so the sweeps' snapshots are in `$TMPDIR/kamchatka` beside any
other session's; name the run's by the time it started. Every snapshot the other sweeps wrote is
already a baseline: an error result, bucketed by its text
with the names and numbers taken out, how often, and what the model did next. The row to act on is
one the model does not recover from - the same call again, or another tool, and the thing it was
doing never done.

For the tools a read-only sweep never offers, `scopes/friction/` holds ordinary tasks, one message
a line, each written to need particular operations without naming them:

```sh
python3 - <<'EOF'       # $SWEEPS/fr.json: every tool, every domain allowed, a question answered no
import json, os
json.dump({"model": "<model>", "max-requests-per-turn": 0,
  "tools": ["fs", "shell", "context", "log", "setup", "fork"],
  "auto-allow": ["fs", "exec", "context", "log", "setup", "fork"], "on-ask": "deny",
  "system-prompt": "You are a software engineer working in the Rust workspace in the current directory, "
    "for a person who is not watching and cannot answer questions. Do what each message asks "
    "with the tools you have, and say plainly when something cannot be done. Do not run cargo: "
    "there is no toolchain here."}, open(os.environ["SWEEPS"] + "/fr.json", "w"))
EOF
for t in $SKILL/scopes/friction/*.txt; do          # all of them, staggered; each ends in `done`
    $SKILL/friction.sh f-$(basename $t .txt) $t > /dev/null 2>&1 &
    sleep 30
done
wait
python3 $SKILL/friction.py $SWEEPS/fr/tmp/kamchatka/*.json
```

- `friction.sh` drives its session with `drive.py`, as the sweeps are driven, and resumes one
  it gave up on up to six times (`kill.sh` does the same), so an endpoint's 429s cost time rather
  than the session, and nothing caps how many run at once.
- Resumed sessions leave a snapshot per process, each holding the whole history before it;
  `friction.py` reads only the last of each, `NAME-N.json` with the highest N.

- Each session works in a worktree of its own, removed afterwards; what it changed is kept as
  `$SWEEPS/fr/NAME.diff`. The network is left to be asked about, so a command that reaches for it
  meets a real refusal.
- A read-only session and an open one fail differently: under a policy that allows a few
  operations, a call nobody can place is refused by the policy before the tool sees it, and that
  refusal is the sentence the model has to recover from. Read both.
- The fix is a sentence - a refusal that says nothing was done and what to call, an error that
  names the right argument - with a test that holds the sentence, and a changelog bullet, since a
  model reads it. A fix that changes what a tool *does* is a decision.
- Error counts are not the whole of it. Read the transcripts for an operation a task needed that
  the model never reached for, or one it used and misread.

## mutants: tests for what `cargo mutants` finds surviving

A third kind of sweep: the work list comes from `cargo mutants` rather than from a model, sessions
draft the tests, and agents verify them. Everything below `target/agents/` is git-ignored and on
disk; keep it there rather than on `/tmp`, which is a tmpfs.

1. **Run the crate against its own tests first**, then iterate over the survivors against the whole
   workspace, since a mutant another crate's tests catch is not a gap. One crate at a time, and
   one run at a time:
   ```sh
   $SKILL/shards.sh X-own 4 -p <crate> --all-features --timeout <3x its own tests>
   python3 $SKILL/merge.py target/agents/out/X-own-merged target/agents/out/X-own-{1,2,3,4}
   SEED=X-own-merged $SKILL/shards.sh X 4 --workspace --file '<crate>/src/**/*.rs' \
       --all-features --test-workspace=true --iterate --timeout <3x the measured suite>
   python3 $SKILL/merge.py target/agents/out/X-merged target/agents/out/X-{1,2,3,4}
   ```
   **Leave out what the ledger settles, before anything runs.** A mutant in `verdicts.jsonl`
   survives by definition, and each one in a run costs a whole suite to learn nothing again; over
   all of `kamchatka` that is well over a hundred of them. `ledger.py exclude` takes the run's own
   selection and prints an `--exclude-re` for each, which adds to `.cargo/mutants.toml`'s list
   rather than replacing it:
   ```sh
   mapfile -t settled < <(python3 $SKILL/ledger.py exclude -p <crate> --all-features)
   $SKILL/shards.sh X-own 4 -p <crate> --all-features --timeout <3x its own tests> "${settled[@]}"
   ```
   and the same selection for the `--workspace` run (`--workspace --file '<crate>/src/**/*.rs'`).

   **Only what changed since a commit** - since the last mutants sweep, say - is the same two runs
   with `--in-diff` added to each, naming a diff of the source since then, by an absolute path,
   since each shard runs from its own worktree:
   ```sh
   git diff <commit> HEAD -- '*.rs' > $REPO/target/agents/since.diff
   $SKILL/shards.sh X-own 4 -p <crate> --all-features --timeout <3x its own tests> \
       --in-diff $REPO/target/agents/since.diff
   ```
   and the same for the `--workspace` run. cargo-mutants then makes only the mutants on lines the
   diff adds or changes, which is a fraction of the crate's, and everything below is as for a whole
   crate. `cargo mutants --list --in-diff FILE -p <crate> --all-features | wc -l` says how many,
   before a build: count each one at a few minutes of the workspace's suite, divided by the shards.

   `shards.sh` runs cargo-mutants `--in-place`, one `--shard` in each of the worktrees
   `$WORKTREES/w1`..`wN` (`$REPO` by default, where `.git/info/exclude` keeps them out of
   `git status`), under one `guard.py`. Set `WORKTREES` to a short directory outside the repository
   wherever the session can write one: a mutant that climbs out of its test's directory then
   reaches the worktrees and not the repository (see "A mutant can delete the repository"). Not
   `mutants.sh`'s copies: a copy is at `target/agents/mt/cargo-mutants-PKG-XXXXXX.tmp`, and
   kamchatka's served-session tests bind a unix socket under the copy's own target directory -
   118 bytes there, over the 107 a socket path may be - so they fail unmutated and every mutant
   in a workspace pass looks caught. Nothing under the repository is short enough for a copy,
   and nothing outside it is writable. A worktree at `$REPO/wI` is. cargo-mutants' copies also
   take the worktrees along, since it does not read `.git/info/exclude`: once they exist, every
   run is a sharded one.

   The shards of a later `--iterate` run have to skip the same mutants, or each divides a
   different list and some are tested twice and others never: seed every shard from the merged
   output (`SEED`), and before a retry of tainted shards `merge.py --unify` them. `--iterate`
   rewrites `outcomes.json` with only what it tested again, so copy a shard aside before
   retrying it, and merge the copy first and the shard last (the last outcome wins).

   Each shard prints how many outcomes are tainted. Anything but `0 tainted, 0 untested` means
   `python3 $SKILL/tainted.py target/agents/out/X-I --strip` for each such shard, then
   `python3 $SKILL/merge.py --unify` over all of them, and the same `--iterate` run again, until it
   is. A shard that drew no mutants writes no `outcomes.json`, and is clean.
   Check the "Found N mutants to test" lines against what was expected, and spot-check a few
   `log/*.log`: `Compiling <crate>` for the mutated crate, and failures that are about the
   mutated code - a `path must be shorter than SUN_LEN` is the long path, not a catch.
2. **Sessions**: `python3 $SKILL/mutants_tasks.py target/agents/out/X-merged/mutants.out $SWEEPS/tasks/X 8`,
   then `queue.sh 4 $SWEEPS/tasks/X/*.txt`, with `SWEEPS=target/agents/sw` and the key sourced.
   A mutant `verdicts.jsonl` already settles is left out and counted on stderr; add
   `--retry-unsettled` to give the ones an earlier sweep could not settle another session.
   `$SWEEPS/mt.json` is the session settings: every tool but `fs`, `shell` and `context` off, and a
   `sandbox-read` naming this session's `$CARGO_HOME`, `~/.rustup` and the repository's `.git`.
   Run `cargo fetch` first when `$CARGO_HOME` is new, because the sessions are offline:
   ```sh
   python3 - <<'EOF'        # from the repository's root
   import json, os
   cargo = os.environ.get("CARGO_HOME") or os.path.expanduser("~/.cargo")
   json.dump({"model": "<model>", "max-requests-per-turn": 0,
     "tools": ["fs", "shell", "context"], "auto-allow": ["fs", "exec", "context"], "on-ask": "deny",
     "sandbox-read": [cargo, "~/.rustup", os.path.join(os.getcwd(), ".git")],
     "system-prompt": "You are a software engineer writing tests in the Rust workspace in the "
       "current directory, for a person who is not watching and cannot answer questions. Do what "
       "each message asks with the tools you have, and say plainly when something cannot be done. "
       "The network is off: cargo runs offline."}, open(os.environ["SWEEPS"] + "/mt.json", "w"))
   EOF
   ```
3. **Verify** with one agent per group of about three sessions, at most four at a time, from
   `mutants_prompt.md`. Each keeps its verdicts in a file as it goes. A test is kept only when
   `scripts/mutate.sh` says nothing else caught it.
4. **Commit** as in section 5, redoing each mutation check yourself. Write every mutant left
   surviving into the report with its reason: equivalent (the mutated code cannot be told apart
   from the original by any caller), or the exact edge of a private threshold, which is not
   pinned.
5. **Record what survives** in `$SKILL/verdicts.jsonl`, so that the next sweep does not spend a
   session on it again: every mutant left equivalent, not pinned, dead (`no-caller`, with its
   POSTPONED entry), unsettled or compiled out (`feature-gated`), with the reason:
   `python3 $SKILL/ledger.py add target/agents/out/X-merged/mutants.out equivalent "<why>" "<name>"...`,
   the names as `outcomes.json` gives them. `ledger.py` says how an entry is keyed - the
   file, the function, the mutation and the text of its line, never the line number - and
   `ledger.key(mutant, diff)` makes the key from an `outcomes.json` entry and the diff
   cargo-mutants wrote for it. An entry stops matching when its line is edited, which is the
   point: the code it was about is gone. A killed mutant needs no entry; its test is the record.
   Commit the ledger with the tests.

### what goes wrong

- `CARGO_TARGET_DIR` set in the shell is passed on, so every copy builds into one target and
  tests run another copy's binary. `mutants.sh` unsets it.
- `-p <crate>` pins the tested packages and overrides `--test-workspace`. The whole workspace
  against one crate's mutants is `--workspace --file '<crate>/src/**/*.rs' --test-workspace=true`.
- **Set the timeout from a measurement, never by habit.** Every mutant that hangs costs the whole
  timeout, and one that runs out of time counts as caught, so too long wastes hours and too short
  hides misses. For the first run, against the crate's own tests, take three times their time
  (`Unmutated baseline in Xs build + Ys test` in a shard's log, or `cargo test -p <crate>
  --all-features` run once): `nachalnik`'s take two seconds, so 60 is ample, but
  `nachalnik-providers`' take 36, a test there waiting out a stalled stream, so 110. A timeout in
  the first run is tested again in the second, so one too short there costs time rather than a
  false catch; it is the second run's timeout that decides. 300 against `nachalnik`'s own tests
  was most of the run, spent waiting on mutants as good as caught. The `--test-workspace` run's log is no guide: its
  baseline also runs only the crate's own tests, and the automatic timeout and
  `--timeout-multiplier` both come out at 20 seconds, under which every mutant would time out and
  count as caught. Measure the workspace's suite as the shards will run it, all at once:
  ```sh
  for i in 1 2 3 4; do (cd $REPO/w$i && env -u CARGO_TARGET_DIR cargo test --workspace --all-features --no-run -q); done
  for i in 1 2 3 4; do ( cd $REPO/w$i && s=$(date +%s); env -u CARGO_TARGET_DIR RUST_TEST_THREADS=8 \
      cargo test --workspace --all-features --no-fail-fast -q -- --skip <shards.sh's skips> > /dev/null 2>&1; \
      echo "w$i $? $(( $(date +%s) - s ))s" ) & done; wait
  ```
  and pass three times the slowest. It was 65 seconds on a 32-core machine, so `--timeout 200`;
  a run that logs `Auto-set test timeout to 20s` beside `--test-workspace` is stopped at once.
- **A worktree can be poisoned, and then a test it keeps failing "catches" every mutant.**
  `a_write_refused_for_anything_else_is_not_told_to_make_a_directory` makes a directory mode
  `000` and puts it back after the call; a mutant that panicked or timed out in between left it
  so, kamchatka's `scratch` could not remove it and said nothing, and the test failed at its first
  line in every later run in that worktree. In the run since the last mutants sweep it did so in
  one shard from the middle of the run on, and 28 mutants were counted caught by it alone.
  `scratch` now opens up what an earlier run left before removing it, and `shards.sh` empties each
  worktree's `target/tmp` as it resets it, but a test that does the same in a directory of its own
  can still poison a shard part way. So after every run, `python3 $SKILL/screen.py
  target/agents/out/X-*`: it names the tests that failed in the most catches and in how many
  files those mutants were, and a test failing for mutants all over the crate is the suspect.
  `--flaky TEST` lists the catches it made alone; take them out of the shard's `caught.txt`
  (keeping a copy) so the next `--iterate` tests them again, and count what it will test from the
  merged skip lists rather than the outcomes.
- **Shards that share a temporary directory break each other's tests.** A unit test has no
  `CARGO_TARGET_TMPDIR`, so `kamchatka`'s `wiring::record` tests work in directories of fixed names
  under `temp_dir()`, and with one `TMPDIR` for every shard two of them ran those tests at once:
  two baselines failed and ended their shards, and one mutant in `nachalnik-providers` was counted
  caught by those tests alone. `shards.sh` gives each shard a `TMPDIR` of its own now. A run made
  before that is screened with `screen.py --flaky` naming those tests, and the catches it lists
  are tested again.
- **A shard at zero CPU is usually a deadlocked mutant, not a hung run.** Many mutants of the
  kernel's state machine (`is_interrupted` made `true`, `Restore::disarm` emptied) leave a test
  waiting on a lock forever: its binary sits on a futex using nothing until the timeout kills it,
  and the mutant is recorded as TIMEOUT, which counts as caught. Look before concluding anything:
  `ps -o pid,stat,etimes,pcpu,wchan:20,args --ppid <cargo test's pid>` shows the test binary and
  what it waits on. Mutants are ordered by file, so one shard can draw a whole file of them and
  hold the run while the others have finished.
- **A shard stuck on too long a timeout is stopped, not waited out, and not resumed alone.**
  SIGTERM its `cargo mutants` by pid (it puts the source back), SIGKILL the test binary if it
  lingers, copy the shard's output aside and reset its worktree. Do not run that `--shard` again
  with `--iterate`: the settled mutants are dropped before the list is divided, so shard 3 of 4 of
  the shorter list is a different set, most of it other shards' work. Merge the shards (the copy
  first) and go on to the `--test-workspace` run, which tests everything not caught, the mutants
  the stopped shard never reached included.
- A copy's path is long enough that seven tests fail unmutated, over the unix socket path limit
  or reading a `.gitignore` above the copy. `mutants.sh` skips them and passes `--no-fail-fast`, so
  one failing test binary does not stop the suite - but the served-session tests added since are
  more than seven, which is why runs are sharded now (step 1). In the worktrees two fail
  unmutated, the pty test this machine refuses and the `.gitignore` one, and `shards.sh` skips
  just those.
- `tainted.py` looks for EAGAIN as `os error 11` exactly: tests make `os error 111`, a refused
  connection, on purpose. EAGAIN is also a socket read's timeout, and kamchatka's served-session
  tests read with one: a failed `Command::spawn` and a `stream.read` print the same
  `Os { code: 11, kind: WouldBlock, ... }`. So it takes a line for a fork's when one of the six
  lines above it says `fork`, `spawn`, `could not execute` or `never executed`, and for a socket's only when it is a panic at a read; those it lists as
  `wouldblock` and leaves alone. In the run since the last mutants sweep three timeouts and a
  catch were flagged by socket reads alone: the timeouts failed other tests on assertions about the
  mutated code, and the catch, `web::forward` made to relay nothing, is a read that waits for an
  answer the mutant never sends.
- A whole-workspace copy is about 3 GB. Put the copies in the repository's `target/agents`
  (`mutants.sh` does), not in a temporary directory with a quota.
- **A mutant can spawn without end** and fill the user's process limit, and then this session
  cannot fork and dies. `systemd-run` is out of reach in the confinement, so `mutants.sh` caps the
  run with `ulimit -u`. A runaway then starves the rest of its own run instead, whose builds fail
  to fork and are recorded as Unviable, and **`--iterate` skips an Unviable mutant forever**.
  That is what `tainted.py --strip` undoes.
- **The process cap is not a memory cap.** A thousand start-ups of the program exhaust RAM well
  under it, and three runs at once did once take the machine down. `mutants.sh` runs `guard.py`
  beside each run: it SIGKILLs orphaned mutated binaries, kills alone a binary built in a copy
  that passes `MAX_RSS_GIB` (8) - `Context::undo` replaced with `true` under a test that undoes
  until it cannot grew one to 44 GB; killed, its test fails and the mutant is caught - and kills
  the whole run when
  MemAvailable falls under `MIN_AVAIL_GIB` (10) or the run passes `MAX_PROCS` (4000) processes,
  logging the top consumers to `out/NAME.guard`. Run one `cargo mutants` at a time regardless.
- **A mutant can signal everything the person has.** `Stragglers::call_of` replaced with
  `Some(0)` made a unit test's `stop` take every process for its own, and SIGTERM then SIGKILL
  ended the desktop, the session driving the run and the run with it - no OOM, and the guard,
  dying with the rest, logged nothing. `.cargo/mutants.toml` excludes those mutants, and the tests
  that reach `stop` scope their own thread's signals. The confinement a sweep runs under used to
  scope nothing, `--confine-and-run` by hand having no session above it; it scopes signals itself
  now, so a run under it can still stop the session driving it, and nothing outside. A run that
  ends with every shard `ERROR interrupted` at the same second was signalled: look at what the
  mutants in flight do with signals before resuming.
- **A mutant can start the program over and over.** `Sandbox::argv` emptied made the sandbox
  probe a session runs at its start start a session instead, which probed again: 5566 processes
  when the guard fired, and what its path sweep missed in the `cargo test`'s process group grew
  back to 14601 after it had gone, asleep and so quiet. `.cargo/mutants.toml` excludes it, and
  the guard now freezes the run, kills the process groups cargo-mutants made under it as well as
  what is under ROOT, and sweeps until nothing is left. After an EMERGENCY in a `.guard` log,
  count what is still there (`pgrep -fc "^$WORKTREES/w[0-9]+/target/"`, with `$WORKTREES` as the run had it) before anything else.
- **A mutant can delete the repository.** `empty` in `sandbox/confinement.rs`, which empties a
  command's temporary directory, with `||` made `&&` in its skip of `.` and `..`, climbed from a
  test's directory in `w2` up into the repository: it opened up each directory to `0700` and
  unlinked every file in the root, in each directory at the top and in `.git` - `HEAD`, `config`,
  the index and `packed-refs` - and stopped only where the session running the sweep could not
  write. The worktrees are inside the repository, so whatever a test escapes into is the
  repository. `empty` now also refuses a directory that is the one it is emptying or the one above
  it, by device and inode, so no one change gets past both checks, and the skip's mutants are
  caught by `a_temporary_directory_the_command_shut_is_removed_all_the_same` instead; the guard's
  own mutants survive, since the name check holds without it, and are equivalent. Other code that
  removes files can still climb, so **before every run, bundle every ref outside the repository**:
  ```sh
  git bundle create $TMPDIR/nachalnik-all.bundle --all && cp .git/config .git/HEAD $TMPDIR/
  ```
  A run whose later mutants all fail to build in under a second, with `could not find
  Cargo.toml` in their logs, took the tree down: stop, look at the root, and find the mutant that
  was in flight in each shard - the one before the first such log in `outcomes.json`'s order, not
  the log with the latest time, which for a mutant whose test hangs is when its test started.
  Without the bundle, the files come back from `git checkout`, the branches from their reflogs
  and annotated tags from `git fsck --dangling`; anything untracked at those levels does not. A
  narrower sandlock around each shard, writing only its worktree, would hold it, but under it 144
  of `kamchatka`'s tests fail on refused sockets and binds.
- Mutated `kamchatka --headless` binaries ignore SIGTERM and outlive the run. Look for processes
  under `target/agents/mt/cargo-mutants-*` afterwards and SIGKILL them by pid.
- The sessions' network gate refuses loopback, so they cannot run a test that serves anything,
  and a session's claim about one means nothing until an agent has run it.
- A `--sandbox-read` on the command line replaces `mt.json`'s list instead of adding to it, and
  cargo loses its toolchain.
- Run one crate at a time. `kamchatka` is the long one: most of its mutants are Unviable, since its
  return types mostly have no `Default`.
- The runaway was `Sandbox::argv` replaced with `vec![]` or `vec![Default::default()]`, when a
  session still probed its confinement at start-up by running the program with `argv("exit 0")`:
  with those arguments gone the child was a whole start-up of its own, which probed again. Under
  `mutants.sh` at `-j 1` the cap held it at about a thousand processes; under eight shards it
  outgrew the guard (see "A mutant can start the program over and over" above). The probe now runs
  in-process, but the sandbox tests still run the program with `argv`, and with it emptied each of
  them starts a session, so `.cargo/mutants.toml` still generates neither. Before a run, read this section and the notes
  above for every mutant they name, and check `mutants.toml` still excludes the dangerous ones.
- **A diff's file name is not the mutant's.** cargo-mutants names diffs and logs by line and
  column, numbered within one run, so the first run's `..._line_568_col_27.diff` (`+` made `-`)
  and the second's (`+` made `*`) are two mutants under one name. `merge.py` used to copy one over
  the other, and in the run since the last mutants sweep 72 merged outcomes pointed at another
  mutant's diff, one of them a survivor a session would have been handed. It now renames the
  second; to check a merge, the second line of a diff is `+++ <the mutation>` and a log's second
  is `*** <the mutant's name>`.
- `--iterate` rewrites `outcomes.json`, `missed.txt` and `mutants.json` with the current run's
  mutants only, and `mutants_tasks.py` reads `outcomes.json`. Copy the output directory aside
  before each further run over it, and make tasks from every copy that still has a miss.
- **A mutant in code a feature leaves out survives whatever the tests are.** The runs build with
  `--all-features`, which compiles out every `#[cfg(not(feature = ...))]` arm and function, so a
  mutant there builds, every test passes and it is counted missed. CI runs kamchatka's suite with
  `--no-default-features` too, where that code is built. Before making tasks, find these misses
  (the nearest `cfg` above each line), and check each by hand: `cargo test -p <crate>
  --no-default-features --no-fail-fast` in a worktree, unmutated and with the mutant's patch,
  and see which tests fail only with it. A `Default` replacement may not build there at all. Write
  each into the ledger as `feature-gated`, naming the test. The nearest `cfg` can be the attribute
  on the function rather than one inside it. A combination CI does not test is worth a line in the
  report: `tui` without `webui` is one, and the only tests that catch `overlay.rs`'s mutant there
  run in no CI job. In the run since PR #65 there were six, in `args.rs`, `app/views.rs` and
  `ui/overlay.rs`.

## gotchas

- `pkill -f PATTERN` matches the shell running it; kill by pid. So does `kill $(pgrep -f PATTERN)`,
  and it also takes every other shell whose command line names the pattern - a watch loop looking
  for the same process, say. Kill the pid a script wrote down when it started the process, or one
  read off `ps -o pid,args --ppid` and checked by eye.
- **A mutants run longer than a tool's time limit is run detached** (`nohup setsid ... &`),
  and watched with checks that end. A run of several crates, or of `kamchatka` alone, is many
  hours, and a background task with a time limit is killed with the run inside it.
- **A run that failed at once looks like one with nothing in it.** `shards.sh` exits 0 whatever
  cargo-mutants did, and an argument cargo-mutants refuses (an empty one, from an empty list read
  into a shell array) ends every shard with a usage message and no outcomes. Before a run, count
  what it should test with `cargo mutants --list` and the same arguments; after it, check the
  merged outcomes account for every one, and the `--iterate` run's `Found N mutants` lines add up
  to the first run's missed, timed out and untested. Stop at the first that does not.
- **A `--test-workspace` run that was stopped is finished by name, not by `--iterate` alone.**
  `--iterate` leaves out only what was caught or unviable, so it would test every mutant the
  stopped run already found missed again, each at a whole suite. Make an `--exclude-re=^NAME$` for
  every mutant in the stopped shards' outcomes, run it again seeded from the first run's merge,
  check `Found` adds up to what the stopped run never reached, and merge the first run, the
  stopped shards (copied aside first) and the new ones, in that order.
- **Never edit a script while bash runs it**, such as a loop driving crate after crate of mutants
  runs. Bash reads a script as it goes and resumes at its old offset in the changed file, which
  can run half a command. Write the new version under another name for the next run.
- A command with `&&` before a heredoc, and `git commit` on the next line, commits even when the
  first command failed.
- `/tmp` itself is not writable here; use `$TMPDIR`.
- Delete `$TMPDIR/target-*` and old `$TMPDIR/kamchatka/*` session files between waves.
- `git stash` is shared between worktrees: agents must not use it.
