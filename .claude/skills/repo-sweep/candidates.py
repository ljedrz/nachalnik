#!/usr/bin/env python3
"""What a sweep would otherwise spend requests finding: the work list its first message carries.

usage: candidates.py KIND SCOPEFILE [TREE]      (TREE defaults to the repository this file is in)
       candidates.py --check                    every scope's `files:` line resolves to something

A scope's first line is `files: PATH...`, each a tracked file or directory relative to the tree,
or `!PATH` to leave one out. A second line `split: no` keeps a scope larger than `SHARE` of its
kind's cut whole (see `parts`): one whose model works from the lists below rather than reading
every file, such as a search for logic written twice across the workspace. This prints one line - the session takes a line as a message - with:
- FILES: each file and its length in lines, so that a sweep plans whole-file reads;
- POSTPONED: the entries of POSTPONED.md that name one of the files, which settle what they say;
- by kind, what a search of the files found (see `KINDS`), for the model to judge rather than to
  look for: the matches of each of the kind's `CLASSES` patterns; for compact, items nothing else
  names and passages repeated nearly word for word elsewhere, functions defined twice in the
  skills' scripts, and test bodies that are the same; for maintain, the largest files and
  functions and functions of one name in two crates; for docs, names in backticks that nothing
  but prose contains.

note: every list is capped, and what is left out is counted rather than dropped silently. A
candidate is a lead, not a finding: a name nothing else contains can still be used by a macro, a
trait or serde, and the model judges each.

note: one request a search, with a few thousand tokens of thinking before each, was where a
sweep's time went: a sweep looking for unused public items made 107 greps in 93 requests. This
does the searching once, without a model.
"""

import collections
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import configure  # noqa: E402

CAP = 40
# names too common to say anything about whether one definition is used or duplicated
COMMON = set(
    "new default from into fmt drop clone eq hash next deref deref_mut as_ref borrow from_str "
    "try_from serialize deserialize visit_str main name len is_empty iter run build get set "
    "with call poll partial_cmp cmp write read flush kind description source to_string parse "
    "test setup start stop open close apply update render draw handle text value id path".split()
)


def tracked(tree: str) -> list[str]:
    out = subprocess.run(["git", "-C", tree, "ls-files"], capture_output=True, text=True,
                         check=True).stdout
    return [line for line in out.split("\n") if line]


def resolve(spec: list[str], all_files: list[str]) -> list[str]:
    """The tracked files a `files:` line names, in the order named."""
    keep, drop = [], []
    for item in spec:
        (drop if item.startswith("!") else keep).append(item.lstrip("!").rstrip("/"))

    def under(f, p):
        return f == p or f.startswith(p + "/")

    out = []
    for p in keep:
        out += [f for f in all_files if under(f, p) and f not in out]
    return [f for f in out if not any(under(f, d) for d in drop)]


def read(tree: str, path: str) -> list[str]:
    try:
        with open(os.path.join(tree, path), encoding="utf-8") as f:
            return f.read().splitlines()
    except (UnicodeDecodeError, OSError):
        return []


def capped(items: list[str], sep: str = "; ") -> str:
    head = sep.join(items[:CAP])
    return head + (f"{sep}and {len(items) - CAP} more" if len(items) > CAP else "")


def sizes(tree, files):
    # every file, uncapped: the first message asks the model to cover each one
    return ", ".join(f"{f} {len(read(tree, f))}" for f in files)


def postponed(tree, files, all_files):
    """The titles of the POSTPONED.md entries that name one of the files."""
    lines = read(tree, "POSTPONED.md")
    entries, cur = [], None
    for i, line in enumerate(lines, 1):
        if line.startswith("- **"):
            cur = [i, line, line]
            entries.append(cur)
        elif cur and line.startswith("  "):
            cur[2] += " " + line.strip()
        elif not line.strip():
            continue
        else:
            cur = None
    generic = {"mod.rs", "lib.rs", "main.rs", "README.md", "Cargo.toml", "CHANGELOG.md"}
    # a bare file name counts only where no other tracked file has it
    count = collections.Counter(f.rsplit("/", 1)[-1] for f in all_files)
    keys = set()
    for f in files:
        keys.add(f)
        parts = f.split("/")
        if parts[-1] not in generic and count[parts[-1]] == 1:
            keys.add(parts[-1])
        if len(parts) > 2:
            keys.add("/".join(parts[-2:]))
    out = []
    for i, title, text in entries:
        if any(re.search(r"(?<![\w/.])" + re.escape(k) + r"(?![\w])", text) for k in keys):
            m = re.match(r"- \*\*(.+?)\*\*", text)
            out.append(f"line {i}: {m.group(1) if m else title[:80]}")
    return capped(out)


