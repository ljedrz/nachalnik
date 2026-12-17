//! What `fs` may reach: the boundary the shell's ruleset draws, held by this program's own code
//! for the tools the kernel cannot confine.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use nachalnik::{Capability, Verdict};

use crate::tools::{Careful, barred, path_matches};

use super::{resolve, writes};

/// Where the tools may work, for the ones the kernel cannot confine.
///
/// note: Landlock confines a *process*, and `fs` is not one - its `read`, `write`, `edit`, `grep`
/// and `glob` run on the terminal's own threads (the last two on a thread that may block, which is
/// still this process), and a ruleset applied there would confine the terminal. So they are held to
/// the same boundary by the only thing that can hold them to it, which is their own code. That is
/// weaker in kind: it is this program refusing rather than the kernel refusing, and a bug here is a
/// way out where a bug in the ruleset is not. It is still the difference between an `fs` that will
/// hand a model `~/.ssh/id_rsa` and one that will not.
///
/// note: the roots are used only while no link stands on the way to them, so they are given
/// resolved, as `Setup::wire` gives them. A root inside a directory a command may write can be
/// renamed and a link left at its name; resolved again on each call, it would reach wherever the
/// link pointed. The confined child holds the shell to the same rule.
#[derive(Debug, Clone)]
pub struct Reach {
    /// The directory the tools may work in.
    pub workdir: PathBuf,
    /// Paths outside the working directory the user opened up, read-write.
    pub writable: Vec<PathBuf>,
    /// Paths outside the working directory the user opened up for reading only.
    pub readable: Vec<PathBuf>,
    /// The paths `shell` reads and these tools do not: `shell-read`. Nothing here reaches them;
    /// they are what a refusal sends the model to `shell` for.
    pub shell_readable: Vec<PathBuf>,
    /// Whether to hold them to it at all; `--no-sandbox` turns this off.
    pub confined: bool,
}

/// What a tool is about to do with a path, which decides whether a read-only path is in reach for
/// it.
///
/// note: an argument rather than two methods, so every call site says which it is. The distinction
/// exists only because of `--sandbox-read`; a default would let `write` quietly go somewhere only
/// `read` was meant to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Opening it and no more.
    Reading,
    /// Creating, changing or replacing it.
    Writing,
}

/// Whether a refusal from `fs` may send a model to `shell`: it is offered, and may run; see
/// [`Careful::reachable`].
fn runs(policy: &Careful) -> bool {
    policy.reachable(&Capability::exec("run"))
}

