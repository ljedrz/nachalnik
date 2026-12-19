//! Tests that run a command under the sandbox and check what it could not do.
//!
//! note: these spawn the real binary in its confining mode and assert on what the kernel refused,
//! because a sandbox is a claim like any other and the only way to check it is to try. A test that
//! asserted the ruleset was *built* would pass on a kernel that ignored every word of it.
//!
//! note: skipped rather than failed where Landlock is not available - which is what
//! `Confinement::Unavailable` is for. A machine that cannot enforce this should say so once, not
//! fail a suite.
//!
//! note: everything here starts a process under a confinement the kernel has to hold, which is
//! what decides what belongs here. The half that does not is `boundary.rs`: which paths `Reach`
//! admits, what a refusal names, what a confinement travels as on a command line - all of which
//! runs whether or not the kernel here confines anything.

use std::{
    net::UdpSocket,
    os::unix::net::{UnixDatagram, UnixListener},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use kamchatka::{
    sandbox::{Confinement, Network, Roots, Sandbox, available, make_scratch},
    tools::{Careful, Limits, Shell, Subject},
};
use nachalnik::{
    Capability, Config, ContextItem, ContextKind, Kernel, ModelResponse, OutputSink, Tool, Verdict,
    test::{AllowAll, ScriptedProvider, call},
};
use serde_json::json;

mod common;

/// Runs a command under the given sandbox, returning its output and whether it succeeded.
///
/// note: through `--confine-and-run`, which supervises the command itself and removes its
/// temporary directory once it is over. Nobody is there to ask, so a network held for a question
/// is refused as a shut one is; the tests that answer otherwise go through the tool.
fn run(sandbox: &Sandbox, cmd: &str) -> (bool, String) {
    let output = common::command()
        .args(sandbox.argv(cmd))
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the binary under test is built");

    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));

    (output.status.success(), said)
}

fn sandbox(workdir: PathBuf, workdir_writable: bool, network: Network) -> Sandbox {
    Sandbox {
        workdir,
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable,
        network,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    }
}

/// The scratch directory is granted as it was made, and a link put at its name afterwards opens up
/// nothing.
///
/// note: the rule was built from the path, opened again when the ruleset was built and following
/// whatever was there by then - and the scratch is made where a job an earlier command left
/// running may write, so swapping the new directory for a link granted writing wherever the link
/// led. The directory is made, moved aside and a link put where it was, and then a command is run
/// in a sandbox built from it, trying both.
#[tokio::test]
async fn a_link_swapped_in_for_the_scratch_directory_grants_nothing() {
    if !enforced() {
        return;
    }

    let root = common::scratch("scratch-swap");
    for dir in ["elsewhere", "work"] {
        std::fs::create_dir_all(root.join(dir)).expect("a directory");
    }
    let (path, moved) = (root.join("kamchatka-swap"), root.join("moved"));
    let scratch = make_scratch(&path).expect("the scratch is made");
    std::fs::rename(&path, &moved).expect("moved aside");
    std::os::unix::fs::symlink(root.join("elsewhere"), &path).expect("a link in its place");

    let sandbox = Sandbox {
        workdir: root.join("work"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: false,
        network: Network::Open,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };
    let (built, rules) = sandbox.sandlock(Some(&scratch), None, true);
    let mut built = built.build().expect("it builds");
    assert_eq!(kamchatka::sandbox::degraded(&built), Confinement::Full);
    let cmd = format!(
        "(echo x > {}/planted.txt) 2>/dev/null && echo through; (echo x > {}/kept.txt) && echo held",
        path.display(),
        moved.display()
    );
    let ran = built.run(&["sh", "-c", &cmd]).await.expect("it ran");
    drop(rules);
    let said = ran.stdout_str().unwrap_or_default();

    assert!(
        !said.contains("through"),
        "a link put at the scratch's name was granted what it pointed at: {said}"
    );
    assert!(
        said.contains("held"),
        "the directory made for the command was not granted: {said} {:?}",
        ran.stderr_str()
    );
    assert!(!root.join("elsewhere/planted.txt").exists());
}

/// A root swapped for a link after it was held, and before the sandbox is built, is still the one
/// granted, and the link grants nothing.
///
/// note: each root was opened without following a link and then granted by the path the kernel
/// gave back, which sandlock opened again in the child it forked. A job an earlier command left
/// running could rename the root in between and leave a link at its name, and the command was
/// granted wherever the link led. A root is granted by its descriptor now.
#[tokio::test]
async fn a_root_swapped_for_a_link_while_the_sandbox_is_built_grants_nothing() {
    if !enforced() {
        return;
    }

    let root = common::scratch("root-swap-built")
        .canonicalize()
        .expect("it exists");
    for dir in ["work/shelf", "secret"] {
        std::fs::create_dir_all(root.join(dir)).expect("a directory");
    }
    let (shelf, moved) = (root.join("work/shelf"), root.join("work/shelf-was"));
    let sandbox = Sandbox {
        writable: vec![shelf.clone()],
        ..sandbox(root.join("work"), false, Network::Open)
    };
    let (built, _) = sandbox.sandlock(None, None, true);
    std::fs::rename(&shelf, &moved).expect("moved aside");
    std::os::unix::fs::symlink(root.join("secret"), &shelf).expect("a link in its place");

    let mut built = built.build().expect("it builds");
    let cmd = format!(
        "(echo x > {}/planted.txt) 2>/dev/null && echo through; (echo x > {}/kept.txt) && echo held",
        shelf.display(),
        moved.display()
    );
    let ran = built.run(&["sh", "-c", &cmd]).await.expect("it ran");
    let said = ran.stdout_str().unwrap_or_default();

    assert!(
        !said.contains("through"),
        "a link put at a root's name was granted what it pointed at: {said}"
    );
    assert!(
        said.contains("held"),
        "the root that was held was not granted: {said} {:?}",
        ran.stderr_str()
    );
    assert!(!root.join("secret/planted.txt").exists());
}

/// A command's sandbox is not registered, so nothing else of the person's can find it by name.
///
/// note: a registered sandbox can be listed, have its policy read and be killed through an
/// abstract socket this process binds, by any process of the same user; below Linux 6.12 that
/// includes a job an earlier command left running.
#[test]
fn a_commands_sandbox_is_not_registered() {
    let sandbox = sandbox(common::workdir("unregistered"), true, Network::Shut);
    let (built, _) = sandbox.sandlock(None, None, false);
    let built = built.build().expect("it builds");

    assert!(!built.registration, "a command's sandbox is registered");
}

/// A command's temporary directory is removed once it is over, even where the command shut a
/// directory in it, and a link it left there leads the removal nowhere.
///
/// note: `remove_dir_all` gave up on a directory it could not read, so `chmod 000` on one inside
/// left the whole temporary directory behind with whatever was written to it.
#[test]
fn a_temporary_directory_the_command_shut_is_removed_all_the_same() {
    if !enforced() {
        return;
    }

    let work = common::workdir("tmpdir-shut");
    std::fs::create_dir_all(work.join("kept")).expect("a directory of the working directory's");
    std::fs::write(work.join("kept/file.txt"), "kept").expect("a file in it");
    let mode = || {
        std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(work.join("kept"))
                .expect("still there")
                .permissions(),
        )
    };
    let before = mode();
    let cmd = "mkdir -p \"$TMPDIR/a/b/c\" && echo left > \"$TMPDIR/a/b/c/left.txt\" \
               && ln -s \"$PWD/kept\" \"$TMPDIR/a/out\" \
               && chmod 000 \"$TMPDIR/a/b\" && chmod 500 \"$TMPDIR/a\" && printf '%s' \"$TMPDIR\"";
    let (ok, said) = run(&sandbox(work.clone(), true, Network::Shut), cmd);
    assert!(ok, "{said}");
    let tmpdir = PathBuf::from(said.lines().last().expect("it said where"));

    assert!(
        tmpdir.starts_with(std::env::temp_dir()) && !tmpdir.exists(),
        "left behind: {}",
        tmpdir.display()
    );
    assert_eq!(
        std::fs::read_to_string(work.join("kept/file.txt")).expect("still there"),
        "kept"
    );
    // as it was: the removal opens what it removes up to its owner, and one that followed the
    // link would leave owner bits behind as well
    assert_eq!(mode(), before, "its mode was changed through the link");
}

/// A temporary directory nested deeper than its removal follows keeps what is down there, and the
/// removal says it failed rather than that the directory is gone.
///
/// note: the removal holds a descriptor for every level it is below, so a command that nested
/// directories without end would run this process out of them if it were followed to the bottom.
#[test]
fn a_temporary_directory_nested_without_end_is_not_followed_to_its_end() {
    let tmpdir = common::scratch("nested-without-end").join("tmp");
    let mut bottom = tmpdir.clone();
    for _ in 0..300 {
        bottom.push("d");
    }
    std::fs::create_dir_all(&bottom).expect("a deep tree");
    std::fs::write(bottom.join("left.txt"), "left").expect("a file at its bottom");

    let removed = kamchatka::sandbox::remove_scratch(&tmpdir);

    assert!(removed.is_err(), "it is not gone");
    assert!(bottom.join("left.txt").exists(), "the bottom was reached");
}

/// A root a command swapped for a link grants the next command nothing: not where the link
/// points, and not through it - whether the root was one beneath the working directory or the
/// working directory beneath a root.
///
/// note: the ruleset opened each root by its path and followed whatever was there, so one command
/// could rename a root it could write beside and put a link at its name, and every later command
/// was granted wherever the link pointed, read-only or read-write as the root was. A root is now
/// opened without following a link, and one that cannot be is left out and said.
#[test]
fn a_root_swapped_for_a_link_grants_the_next_command_nothing() {
    if !enforced() {
        return;
    }
    let base = common::scratch("root-swap")
        .canonicalize()
        .expect("it exists");
    let (work, secret) = (base.join("w"), base.join("secret"));
    std::fs::create_dir_all(work.join("shelf")).expect("a root inside the working directory");
    std::fs::create_dir_all(work.join("proj")).expect("a working directory inside a root");
    std::fs::create_dir_all(&secret).expect("a directory nobody opened up");
    std::fs::write(secret.join("key.txt"), "not yours").expect("a file outside");

    // a root beneath the working directory
    let nested = Sandbox {
        writable: vec![work.join("shelf")],
        ..sandbox(work.clone(), true, Network::Open)
    };
    let (ok, said) = run(&nested, "mv shelf shelf-was && ln -s ../secret shelf");
    assert!(ok, "the working directory is writable: {said}");
    let (ok, said) = run(
        &nested,
        "cat shelf/key.txt; echo planted > shelf/planted.txt",
    );
    assert!(
        !ok && !said.contains("not yours"),
        "read through the link: {said}"
    );
    assert!(said.contains("not granted to this command"), "{said}");

    // and the working directory beneath one
    let beneath = Sandbox {
        writable: vec![work.clone()],
        ..sandbox(work.join("proj"), true, Network::Open)
    };
    let (ok, said) = run(
        &beneath,
        "cd .. && mv proj proj-was && ln -s ../secret proj",
    );
    assert!(ok, "the root above it is writable: {said}");
    let (ok, said) = run(&beneath, "cat key.txt; echo planted > planted.txt");
    assert!(
        !ok && !said.contains("not yours"),
        "read through the link: {said}"
    );

    assert!(
        !secret.join("planted.txt").exists(),
        "written through a link"
    );
}

/// Whether this machine can enforce any of it; the tests say so and stop rather than failing.
fn enforced() -> bool {
    match available().confinement {
        Confinement::Full => true,
        other => {
            eprintln!("skipped: {other}");
            false
        }
    }
}

/// Whether the gate holds here as well; the tests about it say so and stop, as `enforced` does.
fn gated() -> bool {
    if !common::inet() {
        return false;
    }
    match available() {
        probed if probed.confinement == Confinement::Full && probed.gated => true,
        _ => {
            eprintln!("skipped: the network gate does not hold here");
            false
        }
    }
}

/// A session that refused `fs:write` says so in `shell`'s own description.
///
/// note: the point of failure cannot. `Sandbox::note_for` says nothing about a refusal naming a
/// path this session reaches, because such a refusal is normally the file's own permissions - and
/// with the working directory read-only it is the boundary instead, with the same wording and
/// nothing to tell them apart. Standard error does not say whether a refusal was a read or a
/// write, so the sentence that can be certain is the one written before anything runs.
#[test]
fn a_shell_that_may_not_write_says_so_before_it_is_asked_to() {
    let dir = common::workdir("sandbox-read-only-said");
    let opened = common::scratch("sandbox-read-only-said-opened");
    let policy = Arc::new(Careful::new());

    let said = |policy: &Arc<Careful>| {
        Shell {
            workdir: dir.clone(),
            writable: vec![opened.clone()],
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            policy: policy.clone(),
            confined: true,
            limits: Limits::default(),
            stragglers: Default::default(),
            layout: kamchatka::tools::Layout::Wrapped,
            env_exclude: kamchatka::tools::env_exclude(),
        }
        .spec()
        .description
    };

    let open = said(&policy);
    assert!(
        !open.contains("read-only in this session"),
        "nothing was refused, so nothing is said"
    );
    assert!(
        open.contains(&format!("{} read-write", opened.display())),
        "{open}"
    );

    policy.set(&Subject::Capability(Capability::fs("write")), Verdict::Deny);
    let refused = said(&policy);
    assert!(
        refused.contains("The working directory is read-only in this session"),
        "a refused `fs:write` is a read-only working directory: {refused}"
    );
    // and the path opened for writing is read-only with it, which is what the command will find
    assert!(
        refused.contains(&format!("{} read-only", opened.display())),
        "{refused}"
    );
    // and the one place it may still write is named, which a read-only session has no other way
    // to know of
    assert!(refused.contains("`$TMPDIR`"), "{refused}");
}