def pattern(cls: str) -> str | None:
    m = re.search(r"\(`([^`]+)`\)\s*$", cls)
    return m.group(1) if m else None


def class_hits(kind, tree, files):
    out = []
    for i, cls in enumerate(configure.CLASSES.get(kind, [])):
        letter = chr(ord("a") + i)
        pat = pattern(cls)
        if not pat:
            out.append(f"({letter}) no pattern: read for it")
            continue
        rx = re.compile(pat)
        searched = [f for f in files if f.endswith((".rs", ".py", ".sh"))]
        if not searched:
            # nothing the pattern reads is in the scope, so its silence clears nothing
            out.append(f"({letter}) not searched: the scope names no code file")
            continue
        hits = collections.OrderedDict()
        for f in files:
            if not f.endswith((".rs", ".py", ".sh")):
                continue
            nums = [str(n) for n, line in enumerate(read(tree, f), 1) if rx.search(line)]
            if nums:
                hits[f] = nums
        total = sum(len(v) for v in hits.values())
        if not total:
            out.append(f"({letter}) none: cleared")
        elif total <= CAP:
            out.append(f"({letter}) " + ", ".join(f"{f}:{','.join(v)}" for f, v in hits.items()))
        else:
            out.append(f"({letter}) {total} lines, by file: "
                       + ", ".join(f"{f} {len(v)}" for f, v in hits.items()))
    return " | ".join(out)


ITEM = re.compile(r"^\s*(?:pub(?:\([\w:]+\))?\s+)?(?:async\s+)?(?:const\s+)?(?:unsafe\s+)?"
                  r"(fn|struct|enum|const|static|type|trait|macro_rules!)\s+([A-Za-z_]\w*)")


def rust_items(tree, files):
    """(name, file, line, kind, public) for items outside test modules and trait impls."""
    out = []
    for f in files:
        if not f.endswith(".rs") or "/tests/" in f or "/examples/" in f:
            continue
        lines = read(tree, f)
        in_tests = False
        impl_for = 0  # brace depth inside an `impl X for Y`, whose methods a trait names
        depth = 0
        for n, line in enumerate(lines, 1):
            s = line.strip()
            if re.match(r"#\[cfg\(test\)\]", s):
                in_tests = True
            if in_tests:
                break
            if re.match(r"(?:unsafe\s+)?impl\b.*\bfor\b", s) and impl_for == 0:
                impl_for = depth + 1
            m = ITEM.match(line)
            if m and not (impl_for and depth >= impl_for):
                out.append((m.group(2), f, n, m.group(1), s.startswith("pub")))
            depth += line.count("{") - line.count("}")
            if impl_for and depth < impl_for:
                impl_for = 0
    return out


def word_index(tree, all_files, names):
    """Where each of `names` appears as a word, in tracked Rust, Python, shell and data files."""
    if not names:
        return {}
    rx = re.compile(r"\b(" + "|".join(sorted(map(re.escape, names), key=len, reverse=True)) + r")\b")
    where = collections.defaultdict(list)
    for f in all_files:
        if not f.endswith((".rs", ".toml", ".json", ".py", ".sh", ".yml", ".html")):
            continue
        for n, line in enumerate(read(tree, f), 1):
            if line.lstrip().startswith(("//", "#")) and f.endswith(".rs"):
                continue  # a name in a comment is not a use
            for m in rx.finditer(line):
                where[m.group(1)].append((f, n))
    return where


def published(f):
    return f.split("/")[0] in {"nachalnik", "nachalnik-providers", "nachalnik-mcp", "nachalnik-eval"}


def unused_items(tree, files, all_files):
    items = [i for i in rust_items(tree, files) if i[0] not in COMMON and len(i[0]) > 2]
    where = word_index(tree, all_files, {i[0] for i in items})
    none, once = [], []
    for name, f, n, kind, public in items:
        uses = [u for u in where.get(name, []) if u != (f, n)]
        tag = f"{kind} {name} {f}:{n}" + (" (published: DECISION)" if public and published(f) else "")
        if not uses:
            none.append(tag)
        elif len(uses) == 1 and kind not in ("const", "static"):
            u = uses[0]
            once.append(f"{tag} used only at {u[0]}:{u[1]}")
    return none, once


