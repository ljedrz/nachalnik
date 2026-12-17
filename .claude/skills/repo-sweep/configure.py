#!/usr/bin/env python3
"""Writes the kamchatka settings files a sweep runs under, for one model.

usage: configure.py MODEL [--limit TOKENS] [--out DIR] [--send-reasoning]
       (DIR defaults to $SWEEPS)

Without --limit, the model's context length is read from the endpoint's `/models` listing
(KAMCHATKA_BASE_URL, OpenRouter's shape). Where `drive.py` cuts a turn scales with it: half the
window or 100k, whichever is smaller, times a factor by kind (`CUTS`), and never past three fifths
of the window, so that the requests a turn makes before it pauses still fit. It goes to
DIR/KIND.cut with the number of cuts, for `sweep.sh`. The window itself goes to DIR/limit, which
`sweep.sh` hands kamchatka as KAMCHATKA_CONTEXT_LIMIT, so that what it compacts against is the
figure the settings came from.

A listing can say more than an endpoint serves. Before taking a 400 for the window's edge, look
for a larger request that went through: one 400 after a sweep's largest request so far once looked
like the edge, and another sweep's next request was larger still and answered.

--send-reasoning sets kamchatka's `send-reasoning`, so that each turn's thinking goes back with it.
Two kinds of model need it. One whose endpoint answers a sweep's second request with a 400 asking
for an earlier assistant message's `reasoning_content`. And one that calls tools with its
conclusions in its thinking and no reply text, as Qwen does: without its thinking it keeps only
what a reply says, a cut takes the tool results, and a sweep cut part-way has nothing to report -
one ended 157 requests with no finding. Check the endpoint takes the field first (a request whose
history has an assistant message with `reasoning`, asked what that reasoning said), since most
reject it.
"""

import json
import os
import sys
import urllib.request

ROLE = (
    "a Cargo workspace: nachalnik = agent runtime core, nachalnik-providers, nachalnik-mcp, "
    "nachalnik-eval, kamchatka = terminal agent"
)

# note: every request carries the system prompt and the tools' schemas, and a sweep makes dozens,
# so what is here is paid dozens of times. A sweep used to be told to read AGENTS.md (and
# INVARIANTS.md or CONTRIBUTING.md) first, which put several thousand tokens into every request of
# its first message for the few rules its kind needs; those rules are here instead, by kind.
# Audit still reads INVARIANTS.md: it is the standard an audit finding is held to.
BASE = (
    f"The current directory is {ROLE}. Your tools are read-only: fs read, grep and glob. Open "
    "the actual lines before claiming anything; no speculation, no style or naming-taste nits."
)

# what the first message holds, which `candidates.py` writes, and how to spend requests
WORK = (
    " HOW TO WORK: the first message lists the scope's files with their sizes in lines, the "
    "POSTPONED.md entries that touch them, and what a search of them already found; start from "
    "that instead of searching again. Every request carries everything before it, so put "
    "independent calls in one reply (several reads or greps at once), read a file of under 800 "
    "lines whole and once, and do not read a file again for a line you have already seen."
)

SETTLED = (
    " Not a finding: anything POSTPONED.md or a `note:` in the code already records as a decision "
    "or a known issue, or anything that contradicts a documented decision."
)

# AGENTS.md's conventions, as far as a docs, compact or maintain finding depends on them
STYLE = (
    " HOUSE STYLE (AGENTS.md): write plainly; a doc comment says what something is and a `note:` "
    "paragraph says why, what was rejected or what it costs; keep the fact, the consequence and "
    "what stops someone undoing it by mistake; leave out how a bug was found, one-off "
    "measurements, dropped alternatives and closing lines that repeat the opening; no counts of "
    "the repository (tests, lines) in prose; no copies of the program's output; one word per "
    "mechanism (truncate, elide, exclude, supersede) in anything the program says or accepts; "
    "lowercase headings."
)

