//! `grep` and `glob`: finding text, and finding files, with no shell in front of either.
//!
//! note: ripgrep's own engine rather than a search written here or a call out to `rg`. The binary
//! is these four crates plus a printer - `grep-searcher` is the search loop, `grep-regex` the
//! matcher, `ignore` the walker that knows what a `.gitignore` means, and `globset` the patterns
//! both tools filter with - so linking them is not implementing a search, and it needs no `rg` on
//! the machine. The printer is the part this program writes itself: one that cuts at *matches*
//! rather than at bytes and says how many it did not show, because a search truncated mid-file with
//! nothing accounting for the rest makes a model run it again.
//!
//! note: what the pair buys is which capability they ride. Without them, finding a symbol means
//! `shell`, which subsumes every other capability, so a session that only wants to be asked about
//! the repository has to hand over the one permission that answers for everything. These need
//! `fs:read`, as reading a file does, and the path rules that bind a read bind them too: see
//! [`Looking::barred`], which is the part that had to be built rather than linked.

use std::{
    ffi::OsStr,
    io,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::Arc,
};

use globset::GlobBuilder;
use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkBuilder;
use nachalnik::{BoxError, OutputSink, ToolOutput, Verdict};
use serde_json::Value;

use crate::{
    sandbox::{Access, Reach},
    tools::{
        Careful, Limits, arg,
        files::judged_off,
        names::{self, Names, Other},
        path_matches, truth, whole, words,
    },
};

/// How many matching lines one `grep` answers with.
///
/// note: matches rather than bytes, and the two are different cuts. A byte limit takes the tail of
/// the last file searched, so the model believes it has seen the whole of the rest; this stops the
/// search and says it stopped, which the model can act on by narrowing the pattern or naming a
/// directory. The byte limit is still in force underneath as a backstop for the pathological line,
/// not as the thing that shapes the answer.
pub(super) const MATCHES: usize = 100;

/// How many paths one `glob` answers with.
pub(super) const PATHS: usize = 200;

/// How many lines either side of a match `context` will go to.
///
/// note: said out loud when a call asks for more, rather than clamped silently. An answer that does
/// not say what it did with an argument reads as an answer to the argument given, so a model
/// clamped in silence asks again for more and gets the same answer back, a request spent on a
/// number nothing told it was a ceiling.
const CONTEXT: u64 = 10;

/// How much of one line is shown, in characters.
///
/// note: enough for any line somebody wrote and not enough for a minified one. `MATCHES * WIDTH` is
/// under the byte limit, so the two cuts do not both fire on an ordinary answer without context
/// lines. With context lines, a hundred matches can pass the limit, and the answer becomes the
/// files the matches are in.
pub(super) const WIDTH: usize = 200;

/// What both tools say about a glob.
///
/// note: one string for the same reason [`PATH_ARG`](crate::tools::files) is one: `grep`'s filter
/// and `glob`'s pattern are the same language, and two descriptions are two places for a model to
/// learn two different rules. The last clause is there because a model that reads `*` as "not
/// across a separator", which a shell taught it, writes `**/*.rs` where `*.rs` would have done and
/// `src/*.rs` where it wanted everything under `src`.
pub(super) const GLOB_ARG: &str = "a glob over the whole path, not just the name: `**/*.rs`, `src/**/mod.rs`, \
                        `Cargo.*`. It is matched against each file's path relative to the \
                        working directory (absolute for files outside it), never relative to \
                        `path`, so `src/**/mod.rs` works with or without `path: src`. `*` \
                        crosses `/`, so `*.rs` finds every Rust file at any depth";

/// What both tools need: where they may look, what they may not open, and how much they may say.
///
/// note: the policy is here rather than consulted through the kernel because the question is not
/// "may this call run" - that was answered before `invoke` - but "may this file be opened", once
/// per file in a walk, without asking anybody. [`Careful::paths`] answers it as data.
#[derive(Clone)]
pub(super) struct Looking {
    pub(super) reach: Arc<Reach>,
    pub(super) policy: Arc<Careful>,
    pub(super) limits: Limits,
}

impl Looking {
    /// The path rules a walk must honour, in the order consulted, by not opening things.
    ///
    /// note: this is why a search is not simply `read` in a loop. [`Careful::judges`] matches path
    /// rules against the path in the call. A search names a directory, so files under it are never
    /// judged: `.env*: ask` would otherwise bind `read` and let `grep` through. A rule that is not
    /// `allow` bars the file from the walk, and the answer says how many it barred and which kind.
    /// `ask` cannot be honoured once for every file in a walk, so the answer does not read them and
    /// says so. A refusal is counted apart from an ask: the first is closed, the second is a
    /// question this answer is not.
    ///
    /// note: this does not cover the path the call itself names. That goes through `judges` like
    /// any other, so `grep` in `.env` is a question as `read` of it is, and a file somebody has
    /// just answered that question about is not then skipped for the same rule. The distinction is
    /// between what was asked about and what was merely walked over.
    fn barred(&self) -> Vec<(String, Verdict)> {
        barred(&self.policy)
    }