def paragraphs(tree, f):
    """(first line, words) for each paragraph of a Markdown file or crate-level doc comment."""
    lines = read(tree, f)
    if f.endswith(".rs"):
        lines = [line[3:] if line.startswith("//!") else "" for line in lines]
    out, start, buf = [], None, []
    for n, line in enumerate(lines + [""], 1):
        if line.strip() and not line.startswith(("```", "|", "#")):
            start = start or n
            buf.append(line)
        elif buf:
            words = re.findall(r"[a-z0-9]+", " ".join(buf).lower())
            if len(words) >= 25:
                out.append((start, words))
            start, buf = None, []
    return out


def shingles(words, k=6):
    return {" ".join(words[i:i + k]) for i in range(len(words) - k + 1)}


def repeated_prose(tree, files, all_files):
    """Paragraphs of the scope's documents of which much is said nearly word for word elsewhere."""
    docs = [f for f in all_files if f.endswith(".md") or f.endswith("/lib.rs")]
    index = collections.defaultdict(set)
    paras = {}
    for f in docs:
        for start, words in paragraphs(tree, f):
            sh = shingles(words)
            paras[(f, start)] = sh
            for s in sh:
                index[s].add((f, start))
    out = []
    mine = [p for p in paras if p[0] in files]
    for p in mine:
        counts = collections.Counter(q for s in paras[p] for q in index[s] if q != p)
        for q, c in counts.most_common(2):
            share = c / max(1, len(paras[p]))
            if share >= 0.3 and (q[0] not in files or p < q):
                out.append((share, f"{p[0]}:{p[1]} ~ {q[0]}:{q[1]} ({round(share * 100)}%)"))
    return [t for _, t in sorted(out, reverse=True)]


def script_defs(tree, all_files, files):
    """Functions a script in the scope defines that another script of the skills defines too."""
    defs = collections.defaultdict(list)
    for f in all_files:
        if f.startswith(".claude/skills/") and f.endswith((".py", ".sh")):
            for n, line in enumerate(read(tree, f), 1):
                m = re.match(r"\s*def (\w+)\(|^(\w+)\(\)\s*\{", line)
                if m:
                    defs[m.group(1) or m.group(2)].append(f"{f}:{n}")
    return [f"{name}: {', '.join(at)}" for name, at in sorted(defs.items())
            if len(at) > 1 and name not in {"main", "__init__", "option"}
            and len({a.split(':')[0] for a in at}) > 1 and any(a.split(":")[0] in files for a in at)]


def same_tests(tree, files):
    """Test functions in the scope whose bodies are the same once names and spacing are gone."""
    bodies = collections.defaultdict(list)
    for f in files:
        if not f.endswith(".rs"):
            continue
        lines = read(tree, f)
        for n, line in enumerate(lines):
            m = re.match(r"\s*(?:async\s+)?fn (\w+)\(", line)
            if not m or n == 0 or "#[" not in "".join(lines[max(0, n - 3):n]):
                continue
            depth, body = 0, []
            for later in lines[n:]:
                depth += later.count("{") - later.count("}")
                body.append(later.strip())
                if depth <= 0 and "{" in "".join(body):
                    break
            text = re.sub(r"\s+", "", "".join(body[1:]))
            if len(text) > 80:
                bodies[text].append(f"{m.group(1)} {f}:{n + 1}")
    return [" = ".join(v) for v in bodies.values() if len(v) > 1]


def helper_names(tree, files):
    """Non-test helper functions defined under one name in more than one test file."""
    defs = collections.defaultdict(list)
    for f in files:
        if f.endswith(".rs") and "/tests/" in f:
            lines = read(tree, f)
            for n, line in enumerate(lines):
                m = re.match(r"(?:pub(?:\(\w+\))?\s+)?(?:async\s+)?fn (\w+)\(", line)
                if m and "#[" not in "".join(lines[max(0, n - 2):n]) and m.group(1) not in COMMON:
                    defs[m.group(1)].append(f"{f}:{n + 1}")
    return [f"{k}: {', '.join(v)}" for k, v in sorted(defs.items())
            if len({x.split(':')[0] for x in v}) > 1]


def long_functions(tree, files, limit=120):
    out = []
    for f in files:
        if not f.endswith(".rs"):
            continue
        lines = read(tree, f)
        for n, line in enumerate(lines):
            m = re.match(r"\s*(?:pub(?:\([\w:]+\))?\s+)?(?:async\s+)?fn (\w+)", line)
            if not m or line.rstrip().endswith(";"):
                continue
            depth, seen, end = 0, False, n
            for end in range(n, len(lines)):
                depth += lines[end].count("{") - lines[end].count("}")
                seen = seen or "{" in lines[end]
                if seen and depth <= 0:
                    break
            if end - n + 1 >= limit:
                out.append((end - n + 1, f"{m.group(1)} {f}:{n + 1} {end - n + 1} lines"))
    return [t for _, t in sorted(out, reverse=True)]