/// A path the ruleset cannot open is left out of it, and the confinement still holds.
///
/// note: the premise the code above `confine` rests on, and it belongs to `landlock` rather than
/// to this program: `path_beneath_rules` drops a path it cannot open rather than failing, so a
/// `--sandbox-write` directory that has gone away costs its own rule and nothing else. The note
/// there used to say such a path made `add_rules` fail and the command run unconfined - which
/// would make this test the one that catches a version where it becomes true.
#[test]
fn a_path_the_ruleset_cannot_open_costs_its_own_rule_and_no_more() {
    use std::os::unix::fs::PermissionsExt as _;

    if !enforced() {
        return;
    }

    let dir = common::workdir("sandbox-unopenable");
    let shut = dir.join("shut");
    std::fs::create_dir_all(&shut).expect("a directory");
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).expect("shut it");
    let outside = common::scratch("sandbox-unopenable-outside");

    let mut asked = sandbox(dir.clone(), true, Network::Shut);
    asked.writable = vec![shut.clone(), dir.join("gone")];

    let (ok, said) = run(&asked, "echo ran > ran.txt");
    assert!(
        ok,
        "the confinement was dropped over a path it could not open: {said}"
    );
    assert!(dir.join("ran.txt").exists(), "and the command ran: {said}");

    let (ok, said) = run(&asked, &format!("echo out > {}/out.txt", outside.display()));
    assert!(!ok, "the sandbox was not in force: {said}");
    assert!(
        !outside.join("out.txt").exists(),
        "a command wrote outside the working directory: {said}"
    );

    let _ = std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700));
}

/// A path opened up for reading that the person may enter but not list is granted all the same,
/// and a file in it is read by its name.
///
/// note: the ruleset holds each root by an `O_PATH` open, which asks nothing of the directory's
/// own permissions. Opened for reading instead, a directory without its read bit was refused, and
/// the path was left out of the confinement without a word.
#[test]
fn a_path_that_cannot_be_listed_is_still_granted() {
    use std::os::unix::fs::PermissionsExt as _;

    if !enforced() {
        return;
    }

    let dir = common::workdir("sandbox-unlistable");
    let outside = common::scratch("sandbox-unlistable-outside");
    std::fs::write(outside.join("note.txt"), "found it\n").expect("a file");
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o100)).expect("unlisted");

    let mut asked = sandbox(dir, true, Network::Shut);
    asked.readable = vec![outside.clone()];
    let (ok, said) = run(&asked, &format!("cat {}/note.txt", outside.display()));
    let _ = std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o700));

    assert!(ok, "the path was left out of the confinement: {said}");
    assert!(said.contains("found it"), "{said}");
}

/// A file opened up for reading on its own is granted as a file, the rest stays confined, and the
/// confinement is whole.
///
/// note: a file takes only the rights a file can have. Asked for a directory's, the ruleset took
/// those off itself and counted the rule as only partly met, so the confinement was called partial
/// on a kernel that enforces all of it.
#[test]
fn a_file_opened_up_on_its_own_is_read_and_nothing_beside_it() {
    if !enforced() {
        return;
    }

    let dir = common::workdir("sandbox-one-file");
    let outside = common::scratch("sandbox-one-file-outside");
    std::fs::write(outside.join("note.txt"), "found it\n").expect("a file");
    std::fs::write(outside.join("beside.txt"), "not this\n").expect("a file");
    std::fs::create_dir_all(outside.join("work")).expect("a directory");

    let mut asked = sandbox(dir, true, Network::Shut);
    asked.readable = vec![outside.join("note.txt")];
    let (ok, said) = run(&asked, &format!("cat {}/note.txt", outside.display()));
    assert!(ok, "the file was not granted: {said}");
    assert!(said.contains("found it"), "{said}");
    let (ok, said) = run(&asked, &format!("cat {}/beside.txt", outside.display()));
    assert!(!ok, "the file beside it was read: {said}");

    let (built, _rules) = asked.sandlock(None, None, true);
    assert_eq!(
        kamchatka::sandbox::degraded(&built.build().expect("it builds")),
        Confinement::Full,
        "a file opened up on its own made the confinement partial"
    );
}

#[test]
fn a_command_can_read_and_write_inside_the_working_directory() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("inside");
    let sandbox = sandbox(dir.clone(), true, Network::Shut);

    let (ok, said) = run(
        &sandbox,
        "cat inside.txt && echo written > made.txt && cat made.txt",
    );

    assert!(ok, "{said}");
    assert!(said.contains("hello"), "{said}");
    assert!(said.contains("written"), "{said}");
    assert!(dir.join("made.txt").exists());
}

#[test]
fn the_system_directories_are_readable_and_that_is_where_the_line_is() {
    if !enforced() {
        return;
    }
    // a command that cannot read `/usr/bin` cannot be a command at all, so `SYSTEM` is readable
    // on purpose and what is interesting is what is *writable*. It gets a test of its own because
    // the readme claimed "nothing outside that directory is reachable either way", which two live
    // sessions disproved by reading `/etc/passwd` through this with nothing refusing them - and
    // the test that sounded like it covered the claim reaches for a home directory, which is not
    // in `SYSTEM` and so was never the case in question
    let (ok, said) = run(
        &sandbox(common::workdir("system"), true, Network::Shut),
        "cat /etc/passwd",
    );
    assert!(ok, "the system directories are readable on purpose: {said}");
    assert!(said.contains("root:"), "{said}");

    // readable, and no more than that. Asked of a directory this user may write, granted as the
    // system's are: `/etc` refuses a write from anybody but root whatever the sandbox says
    let system = common::scratch("system-dir");
    std::fs::write(system.join("unconfined"), "").expect("this user writes it unconfined");
    let mut granted = sandbox(common::workdir("system"), true, Network::Shut);
    granted.shell_readable.push(system.clone());
    let (wrote, said) = run(
        &granted,
        &format!("touch {}", system.join("probe").display()),
    );
    assert!(!wrote, "a system directory is not writable: {said}");
    assert!(!system.join("probe").exists());
}

/// The shell reads what `shell-read` names and nothing it leaves out: `/run` by default, and
/// `/etc` once somebody's list does without it.
///
/// note: the list was a constant nobody could see or change, and `/run` was on it - the person's
/// running session, with the sockets that run a command outside the sandbox on its behalf.
#[test]
fn the_shell_reads_what_shell_read_names_and_no_more() {
    if !enforced() {
        return;
    }
    let (ok, said) = run(
        &sandbox(common::workdir("shell-read-run"), true, Network::Shut),
        "ls /run",
    );
    assert!(!ok, "`/run` is not on the usual list: {said}");

    let mut without_etc = sandbox(common::workdir("shell-read-etc"), true, Network::Shut);
    without_etc
        .shell_readable
        .retain(|path| path != Path::new("/etc"));
    let (ok, said) = run(&without_etc, "cat /etc/passwd");
    assert!(!ok, "`/etc` was left off the list: {said}");
    assert!(said.contains("Permission denied"), "{said}");

    // `/proc` too, which sandlock serves itself rather than through a rule: the list still decides
    let (ok, said) = run(
        &sandbox(common::workdir("shell-read-proc"), true, Network::Shut),
        "cat /proc/self/status",
    );
    assert!(
        ok && said.contains("Pid:"),
        "`/proc` is on the usual list: {said}"
    );
    let mut without_proc = sandbox(common::workdir("shell-read-proc"), true, Network::Shut);
    without_proc
        .shell_readable
        .retain(|path| path != Path::new("/proc"));
    let (ok, said) = run(&without_proc, "cat /proc/self/status");
    assert!(!ok, "`/proc` was left off the list: {said}");
}

/// A `shell-read` path beneath the working directory grants nothing of its own, so a link put
/// there leads nowhere.
///
/// note: its rule follows links, as `/bin` needs. Beneath a root a command may write, one command
/// could leave a link at its name and the next command's rule would grant reading wherever the
/// link led; the root grants reading the path anyway.
#[test]
fn a_shell_read_path_beneath_a_root_grants_nothing_of_its_own() {
    if !enforced() {
        return;
    }
    let outside = common::scratch("shell-read-outside");
    std::fs::write(outside.join("secret.txt"), "hunter2").expect("a file outside");
    let dir = common::workdir("shell-read-beneath");
    std::os::unix::fs::symlink(&outside, dir.join("tools"))
        .expect("a link in the working directory");

    let mut linked = sandbox(dir.clone(), true, Network::Shut);
    linked.shell_readable.push(dir.join("tools"));
    let (ok, said) = run(&linked, "cat tools/secret.txt");

    assert!(
        !ok,
        "a link beneath the working directory was followed: {said}"
    );
    assert!(!said.contains("hunter2"), "{said}");
}

/// `/proc` is readable, and the environment of the process that spawned a command is not.
///
/// note: the keys are taken out of a command's own environment, and `/proc/$PPID/environ` would
/// hand them straight back - `/proc` is in `SYSTEM`, and the parent is the program holding them.
/// What refuses it is Landlock rather than the file's mode: a confined process may not look into
/// one outside its domain, which is the access a process's environment is read under. Unconfined,
/// the same command reads it, and SECURITY.md says so.
#[test]
fn a_command_cannot_read_the_environment_of_the_program_that_ran_it() {
    if !enforced() {
        return;
    }
    let (ok, said) = run(
        &sandbox(common::workdir("environ"), true, Network::Shut),
        "cat /proc/self/environ > /dev/null && echo own && cat /proc/$PPID/environ > /dev/null",
    );
    assert!(said.contains("own"), "its own is readable: {said}");
    assert!(!ok, "the parent's environment was read: {said}");
}

/// A command cannot take a descriptor out of a process outside its domain, even one that lets
/// anybody trace it.
///
/// note: the sandbox holds a connection as it is made, and `pidfd_getfd` is a way to a connected
/// socket without making one: copy one some other process already has. What refuses it is Landlock, which lets a confined
/// process look into none outside its domain - Yama is out of it here, since the process holding
/// the socket asked it to let anybody in, and the same command unconfined is the proof.
#[test]
fn a_command_cannot_take_a_descriptor_from_a_process_outside_it() {
    // the descriptor it is refused is a socket, which this machine has to let it make first
    if !enforced() || !common::inet() {
        return;
    }
    use std::io::BufRead as _;

    // PR_SET_PTRACER, PR_SET_PTRACER_ANY
    let mut holding = Command::new("python3")
        .args([
            "-c",
            "import ctypes, os, socket, time
ctypes.CDLL(None).prctl(0x59616d61, ctypes.c_ulong(-1), 0, 0, 0)
held = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
print(os.getpid(), held.fileno(), flush=True)
time.sleep(30)",
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("python3 is here");
    let mut line = String::new();
    std::io::BufReader::new(holding.stdout.take().expect("stdout is a pipe"))
        .read_line(&mut line)
        .expect("it says what it holds");
    let (pid, fd) = line.trim().split_once(' ').expect("a pid and a descriptor");
    // pidfd_open and pidfd_getfd, numbered the same on x86_64 and aarch64
    let cmd = format!(
        "python3 -c \"
import ctypes
libc = ctypes.CDLL(None, use_errno=True)
pidfd = libc.syscall(434, {pid}, 0)
taken = libc.syscall(438, pidfd, {fd}, 0) if pidfd >= 0 else -1
print('took' if taken >= 0 else 'refused %d' % ctypes.get_errno())
\""
    );

    let unconfined = Command::new("sh")
        .args(["-c", &cmd])
        .output()
        .expect("sh is here");
    let (_, said) = run(
        &sandbox(common::workdir("pidfd"), true, Network::Shut),
        &cmd,
    );
    let _ = holding.kill();
    let _ = holding.wait();

    let unconfined = String::from_utf8_lossy(&unconfined.stdout);
    if !unconfined.contains("took") {
        eprintln!("skipped: this machine refuses it unconfined as well: {unconfined}");
        return;
    }
    assert!(
        said.contains("refused") && !said.contains("took"),
        "a descriptor was taken: {said}"
    );
}

#[test]
fn a_command_cannot_read_private_files_outside_it() {
    if !enforced() {
        return;
    }
    // outside the working directory *and* outside the system paths, which is the part somebody
    // installing this actually cares about
    //
    // note: a file this test made, rather than whatever `/home` happens to hold: a glob that
    // matched nothing failed with "No such file" whether or not anything was confined
    let private = common::scratch("read-private").join("secret.txt");
    std::fs::write(&private, "the secret").expect("a file to keep out");
    let cmd = format!("cat {}", private.display());
    let unconfined = std::process::Command::new("sh")
        .args(["-c", &cmd])
        .output()
        .expect("sh is here");
    assert!(
        String::from_utf8_lossy(&unconfined.stdout).contains("the secret"),
        "the file is readable unconfined, so a refusal below is the sandbox's"
    );

    let (ok, said) = run(&sandbox(common::workdir("read"), true, Network::Shut), &cmd);

    assert!(!ok, "reading outside the sandbox should fail: {said}");
    assert!(!said.contains("the secret"), "{said}");
    assert!(said.contains("Permission denied"), "{said}");
}

#[test]
fn a_command_cannot_write_outside_it() {
    if !enforced() {
        return;
    }
    // `/tmp` itself, which the sandbox does *not* open up: what a command gets instead is a
    // directory of its own, handed to it as `TMPDIR`
    //
    // note: the one path in this suite that is still in the temp directory rather than under
    // `common::scratch`, and it has to be - the claim is about the *temp directory* being closed
    // even though a writable one inside it is handed to the command, and a path under `target/`
    // would be testing something else. Nothing is left behind: the write is refused, which is
    // what the assertion below is
    let escape = std::env::temp_dir().join("kamchatka-escaped.txt");
    let _ = std::fs::remove_file(&escape);
    let (ok, said) = run(
        &sandbox(common::workdir("write-out"), true, Network::Shut),
        &format!("echo escaped > {}", escape.display()),
    );
    assert!(!ok, "the whole of /tmp is not writable: {said}");
    assert!(!escape.exists());

    let elsewhere = PathBuf::from("/etc/kamchatka-escaped.txt");
    let (ok_etc, said_etc) = run(
        &sandbox(common::workdir("write-etc"), true, Network::Shut),
        &format!("echo escaped > {}", elsewhere.display()),
    );
    assert!(!ok_etc, "writing to /etc should fail: {said_etc}");
    assert!(said_etc.contains("Permission denied"), "{said_etc}");
    assert!(!elsewhere.exists());

    // ... and a temporary file made the way a program actually makes one still works, or a
    // compiler would not run under this at all
    let (ok_tmp, said_tmp) = run(
        &sandbox(common::workdir("write-tmpdir"), true, Network::Shut),
        "echo scratch > \"$TMPDIR/t.txt\" && cat \"$TMPDIR/t.txt\"",
    );
    assert!(ok_tmp, "{said_tmp}");
    assert!(said_tmp.contains("scratch"), "{said_tmp}");
}

/// A command whose temporary directory could not be made is given no `TMPDIR`, rather than the one
/// it could not be made in.
#[test]
fn a_command_with_no_temporary_directory_is_given_no_tmpdir() {
    use std::os::unix::fs::PermissionsExt as _;

    if !enforced() {
        return;
    }
    let closed = common::scratch("closed-tmpdir");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o500)).expect("closed");
    if std::fs::create_dir(closed.join("probe")).is_ok() {
        eprintln!("skipped: a directory this cannot write in is one root can");
        return;
    }

    let output = common::command()
        .args(
            sandbox(common::workdir("no-tmpdir"), true, Network::Shut)
                .argv("printf %s \"${TMPDIR-none}\""),
        )
        .env("TMPDIR", &closed)
        .output()
        .expect("the binary under test is built");
    let said = String::from_utf8_lossy(&output.stdout);
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).expect("reopened");

    assert!(output.status.success(), "{said}");
    assert_eq!(said, "none");
}