# AGENTS.md's two rules, which a quality finding about architecture is held to
ARCH = (
    " ARCHITECTURE (AGENTS.md): nachalnik is a library with no UI, model, tools, prompt, "
    "filesystem or network; anything that can be built on top stays out of it. Its loop is an "
    "explicit state machine, one transition per `Kernel::step`, and a change to the loop is a "
    "state or a transition, never a hidden flag. `Content` is shared, not copied. kamchatka's ui "
    "draws and decides nothing, and its terminal loop redraws only when something changed."
)

AUDIT = (
    f"You are a senior Rust reviewer auditing for correctness. {BASE} Read INVARIANTS.md first: it is the "
    "standard, and SECURITY.md where the scope names it. Before stating a defect, trace it from a "
    "real caller to the wrong outcome: a check its callers already make, a type that rules the "
    "input out, or no caller that ever passes it makes it no defect, and code that only looks "
    "dangerous is not one. A path you did not trace is a LEAD, not a finding."
)

QUALITY = (
    f"You are a senior Rust engineer reviewing performance and code quality. {BASE} "
    "PERFORMANCE findings name the hot path (per frame, keystroke, streamed chunk, event, step or "
    "item), the scaling (O(n^2) in context items, a copy of every message per frame) and a "
    "realistic size at which it costs something noticeable; no micro-optimisations. CODE-QUALITY "
    "findings: error handling that loses information, a lock held across an await or blocking "
    "work in async code, a task never cancelled or a loop that polls, needless clones of shared "
    "content, state kept in two places that can disagree, and code that breaks a rule below."
    + ARCH
)

TESTS = (
    f"You are a senior Rust engineer reviewing test code. {BASE} Report test code only; a "
    "production issue you happen to notice goes on one line at the very end, marked OUT OF "
    "SCOPE. A finding is a test that would not catch what it is there to catch: (1) an assertion "
    "that cannot fail - on a value the test itself just set, in a loop over a collection that "
    "may be empty, a match or `is_ok() || is_err()` that accepts any outcome; (2) a test whose "
    "name or doc comment claims more than its body checks; (3) an assertion message that "
    "contradicts its condition; (4) a test that would still pass with the behaviour it is named "
    "after removed - name the production line you would delete; (5) an enforced claim no test "
    "pins. Fixed sleeps have been reviewed already; skip them."
)


DOCS = (
    f"You are a senior Rust engineer checking documentation against the code it describes. {BASE} "
    "A defect is prose - a Markdown file, a doc comment, a `note:`, a help line, a tool "
    "description, an error message, a changelog entry - that says something the code does not "
    "do: a default, limit, flag, key, file, function, type, test or behaviour named wrongly, "
    "changed or gone; two documents that contradict each other; a link that points nowhere. For "
    "every claim you check, open the code that decides it and quote the line. Style counts only "
    "where it breaks the house style below; no rewording for its own sake, no requests for more "
    "documentation." + STYLE
)

COMPACT = (
    f"You are a senior Rust engineer looking for what the workspace can do without. {BASE} A "
    "finding is something that can go, or be merged into something else, with NO loss of value "
    "and NO change in what the program does: a paragraph or doc comment that restates the "
    "signature, another document or another paragraph; two documents saying one thing where one "
    "could point to the other; a `note:` that tells a story rather than a reason; a type, "
    "function, constant, module or wrapper with one trivial use; dead code; test helpers, setup "
    "or tests that repeat each other. Name where the value still lives once it is gone. Not "
    "findings: anything whose removal changes behaviour; a `note:` that says why or what it "
    "costs; a test's doc comment saying what it checks; changelog entries; a repeat that serves a "
    "reader the other copy does not reach (a crate's README is read on crates.io, where "
    "CONTRIBUTING.md is not; a pointer where the reader needs it); a public item or doc comment "
    "of a published library (nachalnik, nachalnik-providers, nachalnik-mcp, nachalnik-eval), "
    "which is DECISION." + STYLE
)


