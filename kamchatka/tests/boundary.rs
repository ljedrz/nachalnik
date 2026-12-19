//! The boundary as this program works it out and says it, which is everything up to the spawn.
//!
//! note: the other half of `sandbox.rs`, and a file of its own because nothing in here needs the
//! kernel to confine anything. That file skips where Landlock does not hold; these run wherever
//! the suite does. What is under test is which paths `Reach` admits, what a refusal names, what a
//! confinement travels as on a command line, what the scratch directory is allowed to be made
//! through, and which errors `Sandbox::note_for` will claim - all of it arithmetic over paths.

use std::{path::PathBuf, process::Command, sync::Arc};

use kamchatka::{
    sandbox::{Roots, Sandbox},
    tools::{Careful, Limits, Shell},
};

mod common;

#[test]
fn the_file_tools_are_held_to_the_same_boundary() {
    use kamchatka::sandbox::{Access, Reach};

    let dir = common::workdir("reach").canonicalize().expect("it exists");
    let reach = Reach {
        workdir: dir.clone(),
        writable: vec![PathBuf::from("/usr/share")],
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    // inside, by any spelling. `./` is in here because the first live run of this came back
    // `Not a directory`: an empty remainder joined onto a resolved path appends a separator
    assert_eq!(
        reach.allows("inside.txt", Access::Reading),
        Ok(dir.join("inside.txt"))
    );
    assert_eq!(
        reach.allows("./inside.txt", Access::Reading),
        Ok(dir.join("inside.txt"))
    );
    assert_eq!(reach.allows(".", Access::Reading), Ok(dir.clone()));
    assert!(
        reach
            .allows(dir.join("inside.txt").to_str().unwrap(), Access::Reading)
            .is_ok()
    );
    // ... including one that is not there yet, which is most of what `write` is handed. Compared
    // as strings, deliberately: a `PathBuf` compares by component, so a separator on the end of
    // one is invisible to `assert_eq!` and visible to every `fs` call there is. That is how a
    // `write` which could not create a single file went on passing a test that asserted `Ok`
    let name = |path: &str| {
        reach
            .allows(path, Access::Reading)
            .map(PathBuf::into_os_string)
    };
    assert_eq!(
        name("not-there-yet.txt"),
        Ok(dir.join("not-there-yet.txt").into_os_string()),
        "a file about to be created"
    );
    assert_eq!(
        name("./not-there-yet.txt"),
        Ok(dir.join("not-there-yet.txt").into_os_string())
    );
    assert_eq!(
        name("sub/dir/new.txt"),
        Ok(dir.join("sub/dir/new.txt").into_os_string())
    );
    // ... and the whole of what that is for
    let made = reach
        .allows("not-there-yet.txt", Access::Reading)
        .expect("it is inside");
    std::fs::write(&made, "made").expect("a file about to be created can be created");

    // outside, by every spelling somebody would reach for
    assert!(reach.allows("/etc/passwd", Access::Reading).is_err());
    assert!(
        reach
            .allows("../../../etc/passwd", Access::Reading)
            .is_err(),
        "`..` is resolved, not matched"
    );
    assert!(reach.allows("/etc/../etc/passwd", Access::Reading).is_err());

    // ... including through a symlink, which is why the path is resolved rather than compared
    let link = dir.join("out");
    std::os::unix::fs::symlink("/etc", &link).expect("a symlink");
    assert!(
        reach
            .allows(link.join("passwd").to_str().unwrap(), Access::Reading)
            .is_err(),
        "a symlink out is still out"
    );
    // ... and through one to something that is not there, which cannot be canonicalized and is not
    // a file about to be created either: writing through it creates its target
    let outside = std::env::temp_dir().join(format!("kamchatka-not-there-{}", std::process::id()));
    let dangling = dir.join("dangling");
    std::os::unix::fs::symlink(&outside, &dangling).expect("a symlink");
    assert!(
        reach.allows("dangling", Access::Writing).is_err(),
        "a link to a file that does not exist yet let a write out"
    );
    let relative = dir.join("relative");
    std::os::unix::fs::symlink("../../../../../../../../tmp/kamchatka-nowhere", &relative)
        .expect("a symlink");
    assert!(reach.allows("relative", Access::Writing).is_err());
    let (one, two) = (dir.join("one"), dir.join("two"));
    std::os::unix::fs::symlink(&two, &one).expect("a symlink");
    std::os::unix::fs::symlink(&one, &two).expect("a symlink");
    assert!(
        reach.allows("one", Access::Writing).is_ok(),
        "a loop inside is still inside, and the open is what refuses it"
    );
    // a link inside to something inside that is not there yet is a file about to be created
    std::os::unix::fs::symlink(dir.join("later.txt"), dir.join("soon")).expect("a symlink");
    assert_eq!(
        name("soon"),
        Ok(dir.join("later.txt").into_os_string()),
        "a link inside to a file about to be created"
    );

    // what was opened up on purpose
    assert!(reach.allows("/usr/share/anything", Access::Reading).is_ok());
    assert!(reach.allows("/usr/share/anything", Access::Writing).is_ok());

    // ... and what was opened up for reading and no more. The two answers differ only here, which
    // is why `allows` takes what the tool is about to do rather than defaulting to one of them
    let readable = Reach {
        readable: vec![PathBuf::from("/usr/lib")],
        ..reach.clone()
    };
    assert!(
        readable
            .allows("/usr/lib/anything", Access::Reading)
            .is_ok()
    );
    let refused = readable
        .allows("/usr/lib/anything", Access::Writing)
        .expect_err("a read-only path is not writable");
    assert!(
        refused.contains("reading only"),
        "a model that has just read a file there cannot use \"outside what this session \
         reaches\": {refused}"
    );

    // ... and none of it applies when nobody asked for it
    let open = Reach {
        confined: false,
        ..reach
    };
    assert!(open.allows("/etc/passwd", Access::Reading).is_ok());
}

/// A working directory that may be searched but not listed is reached all the same, for reading
/// and for writing.
///
/// note: the open starts from a descriptor for the directory the path was allowed under, and the
/// ordinary way to get one wants read permission on it. `O_PATH` asks for none, which is what a
/// home somebody else serves, or a checkout shared with a group, is set up to need. Writing is the
/// harder half: the new file a `write` makes is made through that same descriptor, so a directory
/// that can be searched and written in but not listed would be reached for a read and not for a
/// write - and `replace` is the one that hands the descriptor to the temporary it renames over the
/// old file, so it is the one that has to be tried.
#[test]
fn a_directory_that_may_only_be_searched_is_still_reached() {
    use kamchatka::sandbox::{Access, Reach};
    use std::os::unix::fs::PermissionsExt;

    let dir = common::workdir("searchable")
        .canonicalize()
        .expect("it exists");
    let reach = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    let read = reach
        .allows("inside.txt", Access::Reading)
        .expect("it is inside");
    let written = reach
        .allows("new.txt", Access::Writing)
        .expect("it is inside");

    let set = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    // search and write, but no read: a directory something else creates files in and nobody lists
    set(0o333).expect("write and search only");
    let listed = std::fs::read_dir(&dir).is_ok();
    let opened = reach.open(&read, Access::Reading).map(|mut opened| {
        let mut said = String::new();
        std::io::Read::read_to_string(&mut opened, &mut said).map(|_| said)
    });
    let replaced = reach.replace(&written, b"made in a directory that is not listed");
    set(0o755).expect("put back");

    if listed {
        eprintln!("skipped: the owner of a directory can list it here without read");
        return;
    }
    let said = opened
        .expect("a file in a directory that may only be searched")
        .expect("text");
    assert_eq!(said, "hello");

    replaced.expect("and a new file is made in a directory that may only be searched");
    assert_eq!(
        std::fs::read_to_string(dir.join("new.txt")).expect("it was made"),
        "made in a directory that is not listed",
    );
    // sorted, because a listing comes in whatever order the filesystem keeps its entries in
    let mut left: Vec<_> = std::fs::read_dir(&dir)
        .expect("the directory, once it can be listed again")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["inside.txt", "new.txt"],
        "and nothing left beside it"
    );
}