/// Truncation is a write, and it does not go through `open`.
///
/// note: `truncate(2)` takes a path and never opens the file, so `WriteFile` does not cover it -
/// the kernel has a right of its own for it, from ABI 3. An access right the ruleset does not
/// *handle* is not restricted at all, so with the ruleset built on ABI 1 this call came back with
/// nothing to say and a file outside the working directory of nought bytes. GNU `truncate(1)`
/// opens the file and so was refused all along, which is exactly why nothing noticed.
#[test]
fn a_command_cannot_truncate_a_file_outside_the_working_directory() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("truncate");
    let outside = common::scratch("truncate-outside").join("whole.txt");
    std::fs::write(&outside, "the whole of it").expect("a file outside");

    let (_, said) = run(
        &sandbox(dir, true, Network::Shut),
        &format!(
            "python3 -c \"import os;os.truncate('{}',0)\" 2>&1 || echo refused",
            outside.display()
        ),
    );

    assert_eq!(
        std::fs::read_to_string(&outside).ok().as_deref(),
        Some("the whole of it"),
        "a file outside the working directory was emptied: {said}"
    );
    let _ = std::fs::remove_file(&outside);
}

/// And it still works where it is supposed to, which is what handling the right rather than
/// leaving it out costs: `from_all` grants it again on every writable path.
#[test]
fn a_command_can_truncate_a_file_inside_it() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("truncate-inside");
    let (ok, said) = run(
        &sandbox(dir.clone(), true, Network::Shut),
        "python3 -c \"import os;os.truncate('inside.txt',0)\" 2>&1",
    );

    assert!(ok, "{said}");
    assert_eq!(
        std::fs::metadata(dir.join("inside.txt"))
            .map(|m| m.len())
            .ok(),
        Some(0)
    );
}

#[test]
fn a_refused_write_stance_makes_the_working_directory_read_only() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("readonly");

    let (ok, said) = run(
        &sandbox(dir.clone(), false, Network::Shut),
        "echo x > nope.txt",
    );

    assert!(!ok, "{said}");
    assert!(said.contains("Permission denied"), "{said}");
    assert!(!dir.join("nope.txt").exists());
    // ... and reading still works, or the shell would be useless
    let (ok, said) = run(&sandbox(dir, false, Network::Shut), "cat inside.txt");
    assert!(ok && said.contains("hello"), "{said}");
}

/// A refusal of `fs:write` reaches the paths `--sandbox-write` opened as well as the working
/// directory: the command can read them and not write them, and the confinement says so.
///
/// note: through `Sandbox::of`, which is where the policy becomes a confinement, rather than a
/// `Sandbox` built by hand. `fs` was already refused the write there, so a shell that could still
/// make one was the two tools disagreeing about one path.
#[test]
fn a_refused_write_stance_reaches_the_paths_opened_for_writing() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("readonly-extra");
    let opened = common::scratch("readonly-extra-opened");
    std::fs::write(opened.join("there.txt"), "there\n").expect("a file to read");

    let policy = Careful::new();
    policy.set(&Subject::Capability(Capability::fs("write")), Verdict::Deny);
    let sandbox = Sandbox::of(
        &policy,
        &Roots {
            writable: vec![opened.clone()],
            ..Roots::new(dir)
        },
        false,
    );

    assert!(sandbox.writable.is_empty(), "{sandbox}");
    assert!(
        sandbox
            .to_string()
            .contains(&format!("{} read-only", opened.display())),
        "{sandbox}"
    );
    let (ok, said) = run(
        &sandbox,
        &format!("echo x > {}", opened.join("nope.txt").display()),
    );
    assert!(!ok && said.contains("Permission denied"), "{said}");
    assert!(!opened.join("nope.txt").exists());
    let (ok, said) = run(
        &sandbox,
        &format!("cat {}", opened.join("there.txt").display()),
    );
    assert!(ok && said.contains("there"), "{said}");
}

#[test]
fn a_refused_network_is_refused_by_the_kernel_rather_than_by_reading_the_command() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("network");

    // the sandbox refuses the connection, whatever the command was written as
    {
        let network = Network::Shut;
        // the way a model asks for the network, which a policy reading the command would also
        // catch
        let (ok, said) = run(
            &sandbox(dir.clone(), true, network),
            "curl -sS --max-time 5 https://example.com",
        );
        assert!(!ok, "{network:?}: {said}");

        // ... and the way it asks after being refused, which no policy reading a command line
        // catches. This is the case that made the sandbox worth having: a live model did exactly
        // this
        let (ok, said) = run(
            &sandbox(dir.clone(), true, network),
            "python3 -c \"import urllib.request; urllib.request.urlopen('https://example.com')\"",
        );
        assert!(
            !ok,
            "{network:?}: the second way round has to fail too: {said}"
        );
        // it never gets as far as a connection: looking the name up reaches the network too, and
        // the refusal of that reads as a lookup failing - which is why `shell` says what it was
        assert!(said.contains("name resolution"), "{network:?}: {said}");
    }
}

/// An `AF_SMC` socket is refused under a refused network, as an internet socket is.
///
/// note: any process can open one, and its `connect` to an internet address falls back to plain
/// TCP when the other end does not speak SMC, on the kernel's own socket rather than the command's.
/// So the family is refused outright. Loopback and a listener this test holds, so what it checks is the confinement
/// rather than whether this machine has a network; skipped where the kernel has no SMC.
#[test]
fn an_smc_socket_is_refused_under_a_refused_network() {
    if !enforced() || !gated() {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    listener
        .set_nonblocking(true)
        .expect("a listener that can be looked at");
    let port = listener.local_addr().expect("it is bound").port();

    let cmd = format!(
        "python3 -c \"
import ctypes, socket, struct
libc = ctypes.CDLL(None, use_errno=True)
fd = libc.socket(43, socket.SOCK_STREAM, 0)
if fd < 0:
    print('refused', ctypes.get_errno())
else:
    at = struct.pack('<HH4s8x', socket.AF_INET, socket.htons({port}), socket.inet_aton('127.0.0.1'))
    print('connected' if libc.connect(fd, at, len(at)) == 0 else 'no connection')
\" 2>&1"
    );
    // asked unconfined first: sandlock refuses the family with `EAFNOSUPPORT`, the answer of a
    // kernel with no SMC, so the refusal under it cannot be what says the kernel has none
    let unconfined = std::process::Command::new("sh")
        .args(["-c", &cmd])
        .output()
        .expect("sh is here");
    let unconfined = String::from_utf8_lossy(&unconfined.stdout).into_owned();
    if unconfined.contains("refused") {
        eprintln!("skipped: no SMC socket here even unconfined: {unconfined}");
        return;
    }
    // and what the unconfined one reached is not the confined one's
    while listener.accept().is_ok() {}

    let (_, said) = run(&sandbox(common::workdir("smc"), true, Network::Shut), &cmd);
    assert!(
        listener.accept().is_err(),
        "a confined command reached a port through SMC: {said}"
    );
    assert!(said.contains("refused"), "{said}");
}

/// A socket in any family that can leave the machine is refused, and a netlink one is opened.
///
/// note: through a command, so that what is checked is the sandbox a command gets. sandlock refuses
/// the family with `EAFNOSUPPORT`, the answer of a kernel that does not have it, so each family is
/// opened unconfined first, and one this machine cannot open at all is skipped rather than passing
/// for the wrong reason.
///
/// note: `AF_RXRPC` sends datagrams to internet addresses, and `AF_VSOCK` reaches the host from
/// inside a virtual machine; any process can open either. Netlink is the other side of the same list: `getifaddrs` opens one, and it reaches
/// nothing past this kernel.
#[test]
fn a_socket_that_can_leave_the_machine_is_refused_by_a_shut_gate() {
    if !enforced() || !gated() {
        return;
    }
    let opening = |family: i32, kind: i32, protocol: i32| {
        format!(
            "python3 -c \"
import socket
try:
    socket.socket({family}, {kind}, {protocol})
    print('opened')
except OSError as e:
    print('refused', e.errno)
\" 2>&1"
        )
    };
    for (name, family, kind, protocol, opens) in [
        ("RDS", libc::AF_RDS, libc::SOCK_SEQPACKET, 0, false),
        (
            "RxRPC",
            libc::AF_RXRPC,
            libc::SOCK_DGRAM,
            libc::AF_INET,
            false,
        ),
        ("vsock", libc::AF_VSOCK, libc::SOCK_STREAM, 0, false),
        ("Bluetooth", libc::AF_BLUETOOTH, libc::SOCK_STREAM, 0, false),
        ("netlink", libc::AF_NETLINK, libc::SOCK_RAW, 0, true),
    ] {
        let cmd = opening(family, kind, protocol);
        let here = Command::new("sh")
            .arg("-c")
            .arg(&cmd)
            .output()
            .expect("sh is here");
        if !String::from_utf8_lossy(&here.stdout).contains("opened") {
            eprintln!("skipped {name}: no such socket here, confined or not");
            continue;
        }

        let (_, said) = run(
            &sandbox(common::workdir("gate-families"), true, Network::Shut),
            &cmd,
        );
        // note: refused as a family the kernel does not have, `EAFNOSUPPORT`: sandlock refuses
        // every family but inet, unix and netlink, whatever the network
        match opens {
            false => assert!(
                said.contains("refused") && !said.contains("opened"),
                "{name}: a shut gate let the socket open: {said}"
            ),
            true => assert!(said.contains("opened"), "{name}: {said}"),
        }
    }
}

/// A confined command cannot write `/dev/shm`, which every process of the person's shares.
///
/// note: `/dev` is reached through [`DEVICES`](kamchatka::sandbox::DEVICES) and nothing else, so
/// a file in the shared memory of the person's other processes is out of reach. The control is the
/// same write unconfined, or a machine where `/dev/shm` is not writable at all would pass this.
#[test]
fn a_confined_command_cannot_write_shared_memory() {
    if !enforced() {
        return;
    }
    let made = PathBuf::from(format!("/dev/shm/kamchatka-test-{}", std::process::id()));
    if std::fs::write(&made, "mine").is_err() {
        eprintln!("skipped: /dev/shm is not writable here, confined or not");
        return;
    }
    std::fs::remove_file(&made).expect("the control is taken away again");

    let (ok, said) = run(
        &sandbox(common::workdir("shm"), true, Network::Shut),
        &format!("echo theirs > {}", made.display()),
    );
    let written = made.exists();
    let _ = std::fs::remove_file(&made);
    assert!(!ok, "{said}");
    assert!(!written, "a confined command wrote into /dev/shm: {said}");
}

/// A datagram to a port this test holds, sent from a confined command; what arrived, if anything.
///
/// note: loopback rather than a DNS query, so what it checks is the confinement rather than
/// whether this machine has a network at all.
fn datagram(network: Network, name: &str) -> (bool, String, Option<Vec<u8>>) {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("a port");
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("a timeout, so a refused datagram is an answer rather than a hang");
    let port = socket.local_addr().expect("it is bound").port();

    let (ok, said) = run(
        &sandbox(common::workdir(name), true, network),
        &format!(
            "python3 -c \"import socket; socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\
             .sendto(b'out', ('127.0.0.1', {port}))\" 2>&1"
        ),
    );
    let mut buf = [0u8; 8];
    let arrived = socket
        .recv_from(&mut buf)
        .ok()
        .map(|(read, _)| buf[..read].to_vec());

    (ok, said, arrived)
}

/// ... and where there is one, the same datagram is refused, which is what lets the words say no
/// network.
#[test]
fn a_shut_gate_refuses_a_datagram_as_well_as_a_connection() {
    if !gated() {
        return;
    }
    let (ok, said, arrived) = datagram(Network::Shut, "udp-shut");

    assert!(!ok, "{said}");
    assert!(said.contains("Permission denied"), "{said}");
    assert_eq!(arrived, None, "a datagram got out past a shut gate");
    let said = sandbox(PathBuf::from("/w"), true, Network::Shut).to_string();
    assert!(said.ends_with("no network"), "{said}");
    // and the one directory a command may write wherever the working directory is read-only
    assert!(said.contains("its own `$TMPDIR` read-write"), "{said}");
}

/// Where Landlock confines and the kernel can hold a call, the probe finds the gate.
///
/// note: every other test of the gate asks the probe first and skips where it says no, so a gate
/// that never went on would read as a machine without one and pass the lot. Here the probe's no is
/// the failure - and what the program does with that no is leave every session reading command
/// lines for program names.
///
/// note: skipped in a process already under a seccomp filter, which is where a suite run from
/// kamchatka's own shell is: the kernel refuses a second listener below a filter that has one.
#[test]
fn the_probe_finds_the_gate_wherever_the_kernel_can_hold_a_call() {
    if !enforced() {
        return;
    }
    let status = std::fs::read_to_string("/proc/self/status").expect("linux says");
    let filtered = status
        .lines()
        .find_map(|line| line.strip_prefix("Seccomp:"))
        .is_some_and(|mode| mode.trim() != "0");
    if filtered {
        eprintln!("skipped: this process is under a filter already");
        return;
    }
    assert!(
        available().gated,
        "the kernel can hold a call here and the probe says the gate did not go on"
    );
}

/// A sandbox asked for below one that already holds says it did not take, and runs nothing.
///
/// note: this is the program run from its own shell. The kernel gives a process one listener and
/// refuses a second below it, and what the inner run owes that refusal is the sentence saying so,
/// the same as for any sandbox that did not take.
#[test]
fn a_gate_below_a_gate_says_it_did_not_go_on_and_runs_nothing() {
    if !gated() {
        return;
    }
    let dir = common::workdir("gate-below-gate");
    let program = common::program();
    let inner = std::iter::once(program.clone().into_os_string())
        .chain(sandbox(dir.clone(), true, Network::Shut).argv("echo reached"))
        .map(|arg| format!("'{}'", arg.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ");
    let mut outer = sandbox(dir, true, Network::Shut);
    outer
        .readable
        .push(program.parent().expect("in a directory").to_path_buf());

    let (ok, said) = run(&outer, &inner);

    assert!(!ok, "{said}");
    assert!(said.contains("the sandbox did not take"), "{said}");
    assert!(!said.contains("reached"), "{said}");
}

/// What a confined command connects to, in the one spelling every one of these tests uses.
fn connect_to(socket: &Path) -> String {
    format!(
        "python3 -c \"import socket; socket.socket(socket.AF_UNIX).connect('{}')\" 2>&1",
        socket.display()
    )
}

/// The hole the UDP one is measured against, and the one that was worth closing: a datagram
/// carries bytes out, where a socket carries a *command* out.
///
/// note: this was live. Under a confinement that refused it the home directory directly,
/// `systemd-run --user` over `/run/user/<uid>/bus` read and wrote there anyway, because the work
/// was done by a process that was never in the domain. The session bus, the compositor and the
/// container daemon are each a pathname socket under `/run`, which is readable because the system
/// directories are - and Landlock has no right a `connect` to one is judged by below ABI 9 (Linux
/// 7.1), so there the ruleset is not consulted about any of them. sandlock's supervisor is.
#[test]
fn a_command_cannot_connect_to_a_unix_socket_it_could_not_write_to() {
    if !enforced() {
        return;
    }
    let outside = common::scratch("connect-outside").join("s.sock");
    let listening = UnixListener::bind(&outside).expect("a socket outside the working directory");

    let (ok, said) = run(
        &sandbox(common::workdir("connect"), true, Network::Shut),
        &connect_to(&outside),
    );

    assert!(
        !ok,
        "a socket outside the working directory was connected to: {said}"
    );
    assert!(said.contains("Permission denied"), "{said}");
    drop(listening);
}

/// And it still works where the command may write, which is what the rule costs: the socket a
/// session listens on is in a directory somebody handed it read-write, and a confinement that
/// refused that would take the session with it.
#[test]
fn a_command_can_connect_to_one_it_could_have_written() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("connect-inside");
    let inside = dir.join("s.sock");
    let listening = UnixListener::bind(&inside).expect("a socket in the working directory");

    let (ok, said) = run(&sandbox(dir, true, Network::Shut), &connect_to(&inside));

    assert!(ok, "{said}");
    drop(listening);
}

/// A socket named relative to the command's directory is reached on every kernel: from Linux 7.1
/// Landlock judges the `connect` and the command makes it, and below, sandlock's supervisor
/// resolves the path from the command's own directory rather than this process's.
#[test]
fn a_socket_named_by_a_relative_path_is_reached() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("connect-relative");
    let listening =
        UnixListener::bind(dir.join("s.sock")).expect("a socket in the working directory");

    let (ok, said) = run(
        &sandbox(dir, true, Network::Shut),
        &connect_to(Path::new("s.sock")),
    );

    assert!(ok, "{said}");
    drop(listening);
}

/// And so is a datagram sent to one, which sandlock's supervisor sends on every kernel, because
/// the network gate holds every send.
///
/// note: the same path from a directory beside it, the one the command may not write, is refused,
/// so the supervisor resolves from the command's directory and still holds what it finds to the
/// rule.
#[test]
fn a_datagram_to_a_socket_named_by_a_relative_path_is_delivered() {
    if !enforced() {
        return;
    }
    let root = common::scratch("send-relative");
    let (dir, beside) = (root.join("work"), root.join("beside"));
    for made in [&dir, &beside] {
        std::fs::create_dir_all(made).expect("a directory for the socket");
    }
    let listening =
        UnixDatagram::bind(dir.join("d.sock")).expect("a socket in the working directory");
    listening
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("a timeout on the socket");
    let refused = UnixDatagram::bind(beside.join("d.sock")).expect("a socket beside it");
    let send_to = |socket: &str| {
        format!(
            "python3 -c \"import socket; socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)\
             .sendto(b'{socket}', '{socket}')\" 2>&1"
        )
    };

    let (ok, said) = run(
        &sandbox(dir.clone(), true, Network::Shut),
        &send_to("d.sock"),
    );

    assert!(ok, "{said}");
    let mut got = [0; 16];
    let len = listening.recv(&mut got).expect("the datagram arrived");
    assert_eq!(&got[..len], b"d.sock");

    let (ok, said) = run(
        &sandbox(dir, true, Network::Shut),
        &send_to("../beside/d.sock"),
    );

    assert!(
        !ok,
        "a socket the command may not write was sent to: {said}"
    );
    assert!(said.contains("Permission denied"), "{said}");
    drop(refused);
}

/// A socket the command may read the path of and not write is refused all the same: a
/// `shell-read` path, as `/run/systemd/resolve` is, or a `--sandbox-read` one.
///
/// note: the connection is held to the writing half of the ruleset, so reading the directory a
/// socket is in buys nothing. A list that opened a daemon's directory for reading must not open the
/// daemon.
#[test]
fn a_command_cannot_connect_to_a_socket_it_may_only_read() {
    if !enforced() {
        return;
    }
    let readable = common::scratch("connect-readable");
    let socket = readable.join("s.sock");
    let listening = UnixListener::bind(&socket).expect("a socket outside the working directory");

    for granted in ["shell-read", "sandbox-read"] {
        let mut read_only = sandbox(
            common::workdir("connect-readable-work"),
            true,
            Network::Shut,
        );
        match granted {
            "shell-read" => read_only.shell_readable.push(readable.clone()),
            _ => read_only.readable.push(readable.clone()),
        }
        let (ok, said) = run(&read_only, &connect_to(&socket));

        assert!(
            !ok,
            "{granted}: a socket that may only be read was connected to: {said}"
        );
        assert!(said.contains("Permission denied"), "{granted}: {said}");
    }
    drop(listening);
}

/// An abstract unix socket made outside the confinement is refused, and one the command makes
/// itself is not.
///
/// note: an abstract socket has no path, so the right the two tests above are about never
/// reaches it - and the X server listens on one, `@/tmp/.X11-unix/X0`, taking a connection from
/// any process of the user's without a cookie. A live session connected to it from a confined
/// shell: a connection that can type into the person's terminal is the whole of the boundary.
#[test]
fn a_command_cannot_connect_to_an_abstract_socket_made_outside_it() {
    use std::os::linux::net::SocketAddrExt as _;

    if !enforced() {
        return;
    }
    if !kamchatka::sandbox::confines_abstract_sockets() {
        eprintln!("skipped: no Landlock scope for an abstract socket here, which is ABI 6");
        return;
    }
    let name = format!("kamchatka-test-{}", std::process::id());
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes())
        .expect("an abstract name");
    let listening = UnixListener::bind_addr(&address).expect("an abstract socket outside it");
    let connect = |name: &str| {
        format!(
            "python3 -c \"import socket; socket.socket(socket.AF_UNIX).connect(b'\\\\0{name}'); \
             print('reached' * 2)\" 2>&1"
        )
    };

    let unconfined = Command::new("sh")
        .args(["-c", &connect(&name)])
        .output()
        .expect("sh is here");
    assert!(
        String::from_utf8_lossy(&unconfined.stdout).contains("reachedreached"),
        "the socket is there to be refused: {unconfined:?}"
    );
    let (ok, said) = run(
        &sandbox(common::workdir("abstract"), true, Network::Shut),
        &connect(&name),
    );
    assert!(!ok && said.contains("Operation not permitted"), "{said}");
    drop(listening);

    // and one the command made itself is in its own confinement, so it answers
    let (ok, said) = run(
        &sandbox(common::workdir("abstract-own"), true, Network::Shut),
        "python3 -c \"import socket
own = socket.socket(socket.AF_UNIX); own.bind(b'\\0kamchatka-own'); own.listen()
socket.socket(socket.AF_UNIX).connect(b'\\0kamchatka-own'); print('reached' * 2)\"",
    );
    assert!(ok && said.contains("reachedreached"), "{said}");
}