impl Reach {
    /// Everywhere it reaches and what may be done there, in the order the rules are consulted.
    ///
    /// note: a refusal that names only the working directory and calls it as far as this session
    /// reaches stops being true as soon as anybody passes `--sandbox-write` or `--sandbox-read`. A
    /// refusal that under-reports the reach is worse than a vague one: the model reads it as the
    /// whole boundary and never goes near the path somebody opened up for exactly this, and nothing
    /// in front of it says otherwise. [`Shell`](crate::tools::Shell) names them in its description
    /// for the same reason.
    ///
    /// note: the spelling is [`Sandbox`](super::Sandbox)'s, down to the `read-write` after each path, because the
    /// two say the same thing about the same session and a reader should not have to notice which
    /// is talking.
    ///
    /// note: it is spelled under what the policy makes of writing, as `Sandbox::of` is. A refusal
    /// of `fs:write` makes every path here read-only for `shell`; a refusal that still called them
    /// read-write would be two rules for one session.
    fn range(&self, writing: bool) -> String {
        let written = match writing {
            true => "read-write",
            false => "read-only",
        };
        std::iter::once(&self.workdir)
            .chain(self.writable.iter())
            .map(|path| format!("{} {written}", path.display()))
            .chain(
                self.readable
                    .iter()
                    .map(|path| format!("{} read-only", path.display())),
            )
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The longest end of `path` that is in the working directory: what a model that guessed at the
    /// working directory's own name meant.
    ///
    /// note: a model told only that the path is outside the reach guesses again under the same
    /// root, and is refused the same way each time.
    ///
    /// note: whether anything is at `path` is never looked at, so a refused path is answered the
    /// same whether or not it exists. Only what a walk of the working directory would show is
    /// offered: an end reached through no link and barred by no path rule.
    fn meant_here(&self, path: &Path, barred: &[(String, Verdict)]) -> Option<PathBuf> {
        if !path.is_absolute() {
            return None;
        }
        let workdir = self.unlinked(&self.workdir)?;
        let parts: Vec<_> = path
            .components()
            .filter_map(|part| match part {
                std::path::Component::Normal(part) => Some(part),
                _ => None,
            })
            .collect();

        (1..parts.len())
            .map(|skip| parts[skip..].iter().collect::<PathBuf>())
            .find(|tail| {
                let here = workdir.join(tail);
                here.canonicalize().is_ok_and(|resolved| resolved == here)
                    && !barred
                        .iter()
                        .any(|(rule, _)| path_matches(rule, &tail.to_string_lossy()))
            })
    }

    /// Everywhere it may change something, which is what a refused write needs to hear.
    fn writable(&self) -> String {
        std::iter::once(&self.workdir)
            .chain(self.writable.iter())
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Returns the path to use, or what to tell the model instead.
    ///
    /// note: the path is resolved before it is compared, so `../` and a symlink out are the same
    /// question as a plain absolute path. A path that does not exist yet, which is most of what
    /// `write` is handed, is resolved through its parent, because a file cannot be created outside
    /// a directory it is not in.
    ///
    /// note: a leading `~` is refused with a sentence rather than expanded, and it is refused
    /// *before* the unconfined early return. These tools run in process with no shell in front of
    /// them, so nothing expands it, and expanding it here would mean `--no-sandbox` handing over
    /// `$HOME/.ssh/id_rsa` for real on a path the model wrote. Not expanding it is the safe
    /// default. Saying nothing is not: `~/.gitconfig` then joins onto the working directory as a
    /// directory literally called `~` and comes back `No such file or directory`. That is the
    /// `access(2)` trap in a second form, an error indistinguishable from the file being absent,
    /// which a model believes: it concludes the home directory is empty rather than that its path
    /// was taken at its word, and nothing in front of it says otherwise.
    ///
    /// note: the sentence says the same path will be refused again, because a refusal that does not
    /// close the retry invites a retry and the same path comes straight back. It names no path but
    /// the one it was handed; the `./~` spelling is in `PATH_ARG`, whose note says why.
    pub fn allows(&self, path: &str, doing: Access) -> Result<PathBuf, String> {
        self.judged(path, doing, true, true, None)
    }

    /// [`Reach::allows`], but a refusal says what `policy` decides about writing.
    ///
    /// note: the allowed set is the same either way. `policy` refuses a write before this is
    /// called; this only names the reach in the refusal.
    pub(crate) fn allows_under(
        &self,
        path: &str,
        doing: Access,
        policy: &Careful,
    ) -> Result<PathBuf, String> {
        let barred = barred(policy);
        self.judged(path, doing, writes(policy), runs(policy), Some(&barred))
    }

    fn judged(
        &self,
        path: &str,
        doing: Access,
        writing: bool,
        shell: bool,
        barred: Option<&[(String, Verdict)]>,
    ) -> Result<PathBuf, String> {
        // `starts_with` matches the whole string, not a path component. `notes.txt~` is a real file
        // and `./~` is a shell's way to name a literal `~`, so both pass untouched and the message
        // says so
        if path.starts_with('~') {
            return Err(format!(
                "{path}: `~` is not expanded here, and this path will be refused again exactly as \
                 it stands. `fs` does not go through a shell, so `~` was read as a directory of \
                 that name rather than as a home directory. Say the path in full, or relative to \
                 {}.",
                self.workdir.display()
            ));
        }

        let path = PathBuf::from(path);
        let absolute = match path.is_absolute() {
            true => path.clone(),
            false => self.workdir.join(&path),
        };
        let Some(mut resolved) = resolve(&absolute) else {
            return Err(format!(
                "{}: a chain of links too long to follow to its end, so where it leads cannot be \
                 checked",
                path.display()
            ));
        };
        // note: resolved even where nothing is held to the reach, because the path rules still
        // are, and a link is refused for leading past one by comparing where it leads with the
        // name it was asked for by. Handed back as it came, the two are the same name
        if !self.confined {
            return Ok(resolved);
        }
        // note: `resolve` leaves a path it cannot resolve as it was. A `..` after a missing
        // directory is one of those: `nope/../../../etc/passwd` came back with its `..`s still in
        // it, and comparing components found the working directory at the front. Where such a path
        // ends up depends on a directory that does not exist yet, so it is refused rather than
        // checked.
        //
        // note: refused as outside the reach where it would land outside, as a path through a
        // directory that is there and lands in the same place is. Said apart, the two refusals
        // would tell whether a directory outside the reach exists
        if resolved
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            let landed = lexical(&resolved);
            if !self.within(&landed, doing) {
                resolved = landed;
            } else {
                return Err(format!(
                    "{}: goes up with `..` out of a directory that is not there, so where it ends \
                     up cannot be checked; say the path without the `..`",
                    path.display()
                ));
            }
        }

        let readable = matches!(doing, Access::Reading);
        let shell_read = (readable && shell)
            .then(|| {
                // compared resolved, since they are held as written: `/bin` is a link on most
                // systems, and a path through it resolves to `/usr/bin`
                self.shell_readable
                    .iter()
                    .find(|root| resolve(root).is_some_and(|root| resolved.starts_with(root)))
            })
            .flatten();
        match self.within(&resolved, doing) {
            true => Ok(resolved),
            // note: written for the model, which reads it. The model cannot restart this program or
            // pass it a flag, so telling it to is worse than telling it nothing. It can work inside
            // the directory, or say what it needs and why. note: a path opened for reading and
            // asked for in writing gets its own answer. Telling a model that `~/.rustup` is outside
            // what this session reaches, when it has just read a file there, is a contradiction it
            // cannot use. The useful fact - that this one is read-only - is one this code knows
            false
                if !readable
                    && self
                        .readable
                        .iter()
                        .filter_map(|allowed| self.unlinked(allowed))
                        .any(|allowed| resolved.starts_with(allowed)) =>
            {
                // under a refused `fs:write` there is nowhere to send the model instead, and naming
                // the working directory as writable would contradict every other refusal it reads
                Err(match writing {
                    true => format!(
                        "{}: opened for reading only, so it cannot be changed. This session may \
                         write in {} - write there instead, or ask for this path to be opened up \
                         for writing and say what you need it for.",
                        path.display(),
                        self.writable()
                    ),
                    false => format!(
                        "{}: opened for reading only, so it cannot be changed, and writing is \
                         refused in this session. Ask for this path to be opened up for writing \
                         and say what you need it for.",
                        path.display()
                    ),
                })
            }
            // note: the `shell-read` paths are in the shell's reach, read-only, and not in this
            // reach. A model sent to ask for one to be opened asks for a file it could already
            // `cat`; told where it can be read, it reads it there
            false if shell_read.is_some() => {
                let root = shell_read.expect("the guard found one");
                Err(format!(
                    "{}: under {}, which `shell` reads and `fs` does not - `fs` reaches {} - so \
                     this path will be refused here again as it stands. Read it through `shell` \
                     instead.",
                    path.display(),
                    root.display(),
                    self.range(writing)
                ))
            }
            false => Err(format!(
                "{}: outside what this session reaches, which is {}. Work where it does, or ask \
                 for this path to be opened up and say what you need it for.{}",
                path.display(),
                self.range(writing),
                barred
                    .and_then(|barred| self.meant_here(&path, barred))
                    .map(|tail| format!(
                        " `{0}` is in the working directory; if that is what you meant, name it \
                         as `{0}`.",
                        tail.display()
                    ))
                    .unwrap_or_default()
            )),
        }
    }
}

impl Reach {
    /// Opens a path [`Reach::allows`] answered for, beneath the directory it was allowed under, for
    /// reading or for writing from the start.
    ///
    /// note: `allows` resolves and checks a path, and the open comes after. A part of the path
    /// swapped for a link in between would be followed wherever the link pointed. On Linux this
    /// opens with `openat2` and `RESOLVE_BENEATH` from the directory the path was allowed under,
    /// and the kernel will not let the open leave that directory whatever is on disk by then, so a
    /// swap is refused rather than followed. On a kernel without `openat2` it is an ordinary open
    /// and the window is the one SECURITY.md describes.
    ///
    /// note: `path` is what `allows` returned, so it is resolved. A link met on the way was not
    /// there when the path was checked, and refusing it refuses nothing that was allowed.
    ///
    /// note: only a regular file. A pipe blocks an open until somebody writes to it, which nobody
    /// will, and an interrupt does not reach an open - so `mkfifo p` and `fs read p` could not be
    /// stopped. The path is checked first; the open does not block either, whatever is there by
    /// then, and what it opened is checked again before anything reads it.
    pub fn open(&self, path: &Path, doing: Access) -> std::io::Result<std::fs::File> {
        self.opened(path, doing, None)
    }