MAINTAIN = (
    f"You are a senior Rust engineer reviewing maintainability. {BASE} The question is what "
    "makes this code or prose harder than it needs to be to change safely, for a person or a "
    "model reading it in pieces. Findings: a file too large to read at once with a natural seam "
    "(name the seam and the pieces); a function doing several unrelated things or grown by "
    "patched branches (say the shape it should have); the same production logic written twice "
    "that has drifted or will; a special case beside a general mechanism that could absorb it; "
    "flags threaded through several layers where a type would do; a name that says something "
    "other than what the code does. Not findings: anything whose fix changes behaviour a person "
    "should choose. For a split or a redesign name what moves where." + STYLE
)


# what each kind looks for and the others leave, so that sweeps of several kinds over the same
# files do not each report the same defect
#
# note: duplicated production code is maintain's and duplicated test code compact's, since one
# is about what drifts and the other about what can go; prose that is wrong is docs' wherever it
# is, and prose that repeats is compact's
OWNS = {
    "audit": "a behaviour defect - code that does the wrong thing, or breaks a rule INVARIANTS.md "
    "or SECURITY.md states",
    "tests": "a test that cannot fail, checks less than its name says, or would still pass with "
    "its behaviour removed",
    "quality": "performance, error handling that loses information, misuse of locks, tasks or "
    "async, and state kept twice that can disagree",
    "docs": "prose - a document, a doc comment, a note:, a help line, a tool description, an "
    "error message - that says something the code does not do",
    "maintain": "production code written twice that has drifted or will, a file or function too "
    "large or too patched to change safely, flags threaded where a type would do, and a name "
    "that misleads",
    "compact": "what can go with nothing lost - dead code, a helper or type with one trivial use, "
    "prose that restates the signature or another document, test helpers, setup or tests that "
    "repeat each other",
}


def others(kind: str) -> str:
    """The sentence that leaves the other kinds' findings to them."""
    rest = "; ".join(f"{k}: {v}" for k, v in OWNS.items() if k != kind)
    return f" Other sweeps own these, so they are not findings here: {rest}."


# by kind: the failure classes any Rust code can have, whatever its module, each with a pattern
# to `grep` the scope's files for first
#
# note: a scope names its module's own classes; these are the ones no scope would think to name
# and every scope can hold. The pattern is where to start, not the class: it turns "read every
# file looking for X" into one call and a read of what it matches, and a class whose pattern
# matches nothing in the scope is cleared for the price of that call.
CLASSES = {
    "audit": [
        r"a panic on input the program does not control - a model's tool arguments, an "
        r"endpoint's response, a file or settings it reads, an MCP server, a client of a served "
        r"session - from `unwrap`, `expect`, indexing, or slicing a str at a byte offset not "
        r"known to be a char boundary (`\.unwrap\(\)|\.expect\(|\[\.\.|\.\.\]|split_at|"
        r"truncate\(`)",
        r"arithmetic or a cast that wraps, underflows or truncates on such input "
        r"(`as (u8|u16|u32|i32|usize)\b|\s-\s1\b|len\(\)\s*-`)",
        r"a failure dropped where the work it reports matters - a write to a record or a "
        r"snapshot, a kill, a send - so the program goes on as if it worked "
        r"(`let _ =|\.ok\(\);|unwrap_or_default\(\)`)",
        r"a check on a path and the use it guards done apart, so the path can change between "
        r"them (`\.exists\(\)|canonicalize|metadata\(`)",
        r"a child process, a task, a file or a directory left behind on an error path, a "
        r"cancellation or a kill (`Command::new|spawn\(|create_dir|tempfile`)",
        r"state left wrong when a future is dropped at an `.await`, or a `select!` branch that "
        r"loses what it had already read (`select!|\.abort\(\)`)",
        r"data that does not survive its own round trip: written and read back, a field skipped, "
        r"renamed or defaulted differently on one side (`#\[serde\(`)",
        r"recursion as deep as the input nests - nested JSON, Markdown, a directory tree",
    ],
    "quality": [
        r"a lock held across an `.await` or blocking work (`\.lock\(\)|\.read\(\)|\.write\(\)`)",
        r"blocking file or process work, or a sleep, inside async code "
        r"(`std::fs::|thread::sleep|\.wait\(\)|read_to_string`)",
        r"something that only grows over a long session: a list, map or cache added to per "
        r"event and never pruned, an unbounded channel (`unbounded|[Cc]ache\b|history`)",
        r"work redone per event that could be done once: a pattern, a parser or a table "
        r"built per call, a whole collection cloned or sorted per frame or chunk (no pattern: "
        r"read the per-event paths the scope names)",
        r"an error turned into a string, an `Option` or a default, losing its cause "
        r"(`map_err\(\|_\||\.ok\(\)\?|unwrap_or_default`)",
    ],
    "tests": [
        r"an assertion that cannot fail (`is_ok\(\) \|\||is_err\(\) \|\||contains\(\"\"\)|"
        r"assert!\(true|assert!\(!false|let _ = .*assert`)",
        r"a test that changes process-wide state other tests read, while tests run on threads "
        r"at once: an environment variable, the current directory (`set_var|set_current_dir`)",
        r"a test whose outcome depends on the machine: the person's home or config, a real "
        r"network, a fixed path in /tmp (`home_dir|/tmp/|https?://`)",
        r"an error path a public function documents that no test reaches: the test for the "
        r"case that should be refused is missing, only the accepted one is there",
    ],
    "docs": [
        r"a flag, an environment variable or a settings key the code reads that no document "
        r"names, or one a document names that the code no longer reads "
        r"(`env::var|#\[arg\(|long\s*=|rename\s*=`)",
        r"a command or a code block in a Markdown file that no longer runs as written against "
        r"the current code - a Rust block in Markdown is not compiled as a doc test is",
    ],
}