/// A path checked and then changed into a link out, before it is opened, is refused at the open
/// rather than followed - for reading, and for writing, which would create or empty a file there.
///
/// note: the swap is done by hand between the two calls, which is the whole of what a race is:
/// something else writing to the directory after `allows` has looked at it. `openat2` is what
/// refuses it, so on a kernel without one - older than 5.6, or behind a container filter that
/// refuses the call - the open is an ordinary one and this fails, which is the right way for that
/// kernel to be found out.
#[test]
fn a_path_turned_into_a_link_out_after_it_was_checked_is_not_opened() {
    use kamchatka::sandbox::{Access, Reach};

    let base = common::scratch("swapped")
        .canonicalize()
        .expect("it exists");
    let (inside, outside) = (base.join("w"), base.join("elsewhere"));
    std::fs::create_dir_all(inside.join("d")).expect("a directory to check");
    std::fs::create_dir_all(&outside).expect("a directory outside it");
    std::fs::write(inside.join("d").join("notes.txt"), "mine").expect("a file inside");
    std::fs::write(outside.join("notes.txt"), "not yours").expect("a file outside");
    let reach = Reach {
        workdir: inside.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let read = reach
        .allows("d/notes.txt", Access::Reading)
        .expect("it is inside");
    let written = reach
        .allows("d/new.txt", Access::Writing)
        .expect("it is inside");
    std::fs::rename(inside.join("d"), base.join("d-was")).expect("moved aside");
    std::os::unix::fs::symlink(&outside, inside.join("d")).expect("and a link out in its place");

    let refused = reach
        .open(&read, Access::Reading)
        .expect_err("the path leads out now");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    reach
        .open(&written, Access::Writing)
        .expect_err("and so does this one");
    reach
        .open(&read, Access::Writing)
        .expect_err("and writing over one that is there");
    reach
        .replace(&written, b"yours now")
        .expect_err("and replacing, which makes its file in the directory");
    reach
        .replace(&read, b"yours now")
        .expect_err("over one that is there as well");
    assert!(
        !outside.join("new.txt").exists(),
        "nothing was created out there"
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("notes.txt")).expect("still there"),
        "not yours",
        "and nothing out there was emptied"
    );

    // and a path that is still what was checked opens as ever
    std::fs::remove_file(inside.join("d")).expect("the link");
    std::fs::rename(base.join("d-was"), inside.join("d")).expect("put back");
    let mut opened = reach
        .open(&read, Access::Reading)
        .expect("it is inside again");
    let mut said = String::new();
    std::io::Read::read_to_string(&mut opened, &mut said).expect("text");
    assert_eq!(said, "mine");
}