    /// Where a walk starts, as the call named it and as it resolved, once reach and path rules
    /// allow it; or a refusal saying nothing was `doing`. `names` is the argument a pattern of
    /// file names goes in, for a `path` that is one.
    async fn root(
        &self,
        args: &Value,
        doing: &'static str,
        names: &str,
    ) -> Result<(String, PathBuf), String> {
        let asked = words(args, "path")?.unwrap_or(".").to_owned();
        // the call's own path is exempt from what a walk bars because it was asked about by name. A
        // link's name is not where it leads
        let root = judged_off(&asked, Access::Reading, &self.reach, &self.policy, doing).await?;
        // note: a root that is not there is said to be, where a walk of it would count it as "a
        // file that could not be read" - present and unreadable, which an absent path is not. After
        // the path rules, so that whether a refused path exists is not said in place of the
        // refusal; and only for a path that is absent, so a root that cannot be read for some
        // other reason is still walked and counted as before. `root` is resolved, so a link to
        // nothing reaches here through its missing target, and is named as what it is
        match std::fs::symlink_metadata(&root) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                let link = self
                    .reach
                    .workdir
                    .join(&asked)
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.file_type().is_symlink());
                Err(match link {
                    true => format!(
                        "`{asked}` is a link to nothing - what it names is not there - so nothing \
                         was {doing}"
                    ),
                    false => format!(
                        "`{asked}` is not there, so nothing was {doing}{}",
                        misnamed(&asked, names)
                    ),
                })
            }
            _ => Ok((asked, root)),
        }
    }
}

/// What a `path` that is not there was meant to be, where it has the shape of something else.
///
/// note: a pattern and a list are what a model puts in `path` most often, and told only that the
/// path is not there it tries other spellings of the same mistake.
fn misnamed(asked: &str, names: &str) -> String {
    if asked.contains(['*', '?', '[', '{']) {
        format!(
            ". `path` is the one directory or file to start from; a pattern of names goes in \
             `{names}`"
        )
    } else if asked.contains(',') {
        ". `path` is one directory or file, not a list; name a directory they are all in".to_owned()
    } else {
        String::new()
    }
}

/// The path rules that are not `allow`, which a walk does not open things under and a link may not
/// lead past, with what each says.
///
/// note: refusals first, so [`led_past`] reports the strictest rule a path falls under, since it
/// takes the first rule it finds. Which rule a path matches is a fact about the tree, not the order
/// it was typed in. A refusal is the rule a model must not be offered a way round.
pub(crate) fn barred(policy: &Careful) -> Vec<(String, Verdict)> {
    let mut barred: Vec<(String, Verdict)> = policy
        .paths()
        .into_iter()
        .filter(|(_, verdict)| *verdict != Verdict::Allow)
        .collect();
    barred.sort_by_key(|(_, verdict)| *verdict != Verdict::Deny);
    barred
}

/// What the strictest of `barred` says about a file a walk came to, by its name unless that is the
/// call's name, and by where it leads; `None` where nothing bars it.
fn barring(
    barred: &[(String, Verdict)],
    path: &str,
    by_name: bool,
    leads: Option<&Path>,
    workdir: &Path,
) -> Option<Verdict> {
    let named = barred
        .iter()
        .filter(|_| by_name)
        .find(|(rule, _)| path_matches(rule, path));
    let led = leads.and_then(|leads| led_past(path, leads, workdir, barred));
    named
        .into_iter()
        .chain(led)
        .map(|(_, verdict)| *verdict)
        .reduce(Verdict::strictest)
}

/// The first of `barred` that is about where a link leads and not about the name it was reached by,
/// if one is.
///
/// note: a rule is about a name, and a link is a second name. This does not make the rule about the
/// target, which would ask a question about a name the model never wrote; it closes the side door.
/// The caller refuses or skips and says the target's name, which is then asked about like any
/// other. A rule that matches both names was already consulted for the name given, and is not
/// consulted again.
///
/// note: matched against the target relative to the working directory, the way a walk's own paths
/// are, so a directory rule is about directories in the tree.
pub(super) fn led_past<'a>(
    named: &str,
    resolved: &Path,
    workdir: &Path,
    barred: &'a [(String, Verdict)],
) -> Option<&'a (String, Verdict)> {
    let target = climbing(resolved, &under(workdir));
    barred.iter().find(|(rule, _)| {
        path_matches(rule, &target.to_string_lossy()) && !path_matches(rule, named)
    })
}

/// A resolved path as the working directory reaches it: relative where it is under it, and with a
/// `..` for each directory it climbs where it is not.
///
/// note: so that a link is matched as the path it stands for. Matched as the absolute path it
/// resolved to, which has no `..` in it, a link out of the working directory passed a `../` rule
/// that the same path written out was refused by.
pub(super) fn climbing(path: &Path, workdir: &Path) -> PathBuf {
    let (mut from, mut to) = (
        workdir.components().peekable(),
        path.components().peekable(),
    );
    while from.peek().is_some() && from.peek() == to.peek() {
        from.next();
        to.next();
    }

    from.map(|_| std::path::Component::ParentDir)
        .chain(to)
        .collect()
}