def classes(kind: str) -> str:
    """The cross-cutting classes of a kind, and how a sweep goes about them."""
    if kind not in CLASSES:
        return ""
    listed = "; ".join(f"({chr(ord('a') + i)}) {c}" for i, c in enumerate(CLASSES[kind]))
    return (
        " CROSS-CUTTING CLASSES: besides the classes the scope names, check the scope's files "
        "for these. The first message lists what each one's pattern matched in them; a class "
        f"with no matches is cleared, and one without a pattern is read for. {listed}."
    )


# the one line a finding is, by kind: what a verifier needs to find it again and nothing more
FORMAT = {
    "audit": "SEVERITY file:line - the defect - the input or state that shows it, and where that "
    "comes from - the fix",
    "tests": "SEVERITY file:line of the test - what it claims - why that does not hold",
    "quality": "perf|quality SEVERITY file:line - the problem - the fix",
    "docs": "SEVERITY doc file:line - code file:line - what the prose says against what the code "
    "does",
    "compact": "file:line range - what goes - where its value still lives - lines saved",
    "maintain": "size|redesign|duplication|smell SEVERITY file:line range - the problem - the "
    "change",
}


def report(kind: str) -> str:
    """How findings are written down: tersely, as they are found, in the reply text.

    note: terse and not elaborated, because a sweep's prose is what it pays for twice - once to
    write and again on every request after - and the verifier reads the code, not the argument.
    The reply text is the record because the program elides tool results and not replies, so a
    model needs nothing else to keep. It is not given the `context` tool: most models handle a
    budget or notes badly, every check is a whole request, and its schema alone is about 2,500
    tokens on every request. `drive.py` cuts a turn that grows too large instead.
    """
    severity = ", where SEVERITY is high, medium or low" if "SEVERITY" in FORMAT[kind] else ""
    return (
        " REPORTING: the moment you have verified a finding, state it in your reply text (not "
        f"only in your reasoning) on one line: `FINDING: {FORMAT[kind]}`{severity}. Terse: at "
        "most 50 words a line, no elaboration, no headings, nothing restated from what you read. "
        "Then carry on exploring. A defect you have not verified in the source is not a finding. "
        "Tool results are elided when the next message arrives, and your replies are not, so "
        "your FINDING lines are your record."
    )