/// A root swapped for a link reaches nothing: not where the link points, and not through it.
///
/// note: a root inside a directory a command may write can be renamed by one command and a link
/// left at its name. The roots were resolved again on every call, so `fs` then reached wherever the
/// link pointed, read-only or read-write as the root was. They are resolved once when the session
/// starts, and a root with a link on the way to it is no root. That holds whether the swap came
/// before the check, between the check and the open, or was made to the working directory itself.
#[test]
fn a_root_swapped_for_a_link_reaches_nothing() {
    use kamchatka::sandbox::{Access, Reach};

    let base = common::scratch("root-swap")
        .canonicalize()
        .expect("it exists");
    let (work, shelf, secret) = (base.join("w"), base.join("w/shelf"), base.join("secret"));
    std::fs::create_dir_all(&shelf).expect("a root inside the working directory");
    std::fs::create_dir_all(&secret).expect("a directory nobody opened up");
    std::fs::write(shelf.join("book.txt"), "mine").expect("a file in the root");
    std::fs::write(secret.join("key.txt"), "not yours").expect("a file outside");
    let reach = Reach {
        workdir: base.join("elsewhere"),
        writable: vec![shelf.clone()],
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    std::fs::create_dir_all(&reach.workdir).expect("a working directory");
    let checked = reach
        .allows(&shelf.join("book.txt").to_string_lossy(), Access::Reading)
        .expect("it is in the root");

    // swapped after the check: the open refuses the link on the way to the root
    std::fs::rename(&shelf, work.join("shelf-was")).expect("moved aside");
    std::os::unix::fs::symlink(&secret, &shelf).expect("and a link in its place");
    std::fs::rename(secret.join("key.txt"), secret.join("book.txt")).expect("the same name");
    reach
        .open(&checked, Access::Reading)
        .expect_err("the root is a link now");

    // and checked after the swap: neither the link nor where it points is in reach
    for path in [shelf.join("book.txt"), secret.join("book.txt")] {
        for doing in [Access::Reading, Access::Writing] {
            reach
                .allows(&path.to_string_lossy(), doing)
                .expect_err("a root with a link on the way to it reaches nothing");
        }
    }

    // and the working directory, inside a root a command may write
    let swapped = Reach {
        workdir: work.join("proj"),
        writable: vec![work.clone()],
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    std::fs::create_dir_all(&swapped.workdir).expect("a working directory");
    std::fs::rename(&swapped.workdir, work.join("proj-was")).expect("moved aside");
    std::os::unix::fs::symlink(&secret, &swapped.workdir).expect("and a link in its place");
    swapped
        .allows("book.txt", Access::Reading)
        .expect_err("the working directory is a link now");
}

/// A path turned after it was checked into a link to somewhere else inside the reach is not
/// opened either.
///
/// note: `RESOLVE_BENEATH` refuses only a link that leaves the directory, so a link from `d` to a
/// directory of protected files beside it was followed, and the open read a file no rule had been
/// asked about. The path `allows` hands back is resolved, so any link on it at the open is a swap.
#[test]
fn a_path_turned_into_a_link_within_after_it_was_checked_is_not_opened() {
    use kamchatka::sandbox::{Access, Reach};

    let base = common::scratch("swapped-within")
        .canonicalize()
        .expect("it exists");
    let inside = base.join("w");
    std::fs::create_dir_all(inside.join("d")).expect("a directory to check");
    std::fs::create_dir_all(inside.join("private")).expect("a directory beside it");
    std::fs::write(inside.join("d").join("notes.txt"), "mine").expect("a file");
    std::fs::write(inside.join("private").join("notes.txt"), "secret").expect("another");
    let reach = Reach {
        workdir: inside.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let read = reach
        .allows("d/notes.txt", Access::Reading)
        .expect("it is inside");
    std::fs::rename(inside.join("d"), base.join("d-was")).expect("moved aside");
    // relative, as a link made in the directory would be: `RESOLVE_BENEATH` refuses an absolute
    // one wherever it points, and lets a relative one through as long as it stays inside
    std::os::unix::fs::symlink("private", inside.join("d")).expect("a link in");

    let refused = reach
        .open(&read, Access::Reading)
        .expect_err("the path is not what was checked");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    reach
        .open(&read, Access::Writing)
        .expect_err("and is not written through either");
    assert_eq!(
        std::fs::read_to_string(inside.join("private").join("notes.txt")).expect("there"),
        "secret"
    );
}

/// A directory a write is to make is not made through a link swapped in after the path was
/// checked.
///
/// note: the directories under a new file are made one name at a time from the one before, held
/// open beneath where the path was allowed, so a link put in place of one of them is refused
/// rather than followed out of the reach - the same race the test above is about, for the
/// directories `write` makes rather than the file it opens.
#[test]
fn a_directory_turned_into_a_link_out_is_not_made_through() {
    use kamchatka::sandbox::{Access, Reach};

    let base = common::scratch("made-swapped")
        .canonicalize()
        .expect("it exists");
    let (inside, outside) = (base.join("w"), base.join("elsewhere"));
    std::fs::create_dir_all(&inside).expect("the working directory");
    std::fs::create_dir_all(&outside).expect("a directory outside it");
    let reach = Reach {
        workdir: inside.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let written = reach
        .allows("d/new/notes.txt", Access::Writing)
        .expect("it is inside");
    std::os::unix::fs::symlink(&outside, inside.join("d")).expect("a link out where `d` goes");

    let refused = reach
        .make_parents(&written)
        .expect_err("the path leads out now");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(!outside.join("new").exists(), "nothing was made out there");

    // and with nothing in the way, every directory is made
    std::fs::remove_file(inside.join("d")).expect("the link");
    reach.make_parents(&written).expect("they are made");
    assert!(inside.join("d/new").is_dir());
}

/// A directory a write is to go in under is made when the one it is in can be searched but not
/// read, as `replace` already requires for the file itself.
///
/// note: the directory is opened to be held and made under, and it is opened without reading it -
/// a directory something else writes into and nobody lists is the case this is for.
#[test]
fn a_directory_made_under_one_that_may_only_be_searched() {
    use kamchatka::sandbox::{Access, Reach};
    use std::os::unix::fs::PermissionsExt;

    let dir = common::workdir("made-searchable")
        .canonicalize()
        .expect("it exists");
    let reach = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    let written = reach
        .allows("d/new/notes.txt", Access::Writing)
        .expect("it is inside");

    // search and write, but no read
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o333)).expect("search only");
    let made = reach.make_parents(&written);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).expect("put back");

    made.expect("the directories are made where it may only be searched");
    assert!(dir.join("d/new").is_dir());
}

/// A directory the write would go in under that is there but cannot be searched is left for the
/// write to be refused by, with the kernel's own reason, rather than made into an error here.
///
/// note: `make_parents` only makes what is not there. Where a part of the path cannot be looked
/// at, its absence is not known, so it is not made - the write is what says why.
#[test]
fn a_directory_that_cannot_be_searched_is_left_to_the_write() {
    use kamchatka::sandbox::{Access, Reach};
    use std::os::unix::fs::PermissionsExt;

    let base = common::scratch("unsearchable")
        .canonicalize()
        .expect("it exists");
    let inside = base.join("w");
    std::fs::create_dir_all(inside.join("locked")).expect("a directory that cannot be searched");
    let reach = Reach {
        workdir: inside.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    let written = reach
        .allows("locked/sub/notes.txt", Access::Writing)
        .expect("it is inside");

    // read and write, but no search: `sub` cannot be looked for from here
    std::fs::set_permissions(
        inside.join("locked"),
        std::fs::Permissions::from_mode(0o600),
    )
    .expect("no search");
    let made = reach.make_parents(&written);
    std::fs::set_permissions(
        inside.join("locked"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("put back");

    made.expect("nothing is made, and no error is said here");
    assert!(!inside.join("locked/sub").exists());
}

/// A refusal names everywhere the session reaches, not only the directory it started in.
///
/// note: it used to say "outside {workdir}, which is as far as this session reaches", which was
/// true until somebody passed `--sandbox-write` and false afterwards - and false in the direction
/// that costs something. A model reads a refusal as the whole boundary, so a path opened up for it
/// on purpose is one it then never goes near, and nothing in front of it says otherwise. The
/// `shell` tool has named them in its own description since the same thing happened to a confined
/// command; these three run in process and were the half left behind.
#[test]
fn a_refusal_names_what_was_opened_up() {
    use kamchatka::sandbox::{Access, Reach};

    let dir = common::workdir("named").canonicalize().expect("it exists");
    let reach = Reach {
        workdir: dir.clone(),
        writable: vec![PathBuf::from("/usr/share")],
        readable: vec![PathBuf::from("/usr/lib")],
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let refused = reach
        .allows("/etc/passwd", Access::Reading)
        .expect_err("it is outside");
    assert!(
        refused.contains(&format!("{} read-write", dir.display())),
        "{refused}"
    );
    assert!(refused.contains("/usr/share read-write"), "{refused}");
    assert!(refused.contains("/usr/lib read-only"), "{refused}");

    // and a write refused for being read-only names where it *may* write, which is the same list
    // minus the half that would be a second refusal
    let refused = reach
        .allows("/usr/lib/anything", Access::Writing)
        .expect_err("a read-only path is not writable");
    assert!(refused.contains("/usr/share"), "{refused}");
    assert!(
        !refused.contains("/usr/lib read-only"),
        "it offered the path it had just refused: {refused}"
    );

    // and a write to a path that is in no root at all is refused as outside the reach rather
    // than as one of the read-only ones, which would name a path it is not under
    let refused = reach
        .allows("/nowhere/in/particular", Access::Writing)
        .expect_err("it is outside everything");
    assert!(
        refused.contains("outside what this session reaches"),
        "a path in no root is not read-only, it is out of reach: {refused}"
    );
    assert!(
        !refused.contains("reading only"),
        "it named a read-only root the path is not under: {refused}"
    );
}

/// Under a refused `fs:write`, a write to a path opened for reading is not sent to write in the
/// working directory instead.
///
/// note: the working directory is read-only too in such a session, as the refusal of any other path
/// says, so pointing the model there sends it to a second refusal.
#[tokio::test]
async fn a_read_only_path_under_a_refused_write_sends_nowhere_else() {
    use kamchatka::{sandbox::Reach, tools::Subject};
    use nachalnik::{Capability, OutputSink, Verdict, test::call};

    let dir = common::workdir("read-only-nowhere")
        .canonicalize()
        .expect("it exists");
    let opened = PathBuf::from("/usr/share");
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::Capability(Capability::fs("write")), Verdict::Deny);
    let tools = kamchatka::tools::builtin(
        Shell {
            workdir: dir.clone(),
            writable: Vec::new(),
            readable: vec![opened.clone()],
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            policy: policy.clone(),
            confined: false,
            limits: Limits::default(),
            stragglers: Default::default(),
            layout: kamchatka::tools::Layout::Wrapped,
            env_exclude: kamchatka::tools::env_exclude(),
        },
        Reach {
            workdir: dir.clone(),
            writable: Vec::new(),
            readable: vec![opened.clone()],
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            confined: true,
        },
        Limits::default(),
    );
    let fs = tools
        .iter()
        .find(|it| it.spec().id == "fs")
        .expect("`fs` is one of them");

    let refused = fs
        .invoke(
            &call(
                "c1",
                "fs",
                serde_json::json!({
                    "action": "write", "path": "/usr/share/nothing-here.txt", "content": "x",
                }),
            ),
            OutputSink::disconnected(),
        )
        .await
        .expect("the tool answers")
        .content
        .to_text()
        .into_owned();
    assert!(refused.contains("opened for reading only"), "{refused}");
    assert!(
        !refused.contains("may write in"),
        "it named somewhere to write in a session that writes nowhere: {refused}"
    );
}

/// Under a refused `fs:write` the refusal calls the reach read-only, in the words the confinement
/// uses for the same session.
///
/// note: through `tools::builtin`, because the policy reaches the refusal through the tool. `Reach`
/// alone knows nothing of it, and called the working directory read-write while `shell` in the
/// same session called it read-only.
#[tokio::test]
async fn a_refusal_under_a_refused_write_says_read_only() {
    use kamchatka::{sandbox::Reach, tools::Subject};
    use nachalnik::{Capability, OutputSink, Verdict, test::call};

    let dir = common::workdir("named-read-only")
        .canonicalize()
        .expect("it exists");
    let opened = PathBuf::from("/usr/share");
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::Capability(Capability::fs("write")), Verdict::Deny);
    let tools = kamchatka::tools::builtin(
        Shell {
            workdir: dir.clone(),
            writable: vec![opened.clone()],
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            policy: policy.clone(),
            confined: false,
            limits: Limits::default(),
            stragglers: Default::default(),
            layout: kamchatka::tools::Layout::Wrapped,
            env_exclude: kamchatka::tools::env_exclude(),
        },
        Reach {
            workdir: dir.clone(),
            writable: vec![opened.clone()],
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            confined: true,
        },
        Limits::default(),
    );
    let fs = tools
        .iter()
        .find(|it| it.spec().id == "fs")
        .expect("`fs` is one of them");

    let refused = fs
        .invoke(
            &call(
                "c1",
                "fs",
                serde_json::json!({ "action": "read", "path": "/etc/passwd" }),
            ),
            OutputSink::disconnected(),
        )
        .await
        .expect("the tool answers")
        .content
        .to_text()
        .into_owned();
    let confined = Sandbox::of(
        &policy,
        &Roots {
            writable: vec![opened],
            ..Roots::new(dir.clone())
        },
        false,
    )
    .to_string();
    for said in [
        format!("{} read-only", dir.display()),
        "/usr/share read-only".to_owned(),
    ] {
        assert!(confined.contains(&said), "{confined}");
        assert!(refused.contains(&said), "{refused}");
    }
    assert!(!refused.contains("read-write"), "{refused}");
}

/// A system file refused by `fs` is refused as one `shell` reads, and where `shell` is refused as
/// well, as any other path outside the reach.
///
/// note: the system directories are in the shell's reach and not in this one, so a refusal that
/// sent the model to ask for `/etc/passwd` to be opened up had it asking for a file it could
/// already `cat`.
#[tokio::test]
async fn a_system_file_is_refused_by_fs_as_one_shell_reads() {
    use kamchatka::{sandbox::Reach, tools::Subject};
    use nachalnik::{Capability, OutputSink, Verdict, test::call};

    let dir = common::workdir("named-system")
        .canonicalize()
        .expect("it exists");
    let refused = |policy: Arc<Careful>, path: &'static str| {
        let tools = kamchatka::tools::builtin(
            Shell {
                workdir: dir.clone(),
                writable: Vec::new(),
                readable: Vec::new(),
                shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
                devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
                policy,
                confined: false,
                limits: Limits::default(),
                stragglers: Default::default(),
                layout: kamchatka::tools::Layout::Wrapped,
                env_exclude: kamchatka::tools::env_exclude(),
            },
            Reach {
                workdir: dir.clone(),
                writable: Vec::new(),
                readable: Vec::new(),
                shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
                confined: true,
            },
            Limits::default(),
        );
        async move {
            let fs = tools
                .iter()
                .find(|it| it.spec().id == "fs")
                .expect("`fs` is one of them");
            fs.invoke(
                &call(
                    "c1",
                    "fs",
                    serde_json::json!({ "action": "read", "path": path }),
                ),
                OutputSink::disconnected(),
            )
            .await
            .expect("the tool answers")
            .content
            .to_text()
            .into_owned()
        }
    };

    let system = refused(Arc::new(Careful::new()), "/etc/passwd").await;
    assert!(system.contains("`shell` reads"), "{system}");
    // the `shell-read` path it is under, not a phrase standing for the whole list
    assert!(system.contains("under /etc,"), "{system}");
    assert!(system.contains(&dir.display().to_string()), "{system}");
    assert!(!system.contains("opened up"), "{system}");

    let elsewhere = refused(Arc::new(Careful::new()), "/nowhere/in/particular").await;
    assert!(elsewhere.contains("opened up"), "{elsewhere}");

    let policy = Arc::new(Careful::new());
    policy.set(&Subject::Capability(Capability::exec("run")), Verdict::Deny);
    let unrun = refused(policy, "/etc/passwd").await;
    assert!(!unrun.contains("`shell`"), "{unrun}");
}

/// `~` is not expanded, and the model is told so rather than left with `No such file or directory`.
///
/// note: the same trap as `access(2)` under Landlock, in a second form. Nothing expands `~` for
/// these tools - they run in process with no shell in front of them - so `~/.gitconfig` joined
/// onto the working directory as a directory literally named `~` and came back absent. A model
/// believes that: it concludes the home directory is empty rather than that its path was taken at
/// its word, and nothing in front of it said otherwise.
#[test]
fn a_leading_tilde_is_refused_in_words_rather_than_expanded() {
    use kamchatka::sandbox::{Access, Reach};

    let dir = common::workdir("tilde").canonicalize().expect("it exists");
    let reach = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    for path in ["~", "~/.gitconfig", "~/", "~root/.ssh/id_rsa"] {
        let refused = reach
            .allows(path, Access::Reading)
            .expect_err("a leading `~` is not a path this can honour");
        assert!(
            refused.contains("`~` is not expanded here"),
            "it has to say what happened to the path: {refused}"
        );
        assert!(
            refused.contains(&dir.display().to_string()),
            "and where to write one instead: {refused}"
        );
        // note: a refusal that does not close the retry is an invitation to retry. Without this
        // sentence one model sent the same path back six times in a single turn
        assert!(
            refused.contains("refused again"),
            "and that sending the same path back will not help: {refused}"
        );
        // note: and it names no other path. Every concrete path in a refusal is read as a path to
        // try, because a refusal is read under pressure to try something else - two models
        // answered a refusal about `~/notes.txt` by reading the `./~` this used to mention
        assert!(
            !refused.contains("./~"),
            "and offers no second path to reach for: {refused}"
        );
        // note: and the shell it names is `fs`'s, for the reason `PATH_ARG` gives: "no shell in
        // front of these tools" reads as a fact about the session beside a `shell` tool
        assert!(
            refused.contains("`fs` does not go through a shell") && !refused.contains("no shell"),
            "and says it is `fs` that has no shell, not the session: {refused}"
        );
    }

    // the security half: expanding it would have `--no-sandbox` hand over a real home directory on
    // a path the model wrote, so the refusal comes before the unconfined early return
    let open = Reach {
        confined: false,
        ..reach.clone()
    };
    assert!(
        open.allows("~/.ssh/id_rsa", Access::Writing).is_err(),
        "an unconfined session is exactly where this must not expand"
    );

    // and it is the leading `~` only: a vim backup is a real file, and `./~` is how a shell asks
    // for a literal one, so neither is anybody's business but the filesystem's
    assert_eq!(
        reach.allows("notes.txt~", Access::Reading),
        Ok(dir.join("notes.txt~"))
    );
    assert_eq!(reach.allows("./~", Access::Reading), Ok(dir.join("~")));

    // the other half of the pair. A sentence at the point of failure is what lands, but it lands
    // as a surprise unless the tool said so first - which is the arrangement `shell` already has
    // with its confinement, and the reason a description is worth the tokens. Said once for every
    // `path` in `fs`'s own description, since each operation's arguments sit under `call`
    let fs = kamchatka::tools::builtin(
        Shell {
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
        },
        reach,
        Limits::default(),
    )
    .into_iter()
    .map(|tool| tool.spec())
    .find(|spec| spec.id == "fs")
    .expect("`fs` is built in");
    let said = &fs.description;
    assert!(
        said.contains("Every `path` is") && said.contains("`~` is not expanded"),
        "`fs` does not warn about it: {said}"
    );
    // and this is where the literal-`~` spelling lives, because here it is read while choosing
    // rather than while looking for something else to try
    assert!(
        said.contains("`./~`"),
        "`fs` does not say how to name one: {said}"
    );
}

/// The scratch directory is never made *through* whatever is already at its name. Its name has to
/// be predictable - it is how the process that spawned the confined one finds it again - and the
/// ruleset grants the resolved path everything a writable root gets, so a link left there by
/// somebody else would have opened up whatever it pointed at and `TMPDIR` would have sent the
/// command into it.
///
/// note: the link here belongs to this test, so it is unlinked and the directory made in its
/// place; what stops one belonging to *somebody else* being unlinked is `/tmp` being sticky, and
/// there is no second account here to write that with. What this checks is the half that can be:
/// whatever the name pointed at is not what the command gets.
#[test]
fn the_scratch_directory_is_never_somebody_elses() {
    use kamchatka::sandbox::make_scratch;

    let root = common::workdir("scratch-name");
    let (elsewhere, path) = (root.join("elsewhere"), root.join("kamchatka-0"));
    std::fs::create_dir_all(&elsewhere).expect("somewhere to point at");
    std::fs::write(elsewhere.join("secret.txt"), "hunter2").expect("something in it");

    std::os::unix::fs::symlink(&elsewhere, &path).expect("a link where the scratch goes");

    let made = make_scratch(&path).expect("it is this test's own, so it gives way");
    assert_eq!(made.path(), path);
    assert!(
        !std::fs::symlink_metadata(&path)
            .expect("it is there")
            .is_symlink(),
        "the scratch is still the link somebody else planted"
    );
    assert_eq!(
        std::fs::read_dir(&path).expect("a directory").count(),
        0,
        "and the command was handed a directory with things already in it"
    );
    assert!(
        elsewhere.join("secret.txt").exists(),
        "what the link pointed at was opened up rather than left alone"
    );

    // and it is the user's own, for the same reason a written session is: what a command leaves in
    // here is whatever it was working on, and a fresh directory under the default umask is one
    // everyone on the machine can read
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = std::fs::metadata(&path).expect("it is there").permissions();
        assert_eq!(mode.mode() & 0o777, 0o700, "{:o}", mode.mode());
    }

    // a directory left by a run whose process identifier has come round again is the common case,
    // and the command must not inherit its leavings
    std::fs::write(path.join("stale.txt"), "from the last run").expect("a leftover");
    assert_eq!(
        make_scratch(&path).as_ref().map(|it| it.path()),
        Some(path.as_path())
    );
    assert_eq!(
        std::fs::read_dir(&path).expect("a directory").count(),
        0,
        "the leftovers of the last run were handed to this one"
    );
}

/// The scratch directory is made and held under a umask that takes the owner's reading away.
///
/// note: it is held by an `O_PATH` descriptor, which needs no permission on the directory at all,
/// so a directory its owner cannot list is held like any other. The umask is the process's, so it
/// is set in a child: this test's own binary run again.
#[test]
fn the_scratch_directory_is_made_under_a_umask_without_reading() {
    use kamchatka::sandbox::make_scratch;

    const CHILD: &str = "KAMCHATKA_TEST_SCRATCH_UMASK";
    if let Some(path) = std::env::var_os(CHILD) {
        let path = PathBuf::from(path);
        // SAFETY: `umask` takes a number and cannot fail
        unsafe { libc::umask(0o400) };
        std::process::exit(match make_scratch(&path) {
            Some(made) if made.path() == path => 0,
            _ => 1,
        });
    }

    let path = common::scratch("scratch-umask").join("kamchatka-0");
    let child = Command::new(std::env::current_exe().expect("this test's binary"))
        .args([
            "--exact",
            "the_scratch_directory_is_made_under_a_umask_without_reading",
            "--test-threads=1",
        ])
        .env(CHILD, &path)
        .output()
        .expect("the child ran");
    assert_eq!(
        child.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

/// Where the gate holds, the network a command is handed follows the stance and what a person
/// allowed for the call: open for an `allow` or a granted call, shut for a `deny`, and asked about
/// otherwise.
///
/// note: `tests/sandbox.rs` runs commands under each of these, but through confinements it builds
/// by hand; this is where the policy becomes one.
#[test]
fn the_network_a_command_is_handed_follows_the_stance_and_the_grant() {
    use kamchatka::{sandbox::Network, tools::Subject};
    use nachalnik::{Capability, Verdict};

    let dir = common::workdir("network-of");
    let policy = Arc::new(Careful::new());
    policy.gate_the_network();
    let network = |granted| Sandbox::of(&policy, &Roots::new(dir.clone()), granted);
    let stance = |verdict| policy.set(&Subject::Capability(Capability::net("reach")), verdict);

    assert_eq!(network(false).network, Network::Asked);
    assert_eq!(network(true).network, Network::Open);
    stance(Verdict::Allow);
    assert_eq!(network(false).network, Network::Open);
    stance(Verdict::Deny);
    assert_eq!(network(false).network, Network::Shut);
}

/// A port a session is served on is closed to the commands confined while it is, and opened again
/// once the session stops listening.
#[tokio::test]
async fn a_served_port_is_closed_to_commands_while_it_is_served() {
    let dir = common::workdir("served-port-closed");
    let closed = || Sandbox::of(&Careful::new(), &Roots::new(dir.clone()), true).closed;

    let server = kamchatka::remote::Server::bind("tcp:127.0.0.1:0")
        .await
        .expect("it listens");
    let port: u16 = server
        .address()
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("a port");
    assert!(closed().contains(&port), "{:?}", closed());

    drop(server);
    assert!(!closed().contains(&port), "{:?}", closed());
}

/// The page's port is closed to confined commands while it listens, since the page can answer
/// permission questions, and wildcard and public addresses are refused.
#[cfg(feature = "webui")]
#[tokio::test]
async fn the_page_is_closed_to_commands_and_listens_only_on_loopback() {
    let dir = common::workdir("page-port-closed");
    let closed = || Sandbox::of(&Careful::new(), &Roots::new(dir.clone()), true).closed;

    let web = kamchatka::web::Web::bind("127.0.0.1:0", "tcp:127.0.0.1:1")
        .await
        .expect("it listens");
    let address = web.address();
    let port: u16 = address
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .and_then(|host| host.rsplit(':').next())
        .and_then(|port| port.parse().ok())
        .expect("a port");
    assert!(closed().contains(&port), "{:?}", closed());

    drop(web);
    assert!(!closed().contains(&port), "{:?}", closed());

    for (elsewhere, said) in [
        ("0.0.0.0:0", "every interface"),
        ("[::]:0", "every interface"),
        ("8.8.8.8:0", "not a loopback or private-network address"),
        (
            "[2001:4860:4860::8888]:0",
            "not a loopback or private-network address",
        ),
    ] {
        let refused = kamchatka::web::Web::bind(elsewhere, "tcp:127.0.0.1:1")
            .await
            .err()
            .unwrap_or_else(|| panic!("{elsewhere} was listened on"));
        assert!(refused.contains(said), "{elsewhere}: {refused}");
    }
    // loopback, by name or not, gives no warning
    let web = kamchatka::web::Web::bind("localhost:0", "tcp:127.0.0.1:1")
        .await
        .expect("localhost is fine");
    assert_eq!(web.reach(), kamchatka::web::Reach::Machine);
    assert_eq!(web.exposure(), None);
    // an invalid session address is refused before anything listens
    let refused = kamchatka::web::Web::bind("127.0.0.1:0", "127.0.0.1:7878")
        .await
        .err()
        .unwrap_or_else(|| panic!("a session address with no scheme was taken"));
    assert!(
        refused.contains("is not an address") && refused.contains("`tcp:HOST:PORT`"),
        "{refused}"
    );
}

/// A host name is refused beyond loopback, even where it resolves to a private address, since
/// what a name resolves to is not up to the person typing it.
#[cfg(feature = "webui")]
#[tokio::test]
async fn a_host_name_is_refused_beyond_loopback_even_when_it_resolves_to_a_private_address() {
    // `192.168.1` is not an address, so it is looked up, and resolves to a private one without
    // any network
    let refused = kamchatka::web::Web::bind("192.168.1:8080", "tcp:127.0.0.1:1")
        .await
        .err()
        .expect("a host name was listened on");
    assert!(refused.contains("is a host name"), "{refused}");
}

#[test]
fn what_goes_out_as_arguments_comes_back_as_the_same_sandbox() {
    use kamchatka::sandbox::Network;

    // every way the network can be, because each is a word on the command line and a word read
    // back as another is a command confined the wrong way
    for network in [Network::Open, Network::Shut, Network::Asked] {
        let sandbox = Sandbox {
            workdir: PathBuf::from("/tmp/work dir"),
            writable: vec![PathBuf::from("/opt/one"), PathBuf::from("/opt/two")],
            readable: vec![PathBuf::from("/opt/three")],
            workdir_writable: false,
            network,
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: vec![PathBuf::from("/dev/null"), PathBuf::from("/dev/pts")],
            closed: vec![7878, 9],
        };

        let argv = sandbox.argv("echo 'hello world'; ls");
        let (read_back, cmd) = Sandbox::from_argv(&argv).expect("it is one of ours");

        assert_eq!(read_back, sandbox, "a path with a space in it survives");
        assert_eq!(cmd, "echo 'hello world'; ls");
    }
    assert!(Sandbox::from_argv(&[]).is_none());
    assert!(Sandbox::from_argv(&["--help".into()]).is_none());
}

/// A refusal that was the confinement says so, and one that was not says nothing.
#[test]
fn a_permission_error_says_when_the_confinement_caused_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let confined = Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    // the shape the live session produced, down to the quotes rustup wraps the path in
    let note = confined
        .note_for(
            "error: could not read settings file: '/home/someone/.rustup/settings.toml': \
             Permission denied (os error 13)\n",
        )
        .expect("the path is out of reach, so this is the confinement");
    assert!(
        note.contains("/home/someone/.rustup/settings.toml"),
        "the useful part is which path: {note}"
    );
    assert!(
        note.contains("/w"),
        "and what it could have used instead: {note}"
    );
    assert!(note.contains("settings.toml is outside"), "{note}");
    // a single path out of reach is said with the sentence that is about that alone, which tells
    // the model to work inside the working directory rather than the mixed-reasons wording
    assert!(note.contains("Work inside the working directory"), "{note}");

    // two paths refused, as `echo hi > /a/out.txt; cat /a/in.txt` is, are two paths
    let note = confined
        .note_for(
            "sh: line 1: /elsewhere/out.txt: Permission denied\n\
             cat: /elsewhere/in.txt: Permission denied\n",
        )
        .expect("both are out of reach");
    assert!(
        note.contains("/elsewhere/out.txt, /elsewhere/in.txt are outside"),
        "{note}"
    );

    // a path this reaches was refused by its own permissions, and a hedge about the sandbox would
    // send a model looking for a boundary that had nothing to do with it
    assert_eq!(
        confined.note_for("cat: /etc/shadow: Permission denied\n"),
        None
    );

    // and another process's environment is the boundary, though `/proc` is readable: the sandbox
    // refuses inspecting a process outside it
    let note = confined
        .note_for("cat: /proc/1/environ: Permission denied\n")
        .expect("another process is outside the sandbox");
    assert!(note.contains("/proc/1/environ is outside"), "{note}");
    // ... and only a process's own directory: a file of `/proc` that is no process's is in reach,
    // and refused by its own permissions
    assert_eq!(
        confined.note_for("cat: /proc/kcore: Permission denied\n"),
        None
    );

    // nothing refused, nothing to say
    assert_eq!(confined.note_for("ls: no such file\n"), None);

    // refused, and naming no path this can pick out: the general answer rather than silence
    let note = confined
        .note_for("bind: Permission denied\n")
        .expect("something was refused");
    assert!(note.contains("confined"), "{note}");

    // and still where another line names a path refused by its own permissions: that line says
    // nothing about this one, which may have been the boundary
    let note = confined
        .note_for(
            "cat: /etc/shadow: Permission denied\n\
             bind: Permission denied\n",
        )
        .expect("the line naming no path may have been the confinement");
    assert!(note.contains("confined"), "{note}");

    // ... and a path that has been opened up is not the confinement either. A real directory,
    // because a root that is not there is not one this opens up - the same answer `Reach::allows`
    // gives, and for the same reason - and a real file its own permissions refuse, since a file
    // in reach that could be read would have been
    let opened_up = common::workdir("opened-up");
    let settings = opened_up.join("settings.toml");
    std::fs::write(&settings, "").expect("a file");
    std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o000))
        .expect("its permissions");
    let mut opened = confined.clone();
    opened.readable = vec![opened_up.clone()];
    assert_eq!(
        opened.note_for(&format!(
            "error: could not read settings file: '{}': Permission denied (os error 13)\n",
            settings.display()
        )),
        None,
    );

    // but a write there that the person could have made is the confinement: reached for reading
    // and not for writing, as `--sandbox-read` is and as the working directory is under
    // `--auto-deny fs:write`
    let note = opened
        .note_for(&format!(
            "sh: line 1: {}/out.txt: Permission denied\n",
            opened_up.display()
        ))
        .expect("a write the person could make, refused where this reads only");
    assert!(note.contains("may read and not write"), "{note}");
    // and only a write: running a script there that has no execute bit is refused by its own
    // mode, with the same error
    assert!(
        note.contains("if the permission error below is a write"),
        "{note}"
    );

    // refused for two reasons in one command, as `echo hi > opened/out.txt; cat /elsewhere/in.txt`
    // is: each path is said with its own, and the one this may read is not called out of reach
    let note = opened
        .note_for(&format!(
            "sh: line 1: {}/out.txt: Permission denied\n\
             cat: /elsewhere/in.txt: Permission denied\n",
            opened_up.display()
        ))
        .expect("both are the confinement");
    assert!(
        note.contains(&format!(
            "{}/out.txt is where this session may read and not write",
            opened_up.display()
        )),
        "{note}"
    );
    assert!(
        note.contains("/elsewhere/in.txt is outside what this session reaches"),
        "{note}"
    );
    // and the one held for reading keeps its hedge: a read refused there is its own mode
    assert!(
        note.contains("except a read refused where this session may read"),
        "{note}"
    );
}

