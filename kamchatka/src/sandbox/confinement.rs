//! How much of a [`Sandbox`] the kernel takes, and the sandlock sandbox a command runs in: the
//! probes, the rules, the scratch directory a confined command writes into, and the mode this
//! program runs a command confined from the command line in. The notes at the top of
//! [the module](crate::sandbox) say why it is shaped this way.

use std::{
    ffi::OsString,
    fmt,
    os::fd::{AsRawFd as _, OwnedFd},
    path::{Path, PathBuf},
};

use sandlock_core::{
    Protection, ProtectionStatus, SandboxBuilder, StdioMode,
    policy_fn::{Permissions, PolicyFn, SyscallCategory, Verdict},
};

use super::{DEVICES, Network, SYSTEM, Sandbox, device, reach::lexical, resolve};

/// How much of a [`Sandbox`] the kernel agreed to.
///
/// note: a separate value, so that "not confined" is sayable. A sandbox that silently did nothing
/// on an old kernel would be a promise on the screen and nothing behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confinement {
    /// Every restriction asked for is in force.
    Full,
    /// The kernel understood some of it; what it did not understand is not restricted.
    Partial,
    /// The sandbox would not start - too old a kernel, Landlock not enabled at boot, or seccomp
    /// refused.
    Unavailable,
    /// Nobody asked for one: `--no-sandbox`, or a session nothing has probed for it.
    Off,
}

impl Confinement {
    /// Returns whether a command running under this is actually restricted.
    pub fn is_confined(self) -> bool {
        matches!(self, Self::Full | Self::Partial)
    }
}

impl fmt::Display for Confinement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "confined",
            Self::Partial => "partly confined",
            Self::Unavailable => "not confined (the sandbox would not start in this kernel)",
            Self::Off => "not confined (the sandbox is off)",
        })
    }
}

/// The Landlock ABI this kernel has; `0` where it has none.
fn abi() -> u32 {
    sandlock_core::landlock_abi_version().unwrap_or(0)
}

/// Whether this kernel refuses a confined command a connection to an abstract unix socket made
/// outside its confinement.
///
/// note: an abstract socket has no path for a filesystem rule to name, and a desktop listens on
/// them: the X server's `@/tmp/.X11-unix/X0` takes a connection from any process of the user's
/// with no cookie, and a connection to it can type into any window - the person's terminal
/// included. Landlock scopes it from ABI 6, which is Linux 6.12.
pub fn confines_abstract_sockets() -> bool {
    Protection::AbstractUnixSocketScope.min_abi() <= abi()
}

/// Whether this kernel can refuse a process a signal to anything outside its Landlock domain.
///
/// note: the scope is ABI 6, which is Linux 6.12.
pub fn confines_signals() -> bool {
    Protection::SignalScope.min_abi() <= abi()
}

/// What this kernel leaves out of a confined command's sandbox, in a sentence for the person; `None`
/// where it leaves out nothing this program asks it for.
///
/// note: said at startup rather than only on the permissions tab, because what is missing is the
/// kernel's age and the tab draws a sandbox that took as "confined" either way. Not worked around:
/// every gap here is closed by a kernel a year or more old.
pub fn weaker_here() -> Option<String> {
    weaker(Kernel {
        landlock: abi() > 0,
        abstract_sockets: confines_abstract_sockets(),
        signals: confines_signals(),
        scope_refused: SCOPE_REFUSED.load(std::sync::atomic::Ordering::Relaxed),
    })
}

/// What is said at startup about the sandbox: that it would not start, where it did not on a kernel
/// with Landlock, and otherwise what [`weaker_here`] says.
///
/// note: a sandbox that would not start leaves the shell unconfined, which matters more than any
/// part a partial one leaves out, and was said only on the permissions tab, which a headless run
/// never draws. A kernel with no Landlock is said by [`weaker_here`], in words about the kernel
/// rather than the probe's.
pub fn weaker_or_missing(confinement: Confinement, why: Option<&str>) -> Option<String> {
    match confinement {
        Confinement::Unavailable if abi() > 0 => Some(match why {
            Some(why) => format!(
                "the sandbox would not start here ({}), so shell commands run unconfined; only the \
                 file tools are held to the working directory and the paths opened for them",
                why.lines().next().unwrap_or(why)
            ),
            None => "the sandbox would not start here, so shell commands run unconfined; only the \
                     file tools are held to the working directory and the paths opened for them"
                .to_owned(),
        }),
        _ => weaker_here(),
    }
}

/// Whether [`scope_signals`] was refused by a kernel that has the scope.
static SCOPE_REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What a kernel's Landlock confines, of what [`weaker_here`] asks about.
#[derive(Clone, Copy)]
struct Kernel {
    landlock: bool,
    abstract_sockets: bool,
    signals: bool,
    /// Whether the kernel has the signal scope and refused to put this process in one.
    scope_refused: bool,
}