/// A read-only working directory is read-only for this too, and a path opened up for reading
/// alone stays that way.
///
/// note: connecting is the writing half of the rule rather than the reading half, because what
/// comes back from a socket is whatever the process behind it was willing to do. A `--sandbox-read`
/// path that let a command drive a daemon would be the one flag in here that does not mean what
/// it says.
#[test]
fn reading_a_path_is_not_connecting_to_a_socket_in_it() {
    if !enforced() {
        return;
    }
    let opened = common::scratch("connect-read-opened");
    let socket = opened.join("s.sock");
    let listening = UnixListener::bind(&socket).expect("a socket in the readable directory");

    let mut readable = sandbox(common::workdir("connect-read"), true, Network::Shut);
    readable.readable = vec![opened];
    let (ok, said) = run(&readable, &connect_to(&socket));

    assert!(
        !ok,
        "a socket in a path opened for reading alone was connected to: {said}"
    );
    assert!(said.contains("Permission denied"), "{said}");
    // and what the shell says about it, on the line `docker` writes - Python's names no path. The
    // path is one the session reads, which used to be taken for the socket's own permissions and
    // left without a word
    let note = readable
        .note_for(&format!(
            "dial unix {}: connect: permission denied\n",
            socket.display()
        ))
        .expect("a refused connection is the confinement's");
    assert!(
        note.contains(&format!("{} is a socket", socket.display())),
        "{note}"
    );
    drop(listening);
}

/// Two paths can be opened up in one flag, and both of them arrive.
///
/// note: through the program rather than through `Reach`, because what was in doubt is the
/// argument: `--sandbox-write` took one value per use, so two paths meant saying it twice and
/// `--sandbox-write a b` quietly read `b` as the message to send. It takes a comma-separated list
/// now, the way `--auto-allow` and `--auto-deny` do, and this asks the program what it ended up
/// with - `shell` names the paths that were opened up in its own description, so `/tools` is the
/// answer without a model anywhere.
#[test]
fn two_paths_go_in_as_one_flag() {
    if !enforced() {
        return;
    }

    let mut child = common::no_model()
        .args([
            "-m",
            "nothing-serves-this",
            "--no-record",
            "--sandbox-write",
            "/usr/share,/usr/include",
            "--sandbox-read",
            "/usr/lib,/usr/bin",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin is a pipe");
        stdin.write_all(b"/tools\n").expect("the line was not sent");
    }
    let out = child.wait_with_output().expect("the program never ended");
    let said = String::from_utf8_lossy(&out.stderr);

    for path in [
        "/usr/share read-write",
        "/usr/include read-write",
        "/usr/lib read-only",
        "/usr/bin read-only",
    ] {
        assert!(said.contains(path), "`{path}` did not arrive: {said}");
    }
}

/// A path opened up through a link is opened up where the link pointed when the session started.
///
/// note: a root is used only while no link stands on the way to it, so one named through a link -
/// a toolchain kept on another disk, say - would reach nothing if it were taken as typed. It is
/// resolved once, at the start, which is what `shell`'s own description names.
#[test]
fn a_root_named_through_a_link_is_opened_where_it_points() {
    if !enforced() {
        return;
    }
    let base = common::scratch("root-through-link")
        .canonicalize()
        .expect("it exists");
    let (real, named) = (base.join("real"), base.join("named"));
    std::fs::create_dir_all(&real).expect("a directory");
    std::os::unix::fs::symlink(&real, &named).expect("a link to it");

    let mut child = common::no_model()
        .args(["-m", "nothing-serves-this", "--no-record", "--sandbox-read"])
        .arg(&named)
        .current_dir(common::scratch("root-through-link-work"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin is a pipe");
        stdin.write_all(b"/tools\n").expect("the line was not sent");
    }
    let out = child.wait_with_output().expect("the program never ended");
    let said = String::from_utf8_lossy(&out.stderr);

    let opened = format!("{} read-only", real.display());
    assert!(said.contains(&opened), "`{opened}` did not arrive: {said}");
}

/// A kernel whose one tool is the confined `shell`, answering with a fixed script.
///
/// note: through the tool rather than the binary, because what a confined command leaves behind is
/// removed by whoever *spawned* it, and a test that started the sandbox itself would be checking
/// nobody's work but its own.
fn confined_agent(workdir: &Path, script: impl IntoIterator<Item = ModelResponse>) -> Kernel {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(script)));
    kernel.set_policy(Arc::new(AllowAll));
    kernel.add_tool(Arc::new(Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: workdir.to_path_buf(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    }));

    kernel
}

#[tokio::test]
async fn a_command_takes_its_temporary_directory_with_it() {
    if !enforced() {
        return;
    }
    let kernel = confined_agent(
        &common::workdir("scratch"),
        [
            ModelResponse::tool_calls(vec![call(
                "1",
                "shell",
                json!({ "cmd": "printf %s \"$TMPDIR\"" }),
            )]),
            ModelResponse::text("done"),
        ],
    );
    kernel.push(ContextItem::user("go"));
    kernel.turn().await.expect("the turn runs");

    let said = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .map(|item| item.content.to_text().into_owned())
        .expect("the shell answered");
    let prefix = format!("{}/kamchatka-", std::env::temp_dir().display());
    let scratch = said
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| {
            panic!("the command should have been given a TMPDIR of its own: {said}")
        });

    assert!(
        !Path::new(scratch).exists(),
        "{scratch} outlived the command it was made for"
    );
}

/// A call dropped while its command runs takes the command's temporary directory with it, as it
/// takes the command.
#[tokio::test]
async fn a_dropped_call_takes_its_temporary_directory_with_it() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("dropped-scratch");
    let shell = Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };
    let args = json!({ "cmd": "printf %s \"$TMPDIR\" > where.txt; sleep 20" });

    let dropped = tokio::time::timeout(
        Duration::from_secs(2),
        shell.invoke(&call("1", "shell", args), OutputSink::disconnected()),
    )
    .await;
    assert!(
        dropped.is_err(),
        "the command was meant to still be running"
    );

    let scratch = std::fs::read_to_string(dir.join("where.txt")).expect("the command said where");
    assert!(scratch.contains("kamchatka-"), "{scratch}");
    assert!(
        !Path::new(&scratch).exists(),
        "{scratch} outlived the call it was made for"
    );
}