/// What a walk left behind, and why.
///
/// note: counted rather than listed, so an answer accounts for itself: a model can tell "it is not
/// there" from "eleven files were not opened". The names are longer and, for path rules, what
/// somebody did not want handed over.
///
/// note: a path that is not a file is among them, as the tool's own description promises: the walks
/// count everything they passed over, and a pipe passed over in silence makes a model conclude the
/// pipe is not there. What is left out is a directory, which the walk descended into rather than
/// passed over.
///
/// note: a binary file is named by the byte that made it one. `read` reads a NUL as a character and
/// shows the file as text, so a model that has just read a file and then greps it gets two opposite
/// accounts of it, with nothing in either saying why. This is the engine's criterion, not this
/// tool's: `BinaryDetection::quit(b'\0')` stops the search at the first NUL, and a file holding one
/// is stopped at whatever line it is in.
#[derive(Default)]
struct Skipped {
    /// Files a path rule says to ask about, which a walk cannot ask about.
    asked: usize,
    /// Files a path rule refuses.
    refused: usize,
    /// Links pointing at something outside what this session reaches.
    links: usize,
    /// Files that turned out to be binary.
    binary: usize,
    /// Files that could not be read at all.
    unreadable: usize,
    /// Paths a walk passed over that are not files - a pipe, a socket, a device.
    elsewhere: usize,
    /// Links to nothing: what they name is not there, or is a link back to themselves.
    nowhere: usize,
    /// Links to a directory outside the one walked, which the walk does not follow.
    away: usize,
}

impl Skipped {
    /// One line, or nothing when nothing was skipped.
    fn line(&self) -> Option<String> {
        let said: Vec<String> = [
            (self.asked, "file(s) a path rule says to ask about"),
            (self.refused, "file(s) a path rule refuses"),
            (self.links, "link(s) pointing out of reach"),
            (
                self.away,
                "link(s) to a directory outside the one searched, not followed - search it by its \
                 own path",
            ),
            (
                self.binary,
                "binary file(s) - one holding a NUL, where the search stops",
            ),
            (self.unreadable, "file(s) that could not be read"),
            (
                self.elsewhere,
                "path(s) that are not files - a pipe, a socket, a device",
            ),
            (
                self.nowhere,
                "link(s) to nothing - what they name is not there",
            ),
        ]
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, why)| format!("{count} {why}"))
        .collect();

        (!said.is_empty()).then(|| format!("skipped: {}", said.join(", ")))
    }
}

/// The walk both tools do, with a different question asked of each file.
///
/// note: each setting stops a model concluding something false. Sorted, because the parallel
/// walker's order is nondeterministic and identical searches in different orders would be different
/// context items. Hidden files are searched, because a model that cannot find `.github/workflows`
/// concludes the file does not exist, and an absence it cannot account for is worse than a few
/// extra files opened. `.git` alone is skipped, because it is a database rather than anything
/// anybody wrote. The walker does not follow links: each one is yielded as itself, and [`followed`]
/// decides about it one at a time; a link is a question about reach, not walking.
///
/// note: `require_git(false)` makes the tool's description true. By default the walker honours a
/// `.gitignore` only inside a git repository, and `fs` tells the model it obeys one
/// unconditionally; outside a repository a session would be handed build output while its
/// definition said it had been spared it. A `.gitignore` says what it says wherever it is found.
fn walk(root: &Path) -> ignore::Walk {
    WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| entry.file_name() != OsStr::new(".git"))
        .sort_by_file_path(Path::cmp)
        .build()
}

/// A file a walk came to that nothing bars: the name it is known by, relative to the working
/// directory, and the path to open it at, which for a link is where it resolved to.
struct Seen {
    path: String,
    opening: PathBuf,
}