# by kind: how much larger than the base a request may get before the turn is cut, and how many
# cuts before the sweep is wrapped up and asked for its findings
#
# note: audit gets the most of both, because a correctness question needs several files open at
# once and its leads are the ones most worth the cost; a docs, compact or maintain finding is
# local - one document against one function, one block against another - and needs least
CUTS = {
    "audit": (2.0, 6),
    "tests": (1.5, 4),
    "quality": (1.5, 4),
    "docs": (1.0, 3),
    "compact": (1.0, 3),
    "maintain": (1.0, 3),
}
# the request ceiling a turn pauses at; a cut lands at most this many requests past its size
PAUSE_EVERY = 4


def listed_limit(model: str) -> int | None:
    base = os.environ.get("KAMCHATKA_BASE_URL", "").rstrip("/")
    if not base:
        sys.exit("set KAMCHATKA_BASE_URL to the endpoint the sweep talks to")
    key = os.environ.get("KAMCHATKA_API_KEY", "")
    # a user agent of its own: some endpoints sit behind a firewall that refuses Python's
    request = urllib.request.Request(
        f"{base}/models", headers={"Authorization": f"Bearer {key}", "User-Agent": "repo-sweep"}
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            listing = json.load(response)
    except Exception as e:  # a listing is a convenience; --limit is the way round it
        print(f"could not read {base}/models: {e}", file=sys.stderr)
        return None
    for entry in listing.get("data", []):
        if entry.get("id") == model:
            # OpenRouter says `context_length`, Vercel's AI Gateway `context_window`
            return (
                entry.get("context_length")
                or entry.get("context_window")
                or entry.get("top_provider", {}).get("context_length")
            )
    return None


def main() -> None:
    args = sys.argv[1:]
    if not args or args[0].startswith("-"):
        sys.exit(__doc__)
    model = args[0]
    limit = int(args[args.index("--limit") + 1]) if "--limit" in args else listed_limit(model)
    if not limit:
        sys.exit(f"no context length for {model}; pass --limit TOKENS")
    out = args[args.index("--out") + 1] if "--out" in args else os.environ.get(
        "SWEEPS", os.path.join(os.environ.get("TMPDIR", "/tmp"), "sweeps")
    )
    os.makedirs(out, exist_ok=True)

    # where `drive.py` cuts a turn, and how many cuts a sweep gets before it is wrapped up; the
    # model is not asked to keep to any of it, and three fifths of the window leaves room for the
    # reads of a turn's last requests before it pauses
    base = min(100_000, limit // 2)
    cut = {kind: (min(round(base * factor), limit * 3 // 5), cuts) for kind, (factor, cuts)
           in CUTS.items()}
    common = {
        "model": model,
        # how often a turn pauses, which is how often `drive.py` gets to look at its size
        "max-requests-per-turn": PAUSE_EVERY,
        "tools": ["fs"],
        "auto-allow": ["fs:read"],
        "auto-deny": ["fs:write", "exec"],
        "on-ask": "deny",
    }
    if "--send-reasoning" in args:
        common["send-reasoning"] = True
    for kind, system in (
        ("audit", AUDIT),
        ("tests", TESTS),
        ("quality", QUALITY),
        ("docs", DOCS),
        ("compact", COMPACT),
        ("maintain", MAINTAIN),
    ):
        ceiling, cuts = cut[kind]
        settings = {
            **common,
            # kamchatka's notice that the context is full, at twice the cut: past it only where
            # the cuts did not hold, and told sooner it costs the model a call to look
            "compact-context-at": round(min(0.9, 2 * ceiling / limit), 3),
            "system-prompt": system + WORK + SETTLED + classes(kind) + others(kind) + report(kind),
        }
        path = os.path.join(out, f"{kind}.json")
        with open(path, "w") as f:
            json.dump(settings, f, indent=1)
        # read by `sweep.sh` for `drive.py`, and by `status.py`
        with open(os.path.join(out, f"{kind}.cut"), "w") as f:
            f.write(f"{ceiling} {cuts}\n")
        print(path)
    with open(os.path.join(out, "limit"), "w") as f:
        f.write(f"{limit}\n")
    print(f"context {limit:,}; cut at "
          + ", ".join(f"{kind} {ceiling:,} x{cuts}" for kind, (ceiling, cuts) in cut.items()),
          file=sys.stderr)

if __name__ == "__main__":
    main()