/// The punctuation a message wraps a path in is not part of it: neither the full stop that ends
/// the sentence nor the `..` a name climbs with.
///
/// note: both halves of the guard in `bare`, and each is load-bearing. A full stop is only a stop
/// after a name, so `/home/someone/notes.txt.` names the file and not a file called
/// `notes.txt.`; and `../..` is two directories up rather than a name with a stop stripped off it,
/// which leaves `../` - one up - for a boundary to be named at the wrong depth.
#[test]
fn the_punctuation_around_a_path_is_not_part_of_it() {
    let confined = Sandbox {
        workdir: common::workdir("stopped-path"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    for (stderr, said) in [
        // a full stop after a quoted path is the sentence's, and the path is still the path
        (
            "cat: cannot read '/home/someone/notes.txt'. Permission denied\n",
            "/home/someone/notes.txt",
        ),
        // ... and the same where the message did not quote it
        (
            "cat: cannot read /home/someone/notes.txt. Permission denied\n",
            "/home/someone/notes.txt",
        ),
        // `..` is a climb rather than a name, so a refusal naming it is a refusal of the
        // directory it lands in
        ("cd: ../..: Permission denied\n", "../.."),
    ] {
        let note = confined
            .note_for(stderr)
            .unwrap_or_else(|| panic!("`{stderr}` names a path out of reach and nothing was said"));
        assert!(
            note.starts_with(&format!("[{said} is outside")),
            "`{stderr}` was answered with {note}"
        );
    }
}

/// A command whose refusals name more paths than are judged is told the boundary may be the cause,
/// rather than nothing.
///
/// note: `find /` names thousands of paths this reaches, each judged with a dozen `canonicalize`
/// calls and none counted towards the three a note names, so judging stops at `LOOKED`. A confined
/// path after that is not looked at, and silence would call its refusal the file's own.
#[test]
fn a_command_refused_more_paths_than_are_judged_hears_the_boundary_may_be_why() {
    use kamchatka::sandbox::Sandbox;

    let confined = Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };
    let mut stderr: String = (0..2_000)
        .map(|i| format!("find: '/usr/lib/x{i}': Permission denied\n"))
        .collect();
    stderr.push_str("find: '/home/someone/.ssh': Permission denied\n");

    let note = confined
        .note_for(&stderr)
        .expect("a refusal it did not judge may be the boundary's");
    assert!(note.contains("may be that boundary"), "{note}");

    // and the last of the paths judged is still judged: a command whose refusals name exactly
    // `LOOKED` distinct paths, the last of them out of reach, is told which path that is. Judging
    // one more than the cap is what is stopped, not the cap itself
    let dir = common::workdir("judged-to-the-cap");
    let inside = Sandbox {
        workdir: dir.clone(),
        ..confined.clone()
    };
    let mut stderr: String = (0..99)
        .map(|i| format!("cat: {}/missing{i}: Permission denied\n", dir.display()))
        .collect();
    stderr.push_str("cat: /elsewhere/last.txt: Permission denied\n");
    let note = inside
        .note_for(&stderr)
        .expect("a refusal out of reach was judged");
    assert!(
        note.contains("/elsewhere/last.txt is outside what this session reaches"),
        "the 100th path judged is named, not stopped short of: {note}"
    );
}

/// Each of the three spellings of a refusal is a refusal on its own.
///
/// note: they are listed together in `refused` and joined by `||` because any one of them is the
/// same refusal written by a different layer - a C program's `strerror`, Rust's `io::Error`
/// display, and the errno name itself. A message carrying the errno alone is written by programs
/// that have it and nothing else to say: `EACCES` out of a Go client, `os error 13` out of
/// something that formats the raw result. Read as a conjunction, both go unmentioned, and the
/// session carries on as though nothing had been refused.
#[test]
fn a_refusal_written_in_any_of_its_spellings_is_a_refusal() {
    use kamchatka::sandbox::Sandbox;

    let confined = Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    // a refusal naming nothing is owed the general sentence, and a refusal naming a path out of
    // reach is owed that path - both only if the line was recognised as a refusal at all
    for (stderr, said) in [
        (
            "sh: line 1: /home/someone/.ssh/id_rsa: os error 13\n",
            "/home/someone/.ssh/id_rsa is outside what this session reaches",
        ),
        (
            "sh: line 1: /home/someone/.ssh/id_rsa: EACCES\n",
            "/home/someone/.ssh/id_rsa is outside what this session reaches",
        ),
        // the same refusal with nothing in it to pick a path out of
        ("connect: EACCES (13)\n", "ran confined"),
    ] {
        let note = confined
            .note_for(stderr)
            .unwrap_or_else(|| panic!("`{stderr}` is a refusal and nothing was said of it"));
        assert!(note.contains(said), "{stderr}: {note}");
    }
}

/// A token that begins with a slash is a path, and is named whatever else is in it.
///
/// note: the filter leaves a URL out by asking more of a relative token than a `/` in it, and the
/// question is which clause a token reaches first. A token written `/tmp/odd://etc/passwd` is a
/// command quoting its own path with the empty component left in - and it reaches the slash at the
/// front, which is a path, so it is named. Under the second clause alone it would be a URL and
/// dropped, and the refusal would say only that something had been refused.
///
/// note: the token is the shape and not a path anybody has: what is checked is the order the two
/// clauses are read in, and this is the only token where they disagree.
#[test]
fn an_absolute_path_that_looks_like_a_url_is_still_named() {
    use kamchatka::sandbox::Sandbox;

    let confined = Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    let note = confined
        .note_for("sh: /tmp/odd://etc/passwd: Permission denied\n")
        .expect("something was refused, and it named the path");
    assert!(note.contains("/tmp/odd://etc/passwd"), "{note}");

    // ... and a URL that is not a path is left out, which is what the second clause is for: a
    // `docker` refusal naming a registry does not send a model after a path called `https:`
    let note = confined
        .note_for("dial tcp: lookup https://registry.example/v2/: Permission denied\n")
        .expect("something was refused");
    assert!(
        !note.contains("registry.example"),
        "a URL is not a path this session reaches or does not: {note}"
    );
}

/// A relative path in a refusal is judged where the command ran, and is never read as an absolute
/// one: a script with no execute bit is its own permissions, and a write one directory up is the
/// boundary, named as the command wrote it.
#[test]
fn a_relative_path_is_judged_from_the_working_directory() {
    let confined = Sandbox {
        workdir: common::workdir("relative-refusal"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    assert_eq!(
        confined.note_for("sh: line 1: ./build.sh: Permission denied\n"),
        None,
        "a file in the working directory refused is its own permissions"
    );
    let note = confined
        .note_for("sh: line 1: ../escape.txt: Permission denied\n")
        .expect("one directory up is out of reach");
    assert!(note.starts_with("[../escape.txt is outside"), "{note}");
}

/// `/dev` is accounted for as it is granted: a device there was reached, so a refusal of it is its
/// own permissions and nothing is said, while a listing of `/dev` or a file made in it is the
/// boundary and is named.
#[test]
fn a_refusal_in_dev_is_accounted_for_as_dev_is_granted() {
    let confined = Sandbox {
        workdir: common::workdir("dev-accounts"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    assert_eq!(
        confined.note_for("sh: /dev/null: Permission denied\n"),
        None,
        "a device that is there is one the command reached"
    );
    let listed = confined
        .note_for("ls: cannot open directory '/dev': Permission denied\n")
        .expect("a listing of /dev is the boundary");
    assert!(listed.contains("/dev is outside"), "{listed}");
    let made = confined
        .note_for("touch: cannot touch '/dev/made-up-by-a-test': Permission denied\n")
        .expect("a file made in /dev is the boundary");
    assert!(made.contains("/dev/made-up-by-a-test"), "{made}");
}

/// A root the person named under `/dev` is reached like one anywhere else, so a refusal beneath it
/// is the file's own permissions and nothing is said.
///
/// note: `--sandbox-write` and `--sandbox-read` are granted under `/dev` as anywhere, and only
/// `--shell-devices` is limited to it. Judging `/dev` by the devices alone told a command that a
/// terminal beneath an allowed `/dev/pts` was out of reach, when it was the terminal's owner who
/// refused it.
#[test]
fn a_root_named_under_dev_is_reached() {
    for (writable, readable) in [
        (vec![PathBuf::from("/dev/pts")], Vec::new()),
        (Vec::new(), vec![PathBuf::from("/dev/pts")]),
    ] {
        let confined = Sandbox {
            workdir: common::workdir("dev-root"),
            writable,
            readable,
            workdir_writable: true,
            network: kamchatka::sandbox::Network::Shut,
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
            closed: Vec::new(),
        };

        // note: held for reading where the person may write `/dev/pts` - a container that gives
        // them their own - a refused write there is the confinement's, and the note says that much.
        // Either way it is not called outside what the session reaches
        let read_only = !confined.readable.is_empty()
            && rustix::fs::access("/dev/pts", rustix::fs::Access::WRITE_OK).is_ok();
        let note = confined.note_for("cat: /dev/pts/4096: Permission denied\n");
        match read_only {
            false => assert_eq!(
                note, None,
                "a terminal under a root that was named is one the command reached"
            ),
            true => assert!(
                note.as_deref().is_some_and(
                    |note| note.contains("may read and not write") && !note.contains("outside")
                ),
                "a terminal under a root that was named is one the command reached: {note:?}"
            ),
        }
        let other = confined
            .note_for("cat: /dev/made-up-by-a-test: Permission denied\n")
            .expect("the rest of /dev is still the boundary");
        assert!(other.contains("/dev/made-up-by-a-test"), "{other}");
    }
}

/// What this program says about the signal scope is what the kernel does with it: where it says
/// the scope is here, a process put in it cannot signal its parent, and where it says it is not,
/// nothing is put on.
///
/// note: a `false` where the kernel has the scope leaves every command free to signal every
/// process of the person's; a `true` where it does not is a layer that would not apply, said at
/// startup as refused. Asked of what the kernel does rather than of a version number, in a child,
/// since a layer is for good: this test's own binary run again.
#[test]
fn what_this_program_says_about_the_signal_scope_is_what_the_kernel_does() {
    const CHILD: &str = "KAMCHATKA_TEST_SIGNAL_SCOPE";
    if std::env::var_os(CHILD).is_some() {
        let took = kamchatka::sandbox::scope_signals();
        let parent = i32::try_from(std::os::unix::process::parent_id()).expect("a pid");
        // SAFETY: signal 0 only asks whether the signal could be sent, and touches no memory
        let refused = unsafe { libc::kill(parent, 0) } != 0;
        std::process::exit(match (took, refused) {
            (true, true) => 0,
            (false, false) => 1,
            _ => 2,
        });
    }

    let out = Command::new(std::env::current_exe().expect("this test's binary"))
        .args([
            "--exact",
            "what_this_program_says_about_the_signal_scope_is_what_the_kernel_does",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the child ran");
    let claimed = kamchatka::sandbox::confines_signals();
    match (out.status.code(), claimed) {
        (Some(0), true) | (Some(1), false) => {}
        (code, _) => panic!(
            "this program says the scope is {}here, and the child ended with {code:?}: {}",
            if claimed { "" } else { "not " },
            String::from_utf8_lossy(&out.stderr)
        ),
    }
}

/// What the probes say on a kernel with no Landlock at all is that nothing is confined, and the
/// warning says so.
///
/// note: on a kernel that has every right the probes answer `true` whatever they do, so this runs
/// in a child refused the system call they all make, as a kernel without Landlock refuses it. A
/// probe that said `true` there, or a warning that was missing or empty, is a sandbox claiming a
/// right the kernel does not have.
#[test]
fn a_kernel_without_landlock_is_said_to_confine_nothing() {
    const CHILD: &str = "KAMCHATKA_TEST_WITHOUT_LANDLOCK";
    if std::env::var_os(CHILD).is_some() {
        if common::without_landlock().is_err() {
            std::process::exit(77);
        }
        assert!(
            !kamchatka::sandbox::confines_abstract_sockets(),
            "an abstract socket is said to be confined without Landlock"
        );
        assert!(
            !kamchatka::sandbox::confines_signals(),
            "a signal is said to be confined without Landlock"
        );
        let said = kamchatka::sandbox::weaker_here()
            .expect("a kernel without Landlock is told what its sandbox leaves out");
        assert!(said.contains("no Landlock"), "{said}");
        return;
    }

    let out = Command::new(std::env::current_exe().expect("this test's binary"))
        .args([
            "--exact",
            "a_kernel_without_landlock_is_said_to_confine_nothing",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the child ran");
    match out.status.code() {
        Some(0) => {}
        Some(77) => eprintln!("skipped: the child could not be refused Landlock"),
        other => panic!(
            "the child ended with {other:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    }
}

/// A refused connection to a socket outside what the session may write is the confinement; one the
/// session may write is never the confinement.
///
/// note: the socket's path is readable either way, which is why the rule for files said nothing:
/// a socket is held to the writing half.
#[test]
fn a_refused_socket_is_the_confinement_where_the_kernel_says_it_is() {
    use std::os::unix::net::UnixListener;

    let workdir = common::workdir("socket-accounts");
    let inside = workdir.join("s.sock");
    let outside = common::scratch("socket-accounts-out").join("s.sock");
    let _held = (
        UnixListener::bind(&inside).expect("a socket inside"),
        UnixListener::bind(&outside).expect("a socket outside"),
    );
    let confined = Sandbox {
        workdir,
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };
    let refused = |socket: &std::path::Path| {
        confined.note_for(&format!(
            "dial unix {}: connect: permission denied\n",
            socket.display()
        ))
    };

    assert_eq!(
        refused(&inside),
        None,
        "one it may write is its own permissions"
    );
    let note = refused(&outside).expect("the confinement refused it, not the socket");
    assert!(note.contains("is a socket outside"), "{note}");
}

/// A refusal naming a path that climbs out of the working directory past a directory that is not
/// there is the boundary, as `Reach::allows` has it, rather than a path inside.
#[test]
fn a_refusal_that_climbs_out_past_a_missing_directory_is_the_boundary() {
    let workdir = common::workdir("climb-accounts")
        .canonicalize()
        .expect("it exists");
    let confined = Sandbox {
        workdir: workdir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };

    let climbing = workdir.join("missing/../../../../kamchatka-nowhere/secret");
    let note = confined
        .note_for(&format!("cat: {}: Permission denied\n", climbing.display()))
        .expect("it climbed out, so the refusal is the confinement");
    assert!(note.contains("is outside"), "{note}");
}

/// A path that climbs with `..` out of a directory that is not there is refused, rather than
/// checked as though it were still inside, and refused as outside the reach the way a climb through
/// a directory that is there is.
///
/// note: `resolve` peels off what does not exist and stops at a `..` it cannot peel, so the path
/// came back with its `..`s in it and the working directory at its front - which a comparison by
/// components passes. Where there is `openat2` the open that follows refuses it; on a kernel
/// without one, where that open is an ordinary one, creating the missing directory in between was
/// a way out.
#[test]
fn a_climb_out_of_a_directory_that_is_not_there_is_refused() {
    use kamchatka::sandbox::{Access, Reach};

    let dir = common::scratch("climb").canonicalize().expect("it exists");
    let reach = Reach {
        workdir: dir.join("w"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    std::fs::create_dir_all(dir.join("w")).expect("the working directory");

    std::fs::create_dir_all(dir.join("w").join("here")).expect("a directory");
    for doing in [Access::Reading, Access::Writing] {
        let refused = reach
            .allows("nope/../../../etc/passwd", doing)
            .expect_err("it climbs out through a directory that is not there");
        // refused as a climb through a directory that is there is, so the two do not say which
        // directories exist
        let through = reach
            .allows("here/../../../etc/passwd", doing)
            .expect_err("it climbs out through a directory that is there");
        assert!(
            refused.contains("outside what this session reaches"),
            "{refused}"
        );
        assert_eq!(
            refused.replacen("nope", "here", 1),
            through,
            "a missing directory is told apart from one that is there"
        );

        // where it would land inside, the `..` it cannot follow is what is said
        let inside = reach
            .allows("nope/../notes.txt", doing)
            .expect_err("it goes up through a directory that is not there");
        assert!(inside.contains("`..`"), "{inside}");
    }
    // and a `..` through a directory that is there is resolved as it always was
    assert!(reach.allows("here/../notes.txt", Access::Writing).is_ok());
}

/// A chain of links longer than the bound is refused rather than followed to its end.
///
/// note: `LINKS` is there because two links can point at each other and forty of them can be
/// laid out by whoever made them. A counter that never moved is a bound that is not a bound: the
/// whole chain is followed, and where it lands is then compared with a reach it walked out of -
/// so the refusal that must be given is the one that says where it leads cannot be checked.
///
/// note: the chain ends at a file that is there and out of reach, so the last link is followed to
/// the end of the walk rather than to somewhere that does not exist. A chain within the bound is
/// followed here as well, which is what says the refusal is about the length.
#[test]
fn a_chain_of_links_longer_than_the_bound_is_refused() {
    use kamchatka::sandbox::{Access, Reach};

    let dir = common::scratch("links").canonicalize().expect("it exists");
    let reach = Reach {
        workdir: dir.join("w"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    std::fs::create_dir_all(&reach.workdir).expect("the working directory");

    let outside = dir.join("secret");
    std::fs::write(&outside, "").expect("a file out of reach");
    // note: longer than twice what the kernel will resolve in one go, because `resolve` compares
    // a prefix of the chain at a time and `canonicalize` answers for a chain of forty links. A
    // counter over a chain this length is the only thing standing between the walk and the end
    let chain = 82;
    for nth in 0..chain {
        let target = match nth + 1 == chain {
            true => outside.clone(),
            false => PathBuf::from(format!("l{}", nth + 1)),
        };
        std::os::unix::fs::symlink(&target, reach.workdir.join(format!("l{nth}"))).expect("a link");
    }

    let refused = reach
        .allows("l0", Access::Reading)
        .expect_err("a chain this long is not followed to its end, so where it leads is unknown");
    assert!(refused.contains("too long to follow"), "{refused}");

    // ... and one within the bound is followed, so the refusal is about the length of the chain
    // and not about links in general
    std::os::unix::fs::symlink(&outside, reach.workdir.join("near")).expect("a link");
    let refused = reach
        .allows("near", Access::Reading)
        .expect_err("it leads out of the working directory");
    assert!(
        refused.contains("outside what this session reaches"),
        "{refused}"
    );
}

/// A standard error of a great many refused paths is accounted for in a moment, naming three.
///
/// note: every path was compared against every one kept so far, each costing a dozen
/// `canonicalize` calls, before three were kept - minutes of work on a large standard error, after
/// the command had ended, with nothing to interrupt it.
#[test]
fn a_great_many_refusals_are_accounted_for_in_a_moment() {
    use kamchatka::sandbox::Sandbox;

    let confined = Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network: kamchatka::sandbox::Network::Shut,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        closed: Vec::new(),
    };
    let stderr: String = (0..300_000)
        .map(|nth| format!("/x/{nth}: Permission denied\n"))
        .collect();

    let started = std::time::Instant::now();
    let note = confined.note_for(&stderr).expect("they are out of reach");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(note.contains("/x/0") && note.contains("/x/2"), "{note}");
    assert!(!note.contains("/x/3"), "three are named: {note}");
}

/// What a confined command is said to reach names the ports closed to it, where TCP is otherwise
/// open, and says nothing of them where TCP is refused anyway.
///
/// note: found live. A served session's shell was refused a connection to the session's own port,
/// and the note on the refusal said the network was reachable - which left the one refusal that
/// happened unexplained.
#[test]
fn a_closed_port_is_part_of_what_a_command_is_said_to_reach() {
    let served = |network| Sandbox {
        workdir: PathBuf::from("/w"),
        writable: Vec::new(),
        readable: Vec::new(),
        workdir_writable: true,
        network,
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: Vec::new(),
        closed: vec![18790],
    };

    let open = served(kamchatka::sandbox::Network::Open).to_string();
    assert!(
        open.ends_with("but for port 18790 on this machine, where this session is served"),
        "{open}"
    );
    let shut = served(kamchatka::sandbox::Network::Shut).to_string();
    assert!(!shut.contains("18790"), "{shut}");
}