    /// [`Reach::open`], for a tool whose refusal of what is not a file may name where else to go -
    /// as far as `policy` says the model could go there.
    pub(crate) fn open_for(
        &self,
        path: &Path,
        doing: Access,
        policy: &Careful,
    ) -> std::io::Result<std::fs::File> {
        self.opened(path, doing, Some(policy))
    }

    fn opened(
        &self,
        path: &Path,
        doing: Access,
        policy: Option<&Careful>,
    ) -> std::io::Result<std::fs::File> {
        if std::fs::metadata(path).is_ok_and(|meta| !meta.is_file()) {
            return Err(irregular(doing, policy));
        }

        let mut options = std::fs::OpenOptions::new();
        match doing {
            Access::Reading => options.read(true),
            Access::Writing => options.write(true).create(true).truncate(true),
        };
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            rustix::fs::OFlags::NONBLOCK.bits() as i32,
        );
        let opened = match self.confined {
            false => options.open(path)?,
            true => match beneath(&self.root(path, doing)?, path, doing) {
                Some(opened) => opened?,
                None => options.open(path)?,
            },
        };

        match opened.metadata()?.is_file() {
            true => Ok(opened),
            false => Err(irregular(doing, policy)),
        }
    }

    /// Replaces the whole of a file [`Reach::allows`] answered for with `content`, creating it if
    /// it is not there.
    ///
    /// note: writes to a new file beside it and renames it over the original, so a full disk or a
    /// kill halfway leaves the file as it was, not shorter than either version. The new file and
    /// rename go through the directory as opened, beneath where it was allowed, for the reason
    /// [`Reach::open`] gives.
    ///
    /// note: a rename puts a different file at the path, so it writes in place instead when another
    /// hard link shares the file (the link would keep the old contents); when the new file would
    /// not carry the old owner and group, which only root could set; when the owner made it
    /// read-only, so open refuses it as it always did rather than a rename stepping round the
    /// refusal; when the directory will not take a new file or its name is too long for the
    /// temporary's suffix; when what is there is not a regular file; and when the file was allowed
    /// on its own (`--sandbox-write notes.txt`), since the directory was never given and a new file
    /// made there would be one a kill in the middle leaves outside the reach. Permission bits are
    /// copied across. Extended attributes are not.
    pub fn replace(&self, path: &Path, content: &[u8]) -> std::io::Result<()> {
        let was = std::fs::symlink_metadata(path).ok();
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return self.overwrite(path, content);
        };
        // note: the root is this file whether or not it is there yet. Asked whether the root is a
        // file, one not made yet is not, and the write went on to make a new file in a directory
        // the root was taken for
        if self.confined {
            let root = self.root(path, Access::Writing)?;
            if root.is_file() || root == path {
                return self.overwrite(path, content);
            }
        }
        if was
            .as_ref()
            .is_some_and(|was| !was.is_file() || linked(was) || protected(was))
        {
            return self.overwrite(path, content);
        }