def cross_crate(tree, files, all_files):
    """Functions of the scope with a namesake in another crate's source, outside tests."""
    def crate(f):
        return f.split("/")[0]
    defs = collections.defaultdict(set)
    for f in all_files:
        if f.endswith(".rs") and "/src/" in f:
            for n, line in enumerate(read(tree, f), 1):
                m = re.match(r"\s*(?:pub(?:\([\w:]+\))?\s+)?fn (\w+)", line)
                if m and m.group(1) not in COMMON and len(m.group(1)) > 3:
                    defs[m.group(1)].add((f, n))
    out = []
    for name, at in sorted(defs.items()):
        crates = {crate(f) for f, _ in at}
        if len(crates) > 1 and len(at) <= 4 and any(f in files for f, _ in at):
            out.append(f"{name}: " + ", ".join(f"{f}:{n}" for f, n in sorted(at)))
    return out


def dangling(tree, files, all_files):
    """Names in backticks in the scope's prose that no file but prose contains."""
    code = set()
    for f in all_files:
        if not f.endswith((".md", ".html")):
            for line in read(tree, f):
                code.update(re.findall(r"[A-Za-z_][\w-]*", line))
    names = set(all_files)
    out = []
    for f in files:
        if not f.endswith(".md"):
            continue
        for n, line in enumerate(read(tree, f), 1):
            for tok in re.findall(r"`([^`\s]{3,60})`", line):
                # a path's leading dot is its own (`.github/...`); only what prose puts after it goes
                t = tok.strip("()[]{}").rstrip(".,;:")
                if "*" in t:
                    continue
                if re.search(r"\.(rs|md|py|sh|toml|yml|yaml|json|txt|html)$", t):
                    if not any(x == t or x.endswith("/" + t) for x in names):
                        out.append(f"`{tok}` {f}:{n} (no such file)")
                    continue
                parts = [p for p in re.split(r"::|\.|-", t.lstrip("-")) if re.match(r"^[A-Za-z_]\w*$", p)]
                ident = parts[-1] if parts else None
                if ident and len(ident) > 3 and (re.search(r"[A-Z_]", ident[1:]) or "::" in t
                                                  or t.startswith("--")):
                    flag = t.lstrip("-")
                    if ident not in code and flag not in code:
                        out.append(f"`{tok}` {f}:{n}")
    return out


def run(kind, scope, tree):
    lines = open(scope).read().split("\n")
    if not lines[0].startswith("files:"):
        return ""
    all_files = tracked(tree)
    files = resolve(lines[0].split()[1:], all_files)
    parts = [f"FILES (lines): {sizes(tree, files)}."]
    pp = postponed(tree, files, all_files)
    parts.append(f"POSTPONED.md entries that name them: {pp or 'none'}. What an entry describes is "
                 "settled, every instance of it included: do not report it, and open the entry "
                 "only to check whether something you found is one.")
    if kind in configure.CLASSES:
        parts.append(f"CROSS-CUTTING CLASS MATCHES: {class_hits(kind, tree, files)}.")
    if kind == "compact":
        none, once = unused_items(tree, files, all_files)
        if none or once:
            parts.append("ITEMS no other line names (dead, or used by a macro, a trait or serde: "
                         f"check): {capped(none) or 'none'}. ITEMS named once elsewhere (one "
                         f"trivial use?): {capped(once) or 'none'}.")
        prose = repeated_prose(tree, files, all_files)
        if prose:
            parts.append("PASSAGES much of which is said nearly word for word at the other place "
                         f"(read both; a repeat may serve another reader): {capped(prose)}.")
        defs = script_defs(tree, all_files, files)
        if defs:
            parts.append(f"SCRIPT FUNCTIONS defined in more than one script: {capped(defs)}.")
        same = same_tests(tree, files)
        if same:
            parts.append(f"TESTS whose bodies are the same: {capped(same)}.")
        helpers = helper_names(tree, files)
        if helpers:
            parts.append(f"TEST HELPERS of one name in several files: {capped(helpers)}.")
    if kind == "maintain":
        big = sorted(((len(read(tree, f)), f) for f in files), reverse=True)
        large = [f"{f} {n}" for n, f in big[:8] if n > 600]
        if large:
            parts.append("LARGEST FILES: " + ", ".join(large) + ".")
        lf = long_functions(tree, files)
        if lf:
            parts.append(f"LONGEST FUNCTIONS (120 lines and over): {capped(lf)}.")
        cc = cross_crate(tree, files, all_files)
        if cc:
            parts.append(f"FUNCTIONS with a namesake in another crate (same logic twice?): "
                         f"{capped(cc)}.")
        defs = script_defs(tree, all_files, files)
        if defs:
            parts.append(f"SCRIPT FUNCTIONS defined in more than one script: {capped(defs)}.")
    if kind == "docs":
        d = dangling(tree, files, all_files)
        if d:
            parts.append("NAMES in backticks that no code, script or data file contains (gone, "
                         f"renamed, or a word of prose: check): {capped(d)}.")
    return " ".join(parts)