/// [`weaker_here`], from the kernel's answers.
fn weaker(kernel: Kernel) -> Option<String> {
    if !kernel.landlock {
        return Some(
            "this kernel has no Landlock, so shell commands run unconfined: the sandbox needs Linux \
             5.13 or later with Landlock enabled"
                .to_owned(),
        );
    }

    let open: Vec<&str> = [
        (
            kernel.abstract_sockets,
            "abstract unix sockets, the X server's among them (Linux 6.12)",
        ),
        (
            kernel.signals,
            "signals to your other processes (Linux 6.12)",
        ),
    ]
    .into_iter()
    .filter(|(confined, _)| !confined)
    .map(|(_, what)| what)
    .collect();

    let older = (!open.is_empty()).then(|| {
        format!(
            "this kernel's sandbox does not keep shell commands from {}; a newer kernel does",
            open.join("; ")
        )
    });
    // note: said apart from the list, since it is not the kernel's age: this kernel has the scope
    // and would not apply it, so every command may signal every process of yours, as on an older
    // one, and a newer kernel is not the answer
    let refused = (kernel.signals && kernel.scope_refused).then_some(
        "the kernel would not put this session where its shell commands cannot signal your other \
         processes, so they can",
    );
    match (older, refused) {
        (Some(older), Some(refused)) => Some(format!("{older}; and {refused}")),
        (older, refused) => older.or_else(|| refused.map(str::to_owned)),
    }
}

/// A ruleset builder with the protections both of this program's layers accept losing on a kernel
/// too old to enforce them: this process's own, in [`scope_signals`], and each command's, in
/// `Sandbox::sandlock`.
///
/// note: one list for both, so a protection sandlock comes to handle is accepted as missing in
/// one layer and not left to refuse to build in the other. What a layer adds or turns off for
/// itself it says after this.
fn degradable(builder: SandboxBuilder) -> SandboxBuilder {
    builder
        .allow_degraded(Protection::FsRefer)
        .allow_degraded(Protection::FsTruncate)
        .allow_degraded(Protection::NetTcp)
        .allow_degraded(Protection::FsIoctlDev)
}