        let beside = self.beside(dir, path)?;
        let (temporary, mut file) = match beside.create(name) {
            Ok(created) => created,
            // a name too long to carry the temporary's suffix is still one a file can have
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::InvalidFilename
                ) =>
            {
                return self.overwrite(path, content);
            }
            Err(e) => return Err(e),
        };
        let renamed = (|| {
            if let Some(was) = &was {
                if !owned_alike(was, &file.metadata()?) {
                    return Ok(false);
                }
                file.set_permissions(was.permissions())?;
            }
            std::io::Write::write_all(&mut file, content)?;
            file.sync_all()?;
            beside.rename(&temporary, name)?;
            Ok(true)
        })();

        match renamed {
            Ok(true) => Ok(()),
            Ok(false) => {
                beside.remove(&temporary);
                self.overwrite(path, content)
            }
            Err(e) => {
                beside.remove(&temporary);
                Err(e)
            }
        }
    }

    /// Writes over a file where it is, which is what [`Reach::replace`] does when a rename would
    /// change more than the contents.
    fn overwrite(&self, path: &Path, content: &[u8]) -> std::io::Result<()> {
        let mut file = self.open(path, Access::Writing)?;
        std::io::Write::write_all(&mut file, content)?;
        std::io::Write::flush(&mut file)
    }

    /// Makes the directories a file [`Reach::allows`] answered for is to go in, where they are not
    /// there.
    ///
    /// note: inside the reach and nowhere else, so it is `fs:write`'s and not a wider right: a
    /// directory made to hold a file the session may write is no more than the file. The part of
    /// the path that is there was resolved when allowed; what is left is names not there yet. Each
    /// is made from the directory before it, held open beneath where the path was allowed, and
    /// opened again refusing any link, so a link swapped in between is refused rather than
    /// followed, as [`Reach::open`] refuses it. On a kernel that will not open beneath a directory
    /// it is `create_dir_all`, with the window SECURITY.md describes.
    ///
    /// note: only where the directory is not there. A directory that is there but cannot be
    /// searched is left for the write to be refused by, with the kernel's own reason.
    pub fn make_parents(&self, path: &Path) -> std::io::Result<()> {
        let Some(dir) = path.parent() else {
            return Ok(());
        };
        match std::fs::metadata(dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Ok(()),
        }
        if !self.confined {
            return std::fs::create_dir_all(dir);
        }

        let root = self.root(path, Access::Writing)?;
        let Ok(missing) = dir.strip_prefix(&root) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "outside what this session reaches",
            ));
        };
        made_beneath(&root, missing).unwrap_or_else(|| std::fs::create_dir_all(dir))
    }

    /// The directory `path` is replaced in, opened beneath where it was allowed when that can be
    /// done.
    fn beside(&self, dir: &Path, path: &Path) -> std::io::Result<Beside> {
        let named = Beside::Named(dir.to_path_buf());
        if !self.confined {
            return Ok(named);
        }

        match directory_beneath(&self.root(path, Access::Writing)?, dir) {
            Some(held) => held,
            None => Ok(named),
        }
    }

    /// The directories `doing` may happen beneath: the working directory and what
    /// `--sandbox-write` opened, and for reading what `--sandbox-read` opened as well.
    fn roots(&self, doing: Access) -> impl Iterator<Item = &PathBuf> {
        let readable = matches!(doing, Access::Reading);
        std::iter::once(&self.workdir)
            .chain(self.writable.iter())
            .chain(self.readable.iter().filter(move |_| readable))
    }

    /// Whether `resolved` is beneath a directory `doing` may happen in.
    ///
    /// note: asked of [`Reach::root`], so that what a call is judged by and where it is then
    /// opened from are one test and cannot disagree.
    fn within(&self, resolved: &Path, doing: Access) -> bool {
        self.root(resolved, doing).is_ok()
    }

    /// The allowed directory `path` is under, as `open` and `replace` start from it.
    fn root(&self, path: &Path, doing: Access) -> std::io::Result<PathBuf> {
        self.roots(doing)
            .filter_map(|allowed| self.unlinked(allowed))
            .find(|allowed| path.starts_with(allowed))
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "outside what this session reaches",
                )
            })
    }

    /// A root as it is used: the path to it, absolute, where no link stands on the way to it;
    /// `None` where one does. A root not made yet is judged by the part of it that is there.
    ///
    /// note: compared with its resolution rather than opened, because a root is asked about on
    /// every call and opened only by the call that goes ahead. The open refuses a link put there
    /// in between; see `opened_beneath`.
    pub(crate) fn unlinked(&self, root: &Path) -> Option<PathBuf> {
        let absolute = lexical(&self.workdir.join(root));
        resolve(&absolute).filter(|resolved| *resolved == absolute)
    }
}