#[tokio::test]
async fn a_stopped_command_stops_and_says_so_at_once() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("interrupt");
    let kernel = confined_agent(
        &dir,
        [
            // three processes: the shell, what it is waiting on, and one of its own that would
            // outlive it. `carried-on.txt` is how a command that carried on regardless says so
            // afterwards, and `started.txt` says all three are there to be stopped
            ModelResponse::tool_calls(vec![call(
                "1",
                "shell",
                json!({ "cmd": "(sleep 2; touch carried-on.txt) & touch started.txt; sleep 20" }),
            )]),
            ModelResponse::text("stopped"),
        ],
    );
    kernel.push(ContextItem::user("go"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });
    // an interrupt before the command is running stops nothing, and would pass for one that
    // stopped everything
    let waited = std::time::Instant::now();
    while !dir.join("started.txt").exists() {
        assert!(
            waited.elapsed() < Duration::from_secs(10),
            "the command never started"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    kernel.interrupt();

    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("a stopped command answers now, not when whatever it started has finished")
        .expect("the turn is not a panic")
        .expect("an interrupted turn is not a failed one");

    // ... and everything the command started is gone with it, rather than left running with
    // nothing watching it. A confinement that ran the shell under a helper got the first half of
    // this wrong; a kill addressed to the shell alone gets the second half wrong
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(
        !dir.join("carried-on.txt").exists(),
        "the command outlived the call it was stopped in"
    );
}

/// A path opened for reading is readable and is not writable.
///
/// note: what sends most people here is a toolchain. `cargo` is a rustup shim, rustup keeps its
/// settings under `$HOME`, and `$HOME` is not a system directory - so a confined `cargo --version`
/// came back `could not read settings file: Permission denied` and a live model spent six calls
/// hunting for a compiler that was installed all along. Opening `~/.rustup` read-*write* would
/// have fixed that and handed the model the ability to replace the toolchain it was about to run.
#[test]
fn a_path_opened_for_reading_is_not_a_path_that_can_be_written() {
    if !enforced() {
        return;
    }
    let outside = common::workdir("read-only-extra");
    std::fs::write(outside.join("settings.toml"), "default = stable").expect("something to read");

    let mut sandbox = sandbox(common::workdir("read-only-home"), true, Network::Shut);
    sandbox.readable = vec![outside.clone()];

    let (ok, said) = run(
        &sandbox,
        &format!("cat {}/settings.toml", outside.display()),
    );
    assert!(ok, "a read-only path is readable: {said}");
    assert!(said.contains("default = stable"), "{said}");

    let (ok, said) = run(
        &sandbox,
        &format!("echo mine > {}/settings.toml", outside.display()),
    );
    assert!(!ok, "a read-only path is not writable: {said}");
    assert!(said.contains("Permission denied"), "{said}");
    assert_eq!(
        std::fs::read_to_string(outside.join("settings.toml")).expect("it is still there"),
        "default = stable",
    );

    // and truncation, which does not go through `open` and needs its own right to refuse
    let (ok, said) = run(
        &sandbox,
        &format!(
            "python3 -c \"import os; os.truncate('{}/settings.toml', 0)\"",
            outside.display()
        ),
    );
    assert!(!ok, "a read-only path cannot be truncated either: {said}");
    assert_eq!(
        std::fs::read_to_string(outside.join("settings.toml")).expect("it is still there"),
        "default = stable",
    );
}

/// Git is handed a configuration it can read, because an unreadable one is fatal to it.
///
/// note: the trap this exists for is that `access(2)` under Landlock still answers from the file's
/// own permissions. Git asks whether `~/.gitconfig` is readable, is told yes, opens it, gets
/// `EACCES`, and takes the *unreadable configuration* branch rather than the *no configuration*
/// branch: `fatal: unknown error occurred while reading the configuration files`, exit 128, and
/// every git command in the session dead. Not a warning - a coding agent that cannot run `git log`.
#[test]
fn git_is_not_killed_by_a_configuration_it_cannot_read() {
    if !enforced() {
        return;
    }
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git here");
        return;
    }

    // a home of its own, out of reach like the real one, with a configuration in it that exists.
    // A file that is merely absent is not the case that breaks git
    let home = common::workdir("git-home");
    std::fs::write(home.join(".gitconfig"), "[user]\n\tname = someone\n").expect("a configuration");

    let dir = common::workdir("git-repo");
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "one",
        ],
    ] {
        let done = Command::new("git")
            .args(&args)
            .current_dir(&dir)
            .env("HOME", &home)
            .output()
            .expect("git runs");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    let confined = Sandbox {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };
    let said = git_says(&confined, &home, None, "git log -n 1 --oneline");
    assert!(said.contains("one"), "{said}");
    assert!(
        !said.contains("fatal"),
        "an unreadable configuration is not git's problem to solve: {said}"
    );

    // ... and opened up, it is git's own configuration again rather than nothing
    let mut opened = confined.clone();
    opened.readable = vec![home.join(".gitconfig")];
    let said = git_says(&opened, &home, None, "git config --get user.name");
    assert_eq!(
        said.trim(),
        "someone",
        "a configuration in reach is not thrown away"
    );
}

/// Git is not killed by a configuration in `GIT_CONFIG_GLOBAL` either, which is where a person or
/// a wrapper script can put one.
///
/// note: the same trap, reached by the other door. The override is asked for and given out of
/// reach, git asks whether that path is readable, is told yes, opens it, gets `EACCES` and takes
/// the *unreadable configuration* branch. `git log` came back `fatal: unknown error occurred
/// while reading the configuration files` for every command in the session, and a person who
/// points the variable at something has no reason to expect a sandbox to override it.
#[test]
fn git_is_not_killed_by_a_configuration_named_in_the_environment() {
    if !enforced() {
        return;
    }
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git here");
        return;
    }

    // the file exists, is readable to whoever runs this, and is out of reach to the command: the
    // only thing standing between the two is the ruleset
    let elsewhere = common::workdir("git-elsewhere");
    let named = elsewhere.join("gitconfig");
    std::fs::write(&named, "[user]\n\tname = someone\n").expect("a configuration");

    let dir = common::workdir("git-repo-named");
    // a commit in it, so that `git log` has something to print and every `fatal` it says is about
    // the configuration rather than about an empty history
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "one",
        ],
    ] {
        let done = Command::new("git")
            .args(&args)
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    let confined = sandbox(dir, true, Network::Shut);
    let said = git_says(
        &confined,
        &elsewhere,
        Some(&named),
        "git log -n 1 --oneline",
    );
    assert!(said.contains("one"), "{said}");
    assert!(
        !said.contains("fatal"),
        "a configuration out of reach is not git's problem to solve, whichever hand it was given \
         in: {said}"
    );

    // ... and where it is in reach, it is the configuration the command is given, because that is
    // what the person naming it asked for
    let mut opened = confined.clone();
    opened.readable = vec![named.clone()];
    let said = git_says(
        &opened,
        &elsewhere,
        Some(&named),
        "git config --get user.name",
    );
    assert_eq!(
        said.trim(),
        "someone",
        "a configuration somebody pointed at is not thrown away for a command that could have had \
         it"
    );
}

/// Runs `git` under `confined` with `GIT_CONFIG_GLOBAL` set to `named`, and says what it said.
fn git_says(confined: &Sandbox, home: &Path, named: Option<&Path>, git: &str) -> String {
    let mut command = common::command();
    command
        .args(confined.argv(git))
        .env("HOME", home)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    match named {
        Some(named) => {
            command.env("GIT_CONFIG_GLOBAL", named);
        }
        None => {
            command.env_remove("GIT_CONFIG_GLOBAL");
        }
    }

    let child = command.spawn().expect("the binary under test is built");
    let child = child.wait_with_output().expect("it was spawned");

    format!(
        "{}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    )
}

/// ... and the `shell` tool actually puts it in front of the model.
#[tokio::test]
async fn the_shell_tool_accounts_for_a_refusal_it_caused() {
    if !enforced() {
        return;
    }
    // outside the working directory and outside the system paths, readable by whoever runs this,
    // so that the only thing standing between the command and the file is the ruleset
    let elsewhere = common::workdir("out-of-reach");
    let secret = elsewhere.join("secret.txt");
    std::fs::write(&secret, "hunter2").expect("something to be refused");

    let kernel = confined_agent(
        &common::workdir("accounted"),
        [
            ModelResponse::tool_calls(vec![call(
                "1",
                "shell",
                json!({ "cmd": format!("cat {}", secret.display()) }),
            )]),
            ModelResponse::text("done"),
        ],
    );
    kernel.push(ContextItem::user("go"));
    kernel.turn().await.expect("the turn runs");

    let said = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .map(|item| item.content.to_text().into_owned())
        .expect("the shell answered");

    assert!(said.contains("Permission denied"), "{said}");
    assert!(
        said.contains(&secret.display().to_string())
            && said.contains("outside what this session reaches"),
        "the model has no other way to tell a boundary from a protected file: {said}"
    );
    // and near the top, where an output limit cutting from the end cannot take it
    let (status, rest) = said.split_once('\n').expect("a status line");
    assert!(status.starts_with("exit: 1"), "{status}");
    assert!(
        rest.starts_with('['),
        "the note comes before the output: {said}"
    );
}

/// A job a command left running keeps its temporary directory until it is done, and the directory
/// is removed then.
///
/// note: it waits for the test to say the call is over, rather than for a length of time, so the
/// write it makes then is one made after the call. Removed at the end of the call, the directory
/// was gone under the job, and its write failed.
#[tokio::test]
async fn a_job_left_running_keeps_its_temporary_directory_until_it_is_done() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("scratch-outlives-the-call");
    let shell = Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let said = through(
        &shell,
        "(for _ in $(seq 200); do [ -e over ] && break; sleep 0.05; done; \
          echo late > \"$TMPDIR/late.txt\" && cp \"$TMPDIR/late.txt\" done.txt) \
          >/dev/null 2>&1 & printf %s \"$TMPDIR\"",
    )
    .await;
    let tmpdir = PathBuf::from(said.lines().last().expect("it said where"));
    assert!(
        tmpdir.starts_with(std::env::temp_dir()) && tmpdir.is_dir(),
        "gone while the job runs: {said}"
    );
    std::fs::write(dir.join("over"), "").expect("the signal goes in");

    let waited = std::time::Instant::now();
    while !(dir.join("done.txt").exists() && !tmpdir.exists()) {
        assert!(
            waited.elapsed() < Duration::from_secs(20),
            "the job wrote {:?}, and the directory is {}",
            std::fs::read_to_string(dir.join("done.txt")).ok(),
            match tmpdir.exists() {
                true => "still there",
                false => "gone",
            }
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("done.txt")).expect("it was written"),
        "late\n"
    );
}