# how much of a kind's cut a scope's files may take, as a fraction: the rest is for the requests
# that verify what the reading found. A request carries everything before it, so a sweep costs
# about its requests times its context, and both grow with the scope: twice the files is four
# times the tokens. A scope that filled most of the cut was also cut part-way and read again in
# slices (one did so twenty times in 83 requests).
SHARE = 1 / 3
BYTES_PER_TOKEN = 4  # kamchatka's own estimate of a file read


def parts(kind, scope, tree, out_dir, cut):
    """The scope as one or more sweeps, `[(suffix, path)]`: split by file where its files' size
    passes `SHARE` of the kind's cut `cut` (in tokens), each part a scope file of its own written
    under `out_dir`. An unsplit scope is `[("", scope)]`."""
    lines = open(scope).read().split("\n")
    if not lines[0].startswith("files:") or not cut or "split: no" in lines[1:2]:
        return [("", scope)]
    files = resolve(lines[0].split()[1:], tracked(tree))
    budget = cut * SHARE * BYTES_PER_TOKEN
    size = {f: os.path.getsize(os.path.join(tree, f)) for f in files}
    if sum(size.values()) <= budget:
        return [("", scope)]
    groups, cur, used = [], [], 0
    for f in files:
        if cur and used + size[f] > budget:
            groups.append(cur)
            cur, used = [], 0
        cur.append(f)
        used += size[f]
    groups.append(cur)
    base = os.path.splitext(os.path.basename(scope))[0]
    os.makedirs(out_dir, exist_ok=True)
    out = []
    text = " ".join(line for line in lines[1:] if not line.startswith("split:")).strip()
    for i, group in enumerate(groups, 1):
        path = os.path.join(out_dir, f"{base}-p{i}.txt")
        with open(path, "w") as f:
            f.write(f"files: {' '.join(group)}\n{text} This sweep is part {i} of {len(groups)} "
                    "of the scope, split by size: it covers only the files listed below, and the "
                    "other parts cover the rest.\n")
        out.append((f"-p{i}", path))
    return out


def check(tree):
    all_files = tracked(tree)
    bad = 0
    for root, _, names in os.walk(os.path.join(HERE, "scopes")):
        for n in sorted(names):
            path = os.path.join(root, n)
            first = open(path).readline()
            if os.path.basename(root) == "friction":
                continue
            if not first.startswith("files:"):
                print(f"{path}: no files: line")
                bad += 1
                continue
            for item in first.split()[1:]:
                if not resolve([item.lstrip("!")], all_files):
                    print(f"{path}: {item} names nothing tracked")
                    bad += 1
    # not a failure: two scopes of one kind may share a file they look in for different classes,
    # but each pair is listed so that a person decides it rather than nobody
    for kind in sorted(os.listdir(os.path.join(HERE, "scopes"))):
        if kind == "friction":
            continue
        owners = collections.defaultdict(list)
        for n in sorted(os.listdir(os.path.join(HERE, "scopes", kind))):
            first = open(os.path.join(HERE, "scopes", kind, n)).readline()
            if first.startswith("files:"):
                for f in resolve(first.split()[1:], all_files):
                    owners[f].append(n[:-4])
        shared = collections.Counter(tuple(o) for o in owners.values() if len(o) > 1)
        for scopes, count in sorted(shared.items()):
            print(f"shared in {kind}: {count} files by {', '.join(scopes)}")
    return bad


def main():
    args = sys.argv[1:]
    repo = subprocess.run(["git", "-C", HERE, "rev-parse", "--show-toplevel"],
                          capture_output=True, text=True, check=True).stdout.strip()
    if args[:1] == ["--check"]:
        sys.exit(1 if check(args[1] if len(args) > 1 else repo) else 0)
    if len(args) < 2:
        sys.exit(__doc__)
    print(run(args[0], args[1], args[2] if len(args) > 2 else repo))


if __name__ == "__main__":
    main()