/// What opening something that is not a regular file comes to, as `doing` names it.
///
/// note: a directory is not one refusal however it was asked for. Read, it is a list of paths,
/// which is what `glob` answers; `shell` reads one meant to be read, a line in the middle of a log,
/// each named where `policy` says the model could use it, and not where there is no policy to ask.
/// Written, it is the only thing a `write` is never for, and its name is what a caller needs;
/// `shell`, which can make a directory, is no part of that answer.
fn irregular(doing: Access, policy: Option<&Careful>) -> std::io::Error {
    let reading = match doing {
        Access::Reading => policy
            .and_then(|policy| {
                policy.ways(&[
                    (
                        Capability::fs("read"),
                        "`glob` lists what a directory holds",
                    ),
                    (
                        Capability::exec("run"),
                        "`shell` can read one that is meant to be read",
                    ),
                ])
            })
            .map(|ways| format!("; {ways}"))
            .unwrap_or_default(),
        Access::Writing => {
            ", so nothing was written; `fs` writes files, not directories".to_owned()
        }
    };
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!(
            "not a regular file - a directory, a pipe or a device - so it was not opened{reading}"
        ),
    )
}

/// Where the file [`Reach::replace`] writes is made, and renamed from.
enum Beside {
    /// The directory, opened beneath what it was allowed under.
    Held(rustix::fd::OwnedFd),
    /// The directory by name, where the kernel will not open beneath one.
    Named(PathBuf),
}