/// ... and says nothing about one in the command's own temporary directory, which the ruleset
/// grants what it grants the working directory.
///
/// note: through the tool, because only whoever spawned the command knows which directory it was
/// given. The socket's refusal is spelled the way `docker` spells one, since Python's names no path.
#[tokio::test]
async fn a_refusal_in_the_commands_own_temporary_directory_is_its_own() {
    if !enforced() {
        return;
    }
    let shell = Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: common::workdir("scratch-refusal"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let said = through(
        &shell,
        "f=\"$TMPDIR/own.txt\"; echo mine > \"$f\"; chmod 000 \"$f\"; cat \"$f\"",
    )
    .await;
    assert!(said.contains("Permission denied"), "{said}");
    assert!(!said.contains("outside what this session"), "{said}");

    let said = through(
        &shell,
        "python3 -c \"
import os, socket, sys
path = os.environ['TMPDIR'] + '/s.sock'
listening = socket.socket(socket.AF_UNIX)
listening.bind(path)
listening.listen()
os.chmod(path, 0)
try: socket.socket(socket.AF_UNIX).connect(path)
except PermissionError: sys.exit('dial unix ' + path + ': connect: permission denied')
\"",
    )
    .await;
    assert!(said.contains("permission denied"), "{said}");
    assert!(!said.contains("is a socket outside"), "{said}");
}

/// A command's standard input is `/dev/null`, so a command that reads it reads end-of-file.
///
/// note: through the tool rather than by asserting on the description's words: the description is
/// what a model reads, the command is what the words have to be true of, and only the second can
/// be caught here. A command run without a sandbox and one run in one are started by different
/// code, so both are asked. A command that waited for ever instead would be a call nobody can stop.
#[tokio::test]
async fn a_command_reading_its_input_reads_end_of_file() {
    if !enforced() {
        return;
    }

    let dir = common::workdir("shell-input");
    // a shell that confines nothing, which is what a `--no-sandbox` session gets, so the only
    // thing standing between a command and a wait is what `shell` hands it
    let open = Shell {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: false,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    // `read` fails at end-of-file, which is the status it prints, and with nothing read; a word
    // the command echoes itself would be there whatever it had been handed
    let said = through(&open, "read line; echo \"got [$line] $?\"").await;
    assert!(said.contains("got [] 1"), "{said}");

    let said = through(&open, "cat; echo \"cat ended $?\"").await;
    assert!(said.contains("cat ended 0"), "{said}");

    // ... and in a sandbox, which sandlock starts with its own idea of standard input. The gate
    // asks only where a command reaches for the network, and reading its own input is not that,
    // so nothing is answered here
    if !gated() {
        return;
    }
    let (gated, _policy) = gated_shell(&dir);
    let said = through(&gated, "read line; echo \"got [$line] $?\"").await;
    assert!(said.contains("got [] 1"), "{said}");
}

/// A confined shell whose policy knows the gate holds, and the policy, for answering it.
fn gated_shell(dir: &Path) -> (Shell, Arc<Careful>) {
    let policy = Arc::new(Careful::new());
    policy.gate_the_network();
    let shell = Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: policy.clone(),
        workdir: dir.to_path_buf(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    (shell, policy)
}

/// Answers every question a command asks with `allow`, counting them, until it is dropped.
struct Answering {
    asked: Arc<std::sync::atomic::AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl Answering {
    fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn answering(policy: &Arc<Careful>, allow: bool) -> Answering {
    let policy = policy.clone();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut woken = policy.reaching().subscribe();
    let task = tokio::spawn({
        let asked = asked.clone();
        async move {
            while woken.changed().await.is_ok() {
                for question in policy.reaching().waiting() {
                    if policy.reaching().answer(question.id, allow).is_ok() {
                        asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }
            }
        }
    });

    Answering { asked, task }
}

/// Runs one command through the tool, and gives up on it rather than on the suite.
async fn through(shell: &Shell, cmd: &str) -> String {
    tokio::time::timeout(
        Duration::from_secs(20),
        shell.invoke(
            &call("1", "shell", json!({ "cmd": cmd })),
            OutputSink::disconnected(),
        ),
    )
    .await
    .unwrap_or_else(|_| panic!("`{cmd}` never answered"))
    .expect("the tool answers either way")
    .content
    .to_text()
    .into_owned()
}

/// Two datagrams from one command, each on a socket of its own, to a port this test holds; what
/// arrived.
fn two_datagrams(port: u16) -> String {
    format!(
        "python3 -c \"
import socket
for word in (b'one', b'two'):
    try:
        socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(word, ('127.0.0.1', {port}))
        print('sent', word.decode())
    except OSError as e:
        print('refused', e.errno)
\""
    )
}

fn listening() -> (UdpSocket, u16) {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("a port");
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("a timeout");
    let port = socket.local_addr().expect("it is bound").port();

    (socket, port)
}

fn heard(socket: &UdpSocket) -> Vec<String> {
    let mut buf = [0u8; 8];
    std::iter::from_fn(|| {
        socket
            .recv_from(&mut buf)
            .ok()
            .map(|(read, _)| String::from_utf8_lossy(&buf[..read]).into_owned())
    })
    .collect()
}

/// A command is asked about when it reaches for the network, once, and not before.
///
/// note: the point of the gate. Read off its name, `python3` is not a program that wants the
/// network and would never have been asked about; `git status` is one and would have been. Here
/// the question is the attempt itself, and a command that never makes one runs unasked.
#[tokio::test]
async fn a_command_is_asked_about_when_it_reaches_for_the_network_and_not_before() {
    if !gated() {
        return;
    }
    let (shell, policy) = gated_shell(&common::workdir("gate-yes"));
    let answers = answering(&policy, true);

    let said = through(&shell, "echo quiet").await;
    assert!(said.starts_with("exit: 0"), "{said}");
    assert!(!said.contains("reached for the network"), "{said}");
    assert_eq!(
        answers.asked(),
        0,
        "a command that never reached out was asked about"
    );

    let (socket, port) = listening();
    let said = through(&shell, &two_datagrams(port)).await;
    assert!(
        said.contains("sent one") && said.contains("sent two"),
        "{said}"
    );
    assert!(
        said.contains("let through when it was asked about"),
        "the model is told it was an answer: {said}"
    );
    assert_eq!(heard(&socket), ["one", "two"]);
    assert_eq!(
        answers.asked(),
        1,
        "two sockets, and one question about the command"
    );
    assert!(policy.reaching().waiting().is_empty());
}

/// A command started while the network is a question is let through without one where the answer
/// has become `always` by the time it reaches out.
///
/// note: the stance is read at the command's first attempt rather than when it started, so a yes
/// with `always` to another command's question counts for this one too - asking again would be
/// asking the person something they have already answered for good.
#[tokio::test]
async fn a_network_allowed_while_a_command_runs_lets_it_through_unasked() {
    if !gated() {
        return;
    }
    let (shell, policy) = gated_shell(&common::workdir("gate-allowed-meanwhile"));
    let answers = answering(&policy, false);

    let (socket, port) = listening();
    let allowing = tokio::spawn({
        let policy = policy.clone();
        async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            policy.set(
                &Subject::Capability(Capability::net("reach")),
                Verdict::Allow,
            );
        }
    });
    let said = through(&shell, &format!("sleep 1; {}", two_datagrams(port))).await;
    allowing.await.expect("the stance was set");

    assert!(
        said.contains("sent one") && said.contains("sent two"),
        "{said}"
    );
    assert!(!said.contains("reached for the network"), "{said}");
    assert_eq!(heard(&socket), ["one", "two"]);
    assert_eq!(
        answers.asked(),
        0,
        "a command was asked about an answer already given"
    );
}

/// A network that is allowed lets a confined command connect over TCP: one the stance allows, and
/// one the gate held until a person said yes.
///
/// note: Landlock is what refuses TCP, and a ruleset cannot be lifted once the command runs. A
/// confinement that refused TCP here would make an `allow` and a `yes` mean nothing to anything
/// but a datagram.
#[tokio::test]
async fn an_allowed_network_lets_a_confined_command_connect_over_tcp() {
    if !enforced() {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("it is bound").port();
    let cmd = format!(
        "python3 -c \"import socket; \
         socket.create_connection(('127.0.0.1', {port}), timeout=5)\" 2>&1"
    );

    let (ok, said) = run(
        &sandbox(common::workdir("tcp-open"), true, Network::Open),
        &cmd,
    );
    assert!(ok, "{said}");

    if !gated() {
        return;
    }
    let (shell, policy) = gated_shell(&common::workdir("tcp-yes"));
    let answers = answering(&policy, true);
    let said = through(&shell, &cmd).await;
    assert!(said.starts_with("exit: 0"), "{said}");
    assert_eq!(answers.asked(), 1, "{said}");
}

/// A no refuses every network socket the command asks for, and the model is told it was an answer.
#[tokio::test]
async fn a_no_refuses_every_socket_the_command_asks_for() {
    if !gated() {
        return;
    }
    let (shell, policy) = gated_shell(&common::workdir("gate-no"));
    let answers = answering(&policy, false);
    let (socket, port) = listening();

    let said = through(&shell, &two_datagrams(port)).await;

    assert_eq!(answers.asked(), 1);
    assert_eq!(said.matches("refused 13").count(), 2, "{said}");
    assert!(heard(&socket).is_empty(), "a datagram got out after a no");
    assert!(said.contains("refused when it was asked about"), "{said}");
    // near the top, where an output limit cutting from the end cannot take it
    assert!(
        said.lines()
            .nth(1)
            .is_some_and(|line| line.starts_with('[')),
        "{said}"
    );
}

/// A session that refuses the network refuses it without asking anybody, and says so.
#[tokio::test]
async fn a_refused_network_is_refused_without_a_question_and_said() {
    if !gated() {
        return;
    }
    let (shell, policy) = gated_shell(&common::workdir("gate-deny"));
    policy.set(
        &Subject::Capability(Capability::net("reach")),
        Verdict::Deny,
    );
    let (socket, port) = listening();

    let said = through(&shell, &two_datagrams(port)).await;

    assert!(policy.reaching().waiting().is_empty());
    assert_eq!(said.matches("refused 13").count(), 2, "{said}");
    assert!(heard(&socket).is_empty());
    assert!(said.contains("which this session refuses"), "{said}");
}

/// A stopped command takes its question with it, rather than leaving one nobody's answer reaches.
///
/// note: it connects, since a socket opened and never used goes nowhere and is not asked about.
/// The address is one set aside for documentation, which nothing answers.
#[tokio::test]
async fn a_stopped_command_takes_its_question_with_it() {
    if !gated() {
        return;
    }
    let dir = common::workdir("gate-stopped");
    let (shell, policy) = gated_shell(&dir);
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call(
            "1",
            "shell",
            json!({
                "cmd": "python3 -c \"import socket; socket.create_connection(('192.0.2.1', 80))\""
            }),
        )]),
        ModelResponse::text("stopped"),
    ])));
    kernel.set_policy(Arc::new(AllowAll));
    kernel.add_tool(Arc::new(shell));
    kernel.push(ContextItem::user("go"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });
    let waited = std::time::Instant::now();
    while policy.reaching().first().is_none() {
        assert!(
            waited.elapsed() < Duration::from_secs(10),
            "the command never asked"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    kernel.interrupt();

    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("a command waiting on a question stops when asked to")
        .expect("the turn is not a panic")
        .expect("an interrupted turn is not a failed one");
    assert!(
        policy.reaching().waiting().is_empty(),
        "{:?}",
        policy.reaching().waiting()
    );
}

/// An attempt made after the call is over, by something the command left running, is refused
/// rather than asked about.
///
/// note: the question would be about a command that has ended, and its answer would reach nothing.
/// The refusal is what this pins. It watches the queue as well, for a question put there and
/// withdrawn at once, which refuses the attempt too - but whether such a question is put before
/// the end is seen is a race, so that half catches one only some of the time.
#[tokio::test]
async fn an_attempt_after_the_call_is_over_is_refused_without_a_question() {
    if !gated() {
        return;
    }
    let dir = common::workdir("gate-after");
    let (shell, policy) = gated_shell(&dir);
    let answers = answering(&policy, true);
    let questions = policy.reaching().subscribe();
    let (socket, port) = listening();

    // it waits for the test to say the call is over, rather than for a length of time
    let cmd = format!(
        "(for _ in $(seq 200); do [ -e over ] && break; sleep 0.05; done; {}) > later.txt 2>&1 & \
         echo started",
        two_datagrams(port)
    );
    let said = through(&shell, &cmd).await;
    assert!(said.contains("started"), "{said}");
    std::fs::write(dir.join("over"), "").expect("the signal goes in");

    let waited = std::time::Instant::now();
    let later = loop {
        let later = std::fs::read_to_string(dir.join("later.txt")).unwrap_or_default();
        if later.lines().count() >= 2 {
            break later;
        }
        assert!(
            waited.elapsed() < Duration::from_secs(20),
            "what the command left running never tried: {later}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    assert_eq!(later.matches("refused 13").count(), 2, "{later}");
    assert!(
        heard(&socket).is_empty(),
        "a datagram got out after the call"
    );
    assert_eq!(answers.asked(), 0);
    assert!(
        !questions.has_changed().expect("the queue is still there"),
        "a question was put about a command that had ended"
    );
}

/// A confined command cannot open the terminal the program reads its keys from, to push a `y` into
/// it or to draw over the question on it, whether or not what started it holds that terminal.
///
/// note: under a terminal of the test's own, which `python3`'s `pty` makes, and with the standard
/// streams `/dev/null` and a pipe as `shell` hands them out. The same command unconfined reaches the
/// terminal first, or a harness that handed out none would pass this; where no pty can be made -
/// under a confinement of its own with the usual devices - it says so and stops.
#[test]
fn a_confined_command_has_no_terminal_to_type_into() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("sandbox-terminal");
    let reach = "if true 3<>/dev/tty; then echo reached; else echo refused; fi";

    let control = under_a_terminal(&["sh".into(), "-c".into(), reach.into()], &dir, false);
    if !control.contains("reached") {
        eprintln!("skipped: no terminal to be had here: {control}");
        return;
    }

    let mut confined = vec![common::program().into_os_string()];
    confined.extend(sandbox(dir.clone(), true, Network::Shut).argv(reach));
    let said = under_a_terminal(&confined, &dir, false);
    assert!(said.contains("refused"), "{said}");
    assert!(!said.contains("reached"), "{said}");

    let led = under_a_terminal(&confined, &dir, true);
    assert!(led.contains("refused"), "{led}");
    assert!(!led.contains("reached"), "{led}");
}

/// A confinement run by hand from a process that leads a group of its own runs the command, and the
/// command has no terminal to use.
///
/// note: `/dev/tty` is not one of the devices a command may open, so a command has no terminal to
/// type into or draw on whatever group or session it was started from.
#[test]
fn a_confinement_run_from_a_group_of_its_own_runs_with_no_terminal() {
    use std::os::unix::process::CommandExt as _;

    if !enforced() {
        return;
    }
    // a group of its own keeps the terminal this suite was started from, which is not the case
    // this is about
    if std::fs::File::open("/dev/tty").is_ok() {
        eprintln!("skipped: run from a terminal");
        return;
    }
    let dir = common::workdir("sandbox-group");
    let mut command = common::command();
    command
        .args(
            sandbox(dir.clone(), true, Network::Shut).argv(
                "echo ran; if true 3<>/dev/tty; then echo reached; else echo no-terminal; fi",
            ),
        )
        .process_group(0)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = command.spawn().expect("the binary under test is built");
    let output = child.wait_with_output().expect("it was spawned");

    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        said.contains("ran"),
        "{said}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        said.contains("no-terminal"),
        "and the command it ran has no terminal: {said}"
    );
}

/// A confined command that stops itself is ended and says so, as an unconfined one is.
///
/// note: the shell is not a child of this process: sandlock forks a process of its own, which stays
/// behind, and `sh` runs beneath it. Asked of this process's children, a shell stopped by
/// `kill -STOP $$` was never seen to be, and the call waited on it for ever.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_confined_command_that_stopped_itself_is_ended() {
    if !enforced() {
        return;
    }
    let shell = Shell {
        workdir: common::workdir("sandbox-stopped-itself"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: true,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let said = through(&shell, "echo before; kill -STOP $$; echo after").await;

    assert!(said.starts_with("exit: stopped itself"), "{said}");
    assert!(said.contains("before") && !said.contains("after"), "{said}");
}

/// A confined command leads a group of its own, the one `stop` signals, and has no terminal it can
/// open.
///
/// note: not a session of its own any more: sandlock starts it in a group and no further. What a
/// session kept it from - pushing keys into this program's input with `TIOCSTI`, or drawing over
/// it - is refused by sandlock's filter, `TIOCLINUX` with it, and `/dev/tty` is not among the
/// devices it may open. The group is sandlock's, led by the process it forked rather than by `sh`,
/// so what is compared is that it is not this one's.
#[tokio::test]
async fn a_confined_command_leads_a_group_and_has_no_terminal() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("sandbox-session");
    let shell = Shell {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: true,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    // the fifth field of `stat`, after the name in parentheses
    let stat = std::fs::read_to_string("/proc/self/stat").expect("linux says");
    let mine: i32 = stat
        .rsplit_once(") ")
        .and_then(|(_, rest)| rest.split_whitespace().nth(2)?.parse().ok())
        .expect("a group");
    let said = through(
        &shell,
        &format!(
            "python3 -c \"
import os
print('leads' if os.getpgid(0) != {mine} else 'joined')
try:
    open('/dev/tty')
    print('a terminal')
except OSError as e:
    print('no terminal', e.errno)
\""
        ),
    )
    .await;

    assert!(said.contains("leads"), "{said}");
    assert!(said.contains("no terminal"), "{said}");
}

/// A confined command reaches the devices it needs, and not the person's other terminals, where it
/// could take what is typed.
///
/// note: the terminal is one this test opens and types a line into, beside the command rather than
/// its own. The same command unconfined reads the line, or a harness that typed nothing would pass
/// this; where no pty can be made it says so and stops.
#[test]
fn a_confined_command_reaches_named_devices_and_not_another_terminal() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("shell-devices");
    let confined = |cmd: &str| {
        let mut argv = vec![common::program().into_os_string()];
        argv.extend(sandbox(dir.clone(), true, Network::Shut).argv(cmd));
        argv
    };

    let (ok, said) = run(
        &sandbox(dir.clone(), true, Network::Shut),
        "head -c 4 /dev/urandom | wc -c; echo gone >/dev/null && echo null",
    );
    assert!(ok, "{said}");
    assert!(said.contains('4') && said.contains("null"), "{said}");

    let reading = "if read -r line <\"$TERMINAL\"; then echo \"read $line\"; else echo refused; fi";
    let control = beside_a_terminal(&["sh".into(), "-c".into(), reading.into()], &dir);
    if !control.contains("read typed") {
        eprintln!("skipped: no terminal to be had here: {control}");
        return;
    }
    let said = beside_a_terminal(&confined(reading), &dir);
    assert!(said.contains("refused"), "{said}");
    assert!(!said.contains("typed"), "{said}");
}

/// The devices a confinement names are the ones a command reaches: given `/dev/ptmx` and
/// `/dev/pts` it can make a pty, which the usual list leaves out.
#[test]
fn the_devices_named_are_the_ones_reached() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("sandbox-named-devices");
    let pty = "python3 -c 'import os; os.openpty()' 2>/dev/null && echo made || echo refused";
    let here = Command::new("sh")
        .arg("-c")
        .arg(pty)
        .output()
        .expect("sh is here");
    if !String::from_utf8_lossy(&here.stdout).contains("made") {
        eprintln!("skipped: no pty to be had here, confined or not");
        return;
    }

    let (_, said) = run(&sandbox(dir.clone(), true, Network::Shut), pty);
    assert!(said.contains("refused"), "{said}");

    let mut with_ptys = sandbox(dir, true, Network::Shut);
    with_ptys
        .devices
        .extend([PathBuf::from("/dev/ptmx"), PathBuf::from("/dev/pts")]);
    let (_, said) = run(&with_ptys, pty);
    assert!(said.contains("made"), "{said}");
}

/// A device that climbs out of `/dev` is not granted, though it begins with `/dev`.
///
/// note: `Setup::check` refuses the same list where it is given; this is the half that holds for a
/// confinement built by hand, or handed to `--confine-and-run` directly. The control is the same
/// file written unconfined, or a command that could write nothing would pass this.
#[test]
fn a_device_that_climbs_out_of_dev_is_not_granted() {
    if !enforced() {
        return;
    }
    let dir = common::workdir("sandbox-climbing-device");
    let outside = common::workdir("sandbox-climbing-device-outside");
    let target = outside.join("inside.txt");
    let writing = format!(
        "echo written >>{} && echo wrote || echo refused",
        target.display()
    );
    let control = Command::new("sh")
        .arg("-c")
        .arg(&writing)
        .output()
        .expect("sh is here");
    assert!(String::from_utf8_lossy(&control.stdout).contains("wrote"));

    let mut climbing = sandbox(dir, true, Network::Shut);
    climbing
        .devices
        .push(PathBuf::from(format!("/dev/..{}", outside.display())));
    let (_, said) = run(&climbing, &writing);
    assert!(said.contains("refused"), "{said}");
}

/// Runs `argv` with a terminal open beside it, named in `TERMINAL`, into which a line has been
/// typed; returns what it wrote.
fn beside_a_terminal(argv: &[std::ffi::OsString], dir: &Path) -> String {
    let output = Command::new("python3")
        .arg("-c")
        .arg(
            "import os, pty, subprocess, sys\n\
             master, slave = pty.openpty()\n\
             os.write(master, b'typed\\n')\n\
             env = dict(os.environ, TERMINAL=os.ttyname(slave))\n\
             done = subprocess.run(sys.argv[1:], env=env, stdin=subprocess.DEVNULL,\n\
             \x20   capture_output=True, timeout=20)\n\
             sys.stdout.buffer.write(done.stdout + done.stderr)\n",
        )
        .args(argv)
        .env("TMPDIR", dir)
        .output()
        .expect("python3 is here");

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A port the process serves a session on is closed to a confined command whose network is open,
/// and every other port is not.
///
/// note: two listeners of the test's own, one standing for the served port. The other is the
/// control: a command that reached neither would pass the first half.
#[test]
fn a_served_port_is_closed_to_a_command_allowed_the_network() {
    if !enforced() {
        return;
    }
    let served = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let other = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = |listener: &std::net::TcpListener| listener.local_addr().expect("bound").port();
    let mut open = sandbox(common::workdir("sandbox-served-port"), true, Network::Open);
    open.closed = vec![port(&served)];
    let connect = |port: u16| {
        format!(
            "python3 -c \"import socket; socket.create_connection(('127.0.0.1', {port}), timeout=5)\" \
             2>/dev/null && echo reached || echo refused"
        )
    };

    let (_, said) = run(&open, &connect(port(&other)));
    assert!(said.contains("reached"), "{said}");
    let (_, said) = run(&open, &connect(port(&served)));
    assert!(said.contains("refused"), "{said}");
}

/// Under a refused network a served port is closed and nothing else is granted: a command may not
/// reach another port.
///
/// note: closing a port is a deny rule, and in sandlock a deny rule with no allow rule beside it
/// allows everything else. A permission error is the sandbox's refusal; a refused connection to a
/// port nothing listens on is the kernel letting the connect through, which is what a closing that
/// granted every other port would do. No listener is needed to tell them apart.
#[test]
fn a_refused_network_grants_no_other_port_when_one_is_served() {
    if !enforced() {
        return;
    }
    let served = 4242u16;
    let mut refused = sandbox(common::workdir("refused-port"), true, Network::Shut);
    refused.closed = vec![served];
    let other = served + 1;
    let connect = format!(
        "python3 -c \"import socket\ntry:\n socket.create_connection(('127.0.0.1', {other}), timeout=5)\n print('reached')\nexcept PermissionError:\n print('refused')\nexcept OSError:\n print('allowed')\" 2>&1"
    );

    let (_, said) = run(&refused, &connect);
    assert!(
        said.contains("refused"),
        "a port nobody served was granted: {said}"
    );
}

/// A served port stays closed to a command the person let through when it was asked about, while
/// the port beside it is reached.
///
/// note: through the tool, where the gate answers rather than the refusal `--confine-and-run`
/// gives, so a yes is what is under test. A deny rule with no allow rule is a policy that allows
/// everything else in sandlock, which is why the control port matters: the command is asked about
/// it, and reaches it only on the answer.
#[tokio::test]
async fn a_served_port_stays_closed_to_a_command_let_through_when_asked() {
    if !gated() {
        return;
    }
    let server = kamchatka::remote::Server::bind("tcp:127.0.0.1:0")
        .await
        .expect("it listens");
    let served: u16 = server
        .address()
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("a port");
    let other = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let other = other.local_addr().expect("bound").port();
    let (shell, policy) = gated_shell(&common::workdir("gate-served-port"));
    let answers = answering(&policy, true);

    let said = through(
        &shell,
        &format!(
            "python3 -c \"
import socket
for name, port in (('other', {other}), ('served', {served})):
    try:
        socket.create_connection(('127.0.0.1', port), timeout=5)
        print(name, 'reached')
    except OSError as e:
        print(name, 'refused', e.errno)
\""
        ),
    )
    .await;

    assert!(said.contains("other reached"), "{said}");
    assert!(said.contains("served refused"), "{said}");
    assert_eq!(answers.asked(), 1, "{said}");
    drop(server);
}

/// Commands that have ended hold no descriptors in this process, however many there were.
///
/// note: each sandbox's handle names its process groups by a pidfd, and the handles were kept for
/// telling a served session's clients from commands. Only a client arriving let go of the ones
/// whose commands had ended, so a session served nowhere held one per command until it ran out.
#[tokio::test]
async fn ended_commands_hold_no_descriptors() {
    if !enforced() {
        return;
    }
    let (shell, _policy) = gated_shell(&common::workdir("sandbox-descriptors"));
    // pidfds alone, since the tests beside this one open files of their own meanwhile
    let open = || {
        std::fs::read_dir("/proc/self/fd")
            .expect("our descriptors")
            .filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok())
            .filter(|target| target.to_string_lossy().contains("pidfd"))
            .count()
    };

    through(&shell, "true").await;
    let before = open();
    for _ in 0..40 {
        through(&shell, "true").await;
    }
    // what `Confined::keep` holds for a second after a command ends
    tokio::time::sleep(Duration::from_millis(1500)).await;

    assert!(open() < before + 20, "{} then {}", before, open());
}

/// A confined command too long to start is said to be, with the advice for it.
///
/// note: sandlock's child is what would find out, after the fork, and its exit 127 with a line on
/// standard error reads as a command that ran and failed.
#[tokio::test]
async fn a_confined_command_too_long_to_start_says_why() {
    if !enforced() {
        return;
    }
    let (shell, _policy) = gated_shell(&common::workdir("sandbox-too-long"));

    let said = through(&shell, &format!("echo {}", "a".repeat(200_000))).await;

    assert!(said.len() < 500, "{}", &said[..said.len().min(500)]);
    assert!(said.contains("write it to a file"), "{said}");
}

/// Runs `argv` in a session whose controlling terminal is a new one, and returns what it wrote.
///
/// note: `leading` runs it as the session's leader, which is also a group's; otherwise it is a
/// child of a `sh` that leads, with its streams off the terminal, the way `shell` starts one. Its
/// temporary directory goes under `dir`, since there is nobody here to remove it.
fn under_a_terminal(argv: &[std::ffi::OsString], dir: &Path, leading: bool) -> String {
    let output = Command::new("python3")
        .arg("-c")
        .arg(
            "import os, pty, sys\n\
             pid, fd = pty.fork()\n\
             if pid == 0:\n\
             \x20   argv = sys.argv[2:]\n\
             \x20   if sys.argv[1] == 'wrapped':\n\
             \x20       argv = ['sh', '-c', '\"$@\" </dev/null 2>&1 | cat; :', 'sh'] + argv\n\
             \x20   os.execvp(argv[0], argv)\n\
             out = b''\n\
             while True:\n\
             \x20   try:\n\
             \x20       got = os.read(fd, 4096)\n\
             \x20   except OSError:\n\
             \x20       break\n\
             \x20   if not got:\n\
             \x20       break\n\
             \x20   out += got\n\
             os.waitpid(pid, 0)\n\
             sys.stdout.buffer.write(out)\n",
        )
        .arg(match leading {
            true => "leading",
            false => "wrapped",
        })
        .args(argv)
        .env("TMPDIR", dir)
        .output()
        .expect("python3 is here");

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A job a command left running is remembered when its call ends, and stopped when asked.
///
/// note: `sleep 30 &` stays in the command's group when the command exits, so the call is over and
/// the job is not - and it outlived the program too, reparented to init. What is checked here is
/// the list the end of a session reads: the job is on it while it runs, and gone, with its
/// process, once the list has stopped it.
#[tokio::test]
async fn what_a_command_leaves_running_is_remembered_and_stopped() {
    // see `what_this_session_did_not_start_is_left_alone`: `stop` signals from this thread
    kamchatka::sandbox::scope_signals();
    let dir = common::workdir("stragglers");
    let stragglers = kamchatka::tools::Stragglers::default();
    let shell = Shell {
        limits: Limits::default(),
        stragglers: stragglers.clone(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let cmd = "sleep 30 >/dev/null 2>&1 & echo $! > job.pid";
    through(&shell, cmd).await;
    let job: i32 = std::fs::read_to_string(dir.join("job.pid"))
        .expect("the command said which job it started")
        .trim()
        .parse()
        .expect("a process identifier");
    let running = |pid: i32| std::path::Path::new(&format!("/proc/{pid}")).exists();
    assert!(
        running(job),
        "the job was not left running, so this checks nothing"
    );

    // a command that leaves nothing is not remembered
    through(&shell, "true").await;
    assert_eq!(stragglers.running(), vec![cmd.to_owned()]);

    assert_eq!(stragglers.stop(), vec![cmd.to_owned()]);
    // reaped by init, which takes a moment once the signal has landed
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while running(job) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!running(job), "the job outlived being stopped");
    assert!(stragglers.running().is_empty());
}

/// A job left running is given a grace to leave on `SIGTERM` before it is killed, and the wait
/// ends as soon as it has left.
///
/// note: `trap '' TERM` is the job that will not go: a signal a shell ignores stays ignored across
/// the `exec` of the `sleep` it puts in the background. How long the grace is is not what is
/// checked, only that there is one and that a job that goes when it is asked does not wait it out.
#[tokio::test]
async fn a_job_is_given_a_grace_to_leave_and_no_more_than_it_needs() {
    // see `what_this_session_did_not_start_is_left_alone`: `stop` signals from this thread
    kamchatka::sandbox::scope_signals();
    let dir = common::workdir("stragglers-grace");
    let stragglers = kamchatka::tools::Stragglers::default();
    let shell = Shell {
        limits: Limits::default(),
        stragglers: stragglers.clone(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };
    let running = |pid: i32| std::path::Path::new(&format!("/proc/{pid}")).exists();

    let leaves = "sleep 30 >/dev/null 2>&1 & echo $! > job.pid";
    let stays = "trap '' TERM; sleep 30 >/dev/null 2>&1 & echo $! > job.pid";
    for cmd in [leaves, stays] {
        through(&shell, cmd).await;
        let job: i32 = std::fs::read_to_string(dir.join("job.pid"))
            .expect("the command said which job it started")
            .trim()
            .parse()
            .expect("a process identifier");
        assert!(
            running(job),
            "the job was not left running, so this checks nothing"
        );

        let asked = std::time::Instant::now();
        assert_eq!(stragglers.stop(), vec![cmd.to_owned()]);
        let took = asked.elapsed();
        match cmd == stays {
            true => assert!(
                took >= Duration::from_millis(500),
                "a job that would not leave was killed without a grace, in {took:?}"
            ),
            // the grace itself, which is two seconds: a wait that ends inside it did not sit
            // it out, and a machine busy with other suites can take a second to say so
            false => assert!(
                took < Duration::from_secs(2),
                "a job that left when asked was waited for anyway, for {took:?}"
            ),
        }

        // reaped by init, which takes a moment once the signal has landed
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while running(job) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!running(job), "the job outlived being stopped: {cmd}");
    }
}

/// A job that leaves its command's group - `setsid`, or a fork whose parent is gone - is found at
/// the end of the session as well, and stopped and named.
///
/// note: found live: a model asked for a job that outlives its call wrapped it in `setsid nohup`,
/// and the session ended with it still writing into a directory that had been removed. Its own
/// session and its own group, it was in no group a command had been run in.
///
/// note: on a runtime with threads of its own, as the program's is. The jobs are confined, and
/// their supervisor is a task on this runtime, so this test waiting for them on the only thread
/// left them waiting for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_that_left_its_group_is_stopped_too() {
    // see `what_this_session_did_not_start_is_left_alone`: `stop` signals from this thread
    kamchatka::sandbox::scope_signals();
    let dir = common::workdir("stragglers-setsid");
    let stragglers = kamchatka::tools::Stragglers::default();
    let shell = Shell {
        limits: Limits::default(),
        stragglers: stragglers.clone(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let away = "setsid sh -c 'echo $$ > away.pid; exec sleep 30' >/dev/null 2>&1 &";
    let forked = "(sh -c 'echo $$ > forked.pid; exec sleep 30' >/dev/null 2>&1 &)";
    through(&shell, away).await;
    through(&shell, forked).await;
    let job = |name: &str| -> i32 {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(pid) = std::fs::read_to_string(dir.join(name))
                && let Ok(pid) = pid.trim().parse()
            {
                return pid;
            }
            assert!(
                std::time::Instant::now() < until,
                "{name} was never written"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let jobs = [job("away.pid"), job("forked.pid")];
    // note: the identifier is written just before `exec sleep`, and while the exec is under way a
    // process's environment reads as empty, mark and all - so the jobs are looked for once the mark
    // can be read, or a loaded machine finds the one written last without one. Not once they are
    // `sleep`: the kernel names the new program before it places its environment, so for a moment
    // a job is `sleep` and still reads as empty
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let marked = |pid: i32| {
        std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environ| {
            environ.split(|byte| *byte == 0).any(|entry| {
                entry.starts_with(format!("{}=", kamchatka::tools::CALL_VAR).as_bytes())
            })
        })
    };
    while !jobs.iter().all(|job| marked(*job)) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let running = |pid: i32| std::path::Path::new(&format!("/proc/{pid}")).exists();
    assert!(
        jobs.iter().all(|job| running(*job)),
        "not left running, so this checks nothing"
    );
    let group = |pid: i32| -> String {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .unwrap_or_default()
            .rsplit(')')
            .next()
            .and_then(|rest| rest.split_whitespace().nth(2))
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(
        group(jobs[0]),
        jobs[0].to_string(),
        "`setsid` made a group of its own"
    );

    let mut named = stragglers.running();
    named.sort();
    let mut expected = vec![away.to_owned(), forked.to_owned()];
    expected.sort();
    assert_eq!(named, expected);

    let mut stopped = stragglers.stop();
    stopped.sort();
    assert_eq!(stopped, expected);
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while jobs.iter().any(|job| running(*job)) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !jobs.iter().any(|job| running(*job)),
        "a job outlived being stopped"
    );
}

/// A confinement run by hand may signal what it started and nothing else.
///
/// note: found live: `--confine-and-run` around a whole agent left signals unscoped, since the
/// scope is put on by the session and there was none, and a mutated test inside it that took every
/// process for one of its own stopped the person's desktop. The session's half - its commands
/// signalling each other and nothing outside - is a test in `headless/program.rs`.
#[test]
fn a_confinement_run_by_hand_signals_nothing_it_did_not_start() {
    if !enforced() {
        return;
    }
    if !kamchatka::sandbox::confines_signals() {
        eprintln!("skipped: no Landlock scope for a signal here, which is ABI 6");
        return;
    }
    let mut outside = Command::new("sleep")
        .arg("60")
        .spawn()
        .expect("a process outside the confinement");
    let cmd = format!(
        "sleep 30 & kill -0 $! && echo own=reached; \
         kill -0 {} 2>/dev/null && echo outside=reached || echo outside=refused; kill $!",
        outside.id()
    );
    let confined = sandbox(common::workdir("by-hand"), true, Network::Open);
    let output = common::command()
        .args(confined.argv(&cmd))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built")
        .wait_with_output()
        .expect("it was spawned");
    let said = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    // and the process outside is there to be signalled from here, which is what makes a refusal
    // inside the confinement the confinement's
    let reachable = std::process::Command::new("kill")
        .args(["-0", &outside.id().to_string()])
        .status()
        .is_ok_and(|status| status.success());
    outside.kill().expect("it is still there to kill");
    outside.wait().expect("and to reap");

    assert!(
        reachable,
        "the process outside could not be signalled even from here"
    );
    assert!(said.contains("own=reached"), "{said}");
    assert!(said.contains("outside=refused"), "{said}");
}

/// A signal scope the kernel takes is not reported as one it refused.
///
/// note: `scope_signals` confines the process that calls it for good, so it runs in this test's
/// binary run again, as `a_link_swapped_in_for_the_scratch_directory_grants_nothing` does, and
/// the child says what `weaker_here` reports after it. The kernel has the scope and takes it, so
/// the one thing that must not be said is that it refused.
#[test]
fn a_signal_scope_the_kernel_takes_is_not_said_to_be_refused() {
    const CHILD: &str = "KAMCHATKA_TEST_SCOPE_SAID";
    if std::env::var_os(CHILD).is_some() {
        kamchatka::sandbox::scope_signals();
        println!("said: {:?}", kamchatka::sandbox::weaker_here());
        std::process::exit(0);
    }
    if !enforced() {
        return;
    }
    if !kamchatka::sandbox::confines_signals() {
        eprintln!("skipped: no Landlock scope for a signal here, which is ABI 6");
        return;
    }

    let output = Command::new(std::env::current_exe().expect("this test's binary"))
        .args([
            "--exact",
            "a_signal_scope_the_kernel_takes_is_not_said_to_be_refused",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the child ran");
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        said.contains("said: "),
        "the child did not get as far as saying: {said}"
    );
    assert!(
        !said.contains("would not put this session"),
        "a scope the kernel took was said to be refused: {said}"
    );
}

/// A command holds no descriptor on its own temporary directory.
///
/// note: the directory is held open from the moment it is made, so that the ruleset grants that
/// one and not whatever the path names by then. Held open is not held *by the command*: the
/// descriptor is close-on-exec, so the `exec` that replaces this process with the command's shell
/// takes it away. Without that flag the command's own `/proc/self/fd` names the directory, and a
/// command could reach it by number after the name is gone.
///
/// note: the control is that the directory is there to be held at all, so an empty answer cannot
/// come from there being no directory.
#[test]
fn a_command_holds_no_descriptor_on_its_own_temporary_directory() {
    if !enforced() {
        return;
    }
    let (_, said) = run(
        &sandbox(common::workdir("held-scratch"), true, Network::Open),
        "python3 -c \"import os, sys\ntmp = os.environ['TMPDIR']\nprint('made' if os.path.isdir(tmp) else 'no tmp')\nheld = [f for f in os.listdir('/proc/self/fd') if os.path.realpath('/proc/self/fd/' + f) == os.path.realpath(tmp)]\nprint('held=%d' % len(held))\" 2>&1",
    );
    assert!(
        said.contains("made"),
        "there was no temporary directory to hold: {said}"
    );
    assert!(
        said.contains("held=0"),
        "the command holds its temporary directory: {said}"
    );
}

/// A confined command a signal ends leaves `--confine-and-run` with what a shell would say of it:
/// 128 and the signal's number.
///
/// note: a script running a command this way reads its status as it would the command's own, so
/// a command killed has to read as killed, and by what.
#[test]
fn a_confined_command_a_signal_ends_exits_with_128_and_the_signal() {
    let dir = common::scratch("confined-signalled");
    for (signal, code) in [("TERM", 143), ("KILL", 137)] {
        let status = common::command()
            .args(sandbox(dir.clone(), true, Network::Open).argv(&format!("kill -{signal} $$")))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("the binary under test is built");
        assert_eq!(status.code(), Some(code), "SIG{signal}");
    }
}

/// What fits a confined command's start is counted as `execve` counts it: a string, its name and
/// value with the `=` and the end, up to 32 pages exactly, and all of them with a pointer each up
/// to a quarter of the stack's limit.
///
/// note: a command that does not fit is refused before sandlock forks, whose child would otherwise
/// say so with exit 127. Counted short, a command the kernel refuses gets that 127; counted long, a
/// command it would start is refused.
#[test]
fn what_fits_a_command_start_is_counted_to_the_byte() {
    use kamchatka::sandbox::fits;

    const ONE: usize = 32 * 4096;
    let fits = |env: &[(String, String)], cmd: &str| fits(env, cmd).is_ok();
    let var = |length: usize| vec![("K".to_owned(), "v".repeat(length))];

    // one string: `K=` and the value and its end
    assert!(fits(&var(ONE - 3), "true"), "a string of 32 pages exactly");
    assert!(!fits(&var(ONE - 2), "true"), "a byte past them");
    // the command, which is one string with its end
    assert!(fits(&[], &"x".repeat(ONE - 1)));
    assert!(!fits(&[], &"x".repeat(ONE)));
    // a string longer than the rest of the arguments together, which fits
    assert!(fits(&var(100_000), "true"));

    // and all of them together
    let room = match rustix::process::getrlimit(rustix::process::Resource::Stack).current {
        Some(stack) => usize::try_from(stack / 4)
            .unwrap_or(6 << 20)
            .clamp(ONE, 6 << 20),
        None => 6 << 20,
    };
    let many = |total: usize| -> Vec<(String, String)> {
        (0..total / 100_000)
            .map(|n| (format!("K{n}"), "v".repeat(100_000)))
            .collect()
    };
    assert!(fits(&many(room / 2), "true"), "half the room, of {room}");
    assert!(!fits(&many(room + ONE), "true"), "past the room, of {room}");
}

/// A path given to `shell-read` is one a command can read, outside the working directory.
///
/// note: the shell builds each command's sandbox from its own settings, and this is the one it
/// takes from the session alone: a sandbox built from the defaults reads only what every session
/// does, whatever the session said.
#[tokio::test]
async fn a_path_given_to_shell_read_is_read_by_a_command() {
    let dir = common::scratch("shell-read-given");
    let elsewhere = common::scratch("shell-read-elsewhere");
    std::fs::write(elsewhere.join("notes.txt"), "read from elsewhere\n").expect("a file");
    let mut readable: Vec<PathBuf> = kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect();
    readable.push(elsewhere.clone());
    let shell = Shell {
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        policy: Arc::new(Careful::new()),
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: readable,
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        confined: true,
        env_exclude: kamchatka::tools::env_exclude(),
    };

    let cmd = format!("cat {}", elsewhere.join("notes.txt").display());
    let said = shell
        .invoke(
            &call("1", "shell", json!({ "cmd": cmd })),
            OutputSink::disconnected(),
        )
        .await
        .expect("the shell answers")
        .content
        .to_text()
        .into_owned();
    assert!(said.contains("read from elsewhere"), "{said}");
}

/// What a sandbox says it lets a command reach ends with what it does about the network, in words.
///
/// note: said on its own as well as by the test of a shut gate, which needs a socket a confined
/// session may not be able to bind.
#[test]
fn a_sandbox_says_what_it_does_about_the_network() {
    for (network, words) in [
        (Network::Open, "the network reachable"),
        (Network::Shut, "no network"),
        (
            Network::Asked,
            "the network only once the person you are working with allows it",
        ),
    ] {
        let said = sandbox(PathBuf::from("/w"), true, network).to_string();
        assert!(said.ends_with(words), "{said}");
    }
}

/// A `shell-read` path inside one of the session's roots by way of a link is that root's, not a
/// grant of its own: where a link in the root leads is not made readable by it.
///
/// note: a rule is put on what a path leads to when the sandbox is built, and a command may change
/// a link in a writable root before the next one's sandbox is. Judged by its directory resolved,
/// `link/x` is `work/x`, inside the working directory, and is given nothing; judged as written, it
/// was given a rule of its own, on wherever `x` led, which was outside everything the session
/// reaches.
#[test]
fn a_shell_read_path_inside_a_root_by_a_link_is_not_granted_on_its_own() {
    if !enforced() {
        return;
    }
    let base = common::scratch("shell-read-linked");
    let work = base.join("work");
    let outside = base.join("outside");
    std::fs::create_dir_all(&work).expect("the working directory");
    std::fs::create_dir_all(&outside).expect("a directory outside it");
    std::fs::write(outside.join("secret.txt"), "the secret\n").expect("a file outside");
    std::os::unix::fs::symlink(&outside, work.join("x")).expect("a link in the working directory");
    let link = base.join("link");
    std::os::unix::fs::symlink(&work, &link).expect("a link to the working directory");

    let mut confined = sandbox(work.clone(), true, Network::Shut);
    confined.shell_readable.push(link.join("x"));
    let (ok, said) = run(
        &confined,
        &format!("cat {}", outside.join("secret.txt").display()),
    );
    assert!(!ok && !said.contains("the secret"), "{said}");
}

/// A `shell-read` path named inside a writable root is that root's too, though a link in the root
/// leads it out: the command may write the root, so it chooses where the link leads before the next
/// command's rule follows it.
///
/// note: judged by its directory resolved, `work/out/secret.txt` with `out` a link to a directory
/// outside was outside every root, and given a rule of its own that followed the link.
#[test]
fn a_shell_read_path_led_out_of_a_writable_root_by_a_link_is_not_granted() {
    if !enforced() {
        return;
    }
    let base = common::scratch("shell-read-led-out");
    let work = base.join("work");
    let outside = base.join("outside");
    std::fs::create_dir_all(&work).expect("the working directory");
    std::fs::create_dir_all(&outside).expect("a directory outside it");
    std::fs::write(outside.join("secret.txt"), "the secret\n").expect("a file outside");
    std::os::unix::fs::symlink(&outside, work.join("out")).expect("a link out of it");

    let mut confined = sandbox(work.clone(), true, Network::Shut);
    confined
        .shell_readable
        .push(work.join("out").join("secret.txt"));
    let (ok, said) = run(
        &confined,
        &format!("cat {}", outside.join("secret.txt").display()),
    );
    assert!(!ok && !said.contains("the secret"), "{said}");
}