/// Walks `root` the way `grep` and `glob` both walk it, handing `each` every file nothing bars and
/// counting in a [`Skipped`] everything it passed over; whether it stopped because somebody
/// interrupted it, and the count.
///
/// note: one walk for the two tools, because what a walk passes over and why is the boundary a
/// search is held to, and a copy per tool once gave two answers to what a search may open. What
/// differs is what each does with a file, which is `each`'s, including the counts only a search can
/// make - a file that would not open or turned out binary - which is why it is handed the count as
/// well.
fn walked(
    root: &Path,
    reach: &Reach,
    workdir: &Path,
    barred: &[(String, Verdict)],
    sink: &OutputSink,
    mut each: impl FnMut(Seen, &mut Skipped) -> ControlFlow<()>,
) -> (bool, Skipped) {
    let mut skipped = Skipped::default();
    let inside = under(root);
    let resolved = under(workdir);
    let mut names = None;
    for entry in walk(root) {
        if sink.is_interrupted() {
            return (true, skipped);
        }
        let Ok(entry) = entry else {
            skipped.unreadable += 1;
            continue;
        };
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            // a directory is what the walk descends into, not a path it passed over
            continue;
        }
        // a pipe or a device is not a file to search or list, and opening a pipe waits for a
        // writer - so it is left out, and counted, since a walk that passed one over and said
        // nothing has accounted for a path whose file is not there
        if !kind.is_file() && !kind.is_symlink() {
            skipped.elsewhere += 1;
            continue;
        }
        // opened by the name it was checked under: a link by what it resolved to, since an open
        // that stays beneath the root refuses a link however it was made
        let mut leads = None;
        if kind.is_symlink() {
            match followed(reach, entry.path(), &inside) {
                Link::Read(resolved) => leads = Some(resolved),
                Link::Skip => continue,
                Link::Away => {
                    skipped.away += 1;
                    continue;
                }
                // a link to something that is not a file, so nothing to search or list
                Link::Elsewhere => {
                    skipped.elsewhere += 1;
                    continue;
                }
                Link::Nowhere => {
                    skipped.nowhere += 1;
                    continue;
                }
                Link::Refuse => {
                    skipped.links += 1;
                    continue;
                }
            }
        }

        let path = relative(entry.path(), workdir);
        // the policy has already been asked about the file named by the call; only what the walk
        // found under it is barred here. See `Looking::barred`, and `led_past` for a link
        match barring(
            barred,
            &path,
            entry.path() != root,
            leads.as_deref(),
            workdir,
        ) {
            Some(Verdict::Deny) => {
                skipped.refused += 1;
                continue;
            }
            Some(_) => {
                skipped.asked += 1;
                continue;
            }
            None => {}
        }

        let opening = leads.unwrap_or_else(|| entry.path().to_path_buf());
        // and by the other names of a file that has more than one, found once for the whole walk
        // the first time one is come to; see `Names`
        let meta = std::fs::metadata(&opening)
            .ok()
            .filter(|meta| !barred.is_empty() && entry.path() != root && names::shared(meta));
        if let Some(meta) = meta {
            let names = names.get_or_insert_with(|| Names::of(reach));
            match names.other(&path, &opening, &meta, &resolved, barred) {
                Some(Other::Barred((_, Verdict::Deny), _)) => {
                    skipped.refused += 1;
                    continue;
                }
                Some(_) => {
                    skipped.asked += 1;
                    continue;
                }
                None => {}
            }
        }
        if each(Seen { path, opening }, &mut skipped).is_break() {
            break;
        }
    }

    (false, skipped)
}

/// What one symbolic link is: something to read, something to leave alone, or something to count.
///
/// note: a link is not refused for being a link. Where every crate in a workspace carries a
/// `LICENSE-MIT` link to the file at the root, refusing them all would lead every answer to every
/// search with a count of skipped links: noise on a line that is only useful because it is rare,
/// and a claim that something was withheld when nothing was. A link inside the working directory is
/// an ordinary file with a second name.
///
/// note: the question is answered by [`Reach::allows`], which resolves before it compares - the
/// same call, with the same answer, that `read` makes about the same path. So "outside the reach"
/// means here what it means there, rather than being a second opinion that can drift.
///
/// note: a link to a *directory* is left alone rather than descended. Where it points beneath the
/// directory walked, the walk arrives at those files by their real names anyway, and following it
/// as well would report each of them twice - or walk a cycle for ever, so nothing is said of it.
/// Where it points elsewhere, nothing of what it leads to is searched, and an answer that said
/// nothing of it would read as that directory having no matches.
enum Link {
    /// A file with a second name: search it, by its first.
    Read(PathBuf),
    /// A directory the walk reaches by its own name: nothing to do and nothing to say.
    Skip,
    /// A directory in reach that the walk does not come to: passed over, and counted.
    Away,
    /// Something that is not a file at all - a pipe, a socket, a device: passed over, and counted
    /// as the thing itself would be.
    Elsewhere,
    /// Nothing at all: a dangling link or a loop of them. Counted apart from a pipe, because
    /// calling one a pipe, socket, or device sends a model looking for a thing that is not there.
    Nowhere,
    /// Somewhere this session does not reach: count it and say so.
    Refuse,
}

fn followed(reach: &Reach, path: &Path, inside: &Path) -> Link {
    match reach.allows(&path.to_string_lossy(), Access::Reading) {
        Err(_) => Link::Refuse,
        Ok(resolved) if path.is_file() => Link::Read(resolved),
        Ok(resolved) if path.is_dir() && resolved.starts_with(inside) => Link::Skip,
        Ok(_) if path.is_dir() => Link::Away,
        // `metadata` follows the link, so it fails where the chain ends at nothing
        Ok(_) if std::fs::metadata(path).is_err() => Link::Nowhere,
        // a link to a pipe or a device is passed over as the thing itself would be
        Ok(_) => Link::Elsewhere,
    }
}

/// The working directory in the shape of the walked paths, so one is a prefix of the other.
///
/// note: resolved rather than taken from `Reach`, because the walk root came through
/// `Reach::allows`, which canonicalizes. A working directory reached through a link is a different
/// string from the one every walked path starts with, so `strip_prefix` would match nothing and
/// every answer line would carry the whole resolved path in front of it.
fn under(workdir: &Path) -> PathBuf {
    workdir
        .canonicalize()
        .unwrap_or_else(|_| workdir.to_path_buf())
}