impl Beside {
    /// Makes a file nobody else has, named after `name` so that one left behind says whose it was.
    fn create(&self, name: &std::ffi::OsStr) -> std::io::Result<(OsString, std::fs::File)> {
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        loop {
            let mut temporary = OsString::from(".");
            temporary.push(name);
            temporary.push(format!(
                ".{}.{}.kamchatka",
                std::process::id(),
                MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let created = match self {
                Self::Held(dir) => {
                    use rustix::fs::{Mode, OFlags};
                    rustix::fs::openat(
                        dir,
                        temporary.as_os_str(),
                        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
                        Mode::from_raw_mode(0o666),
                    )
                    .map(std::fs::File::from)
                    .map_err(std::io::Error::from)
                }
                Self::Named(dir) => std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(dir.join(&temporary)),
            };
            match created {
                Ok(file) => return Ok((temporary, file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    fn rename(&self, from: &std::ffi::OsStr, to: &std::ffi::OsStr) -> std::io::Result<()> {
        match self {
            Self::Held(dir) => Ok(rustix::fs::renameat(dir, from, dir, to)?),
            Self::Named(dir) => std::fs::rename(dir.join(from), dir.join(to)),
        }
    }

    /// Takes away a file `create` made; one that cannot be is left, and its name says what it is.
    fn remove(&self, name: &std::ffi::OsStr) {
        let _ = match self {
            Self::Held(dir) => rustix::fs::unlinkat(dir, name, rustix::fs::AtFlags::empty())
                .map_err(std::io::Error::from),
            Self::Named(dir) => std::fs::remove_file(dir.join(name)),
        };
    }
}

/// Whether another name shares this file, so that renaming over one would part them.
fn linked(was: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(was) > 1
}

/// Whether the file's owner has taken away their own right to write it.
fn protected(was: &std::fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&was.permissions()) & 0o200 == 0
}

/// Whether a new file has the owner and group of the one it would stand in for.
fn owned_alike(was: &std::fs::Metadata, new: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (was.uid(), was.gid()) == (new.uid(), new.gid())
}

/// Opens `path` without leaving `root`, or `None` where the kernel will not do that.
///
/// note: `None` for `ENOSYS`, a kernel older than 5.6, and for `EPERM`, which a container runtime's
/// seccomp filter answers for `openat2` when it does not know the call. The ordinary open that
/// follows gives the answer it would have given without this, and the real error where there is
/// one.
fn beneath(root: &Path, path: &Path, doing: Access) -> Option<std::io::Result<std::fs::File>> {
    use rustix::fs::{Mode, OFlags};

    // a mode only beside `CREATE`: `openat2` refuses it elsewhere, where `open` ignores it.
    // `NONBLOCK` so a pipe is opened and refused rather than waited on; see `Reach::open`
    let (flags, mode) = match doing {
        Access::Reading => (OFlags::RDONLY | OFlags::NONBLOCK, Mode::empty()),
        Access::Writing => (
            OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NONBLOCK,
            Mode::from_raw_mode(0o666),
        ),
    };
    opened_beneath(root, path, flags, mode).map(|opened| opened.map(std::fs::File::from))
}

/// Makes each directory of `missing` under `root` that is not there, one name at a time from the
/// one before, refusing a link anywhere on the way; `None` where the kernel will not open beneath a
/// directory, as for [`beneath`].
fn made_beneath(root: &Path, missing: &Path) -> Option<std::io::Result<()>> {
    use rustix::{
        fs::{Mode, OFlags, ResolveFlags},
        io::Errno,
    };

    let directory = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut held = match held_root(root, directory)? {
        Ok(held) => held,
        Err(e) => return Some(Err(e)),
    };
    for name in missing.components() {
        let std::path::Component::Normal(name) = name else {
            return Some(Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a directory to make is named by a part that is not a name",
            )));
        };
        match rustix::fs::mkdirat(&held, name, Mode::from_raw_mode(0o777)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Some(Err(e.into())),
        }
        held = match rustix::fs::openat2(
            &held,
            name,
            directory,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
        ) {
            Ok(next) => next,
            Err(Errno::NOSYS | Errno::PERM) => return None,
            Err(Errno::LOOP | Errno::XDEV) => {
                return Some(Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "a part of this path has become a link since it was checked, so no \
                     directory was made through it",
                )));
            }
            Err(e) => return Some(Err(e.into())),
        };
    }

    Some(Ok(()))
}

/// Opens the directory `dir` without leaving `root`, to make files in; `None` as for [`beneath`].
fn directory_beneath(root: &Path, dir: &Path) -> Option<std::io::Result<Beside>> {
    use rustix::fs::{Mode, OFlags};

    opened_beneath(root, dir, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())
        .map(|opened| opened.map(Beside::Held))
}

fn opened_beneath(
    root: &Path,
    path: &Path,
    flags: rustix::fs::OFlags,
    mode: rustix::fs::Mode,
) -> Option<std::io::Result<rustix::fd::OwnedFd>> {
    use rustix::{
        fs::{OFlags, ResolveFlags},
        io::Errno,
    };

    // a file allowed on its own - `--sandbox-read notes.txt` - has nothing beneath it to hold an
    // open to, and opening it as a directory refused a file `Reach::allows` had just allowed. The
    // directory it is in is held instead and its name is the one step taken from there: the
    // place a kernel without `openat2` opens it from as well. One not made yet is the same file:
    // the root is the very path, and it is not a directory
    let root = match root.is_file() || (root == path && !root.is_dir()) {
        true => root.parent().unwrap_or(root),
        false => root,
    };
    let dir = match held_root(root, OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC)? {
        Ok(dir) => dir,
        Err(e) => return Some(Err(e)),
    };
    let relative = match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative,
        _ => Path::new("."),
    };

    // note: and no links at all. `path` is resolved, so a link on it now was put there since it
    // was checked. `BENEATH` alone refuses only one that leaves the directory, and a relative link
    // to a directory of protected files beside it was followed
    match rustix::fs::openat2(
        &dir,
        relative,
        flags | OFlags::CLOEXEC,
        mode,
        ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
    ) {
        Ok(opened) => Some(Ok(opened)),
        Err(Errno::NOSYS | Errno::PERM) => None,
        Err(Errno::LOOP) => Some(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "a part of this path has become a link since it was checked, so it was not opened",
        ))),
        Err(Errno::XDEV) => Some(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "a part of this path has become a link out of what this session reaches since it \
             was checked, so it was not opened",
        ))),
        Err(e) => Some(Err(e.into())),
    }
}