/// Puts this process in a Landlock domain that refuses signals to anything outside it. Everything
/// started from here on - every command, and what a command leaves running - may signal this
/// process and what it started, and nothing else. Returns whether the kernel took it.
///
/// note: applied to this process rather than a command's sandbox, because the scope is checked per
/// layer. A command's own layer is its alone, and a scope there refuses it the jobs an earlier call
/// left running; stopping those jobs is how a background server is stopped. A layer all commands
/// inherit is the session's boundary instead. Without it, `kill -9 -1` from a command reached every
/// process the person has, this program among them. So each command's sandbox has the scope off;
/// see [`Sandbox::sandlock`].
///
/// note: before the runtime exists, since Landlock binds the calling thread and the threads it
/// starts afterwards - a command spawned from an earlier worker thread would be outside the layer -
/// and before anything is spawned, since this process may not signal what it started before it and
/// stops its MCP servers by signal. It costs `no_new_privs` on everything this process starts, so
/// the caller does not ask for it under `--no-sandbox`: a command there, or an MCP server anywhere,
/// gains no privileges through a set-user-ID program such as `sudo`.
///
/// note: a kernel without the scope - below Linux 6.12 - returns `false` and applies nothing,
/// instead of a ruleset that restricts nothing and still costs the privileges.
///
/// note: every filesystem right is granted beneath `/`, because sandlock handles every one the
/// kernel has, and a right handled and not granted is refused: `Refer` alone, left out, made every
/// rename and link between directories `EXDEV`, in every command and in this process, and a
/// compiler writes output in one directory and renames it into another. Granted everywhere, each
/// is the same right on both sides of any move; the kernel's other condition - that a file gains no
/// rights by moving - is for the command's own ruleset.
///
/// note: the abstract socket scope is off, since it would bind this process: a clipboard helper
/// reaches the X server through an abstract socket. Each command's sandbox has it on.
pub fn scope_signals() -> bool {
    if !confines_signals() {
        return false;
    }
    let layer = degradable(sandlock_core::Sandbox::builder())
        .fs_read("/")
        .fs_write("/")
        .disable(Protection::AbstractUnixSocketScope)
        .build();
    // note: Landlock binds a process only once it may gain no privileges; sandlock leaves that to
    // whoever confines themselves
    let scoped = layer.is_ok_and(|layer| {
        rustix::thread::set_no_new_privs(true).is_ok()
            && sandlock_core::landlock_policy::confine_filesystem(&layer).is_ok()
    });
    // a kernel that has the scope but will not apply it is a weaker sandbox than it claims, and
    // `weaker_here` says so
    if !scoped {
        SCOPE_REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    scoped
}

/// What a command's sandbox says about the roots it left out.
///
/// note: each of the session's own roots is opened here without following a link, and granted by
/// the descriptor rather than by a path. Landlock puts the rule on what the descriptor holds and
/// sandlock's supervisor judges by where that is now, so a command left running that swaps a root
/// for a link between here and the child's confinement moves nothing the grant covers.
pub struct Rules {
    /// A line for each root left out, for the command's standard error.
    left_out: Vec<String>,
}

impl Sandbox {
    /// A sandlock sandbox for this, around a command given `scratch` as its temporary directory.
    /// `policy` answers the network, where it is not open; `scope`
    /// asks for signals to be scoped to the command, which only a confinement with no session
    /// above it wants - see [`run_if_asked`].
    ///
    /// note: `scratch` is this run's own directory, handed over as `TMPDIR`, not the whole of
    /// `/tmp`. A command that cannot write a temporary file will not run - a compiler or
    /// interpreter needs one - but opening `/tmp` wholesale gives it a shared write space, and, if
    /// somebody is working in a directory under `/tmp`, quietly makes a refused `write` stance mean
    /// nothing. It is an [`Option`] because [`make_scratch`] may fail and this must not hand the
    /// command a `TMPDIR` that is not there.
    ///
    /// note: under `/dev`, reading and writing [`Sandbox::devices`] and nothing else - [`DEVICES`]
    /// unless somebody said otherwise - because `/dev/null` is not optional and the rest of `/dev`
    /// reaches past the command: another terminal of the person's, their shared memory, a camera.
    ///
    /// note: each protection that needs a newer Landlock than the kernel's is asked for where the
    /// kernel has it and gone without where it does not, and [`degraded`] says which. The ones that
    /// matter are said at startup by [`weaker_here`].
    ///
    /// note: not registered. A registered sandbox claims a name in a registry every process of the
    /// person's shares, and is answered on an abstract socket bound here, outside the command's
    /// confinement: anything of the person's could list the command, read its policy and kill it -
    /// below Linux 6.12, where nothing scopes an abstract socket, a job an earlier command left
    /// running among them. This program reaches its sandboxes through their `Controller`s and
    /// never by name.
    pub fn sandlock(
        &self,
        scratch: Option<&Scratch>,
        policy: Option<PolicyFn>,
        scope: bool,
    ) -> (SandboxBuilder, Rules) {
        let mut builder = degradable(sandlock_core::Sandbox::builder())
            .registration(false)
            .cwd(&self.workdir)
            .allow_degraded(Protection::AbstractUnixSocketScope);
        builder = match scope {
            true => builder.allow_degraded(Protection::SignalScope),
            false => builder.disable(Protection::SignalScope),
        };

        // note: a `shell-read` path beneath one of the session's own roots is left out. The root
        // grants reading it already, and is held open without following a link; this rule follows
        // one, as `/bin` needs, and a command that may write beside the path could swap it for a
        // link the next command's rule then led through. Judged by where the name is - its
        // directory resolved, and the name itself as it is - not by where a link at it leads
        //
        // note: and by the name as written as well. A path named inside a root through a link in
        // that root resolves outside it, and a command that may write the root chooses where that
        // link leads before the next command's rule follows it
        let named: Vec<PathBuf> = std::iter::once(&self.workdir)
            .chain(&self.readable)
            .chain(&self.writable)
            .map(|root| lexical(&self.workdir.join(root)))
            .collect();
        let roots: Vec<PathBuf> = std::iter::once(&self.workdir)
            .chain(&self.readable)
            .chain(&self.writable)
            .filter_map(|root| resolve(root))
            .collect();
        for path in &self.shell_readable {
            let at = match (path.parent().and_then(resolve), path.file_name()) {
                (Some(parent), Some(name)) => parent.join(name),
                _ => path.clone(),
            };
            let written = lexical(&self.workdir.join(path));
            if !roots.iter().any(|root| at.starts_with(root))
                && !named.iter().any(|root| written.starts_with(root))
            {
                builder = builder.fs_read_if_exists(path);
            }
        }
        let mut rules = Rules {
            left_out: Vec::new(),
        };
        let readable = std::iter::once(&self.workdir).chain(&self.readable);
        for root in readable {
            if let Some(held) = rules.hold(root) {
                builder = builder.fs_read_fd(held);
            }
        }
        let writable = std::iter::once(&self.workdir)
            .filter(|_| self.workdir_writable)
            .chain(&self.writable);
        for root in writable {
            if let Some(held) = rules.hold(root) {
                builder = builder.fs_write_fd(held);
            }
        }
        // a device that is not plugged in is not granted; sandlock refuses a rule for a path that is
        // not there rather than leaving it out
        for device in self.devices.iter().filter_map(|named| device(named)) {
            builder = builder.fs_read_if_exists(&device);
            if device.exists() {
                builder = builder.fs_write(device);
            }
        }
        if let Some(held) = scratch.and_then(|scratch| scratch.held.try_clone().ok()) {
            builder = builder.fs_write_fd(held);
        }

        // note: `*:*` is TCP and UDP to anywhere, and `icmp://*` the ping sockets, which nothing
        // implies. The ports this process serves on are refused on any address, and a refusal
        // outranks every allow and every answer
        let anywhere = Permissions::new().net_allow("*:*").net_allow("icmp://*");
        builder = match (self.network, policy) {
            (Network::Open, _) => builder.net_allow("*:*").net_allow("icmp://*"),
            (Network::Shut | Network::Asked, Some(policy)) => builder.policy_fn(
                policy
                    .events(&[SyscallCategory::Network])
                    .verdict_timeout(None)
                    .approvable(anywhere),
            ),
            (Network::Shut | Network::Asked, None) => builder.policy_fn(refusing(anywhere)),
        };
        for port in &self.closed {
            builder = builder.net_deny(format!("tcp://*:{port}"));
        }

        (builder, rules)
    }
}

/// The command sandlock is to run, `cmd` under `sh`, and `builder` with `env` as its whole
/// environment.
pub fn command(
    builder: SandboxBuilder,
    env: impl IntoIterator<Item = (String, String)>,
    cmd: &str,
) -> (SandboxBuilder, [&str; 3]) {
    let builder = env
        .into_iter()
        .fold(builder.clean_env(true), |builder, (key, value)| {
            builder.env_var(key, value)
        });

    (builder, ["sh", "-c", cmd])
}

/// Whether the kernel would start `cmd` with `env`, as [`command`] hands them to sandlock;
/// `E2BIG` where it would not.
///
/// note: asked before sandlock forks, because its child is the one that finds out otherwise, and
/// says so on the command's standard error with exit 127, which a model cannot tell from a command
/// that failed. One string may be 32 pages; all of them, with a pointer each, a quarter of the
/// stack's limit and no more than 6 MiB, as `execve` counts them.
pub fn fits(env: &[(String, String)], cmd: &str) -> std::io::Result<()> {
    const ONE: usize = 32 * 4096;
    const ALL: usize = 6 << 20;

    let room = match rustix::process::getrlimit(rustix::process::Resource::Stack).current {
        Some(stack) => usize::try_from(stack / 4).unwrap_or(ALL).clamp(ONE, ALL),
        None => ALL,
    };
    let pointer = std::mem::size_of::<usize>();
    let environment = env.iter().map(|(key, value)| key.len() + value.len() + 2);
    let arguments = ["sh", "-c", cmd].into_iter().map(|arg| arg.len() + 1);
    let lengths: Vec<usize> = arguments.chain(environment).collect();
    let total: usize = lengths.iter().map(|length| length + pointer).sum();
    let too_long = lengths.iter().any(|length| *length > ONE) || total > room;

    match too_long {
        true => Err(std::io::Error::from_raw_os_error(libc::E2BIG)),
        false => Ok(()),
    }
}

/// A policy that refuses every connection and datagram to an internet address, and lets a unix
/// socket through, for a sandbox nobody is there to ask about.
fn refusing(anywhere: Permissions) -> PolicyFn {
    PolicyFn::new(|event, _| match event.host {
        Some(_) => Verdict::DenyWith(libc::EACCES),
        None => Verdict::Allow,
    })
    .events(&[SyscallCategory::Network])
    .verdict_timeout(None)
    .approvable(anywhere)
}

impl Rules {
    /// A line for each root left out, for the command's standard error.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }

    /// Opens `root` without following a link, for sandlock to grant; `None` where it is left out.
    ///
    /// note: the roots were resolved once, when the session started, and are never followed again.
    /// A root inside a directory a command may write - one beneath the working directory, or the
    /// working directory beneath a `--sandbox-write` path - can be renamed by one command and a
    /// link left at its name, and opened by its path the next command was granted wherever the link
    /// pointed. Such a root is left out and said on standard error, which the model reads. The
    /// `shell-read` paths are opened following links: `/bin` is one on most systems, and one
    /// beneath a root of the session's is left out; see [`Sandbox::sandlock`].
    ///
    /// note: where the kernel has no `openat2` (before 5.6), or a container's seccomp filter refuses
    /// it, the root is opened following links, with the window SECURITY.md describes. A root that is
    /// not there is left out without a word, as Landlock leaves out a rule it cannot build.
    fn hold(&mut self, root: &Path) -> Option<OwnedFd> {
        use rustix::{
            fs::{Mode, OFlags, ResolveFlags},
            io::Errno,
        };

        let flags = OFlags::PATH | OFlags::CLOEXEC;
        let opened = match rustix::fs::openat2(
            rustix::fs::CWD,
            root,
            flags,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
        ) {
            Err(Errno::NOSYS | Errno::PERM) => rustix::fs::open(root, flags, Mode::empty()),
            Err(Errno::LOOP) => {
                self.left_out.push(format!(
                    "{}: not granted to this command, because a link now stands on the way to it \
                     where there was none when the session started",
                    root.display()
                ));
                return None;
            }
            opened => opened,
        };

        // any other reason a root could not be held is said, as a link is: the command runs
        // without it, and a working directory it cannot write with nothing said reads as a broken
        // command rather than a refused grant
        match opened {
            Ok(held) => Some(held),
            Err(Errno::NOENT) => None,
            Err(why) => {
                self.left_out.push(format!(
                    "{}: not granted to this command, because it could not be opened: {why}",
                    root.display()
                ));
                None
            }
        }
    }
}

/// The name the kernel gives `fd` in this process.
fn fd_path(fd: &OwnedFd) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

/// How much of the sandbox `sandbox` came to: `Full` where every protection asked for is in force,
/// and `Partial` where the kernel was too old for some of them.
pub fn degraded(sandbox: &sandlock_core::Sandbox) -> Confinement {
    let partial = sandbox
        .active_protections()
        .into_iter()
        .flatten()
        .any(|(_, status)| status == ProtectionStatus::Degraded);

    match partial {
        true => Confinement::Partial,
        false => Confinement::Full,
    }
}

/// The temporary directory given to a confined command: a name of its own under the system's,
/// distinct from every other this process hands out.
///
/// note: made by this process before the command starts, not by the command: `/tmp` is not
/// writable under the ruleset, and the spawning end is the one that removes it. Removing it is the
/// caller's job - see [`crate::tools::Shell`].
///
/// note: the pid alone does not tell this process apart. Two processes in different pid
/// namespaces - two containers sharing one `/tmp` under one account - can have the same pid at
/// once, and [`make_scratch`] removes a directory of ours it finds at the name, so one would remove
/// the other's under a running command. A random number picked once per process goes in the name
/// beside the pid; `RandomState` is seeded from the operating system's randomness.
pub fn scratch_path() -> PathBuf {
    use std::hash::BuildHasher as _;

    static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static SALT: std::sync::LazyLock<u64> =
        std::sync::LazyLock::new(|| std::hash::RandomState::new().hash_one(std::process::id()));
    let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    std::env::temp_dir().join(format!(
        "kamchatka-{}-{:016x}-{n}",
        std::process::id(),
        *SALT
    ))
}

/// Makes that directory, and only if this process is the one that made it; `None` if it could not
/// be.
///
/// note: exclusively, never through whatever is already there. The name must be predictable so the
/// spawning process can find it again, but a predictable name in a writable directory is a name
/// somebody else can get to first. `create_dir_all` accepts anything it finds, a symlink included,
/// and the ruleset grants the resolved path everything a writable root gets: a link left in `/tmp`
/// by another account opens whatever it pointed at, and `TMPDIR` sends the command there.
///
/// note: what is already there and ours is different: a run that crashed, and picked the same
/// name, left it. It is removed and remade, so a command does not inherit the leavings of whatever
/// held the name last. `/tmp` is sticky, so an entry belonging to somebody else cannot be
/// unlinked and the retry fails, leaving the command with no temporary directory rather than
/// theirs.
///
/// note: `0700`, for the same reason [`crate::app::App::write_session`]'s directory is. A command
/// puts whatever it was working on in here, written without anybody asking for it; under the
/// default umask a fresh directory is readable by everyone on the machine. It is made so rather
/// than changed after, since a directory opened while readable can be listed through that handle
/// for as long as it is held.
///
/// note: nothing is said about a failure. The model gets instead: no `TMPDIR`, a `/tmp` that is not
/// writable, and [`Sandbox::note_for`] on the permission error that follows.
///
/// note: opened as soon as it is made, refusing a link at its name, and held, and the sandbox is
/// granted what is held, as [`Rules`] describes.
pub fn make_scratch(path: &Path) -> Option<Scratch> {
    use std::os::unix::fs::DirBuilderExt as _;

    use rustix::fs::{Mode, OFlags};

    let private = || std::fs::DirBuilder::new().mode(0o700).create(path);
    if private().is_err() {
        // ours from a run whose identifier has come round, or somebody else's; only ours can be
        // unlinked, and `/tmp` being sticky makes that true
        let _ = remove_scratch(path).or_else(|_| std::fs::remove_file(path));
        private().ok()?;
    }
    let held = rustix::fs::open(
        path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;

    Some(Scratch {
        path: path.to_path_buf(),
        held,
    })
}

/// A temporary directory of a confined command's own: where it is, for `TMPDIR`, and the
/// directory itself, held open from the moment it was made; see [`make_scratch`].
#[derive(Debug)]
pub struct Scratch {
    path: PathBuf,
    held: OwnedFd,
}

impl Scratch {
    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Removes a confined command's temporary directory at `path`, with everything in it, opening up
/// on the way each directory the command shut.
///
/// note: not `remove_dir_all`, which gives up on a directory it cannot read: a command that runs
/// `chmod 000` on one inside would leave it behind, holding whatever was written there. The command
/// runs as this process's user, so this process owns each directory in there and may open it up.
///
/// note: every step is taken relative to a directory already open, and never through a link,
/// since something the command left running may still be renaming things in there. A name it swaps
/// for a link is unlinked as a link; a directory is opened up only once it is held, so a `chmod`
/// never reaches past the directory it was meant for. A directory moved in from elsewhere is
/// removed as one the command made, which it could have done itself.
pub fn remove_scratch(path: &Path) -> std::io::Result<()> {
    use rustix::fs::{AtFlags, Mode, OFlags};

    let held = rustix::fs::open(
        path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let emptied = empty(held, 0);
    rustix::fs::unlinkat(rustix::fs::CWD, path, AtFlags::REMOVEDIR)?;

    emptied
}

/// The deepest [`remove_scratch`] follows a directory into.
const DEEPEST: usize = 256;

/// Empties `dir`, held without being read, after opening it up; `depth` is how far below the
/// temporary directory it is.
///
/// note: one descriptor is held for each level, so a command that nests directories without end
/// cannot run this process out of them; what is deeper than [`DEEPEST`] stays.
fn empty(dir: OwnedFd, depth: usize) -> std::io::Result<()> {
    use rustix::{
        fs::{AtFlags, Mode, OFlags},
        io::Errno,
    };

    // through the name the kernel gives the descriptor, which leads to what is held and nowhere
    // else; `fchmod` takes no descriptor opened only to be held, and a directory nobody may read
    // can be opened no other way
    rustix::fs::chmod(fd_path(&dir), Mode::RWXU)?;
    // this directory and the one above it, by device and inode, which a directory found in this
    // one must be neither of; see the note at the descent
    let here = rustix::fs::fstat(&dir)?;
    let above = rustix::fs::statat(&dir, c"..", AtFlags::SYMLINK_NOFOLLOW)?;
    let mut entries = rustix::fs::Dir::new(rustix::fs::openat(
        &dir,
        c".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?)?;
    drop(dir);
    let mut emptied = Ok(());
    while let Some(entry) = entries.read() {
        let entry = entry?;
        let name = entry.file_name();
        if name == c"." || name == c".." {
            continue;
        }
        let at = entries.fd()?;
        let removed = match rustix::fs::unlinkat(at, name, AtFlags::empty()) {
            Err(Errno::ISDIR) if depth < DEEPEST => rustix::fs::openat(
                at,
                name,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(std::io::Error::from)
            .and_then(|inner| {
                // note: the names above are not the only thing between this and the directories
                // over the temporary one. A descent into `.` or `..` opens up and empties
                // whatever is there, and the next `..` from there goes higher: with the names'
                // check made to let them through, a mutation test's run of this climbed out of
                // its worktree and unlinked every file at the top of the repository it was in. So
                // a directory is also refused by what it is, which no one change to the names'
                // check gets past
                let found = rustix::fs::fstat(&inner)?;
                let is =
                    |it: &rustix::fs::Stat| (it.st_dev, it.st_ino) == (found.st_dev, found.st_ino);
                match is(&here) || is(&above) {
                    true => Err(std::io::Error::other(
                        "a directory in it is the one being emptied or the one above it",
                    )),
                    false => empty(inner, depth + 1),
                }
            })
            .and_then(|()| Ok(rustix::fs::unlinkat(at, name, AtFlags::REMOVEDIR)?)),
            removed => removed.map_err(std::io::Error::from),
        };
        emptied = emptied.and(removed);
    }

    emptied
}

/// What a probe found here: how much of a sandbox the kernel takes, and whether its network is
/// held for questions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Probed {
    /// How much of the sandbox the kernel took.
    pub confinement: Confinement,
    /// Why it did not take, where it did not and something said why.
    pub why: Option<String>,
    /// Whether a confined command's network can be held while somebody is asked; see
    /// [`crate::tools::Shell`].
    ///
    /// note: inferred rather than tried: it is true wherever the confinement took. The gate is the
    /// seccomp filter and supervisor that confined the probe's command, so a kernel that started
    /// one runs the other, and trying it would be a second sandbox and a socket at every start.
    pub gated: bool,
}

/// Checks whether a confinement would hold here by running `true` under one, and so whether the
/// network's questions would; see [`Probed::gated`].
///
/// note: on a thread of its own with a runtime of its own, since sandlock's supervisor is a task
/// and this is asked from inside a runtime and outside one alike. A confined command is a child, so
/// nothing about this process changes.
pub fn available() -> Probed {
    let probe = || -> Result<Confinement, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("the probe could not be run: {e}"))?;
        runtime.block_on(async {
            let sandbox = Sandbox {
                workdir: std::env::temp_dir(),
                writable: Vec::new(),
                readable: Vec::new(),
                shell_readable: SYSTEM.iter().map(PathBuf::from).collect(),
                workdir_writable: true,
                network: Network::Shut,
                devices: DEVICES.iter().map(PathBuf::from).collect(),
                closed: Vec::new(),
            };
            let (builder, _) = sandbox.sandlock(None, None, false);
            let (builder, argv) = command(builder, super::environment(), "true");
            let mut confined = builder.build().map_err(|e| e.to_string())?;
            let took = degraded(&confined);
            let ran = confined.run(&argv).await.map_err(|e| e.to_string())?;
            match ran.success() {
                true => Ok(took),
                false => Err("the probe's command did not run".to_owned()),
            }
        })
    };
    let probed = std::thread::scope(|scope| {
        scope
            .spawn(probe)
            .join()
            .unwrap_or_else(|_| Err("the probe panicked".to_owned()))
    });

    match probed {
        Ok(confinement) => Probed {
            confinement,
            why: None,
            gated: true,
        },
        Err(why) => Probed {
            confinement: Confinement::Unavailable,
            why: Some(why),
            gated: false,
        },
    }
}

/// Confines a command and runs it, if this program was asked to from the command line; returns
/// the exit code it should leave with.
///
/// note: checked before anything else in `main`, and before a `tokio` runtime exists; it makes its
/// own, since this process is the command's supervisor for as long as the command runs.
///
/// note: nobody is there to ask about the network, so a network held for a question is refused
/// as a shut one is.
///
/// note: the caller's environment is passed on as it is, API keys included, unlike the `shell`
/// tool's. There is no model here to keep them from: whoever runs this chose the command and its
/// environment, and one wrapped around a whole agent needs that agent's key.
///
/// note: what the command leaves running is stopped when it ends. The supervisor is this process,
/// and a job outliving it would have its next held call refused by a kernel with nobody left to
/// answer.
///
/// note: the command's signals are scoped to what it started, since nothing above it scopes them:
/// a session's commands are under the layer [`scope_signals`] puts on the session, and this has
/// none. Unscoped, `--confine-and-run` around a whole agent was a domain whose processes could
/// signal everything the person had, and a test under it stopping what it took for its own
/// left-over jobs stopped the desktop.
pub fn run_if_asked() -> Option<i32> {
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let (sandbox, cmd) = Sandbox::from_argv(&argv)?;

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("nothing was run: the sandbox's supervisor could not start: {e}");
            return Some(126);
        }
    };

    // a temporary directory for this run, made before anything is restricted and handed to the
    // command as `TMPDIR`; removed again once it is over
    let scratch = make_scratch(&scratch_path());
    let mut env: Vec<(String, String)> = super::environment()
        .filter(|(key, _)| key != "TMPDIR")
        .collect();
    if let Some(scratch) = &scratch {
        env.push(("TMPDIR".to_owned(), scratch.path().display().to_string()));
    }
    // note: a sandbox is in force for the command, and that is the only case this is for.
    // Unconfined, git can read its own configuration, and pointing it elsewhere would take a
    // person's identity and aliases away for nothing
    if let Some(global) = sandbox.git_config_global(true) {
        env.retain(|(key, _)| key != "GIT_CONFIG_GLOBAL");
        env.push(("GIT_CONFIG_GLOBAL".to_owned(), global.display().to_string()));
    }

    let (builder, rules) = sandbox.sandlock(scratch.as_ref(), None, true);
    let cmd = cmd.to_string_lossy();
    let (builder, argv) = command(builder, env, &cmd);
    for line in rules.left_out() {
        eprintln!("{line}");
    }
    // note: asked to confine and to run, in that order, so a sandbox that did not take leaves
    // nothing to do. Running the command anyway would run it unconfined, with the whole filesystem
    // and network, and with nothing saying so. `Confinement` exists to make that sayable
    let code = runtime.block_on(async {
        let mut confined = match builder.build() {
            Ok(confined) => confined,
            Err(e) => {
                eprintln!(
                    "nothing was run: this program was asked to confine the command first and the \
                     sandbox did not take: {e}"
                );
                return 126;
            }
        };
        let started = confined
            .popen(
                &argv,
                StdioMode::Inherit,
                StdioMode::Inherit,
                StdioMode::Inherit,
            )
            .await;
        let mut started = match started {
            Ok(started) => started,
            Err(e) => {
                eprintln!(
                    "nothing was run: this program was asked to confine the command first and the \
                     sandbox did not take: {e}"
                );
                return 126;
            }
        };
        let waited = started.wait().await;
        // note: said, because the note above promises what the command leaves running is stopped,
        // and a shutdown that failed may have left some of it going with nobody told
        if let Err(e) = started.shutdown().await {
            eprintln!("what the command left running may not have been stopped: {e}");
        }
        match waited {
            Ok(sandlock_core::ExitStatus::Code(code)) => code,
            Ok(sandlock_core::ExitStatus::Signal(signal)) => 128 + signal,
            Ok(_) => 137,
            Err(e) => {
                eprintln!("could not run the command: {e}");
                127
            }
        }
    });
    if let Some(scratch) = scratch {
        let _ = remove_scratch(scratch.path());
    }

    Some(code)
}

#[cfg(test)]
mod weaker {
    use super::*;

    /// Each thing a kernel leaves out is named with the version that brings it, and a kernel that
    /// leaves out nothing says nothing.
    #[test]
    fn a_kernel_is_told_what_its_sandbox_leaves_out() {
        let all = Kernel {
            landlock: true,
            abstract_sockets: true,
            signals: true,
            scope_refused: false,
        };
        assert_eq!(weaker(all), None);

        // Linux 6.8: nothing from 6.12
        let said = weaker(Kernel {
            abstract_sockets: false,
            signals: false,
            ..all
        })
        .expect("a warning");
        assert!(
            said.contains("abstract unix sockets") && said.contains("6.12"),
            "{said}"
        );
        assert!(said.contains("signals"), "{said}");

        // and no Landlock at all is the one thing said
        let said = weaker(Kernel {
            landlock: false,
            ..all
        })
        .expect("a warning");
        assert!(
            said.contains("unconfined") && !said.contains("6.12"),
            "{said}"
        );

        // a kernel that has the signal scope and refused it is said to have, and not to be old
        let said = weaker(Kernel {
            scope_refused: true,
            ..all
        })
        .expect("a warning");
        assert!(
            said.contains("would not put this session") && !said.contains("newer kernel"),
            "{said}"
        );
        // and beside what an older kernel leaves out, both are said
        let said = weaker(Kernel {
            abstract_sockets: false,
            scope_refused: true,
            ..all
        })
        .expect("a warning");
        assert!(
            said.contains("abstract") && said.contains("would not put this session"),
            "{said}"
        );
    }

    /// `weaker_here` says nothing or one of `weaker`'s sentences.
    ///
    /// note: which of them depends on the machine, so this holds it to being a sentence about the
    /// kernel and nothing else.
    #[test]
    fn weaker_here_says_nothing_or_a_sentence_about_this_kernel() {
        if let Some(said) = weaker_here() {
            assert!(
                said.starts_with("this kernel") || said.starts_with("the kernel would not"),
                "{said}"
            );
        }
    }

    /// A sandbox that would not start on a kernel with Landlock is said at startup, with the first
    /// line of why; one that started is said as `weaker_here` says it.
    #[test]
    fn a_sandbox_that_would_not_start_is_said_at_startup() {
        assert_eq!(
            weaker_or_missing(Confinement::Full, Some("ignored")),
            weaker_here()
        );
        if abi() == 0 {
            eprintln!("skipped: no Landlock here, which `weaker_here` says instead");
            return;
        }
        let said = weaker_or_missing(Confinement::Unavailable, Some("seccomp refused\nat line 2"))
            .expect("said");
        assert!(
            said.starts_with("the sandbox would not start here (seccomp refused), ")
                && said.contains("shell commands run unconfined"),
            "{said}"
        );
        assert!(
            weaker_or_missing(Confinement::Unavailable, None)
                .is_some_and(|said| said.contains("run unconfined"))
        );
    }
}

#[cfg(test)]
mod asked {
    use super::*;

    /// A root that is not there is left out without a word, and one that could not be opened for
    /// any other reason is said.
    ///
    /// note: only a link on the way was said; a root under a file, an unsearchable directory or a
    /// process out of descriptors was dropped silently, and the command ran without the grant.
    #[test]
    fn a_root_that_could_not_be_held_is_said() {
        let dir = std::env::temp_dir().join(format!("kamchatka-hold-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a-file");
        std::fs::write(&file, "").unwrap();

        let mut rules = Rules {
            left_out: Vec::new(),
        };
        assert!(rules.hold(&dir.join("not-there")).is_none());
        assert!(rules.left_out().is_empty(), "{:?}", rules.left_out());

        assert!(rules.hold(&file.join("beneath")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(rules.left_out().len(), 1, "{:?}", rules.left_out());
        assert!(
            rules.left_out()[0].contains("could not be opened"),
            "{:?}",
            rules.left_out()
        );
    }

    /// Only a confinement that restricts something is a confinement.
    ///
    /// note: what three callers read, and none of them can be asked about it afterwards.
    /// `run_if_asked` runs nothing at all where the sandbox would not build, rather than running
    /// the command with the whole filesystem and the network and a promise on the screen; the
    /// startup probe reports `gated` as `false` without it; and `Setup::wire` confines `shell` only
    /// where this says yes. `Partial` is a yes, because something is restricted even where
    /// something is not - what did not take is named rather than granted.
    #[test]
    fn only_a_ruleset_in_force_is_a_confinement() {
        for (confinement, confined) in [
            (Confinement::Full, true),
            (Confinement::Partial, true),
            (Confinement::Unavailable, false),
            (Confinement::Off, false),
        ] {
            assert_eq!(
                confinement.is_confined(),
                confined,
                "{confinement} ({confinement:?})"
            );
        }
    }

    /// The scratch directories handed out are all different, so two commands running at once
    /// never share one.
    #[test]
    fn every_scratch_directory_is_its_own() {
        assert_ne!(scratch_path(), scratch_path());
    }

    /// A scratch directory's name holds more than the pid and a counter, which another process in
    /// another pid namespace could share.
    #[test]
    fn a_scratch_directory_is_not_named_by_the_pid_alone() {
        let path = scratch_path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let parts: Vec<&str> = name.split('-').collect();

        assert_eq!(parts.len(), 4, "{name}");
        assert_eq!(parts[1], std::process::id().to_string(), "{name}");
        assert_eq!(parts[2].len(), 16, "{name}");
        assert!(parts[2].bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
        assert!(parts[3].parse::<u64>().is_ok(), "{name}");
    }
}

#[cfg(test)]
mod tests {
    use sandlock_core::protection::ProtectionState;

    use super::*;

    /// Each protection both layers can do without is asked for as one that may be missing, so that
    /// an older kernel still gets a sandbox with the rest.
    ///
    /// note: read off the builder, because a kernel that has them all builds either way.
    #[test]
    fn a_protection_an_older_kernel_lacks_does_not_stop_the_sandbox() {
        let builder = degradable(sandlock_core::Sandbox::builder());
        for protection in [
            Protection::FsRefer,
            Protection::FsTruncate,
            Protection::NetTcp,
            Protection::FsIoctlDev,
        ] {
            assert_eq!(
                builder.protection_policy.state(protection),
                ProtectionState::Degradable,
                "{protection:?}"
            );
        }
    }
}