/// What to call a path in an answer: relative to the working directory when it is under it.
///
/// note: the spelling `read` takes back, and the one the person sees in their editor.
/// `Reach::allows` returns a resolved absolute path, so without the strip every answer line would
/// carry the whole of somebody's home directory in front of it.
fn relative(path: &Path, workdir: &Path) -> String {
    path.strip_prefix(workdir)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Shortens a line too wide for the answer, at the point where it cuts it.
fn cut(line: &str, width: usize) -> String {
    match line.char_indices().nth(width) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

/// Collects one file's matches and stops when the answer is full.
///
/// note: a [`Sink`] of its own rather than `grep_searcher::sinks::UTF8`, which cannot carry context
/// lines and cannot tell the caller how many matches a file had. Both are the shape of the answer
/// rather than the search, which is the line this module draws.
#[derive(Default)]
struct Lines {
    /// What to call the file at the front of each line.
    named: String,
    /// The lines, formatted as they will be read.
    kept: Vec<String>,
    /// How many matches this file had, which is not how many lines were kept.
    matched: usize,
    /// How many more matches there is room to keep a line for. `None` keeps none and counts every
    /// one, which is what `files_only` wants.
    room: Option<usize>,
    /// Set where the file turned out to be binary, which discards the rest.
    binary: bool,
}

impl Lines {
    /// Whether the searcher should keep going through this file.
    ///
    /// note: counting to the end of a file is the point of `files_only`, so a sink keeping no lines
    /// is never full. One keeping them stops when it has as many as the answer has room for, so a
    /// hundred matches cost a hundred lines and not a file's worth.
    fn wanted(&self) -> bool {
        self.room.is_none_or(|room| room > 0)
    }

    /// Formats one line the way `grep -n` does: `:` for a match, `-` for the context around it.
    fn keep(&mut self, number: Option<u64>, bytes: &[u8], sep: char) {
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_end_matches(['\n', '\r']);
        let at = number.map(|n| n.to_string()).unwrap_or_default();

        self.kept
            .push(format!("{}{sep}{at}{sep}{}", self.named, cut(text, WIDTH)));
    }
}

impl Sink for Lines {
    type Error = io::Error;

    fn matched(&mut self, _searcher: &Searcher, mat: &SinkMatch<'_>) -> Result<bool, io::Error> {
        self.matched += 1;
        if let Some(room) = self.room.as_mut() {
            *room = room.saturating_sub(1);
            self.keep(mat.line_number(), mat.bytes(), ':');
        }

        Ok(self.wanted())
    }

    fn context(&mut self, _searcher: &Searcher, ctx: &SinkContext<'_>) -> Result<bool, io::Error> {
        if self.room.is_some() {
            self.keep(ctx.line_number(), ctx.bytes(), '-');
        }

        Ok(self.wanted())
    }

    /// note: what a binary file matched on is thrown away rather than reported as
    /// `binary file matches`, which is what `grep` says and what a terminal wants. A model cannot
    /// do anything with a line of object code; only the count in the header matters.
    fn binary_data(&mut self, _searcher: &Searcher, _offset: u64) -> Result<bool, io::Error> {
        self.binary = true;

        Ok(false)
    }
}

/// What one search came to.
struct Found {
    /// The lines, in path order, as they will be read.
    lines: Vec<String>,
    /// How many of them are matches.
    matches: usize,
    /// How many files had at least one.
    files: usize,
    /// How many files were opened and read through.
    searched: usize,
    /// What was left out of the walk, and why.
    skipped: Skipped,
    /// Which files matched and how often, kept whichever way the answer was asked for.
    ///
    /// note: in line mode this is a by-product - one entry per matching file, at most a hundred -
    /// and it is what a lines answer too big to send falls back to. Collected always so the
    /// fallback is a rearrangement of what was already found rather than a second walk.
    by_file: Vec<(String, usize)>,
    /// Whether the room ran out before the walk did.
    full: bool,
    /// Whether somebody stopped it.
    stopped: bool,
}

/// Searches the text of files for a regular expression.
pub(super) struct Grep(pub(super) Looking);

impl Grep {
    pub(super) async fn invoke(
        &self,
        args: &Value,
        output: OutputSink,
    ) -> Result<ToolOutput, BoxError> {
        let pattern = arg(args, "pattern")?.to_owned();
        let (asked, root) = match self.0.root(args, "searched", "glob").await {
            Ok(both) => both,
            Err(refusal) => return Ok(ToolOutput::error(refusal)),
        };

        // read the way `files_only` is, so that `"true"` in quotes is not a case-sensitive search
        let ignore_case = match truth(args, "ignore_case") {
            Ok(ignore) => ignore,
            Err(why) => return Ok(ToolOutput::error(why)),
        };
        // note: the regex is built before anything is walked, so a pattern that does not parse
        // costs no directory. The answer is the one thing a model can act on immediately, so it
        // says how to spell what it probably meant
        let matcher = match RegexMatcherBuilder::new()
            .case_insensitive(ignore_case)
            .build(&pattern)
        {
            Ok(matcher) => matcher,
            Err(e) => {
                return Ok(ToolOutput::error(format!(
                    "`{pattern}` is not a regular expression this understands: {e}\nEscape \
                     anything you meant literally - `.` `^` `$` `*` `+` `?` `(` `)` `[` `]` `{{` \
                     `}}` `|` `\\` all mean something here."
                )));
            }
        };
        let only = match words(args, "glob") {
            Ok(Some(glob)) => match GlobBuilder::new(glob).build() {
                Ok(built) => Some(built.compile_matcher()),
                Err(e) => return Ok(ToolOutput::error(format!("`{glob}` is not a glob: {e}"))),
            },
            Ok(None) => None,
            Err(why) => return Ok(ToolOutput::error(why)),
        };

        // note: read rather than reached for. `as_u64().unwrap_or(0)` on a quoted argument such as
        // `"context": "3"` quietly does something else and says it did what was asked. For
        // `files_only` that is the expensive answer arriving with nothing to explain it. See
        // `tools::whole`
        let wanted = match whole(args, "context", 0) {
            Ok(lines) => lines,
            Err(why) => return Ok(ToolOutput::error(why)),
        };
        let context = wanted.min(CONTEXT) as usize;
        let files_only = match truth(args, "files_only") {
            Ok(only) => only,
            Err(why) => return Ok(ToolOutput::error(why)),
        };
        let barred = self.0.barred();
        let reach = self.0.reach.clone();
        let workdir = under(&reach.workdir);
        let sink = output.clone();

        // note: the walk is blocking and `ignore` has no async form, so it goes on a thread that
        // may block. A blocking task cannot be aborted, so the loop asks the sink whether somebody
        // has pressed escape rather than relying on being cancelled; a search of a large tree that
        // nobody could stop would be worse than the shell
        let found = tokio::task::spawn_blocking(move || {
            let mut searcher = SearcherBuilder::new()
                .binary_detection(BinaryDetection::quit(b'\x00'))
                .line_number(true)
                .before_context(context)
                .after_context(context)
                .build();

            let mut found = Found {
                lines: Vec::new(),
                matches: 0,
                files: 0,
                searched: 0,
                skipped: Skipped::default(),
                by_file: Vec::new(),
                full: false,
                stopped: false,
            };

            let (stopped, skipped) =
                walked(&root, &reach, &workdir, &barred, &sink, |seen, skipped| {
                    let Seen { path, opening } = seen;
                    if only.as_ref().is_some_and(|only| !only.is_match(&path)) {
                        return ControlFlow::Continue(());
                    }

                    let mut lines = Lines {
                        named: path,
                        room: (!files_only).then(|| MATCHES - found.matches),
                        ..Lines::default()
                    };
                    let searched = reach
                        .open(&opening, Access::Reading)
                        .and_then(|file| searcher.search_file(&matcher, &file, &mut lines));
                    if searched.is_err() {
                        skipped.unreadable += 1;
                        return ControlFlow::Continue(());
                    }
                    if lines.binary {
                        skipped.binary += 1;
                        return ControlFlow::Continue(());
                    }
                    // counted here rather than before the search, so the two numbers in the answer
                    // add up: a file that would not open or turned out to be binary is one of the
                    // skipped, and not also one of the files read through
                    found.searched += 1;
                    if lines.matched == 0 {
                        return ControlFlow::Continue(());
                    }

                    // every line reaches the screen as it is found, so a search of a large tree is
                    // visible while it runs rather than at the end
                    match files_only {
                        true => sink.push(format!("{}: {}\n", lines.named, lines.matched)),
                        false => {
                            for line in &lines.kept {
                                sink.push(format!("{line}\n"));
                            }
                        }
                    }
                    found.matches += lines.matched;
                    found.files += 1;
                    found.by_file.push((lines.named, lines.matched));
                    if !files_only {
                        found.lines.extend(lines.kept);
                    }

                    // the cap is on whichever thing the answer is made of: lines of one file after
                    // another, or one line per file
                    let full = match files_only {
                        true => found.files >= PATHS,
                        false => found.matches >= MATCHES,
                    };
                    if full {
                        found.full = true;
                        return ControlFlow::Break(());
                    }

                    ControlFlow::Continue(())
                });
            found.stopped = stopped;
            found.skipped = skipped;

            // note: sorts by match count, then by path; this is the one place not in walk order.
            // `files_only` asks where the thing lives, so a file with many matches answers it more
            // often than a file with one. The path breaks ties, so the same tree gets the same
            // answer twice
            found
                .by_file
                .sort_by(|(a, count), (b, than)| than.cmp(count).then_with(|| a.cmp(b)));
            if files_only {
                found.lines = found.by_file.iter().map(as_a_count).collect();
            }

            found
        })
        .await?;

        let answer = report(&found, &pattern, &asked, files_only, wanted);
        // note: a lines answer that will not fit is answered as the files those lines were in, not
        // as the first however-many-thousand bytes. Both are less than was found; one is true of
        // the whole tree, the other true of whatever the walk reached before the room ran out,
        // which can be one directory that never gets as far as the file the question was about. The
        // tool's advice for a capped answer - ask for `files_only` - is the same move, so taking it
        // rather than printing it saves a round trip and the lines nobody asked for.
        //
        // note: what is lost is that the lines are not excluded beside the shortened copy, as an
        // output limit's truncation leaves them. They were never handed over: a tool deciding what
        // its answer is differs from the kernel shortening one it was given. This tool has always
        // decided: it stops at a hundred matches and never mentions the hundred and first.
        let over = self
            .0
            .limits
            .of(&nachalnik::Capability::fs("read").to_string())
            .is_some_and(|limit| answer.len() > limit);
        let answer = match over && !files_only && !found.by_file.is_empty() {
            true => instead(&found, &pattern, &asked, answer.len()),
            false => answer,
        };

        Ok(ToolOutput::new(answer))
    }
}

/// One file and how often it matched, as `files_only` reads it back.
fn as_a_count((path, count): &(String, usize)) -> String {
    format!("{path}: {count}")
}

/// The answer when a lines search would not fit: where they were.
///
/// note: it says what happened to the lines and what to do to see some of them, because a model
/// handed a list of files where it asked for lines will otherwise ask the same question again. The
/// two ways out are narrow the pattern or name one file; naming them here stops the retry.
fn instead(found: &Found, pattern: &str, path: &str, bytes: usize) -> String {
    let head = format!(
        "{} match(es) in {} file(s) for `{pattern}` in {path}{} · the lines came to {bytes} \
         bytes, which is more than this answers with, so here is where they are. Narrow the \
         pattern or name one of these files to read them",
        found.matches,
        found.files,
        // the same caveat as a capped lines answer: the walk stopped when the room ran out, so
        // these are the files it reached, not every file that matches
        match found.full {
            true => ", which is as many as this searches for, so there may be more",
            false => "",
        },
    );

    said(
        head,
        [found.skipped.line()],
        &found.by_file.iter().map(as_a_count).collect::<Vec<_>>(),
    )
}

/// What a search says about itself, above the lines it found.
///
/// note: above them because an output limit cuts from the end - the same reason `shell` puts its
/// exit line first. A summary under a hundred matches is the first thing a limit takes, and what it
/// leaves is a list of lines with nothing saying how many more there were.
fn report(found: &Found, pattern: &str, path: &str, files_only: bool, wanted: u64) -> String {
    let files = format!("{} file(s) searched", found.searched);
    // what ran out and what to do about it, both named as the thing the caller asked for: a search
    // answering with lines fills up with lines, and one answering with files fills up with files.
    //
    // note: `files_only` is the way out of a lines answer, not of a `files_only` answer, because it
    // answers the situation rather than working around it. A capped lines answer fills from the
    // start of the alphabet and can end before the file the question was about; file names see the
    // whole tree for a fraction of the tokens. An answer that is already file names has said where
    // they are, so advising it spends a turn to get the same lines back
    let (full, advice) = match files_only {
        true => (
            "that is as many file(s) as this answers with",
            "narrow the pattern, give a path, or pass a `glob`",
        ),
        false => (
            "that is as many as this answers with",
            "ask for `files_only` to see where they are, or narrow the pattern, give a path, or \
             pass a `glob`",
        ),
    };
    let head = match (found.stopped, found.matches) {
        (true, 0) => format!("stopped before it found anything · {files} so far"),
        (true, n) => format!("stopped before it finished · {n} match(es) so far, {files}"),
        (false, 0) => format!("no matches for `{pattern}` in {path} · {files}"),
        // note: "there may be more" rather than "there are more", which is the difference between
        // a true sentence and one that is usually true: the room can run out on the last match in
        // the tree. What the model is told is the fact it can act on - that the search stopped
        // early - and nothing beyond it
        (false, n) if found.full => format!(
            "{} · {full}, so there may be more: {advice}",
            counted(n, found.files, files_only)
        ),
        (false, n) => format!("{} · {files}", counted(n, found.files, files_only)),
    };

    // the `context` clamp concerns the lines an answer carries; a `files_only` answer carries none,
    // so `room` is `None`, neither `Lines::keep` nor `Lines::context` is ever called, and nothing
    // was clamped whatever the argument said
    let clamped = (!files_only && wanted > CONTEXT).then(|| {
        format!("context: {CONTEXT} lines either side is the most this answers with, and you asked for {wanted}")
    });

    said(head, [found.skipped.line(), clamped], &found.lines)
}

/// What a search found, counted the way the caller asked for it.
fn counted(matches: usize, files: usize, files_only: bool) -> String {
    match files_only {
        true => format!("{files} file(s) match, {matches} match(es) in all"),
        false => format!("{matches} match(es) in {files} file(s)"),
    }
}

/// A header, the notes, and the lines, with empty parts omitted.
///
/// note: one function for both tools because an empty list joined onto the header leaves a trailing
/// newline of one byte, the difference between answers a test can compare and ones it cannot.
fn said<const N: usize>(head: String, notes: [Option<String>; N], lines: &[String]) -> String {
    std::iter::once(Some(head))
        .chain(notes)
        .chain(std::iter::once(
            (!lines.is_empty()).then(|| lines.join("\n")),
        ))
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Lists the files whose path matches a glob.
pub(super) struct Glob(pub(super) Looking);

impl Glob {
    pub(super) async fn invoke(
        &self,
        args: &Value,
        output: OutputSink,
    ) -> Result<ToolOutput, BoxError> {
        let pattern = arg(args, "pattern")?.to_owned();
        let (asked, root) = match self.0.root(args, "listed", "pattern").await {
            Ok(both) => both,
            Err(refusal) => return Ok(ToolOutput::error(refusal)),
        };
        let matching = match GlobBuilder::new(&pattern).build() {
            Ok(built) => built.compile_matcher(),
            Err(e) => return Ok(ToolOutput::error(format!("`{pattern}` is not a glob: {e}"))),
        };

        let barred = self.0.barred();
        let reach = self.0.reach.clone();
        let workdir = under(&reach.workdir);
        let sink = output.clone();

        let (paths, more, skipped, stopped) = tokio::task::spawn_blocking(move || {
            let mut paths: Vec<String> = Vec::new();
            let mut more = false;

            let (stopped, skipped) = walked(&root, &reach, &workdir, &barred, &sink, |seen, _| {
                let path = seen.path;
                if !matching.is_match(&path) {
                    return ControlFlow::Continue(());
                }

                // note: one past the cap and no further. An exact count means walking the
                // rest of the tree, most of the call on a large tree. The model only narrows on
                // "there are more", whatever the number
                if paths.len() == PATHS {
                    more = true;
                    return ControlFlow::Break(());
                }
                sink.push(format!("{path}\n"));
                paths.push(path);

                ControlFlow::Continue(())
            });

            (paths, more, skipped, stopped)
        })
        .await?;

        let head = match (stopped, paths.len()) {
            (true, n) => format!("stopped before it finished · {n} path(s) so far"),
            (false, 0) => format!("nothing matches `{pattern}` under {asked}"),
            (false, n) if more => format!(
                "{n} path(s), which is as many as this lists, and there are more: narrow the \
                 `pattern` or give a `path`"
            ),
            (false, n) => format!("{n} path(s)"),
        };
        Ok(ToolOutput::new(said(
            head,
            [skipped.line()],
            &listed(&paths),
        )))
    }
}

/// Paths in the shape `ls -R` prints them: each directory's path and a `:`, the names in it one to
/// a line, and a blank line before the next directory; `.` is the working directory.
///
/// note: `ls -R`'s shape, not one of this program's own, because a model has read it a great deal
/// and the tool's description explains it in a sentence. Every directory is written once rather
/// than on every line: a `glob` usually matches most of a tree, and the prefixes were most of its
/// tokens. The cost is a model now and then reading a bare name as a path, one failed call it
/// recovers from, cheaper than paying for the prefixes on every answer.
///
/// note: directories are in the order `ls -R` walks them, a directory before those under it, which
/// is the order `Path` compares in; names are in the order the walk found them, by name. Only what
/// matched is listed, so a directory's subdirectories are not among its names as they are in
/// `ls -R`.
fn listed(paths: &[String]) -> Vec<String> {
    let mut directories: std::collections::BTreeMap<&Path, Vec<&str>> = Default::default();
    for path in paths {
        let (directory, name) = match path.rsplit_once('/') {
            // a path starting with `/`, whose directory is the root
            Some(("", name)) => (Path::new("/"), name),
            Some((directory, name)) => (Path::new(directory), name),
            None => (Path::new("."), path.as_str()),
        };
        directories.entry(directory).or_default().push(name);
    }

    let mut lines = Vec::new();
    for (directory, names) in directories {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{}:", directory.display()));
        lines.extend(names.into_iter().map(str::to_owned));
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line too wide for the answer is cut where it says it is cut.
    ///
    /// note: counted over characters rather than bytes, so a cut never lands inside one. The third
    /// case is a line of two-byte characters, where a byte count and a character count put the cut
    /// in different places.
    #[test]
    fn a_long_line_is_cut_and_says_so() {
        assert_eq!(cut("short", 10), "short");
        assert_eq!(cut("0123456789abc", 10), "0123456789…");
        assert_eq!(cut(&"ł".repeat(12), 10), format!("{}…", "ł".repeat(10)));
    }

    /// A name is written as the walk found it, relative to the working directory, and a file whose
    /// name holds a backslash keeps it.
    #[test]
    fn a_named_path_is_relative_and_keeps_its_own_characters() {
        let root = PathBuf::from("w");
        assert_eq!(relative(&root.join("src").join("a.rs"), &root), "src/a.rs");
        assert_eq!(relative(&root.join(r"a\b.rs"), &root), r"a\b.rs");
    }

    /// Nothing skipped says nothing.
    #[test]
    fn the_skipped_line_is_only_there_when_something_was() {
        assert_eq!(Skipped::default().line(), None);
        assert_eq!(
            Skipped {
                asked: 2,
                binary: 1,
                ..Skipped::default()
            }
            .line()
            .as_deref(),
            Some(
                "skipped: 2 file(s) a path rule says to ask about, 1 binary file(s) - one holding \
                 a NUL, where the search stops"
            )
        );
        assert_eq!(
            Skipped {
                refused: 1,
                elsewhere: 2,
                ..Skipped::default()
            }
            .line()
            .as_deref(),
            Some(
                "skipped: 1 file(s) a path rule refuses, 2 path(s) that are not files - a pipe, \
                 a socket, a device"
            )
        );
    }
}