/// Opens the directory everything beneath it is opened from, refusing a link anywhere on the way
/// to it; `None` where the kernel will not, as for [`beneath`].
///
/// note: the root was checked to have no link on the way to it before this was called. One put
/// there since would be followed by an ordinary open, and everything beneath it opened from
/// wherever it pointed.
fn held_root(
    root: &Path,
    flags: rustix::fs::OFlags,
) -> Option<std::io::Result<rustix::fd::OwnedFd>> {
    use rustix::{
        fs::{Mode, ResolveFlags},
        io::Errno,
    };

    match rustix::fs::openat2(
        rustix::fs::CWD,
        root,
        flags,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    ) {
        Ok(held) => Some(Ok(held)),
        Err(Errno::NOSYS | Errno::PERM) => None,
        Err(Errno::LOOP) => Some(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "a link now stands on the way to where this was allowed, so it was not opened",
        ))),
        Err(e) => Some(Err(e.into())),
    }
}

/// `path` with each `..` taking off the name before it, as though every directory it names were
/// there; for saying where a path that cannot be resolved would land, never for opening it.
pub(super) fn lexical(path: &Path) -> PathBuf {
    let mut landed = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                landed.pop();
            }
            other => landed.push(other),
        }
    }
    landed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of the test's own, empty.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kamchatka-reach-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    /// A root that has become a link is not opened through, whatever the path beneath it.
    ///
    /// note: `Reach::unlinked` refuses such a root when a call is judged, so through `Reach` this
    /// open is reached only by a root swapped in between the check and the open. Called directly,
    /// it is the open's own refusal that is held.
    #[test]
    fn a_root_that_is_a_link_is_not_opened_through() {
        let dir = scratch("linked-root");
        std::fs::create_dir_all(dir.join("real")).expect("a directory");
        std::fs::write(dir.join("real/note.txt"), "found").expect("a file");
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).expect("a link");

        let opened = beneath(
            &dir.join("link"),
            &dir.join("link/note.txt"),
            Access::Reading,
        );
        let _ = std::fs::remove_dir_all(&dir);
        match opened {
            // a kernel without `openat2`, where the ordinary open answers instead
            None => {}
            Some(opened) => assert!(opened.is_err(), "opened through the link"),
        }
    }

    /// A path that climbs out of its root with `..` is not opened, though no link is on the way.
    ///
    /// note: the paths a caller hands over are resolved, so they have no `..` in them; the open
    /// holds the line on its own all the same.
    #[test]
    fn a_path_climbing_out_of_its_root_is_not_opened() {
        let dir = scratch("climbing");
        std::fs::create_dir_all(dir.join("inner")).expect("a directory");
        std::fs::write(dir.join("secret.txt"), "not this").expect("a file");

        let opened = beneath(
            &dir.join("inner"),
            &dir.join("inner/../secret.txt"),
            Access::Reading,
        );
        let _ = std::fs::remove_dir_all(&dir);
        match opened {
            None => {}
            Some(opened) => assert!(opened.is_err(), "climbed out of the root"),
        }
    }
}
