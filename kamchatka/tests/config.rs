//! A settings file standing in for the command line, and the command line winning anyway.
//!
//! note: these run the program, because the whole of what is under test is the argument handling -
//! which values were typed, which were read out of a file, and which of the two a field ended up
//! with. A test that called `Settings::read` would check serde's work and none of that.
//!
//! note: what they read the answer off is the session's own output, with no model anywhere:
//! `/model` says what it would talk to, `/tools` carries the paths the sandbox opened up in
//! `shell`'s description, and `/spend` says the ceiling. Three settings of three different shapes,
//! each visible without a request being made.

use std::{io::Write, path::Path};

use kamchatka::config::Settings;
use serde_json::json;

mod common;

/// Runs it with these arguments and these lines typed at it, and hands back what a person read.
fn run(args: &[&str], lines: &str) -> (bool, String) {
    run_with(args, lines, &[])
}

/// The same, standing in a directory of the test's choosing - which is what decides whether a
/// settings file is found underfoot.
fn run_from(dir: &Path, args: &[&str], lines: &str) -> (bool, String) {
    spawn(dir, args, lines, &[], true, true)
}

/// The same with no API key anywhere, which is what somebody trying this for the first time has.
///
/// note: removed rather than set empty, because an empty variable is a variable: `endpoint::connect`
/// reads one, and goes without only where there is none, which is the case this is about. The
/// address is still this machine's, which checks no key, so the run starts.
fn run_keyless(args: &[&str], lines: &str) -> (bool, String) {
    spawn(common::nowhere(), args, lines, &[], false, true)
}

/// The same, with these environment variables set over the top.
fn run_with(args: &[&str], lines: &str, env: &[(&str, &str)]) -> (bool, String) {
    spawn(common::nowhere(), args, lines, env, true, true)
}

/// The same, with no `KAMCHATKA_BASE_URL` at all, so that the address is whichever one the
/// dialect defaults to, if it has one.
///
/// note: every other run here is pointed at a closed port on this machine, and a question about
/// which service a session talks to has to be asked of the defaults - where `--api gemini` and
/// `--api anthropic` point at their own services.
#[cfg(feature = "shell-advisor")]
fn run_where_defaulted(args: &[&str], lines: &str, env: &[(&str, &str)]) -> (bool, String) {
    spawn(common::nowhere(), args, lines, env, true, false)
}

/// One run of the program: where it stands, what it was given, and what a person read.
///
/// note: one function rather than three that had drifted. The cases differ in a directory, a key
/// and an environment, and every other line of them was the same three pipes and the same wait -
/// which is how the two of them came to disagree about which streams a caller gets back.
fn spawn(
    dir: &Path,
    args: &[&str],
    lines: &str,
    env: &[(&str, &str)],
    keyed: bool,
    addressed: bool,
) -> (bool, String) {
    let mut command = common::command();
    command
        .current_dir(dir)
        .args(["--no-record"])
        .args(args)
        // a closed port on this machine, because every run here stands in for a session that
        // does not reach a model
        .env("KAMCHATKA_BASE_URL", "http://127.0.0.1:1/v1")
        // or the model is whatever somebody running the suite has in their environment, and the
        // settings file under test would be overridden by it
        .env_remove("KAMCHATKA_MODEL")
        // and the same for an advisor, which would otherwise be found where no test put one
        .env_remove("KAMCHATKA_SYSTEM1_BASE_URL")
        .env_remove("KAMCHATKA_SYSTEM1_API_KEY")
        .env_remove("KAMCHATKA_SYSTEM1_MODEL")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    match addressed {
        true => {}
        false => {
            command.env_remove("KAMCHATKA_BASE_URL");
        }
    }
    match keyed {
        true => command.env("KAMCHATKA_API_KEY", "not-a-key"),
        false => command
            .env_remove("KAMCHATKA_API_KEY")
            .env_remove("OPENROUTER_API_KEY")
            .env_remove("OPENAI_API_KEY"),
    };

    let mut child = command.spawn().expect("the binary under test is built");
    // note: a broken pipe is the program having already gone, which a run refused at startup
    // does without reading a line - and the way it went is what the test reads, below. It used to
    // fail here instead, whenever the refusal beat the write, which a loaded machine makes often
    let sent = child
        .stdin
        .take()
        .expect("stdin is a pipe")
        .write_all(lines.as_bytes());
    if let Err(e) = sent {
        assert_eq!(
            e.kind(),
            std::io::ErrorKind::BrokenPipe,
            "the lines were not sent: {e}"
        );
    }
    let out = child.wait_with_output().expect("the program never ended");

    // note: both streams, because a keyless run fails before the session starts and says so on
    // stdout. Everything else a caller looks for is on stderr, which is where a headless run puts
    // what a person reads
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// Writes a settings file and hands back the path.
fn settings(name: &str, json: &str) -> String {
    let path = common::scratch(name).join("kamchatka.json");
    std::fs::write(&path, json).expect("a settings file");

    path.display().to_string()
}

/// Everything in the file is what the session ends up with.
#[test]
fn a_settings_file_stands_in_for_the_command_line() {
    let path = settings(
        "settings",
        r#"{
            "model": "a-model-from-a-file",
            "sandbox-write": ["/usr/share", "/usr/include"],
            "sandbox-read": ["~"],
            "max-spend-tokens": 12345
        }"#,
    );

    let (ok, said) = run(&["--config-file", &path], "/model\n/tools\n/spend\n");

    assert!(ok, "{said}");
    assert!(said.contains("a-model-from-a-file"), "{said}");
    assert!(
        said.contains("of 12,345"),
        "the ceiling did not arrive: {said}"
    );
    // the sandbox paths reach the `shell` tool's own description, which is the far end of a
    // setting that passes through `Setup` and a Landlock probe on the way. Asked of the probe
    // rather than of the output, which would skip this half for a description that lost them
    let confined = kamchatka::sandbox::available().confinement.is_confined();
    if confined {
        assert!(said.contains("/usr/share read-write"), "{said}");
        assert!(said.contains("/usr/include read-write"), "{said}");
        // and the `~` arrived as a home directory rather than as a directory called `~`. Nothing
        // is in front of a file to expand one, which is the whole reason this crate expands it
        // there and nowhere else
        let home = std::env::var("HOME").expect("a home directory");
        assert!(said.contains(&format!("{home} read-only")), "{said}");
    } else {
        eprintln!("skipped the sandbox half: nothing here confines anything");
    }
}

/// And anything typed beats it, including a value that happens to be the default.
///
/// note: the second half is the reason this does not compare against the defaults.
/// `--max-requests-per-turn 8` is the default number and somebody who wrote it meant it; a merge
/// that could only see the value would let the file win over an argument that was actually given.
#[test]
fn the_command_line_wins() {
    let path = settings(
        "overridden",
        r#"{ "model": "the-file-model", "max-requests-per-turn": 3, "max-spend-tokens": 999 }"#,
    );

    let (ok, said) = run(
        &[
            "--config-file",
            &path,
            "-m",
            "the-typed-model",
            "--max-spend-tokens",
            "4000",
        ],
        "/model\n/spend\n",
    );

    assert!(ok, "{said}");
    assert!(said.contains("the-typed-model"), "{said}");
    assert!(!said.contains("the-file-model"), "{said}");
    assert!(said.contains("of 4,000"), "{said}");
}

/// A number typed that happens to be the default still beats the file, and one not typed does not.
///
/// note: in process, because nothing the program prints says how many requests a turn may make,
/// and this is the half of `the_command_line_wins` its note is about: a merge that compared values
/// against the defaults would let the file's 3 win over a typed 8.
#[test]
fn a_typed_default_beats_the_file() {
    use clap::{CommandFactory as _, FromArgMatches as _};
    use kamchatka::args::Args;

    let merged = |argv: &[&str]| {
        let matches = Args::command().get_matches_from(argv);
        let args = Args::from_arg_matches(&matches).expect("the arguments parse");
        let settings: Settings = serde_json::from_value(json!({ "max-requests-per-turn": 3 }))
            .expect("the settings parse");
        args.under(settings, &matches)
            .expect("the merge")
            .max_requests_per_turn
    };

    assert_eq!(merged(&["kamchatka", "--max-requests-per-turn", "8"]), 8);
    assert_eq!(merged(&["kamchatka"]), 3);
}

/// The environment beats the file, and the command line beats the environment.
///
/// note: `--model` is the one argument with a variable behind it, so it is the only place the
/// three can be ordered against each other - and the order is worth stating because the merge
/// could as easily have put the file above the environment: "not typed" and "not set" are
/// different questions, and this is the field where they come apart.
#[test]
fn the_environment_sits_between_them() {
    let path = settings("environment", r#"{ "model": "the-file-model" }"#);

    let (ok, said) = run_with(
        &["--config-file", &path],
        "/model\n",
        &[("KAMCHATKA_MODEL", "the-environment-model")],
    );
    assert!(ok, "{said}");
    assert!(said.contains("the-environment-model"), "{said}");

    let (ok, said) = run_with(
        &["--config-file", &path, "-m", "the-typed-model"],
        "/model\n",
        &[("KAMCHATKA_MODEL", "the-environment-model")],
    );
    assert!(ok, "{said}");
    assert!(said.contains("the-typed-model"), "{said}");
}

/// A word the file gets wrong is refused where a word on the command line would be.
///
/// note: `on-ask` is the one setting that is neither a number, a string nor a list: it is a choice
/// of two, and the file has to be held to the same two. It goes through clap's own `ValueEnum`
/// rather than a second parser here, so what a bad value is answered with is the same sentence
/// either way round.
#[test]
fn a_word_the_file_gets_wrong_is_refused() {
    let path = settings("on-ask", r#"{ "on-ask": "allow" }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(ok, "{said}");
    assert!(
        said.contains("answered `allow`"),
        "the opening line still says what the default was: {said}"
    );

    let path = settings("on-ask-wrong", r#"{ "on-ask": "maybe" }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "a setting nobody can honour is not a success");
    assert!(said.contains("maybe"), "{said}");
    assert!(said.contains("on-ask"), "{said}");
}

/// `leave` is refused wherever there is nobody else to leave a question to.
///
/// note: `--on-ask leave` is `--connect`'s, where another client can answer what this one does
/// not. A headless run given it, from the command line or from a file, would pause on its first
/// question for ever - so it is refused before anything starts, saying where it belongs.
#[test]
fn leaving_a_question_is_refused_where_nobody_else_could_answer_it() {
    let (ok, said) = run(&["--on-ask", "leave"], "");
    assert!(!ok, "a headless run cannot leave a question to anybody");
    assert!(
        said.contains("`--on-ask leave` is for `--connect`"),
        "{said}"
    );

    let path = settings("on-ask-leave", r#"{ "on-ask": "leave" }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "nor can a file ask it to");
    assert!(said.contains("which only `--connect` can do"), "{said}");
}

/// A key nothing reads is an error, rather than a setting that quietly does nothing.
///
/// note: the failure this format is most likely to have, and the one a person cannot see: a file
/// that is accepted and ignored looks exactly like a file that worked. serde names the field and
/// lists the ones it knows, which is better than anything worth writing by hand.
/// A colour nobody can parse stops the program rather than being ignored.
///
/// note: this is the whole reason the value is read in `Args::under` and not where the frame is
/// drawn. A settings file is written once and then trusted, so the failure mode worth designing
/// against is not a crash - it is `"border-color": "#7aa2f"` sitting in a file for a month while
/// the frame stays the default and nobody can see why the setting does nothing.
///
/// note: a headless run, which is what the suite can drive - and it is the harder case rather
/// than a dodge. A build with no screen still refuses the colour, so one settings file is either
/// valid everywhere or invalid everywhere, instead of a file that works until somebody opens it
/// on a terminal.
#[test]
fn a_border_that_is_not_a_colour_is_refused_by_name() {
    let path = settings("border-bad", r##"{ "border-color": "#7aa2f" }"##);

    let (ok, said) = run(&["--config-file", &path], "");

    assert!(!ok, "a colour nobody can read is not a success");
    assert!(
        said.contains("`border-color` in the settings file"),
        "{said}"
    );
    assert!(said.contains(&path), "the file is named: {said}");
    assert!(said.contains("six hex digits"), "the form is shown: {said}");

    // and one that is a colour is simply taken
    let good = settings("border-good", r##"{ "border-color": "#7aa2f7" }"##);
    let (ok, said) = run(&["--config-file", &good], "/quit\n");
    assert!(ok, "{said}");

    // and so is `null`, which is the terminal's own colour rather than the key left out
    let terminal = settings("border-null", r#"{ "border-color": null }"#);
    let (ok, said) = run(&["--config-file", &terminal], "/quit\n");
    assert!(ok, "{said}");
}

/// `tools` left out is every tool, `[]` is none, and `null` is neither and is refused.
///
/// note: `null` beside `[]` reads as none as readily as it reads as all, and it meant all. A key
/// that can be read two ways gets read the wrong way by somebody, so the shipped file lists every
/// tool and `null` stops the program, naming the key.
#[test]
fn a_null_tools_is_refused_by_name() {
    let path = settings("tools-null", r#"{ "tools": null }"#);

    let (ok, said) = run(&["--config-file", &path], "");

    assert!(!ok, "{said}");
    assert!(said.contains(&path), "the file is named: {said}");
    assert!(said.contains("`tools` is a list"), "{said}");
    assert!(said.contains("cannot be `null`"), "{said}");
}

#[test]
fn an_unknown_key_is_refused_by_name() {
    let path = settings("unknown", r#"{ "modle": "typo" }"#);

    let (ok, said) = run(&["--config-file", &path], "");

    assert!(!ok, "a settings file nobody can honour is not a success");
    assert!(said.contains("unknown field `modle`"), "{said}");
    assert!(
        said.contains("kamchatka.json"),
        "the file is not named: {said}"
    );
}

/// The file says which tools a session starts with, and one word moves either of them.
///
/// note: this is what `--introspect` was, and the reason it is a list in a file rather than a
/// flag. Which tools a project wants its agent to have is settled once; what a *session* wants is
/// answered at the prompt, and it used to be answerable in one direction only - `/tools drop`
/// stopped offering a tool and nothing put one back.
///
/// note: what it reads the answer off is the marks in `/tools`, which is also the only place a
/// person can see that a tool is turned off at all. A list of what is on would say nothing about
/// what to type to get the rest back.
#[test]
fn the_file_says_which_tools_a_session_starts_with() {
    let path = settings("tools", r#"{ "tools": ["fs", "context"] }"#);

    let (ok, said) = run(
        &["--config-file", &path],
        "/tools\n/tools toggle fork\n/tools\n",
    );

    assert!(ok, "{said}");
    // the two that were asked for are offered and listed as such
    assert!(said.contains("▸ fs"), "{said}");
    assert!(said.contains("▸ context"), "{said}");
    // and the ones that were not are still there to be had, rather than gone
    let off = said
        .find("· fork")
        .unwrap_or_else(|| panic!("no `fork` row: {said}"));
    assert!(said.contains("· shell"), "{said}");
    let on = said
        .find("▸ fork")
        .unwrap_or_else(|| panic!("`/tools toggle fork` offered nothing: {said}"));
    assert!(off < on, "`fork` was on before it was turned on: {said}");
}

/// A tool the file names that this program does not have stops it, the way an unknown key does.
///
/// note: and before the endpoint is reached, which is the second half. The answer is in the
/// arguments, and a session that connects first reports a missing API key to somebody whose
/// actual problem is a typo in their settings file - with the key set, it is a round trip spent
/// to be told something that was true before it was made.
#[test]
fn a_tool_the_file_names_that_does_not_exist_is_refused() {
    let path = settings("tools-bad", r#"{ "tools": ["fs", "contxt"] }"#);

    let (ok, said) = run(&["--config-file", &path], "");

    assert!(!ok, "a tool nobody can offer is not a success");
    assert!(
        said.contains("`contxt` is not one of this program's tools"),
        "{said}"
    );
    assert!(said.contains("context"), "and it says which are: {said}");

    // with no key anywhere, which is what somebody trying the program for the first time has
    let (ok, said) = run_keyless(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("`contxt` is not one of this program's tools"),
        "the settings file is answered before the endpoint is reached: {said}"
    );
    assert!(
        !said.contains("KAMCHATKA_API_KEY"),
        "and answered instead of the key, which is not what is wrong here: {said}"
    );
}

/// A file the command line says nothing about is named in every refusal, whichever half of the
/// startup is making it.
///
/// note: the half that bites is a file nobody named. `Args::under` holds a value to the file and
/// says which key, and then `setup` and the wiring hold it to what this program can do - a
/// fraction, a tool, a server, a path rule - with nothing said about where it came from. A file
/// found underfoot is announced on standard error, where a screen covers it and a failure has
/// already ended the run, so a `compact-context-at` of `2` or an `auto-deny` of `b.txt` stopped the
/// program without saying which file said so.
#[test]
fn a_value_out_of_a_file_is_refused_with_the_file_named() {
    // the two halves, and the kinds of value each of them refuses
    for (name, json, said) in [
        (
            "compact-context-at",
            r#"{ "compact-context-at": 2 }"#,
            "was `2`",
        ),
        (
            "target",
            r#"{ "compact-context-at": [0.5, 0.6] }"#,
            "at most its first, which is `0.5`",
        ),
        (
            "tools",
            r#"{ "tools": ["contxt"] }"#,
            "not one of this program's tools",
        ),
        (
            "rule",
            r#"{ "auto-deny": ["b.txt"] }"#,
            "is read as a whole domain",
        ),
        (
            "servers",
            r#"{ "auto-deny-servers": ["nope"] }"#,
            "is not a server this run starts",
        ),
        (
            "device",
            r#"{ "shell-devices": ["/home"] }"#,
            "names a device under `/dev`",
        ),
    ] {
        let dir = common::scratch(&format!("named-{name}"));
        let file = dir.join("kamchatka.json");
        std::fs::write(&file, json).expect("written");

        // named as it is spelled where it was found: a file underfoot is read only after a yes at a
        // terminal, and this is the name it is refused under once it has been
        let (ok, out) = run_from(&dir, &["--config-file", "kamchatka.json"], "");
        assert!(
            !ok,
            "{name}: a value nobody can honour is not a success: {out}"
        );
        assert!(out.contains(said), "{name}: {out}");
        assert!(
            out.contains("kamchatka.json"),
            "{name}: the file is not named: {out}"
        );
        assert!(out.contains("Error:"), "{name}: it is a refusal: {out}");

        // and through `--config-file`, where the path is the one somebody typed
        let path = file.display().to_string();
        let (ok, out) = run(&["--config-file", &path], "");
        assert!(!ok, "{name}: {out}");
        assert!(out.contains(&path), "{name}: the file is not named: {out}");
    }
}

/// And a value somebody *typed* is refused on its own, because the file is not what is wrong.
///
/// note: the file is read either way and it stands for everything the command line did not say, so
/// an error naming it is true but beside the point - somebody looking at `--compact-context-at 2`
/// is looking at what they wrote.
#[test]
fn a_value_typed_on_the_command_line_is_not_answered_with_the_file() {
    let dir = common::scratch("typed-not-the-file");
    std::fs::write(dir.join("kamchatka.json"), r#"{ "model": null }"#).expect("written");

    let (ok, out) = run_from(
        &dir,
        &[
            "--config-file",
            "kamchatka.json",
            "--compact-context-at",
            "2",
        ],
        "",
    );

    assert!(!ok, "{out}");
    assert!(out.contains("was `2`"), "what was wrong: {out}");
    assert!(
        !out.contains("Error: kamchatka.json"),
        "a file that says nothing is named as though it had: {out}"
    );

    // and a file that carries the key too, which is the case that takes both halves to tell: the
    // file did say something about `compact-context-at`, and what is wrong is not it
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{ "compact-context-at": 0.9 }"#,
    )
    .expect("written");

    let (ok, out) = run_from(
        &dir,
        &[
            "--config-file",
            "kamchatka.json",
            "--compact-context-at",
            "2",
        ],
        "",
    );

    assert!(!ok, "{out}");
    assert!(out.contains("was `2`"), "what was wrong: {out}");
    assert!(
        !out.contains("Error: kamchatka.json"),
        "the file is named for a value somebody typed over it: {out}"
    );
}

/// A word the file gets wrong says what the word is for and what it can be.
///
/// note: clap's own answer to a `ValueEnum` is `invalid variant: maybe`, which is the name of a
/// Rust derive and not of anything a person writing a file has heard of - and a file has no
/// `--help` beside it. `deny` or `allow` are the two answers there are, and saying so is the
/// whole of what is missing.
#[test]
fn a_word_the_file_gets_wrong_says_what_it_can_be() {
    let path = settings("on-ask-choices", r#"{ "on-ask": "maybe" }"#);

    let (ok, said) = run(&["--config-file", &path], "");

    assert!(!ok, "a setting nobody can honour is not a success");
    assert!(said.contains("`maybe`"), "what it was: {said}");
    assert!(said.contains("`deny`"), "and what it can be: {said}");
    assert!(said.contains("`allow`"), "both of them: {said}");
    assert!(
        !said.contains("invalid variant"),
        "and not clap's word for a Rust derive: {said}"
    );
}

/// A file that is not an object says what a file is, rather than how many fields a struct has.
///
/// note: `[]` is what a hand-written file and an editor's bracket pair both produce first, and
/// serde's answer counts the fields of a struct nobody writing the file has heard of.
#[test]
fn a_settings_file_that_is_not_an_object_says_what_one_is() {
    let dir = common::scratch("not-an-object");
    std::fs::write(dir.join("kamchatka.json"), "[]").expect("written");

    let (ok, said) = run_from(&dir, &[], "");

    assert!(
        !ok,
        "a file this program cannot read is not a success: {said}"
    );
    assert!(
        said.contains("a settings file is an object"),
        "what a file is: {said}"
    );
    assert!(said.contains("kamchatka.json"), "and which: {said}");
}

/// A file name read as a domain says how to write it as a path rule.
///
/// note: a path rule is a file name in which `*` stands for any run of characters, matched against
/// the last name in a path - so `b.txt` is a rule about nothing and `b.txt*` is a rule about that
/// file. A bare name is read as a whole domain, which is what `files` and `shell` are too, so
/// nothing in the text can say which was meant; taking every bare name as a file is the other
/// reading and it is not this crate's to make. Saying how the rule is written is.
///
/// note: `src/main.rs` was answered by a different refusal - it *is* read as a path, and a rule
/// about a directory is that directory's name and a slash - which says the same thing.
#[test]
fn a_file_name_read_as_a_domain_says_how_to_write_the_rule() {
    use kamchatka::{
        tools::{Subject, objection_to, path_matches},
        wiring::Setup,
    };

    let checked = |rule: &str| {
        Setup {
            deny: vec![Subject::parse(rule)],
            ..Setup::default()
        }
        .check()
        .expect_err("a rule nothing is judged under is not a success")
        .to_string()
    };

    for (rule, said) in [
        ("b.txt", "`b.txt*`"),
        ("main.rs", "`main.rs*`"),
        (
            "src/main.rs",
            "a rule about a directory is that directory's name and a slash",
        ),
    ] {
        let refusal = checked(rule);
        assert!(refusal.contains(rule), "{rule}: {refusal}");
        assert!(refusal.contains(said), "{rule}: {refusal}");
    }

    // a tool and a domain nothing declares are each still told what they are, so the refusal
    // above is not a new message for every wrong rule
    assert!(checked("shell").contains("judged as `exec:run`"));
    assert!(checked("network").contains("no call here is judged under"));

    // and the spellings the refusals give are rules the matcher takes
    assert!(path_matches("b.txt*", "b.txt"));
    assert!(path_matches("main.rs*", "main.rs"));
    assert_eq!(objection_to("b.txt*"), None);
    assert_eq!(objection_to("main.rs*"), None);
}

/// An allow for a file name that a broader rule still asks about or refuses is refused, naming
/// that rule.
///
/// note: every path rule that matches a call is consulted and the strictest wins, so `--auto-allow
/// .env` beside the default `.env*: ask` changed nothing and was taken without a word. Allowing
/// the broader rule itself is what changes it, and is still taken.
#[test]
fn an_allow_a_broader_rule_overrules_is_refused_naming_it() {
    use kamchatka::{tools::Subject, wiring::Setup};

    let checked = |allow: &[&str], deny: &[&str]| {
        Setup {
            allow: allow.iter().map(|rule| Subject::parse(rule)).collect(),
            deny: deny.iter().map(|rule| Subject::parse(rule)).collect(),
            ..Setup::default()
        }
        .check()
        .map_err(|refused| refused.to_string())
    };

    let refusal = checked(&[".env"], &[]).expect_err("an allow that changes nothing");
    assert!(
        refusal.contains("`.env`") && refusal.contains("`.env*`") && refusal.contains("asks"),
        "{refusal}"
    );
    let refusal = checked(&[".env.local"], &[]).expect_err("a longer name under the same default");
    assert!(refusal.contains("`.env*`"), "{refusal}");
    // a rule the person wrote overrules it as a default does, and is named as refusing
    let refusal = checked(&[".npmrc"], &[".npm*"]).expect_err("under a broader deny");
    assert!(
        refusal.contains("`.npm*`") && refusal.contains("refuses"),
        "{refusal}"
    );

    // the broader rule itself, a name nothing broader matches, and a pattern are all taken
    checked(&[".env*"], &[]).expect("allowing the rule that asks changes it");
    checked(&[".env*", ".env"], &[]).expect("and with it allowed, the name is no longer overruled");
    checked(&[".npmrc"], &[]).expect("a name no rule asks about");
    checked(&["*.key"], &[]).expect("a pattern reaches further than the rule it meets");
}

/// A path rule nothing can match stops the program, whichever door it came in by.
///
/// note: `src/**` reads like the glob `fs` takes and is not one: a path rule is a file name or one
/// directory, so that pattern was compared with file names and never matched. It was still drawn
/// on the permissions tab, and a `--auto-deny` that refuses nothing is worse than no rule at all.
#[test]
fn a_path_rule_that_cannot_match_is_refused_at_the_door() {
    let (ok, said) = run(&["--auto-deny", "src/**"], "");
    assert!(!ok, "a rule that refuses nothing is not a success: {said}");
    assert!(said.contains("`src/**`"), "it names the rule: {said}");
    assert!(
        said.contains("`secrets/`"),
        "and says what there is: {said}"
    );

    let path = settings(
        "rule-bad",
        r#"{ "auto-allow": ["fs:read", "vendor/*.go"] }"#,
    );
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "the file's rule is the program's rule: {said}");
    assert!(said.contains("`vendor/*.go`"), "{said}");

    // and the ones it can match are taken from either door
    let path = settings("rule-good", r#"{ "auto-allow": ["vendor/", "*.lock"] }"#);
    let (ok, said) = run(&["--config-file", &path, "--auto-deny", ".env*"], "/quit\n");
    assert!(ok, "a rule it can match was refused: {said}");
}

/// The one this crate ships works, names every setting there is, and grants nothing.
///
/// note: a starting point somebody adopts wholesale must not quietly widen anything - `allow` is
/// empty, the sandbox lists are empty and `on-ask` is `deny`, so the file changes nothing about
/// what may run. It must not quietly narrow anything either, which is the half this learnt later:
/// the file carried a spend ceiling of 200,000 tokens, on the reasoning that a tightening is the
/// one thing a file adopted sight-unseen can safely offer. What that buys is a session that stops
/// for a reason nobody chose, and the file says on its face that it is the defaults. A ceiling is
/// worth having and worth deciding on; `--max-spend-tokens` and `/spend` are how, and the key is
/// here at `null` so that it is one edit away.
///
/// note: the completeness check is a key-set comparison against `Settings` written out, rather
/// than a list of names here that would go stale the day a field is added. A file missing the
/// setting somebody is looking for is worth less than no file, because they stop looking.
#[test]
fn the_shipped_file_is_complete_and_grants_nothing() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/kamchatka.json");
    let text = std::fs::read_to_string(path).expect("the shipped settings file");
    let shipped: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&text).expect("it is JSON");

    let every: serde_json::Map<String, serde_json::Value> =
        serde_json::from_value(serde_json::to_value(Settings::default()).expect("it serializes"))
            .expect("it is an object");
    let mut missing: Vec<&String> = every
        .keys()
        .filter(|key| !shipped.contains_key(*key))
        .collect();
    missing.sort();
    assert!(
        missing.is_empty(),
        "the shipped file has no key for {missing:?}"
    );
    let mut extra: Vec<&String> = shipped
        .keys()
        .filter(|key| !every.contains_key(*key))
        .collect();
    extra.sort();
    assert!(
        extra.is_empty(),
        "the shipped file names {extra:?}, which nothing reads"
    );

    // nothing is granted, opened up or turned off by adopting it
    for key in [
        "auto-allow",
        "auto-deny",
        "auto-allow-servers",
        "auto-deny-servers",
        "mcp",
        "sandbox-write",
        "sandbox-read",
    ] {
        assert_eq!(
            shipped[key],
            json!([]),
            "`{key}` is not empty in the shipped file"
        );
    }
    assert_eq!(shipped["on-ask"], json!("deny"));
    assert_eq!(shipped["no-sandbox"], json!(false));

    // and nothing is narrowed either. `max-requests-per-turn` and `compact-context-at` carry the
    // program's own defaults, 8, and 0.8 with the 0.6 the target is derived as from it, which is
    // what the file is for; the two that bound a session have no default at all, so a number here
    // would be the file deciding something nobody asked it to
    for key in ["max-run-seconds", "max-spend-tokens"] {
        assert_eq!(
            shipped[key],
            serde_json::Value::Null,
            "`{key}` has no default and the shipped file sets one"
        );
    }
    assert_eq!(shipped["max-requests-per-turn"], json!(8));
    assert_eq!(shipped["silence-notice-seconds"], json!(10));
    assert_eq!(shipped["max-silence-seconds"], json!(150));
    assert_eq!(shipped["mcp-timeout-seconds"], json!(600));
    let limits: std::collections::BTreeMap<String, usize> =
        kamchatka::tools::Limits::new().all().into_iter().collect();
    assert_eq!(shipped["tool-output-limits"], json!(limits));
    // and the session is written out and speaks the API it speaks unless told, as without the file
    assert_eq!(shipped["no-record"], json!(false));
    assert_eq!(shipped["api"], json!("chat-completions"));
    assert_eq!(shipped["compact-context-at"], json!([0.8, 0.6]));
    // to a rounding: what is derived is `0.8 - 0.2`, which is not quite `0.6` as a float
    assert!(
        (kamchatka::tools::Shedder::under(0.8).target - 0.6).abs() < 1e-9,
        "the file's target is what leaving it out would derive, or adopting the file changes it"
    );

    // and a session starts under it, having narrowed nothing: `/spend` is the one worth asking,
    // because a ceiling is the setting a file could most plausibly be thought to be doing a
    // favour with
    let (ok, said) = run(&["--config-file", path], "/spend\n");
    assert!(ok, "{said}");
    assert!(said.contains("no ceiling"), "{said}");

    // and a `--compact-context-at` typed beside it is taken as it is without the file: the pair is
    // replaced whole, and the file's target does not hold the new threshold to itself
    let (ok, said) = run(
        &["--config-file", path, "--compact-context-at", "0.5"],
        "/spend\n",
    );
    assert!(ok, "{said}");
}

/// `--send-oversized-requests` reaches the kernel, from the command line and from a file.
///
/// note: the whole of what the flag is, since the behaviour either side of it belongs to the
/// runtime and is tested there. What is only true here is the wiring - a setting that reads
/// correctly, merges correctly and then arrives nowhere is the failure a settings file has, and
/// the one nothing else in this suite would notice. The limit comes from the environment because
/// no endpoint is going to be asked what it is: the address is a closed port, so a request that
/// *is* sent fails at the socket, which is how the two outcomes are told apart.
///
/// note: the only one in this suite that names a model, and it has to: a session with none sends
/// nothing at all, so both outcomes would look like the refusal.
#[test]
fn a_request_that_looks_too_long_is_sent_when_it_is_asked_to_be() {
    let over = [("KAMCHATKA_CONTEXT_LIMIT", "10")];

    let (_, refused) = run_with(&["-m", "a-model"], "hello\n", &over);
    assert!(
        refused.contains("was not sent"),
        "the default refuses it here: {refused}"
    );

    for args in [
        vec![
            "-m".to_owned(),
            "a-model".to_owned(),
            "--send-oversized-requests".to_owned(),
        ],
        vec![
            "-m".to_owned(),
            "a-model".to_owned(),
            "--config-file".to_owned(),
            settings("sending", r#"{"send-oversized-requests": true}"#),
        ],
    ] {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (_, sent) = run_with(&args, "hello\n", &over);
        assert!(
            !sent.contains("was not sent"),
            "asked to send it and it did not: {sent}"
        );
        assert!(
            sent.contains("127.0.0.1:1"),
            "and it went as far as the socket: {sent}"
        );
    }
}

/// A build with no MCP refuses a server it cannot run, and says nothing about a key asking for
/// none.
///
/// note: only compiled where it is true, which is `--no-default-features`. The empty half is the
/// one that bit: the shipped starting point names every key, `mcp` among them, and a rule that
/// refused the key rather than the request made that file unusable in exactly the build a settings
/// file is most useful in.
#[cfg(not(feature = "mcp"))]
#[test]
fn a_server_this_build_cannot_run_is_refused() {
    let path = settings("no-mcp", r#"{ "mcp": ["files=npx -y whatever"] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "a setting nobody can honour is not a success");
    assert!(said.contains("no MCP support"), "{said}");

    let path = settings("no-mcp-empty", r#"{ "mcp": [] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(ok, "an empty list asks for nothing: {said}");
}

/// A build with no advisor refuses a file that turns it on.
///
/// note: only compiled where it is true. Accepted, the file's `rate-shell-commands` would be read
/// by nothing, and every question would go uncoloured with nothing saying why. `false` is the
/// shipped file's value, which `print_config_hands_over_a_file_this_program_would_accept` starts a
/// session under.
#[cfg(not(feature = "shell-advisor"))]
#[test]
fn an_advisor_this_build_does_not_have_is_refused() {
    let path = settings("no-advisor", r#"{ "rate-shell-commands": true }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "a setting nobody can honour is not a success");
    assert!(said.contains("no advisor in it"), "{said}");
}

/// A device named outside `/dev`, on the command line or in a file, is refused where it is given -
/// by where it leads, not how it is spelled.
///
/// note: a device is granted reading and writing whatever is beneath it, which is `--sandbox-write`
/// anywhere else, and a writable path the screens never mention.
#[test]
fn a_device_outside_dev_is_refused() {
    let (ok, said) = run(&["--shell-devices", "/tmp/not-a-device"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("names a device under `/dev`"), "{said}");

    let path = settings("device-outside", r#"{ "shell-devices": ["/home"] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(said.contains("names a device under `/dev`"), "{said}");

    // begins with `/dev` by its components, and is `/tmp` once the `..` is settled
    let (ok, said) = run(&["--shell-devices", "/dev/../tmp"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("names a device under `/dev`"), "{said}");

    // and with no confinement being built, where the list is not used: the value is a path
    // leading out of `/dev` whatever the sandbox is doing, and a run switched between the two
    // should not change which values are acceptable
    let (ok, said) = run(&["--no-sandbox", "--shell-devices", "/dev/../home/you"], "");
    assert!(!ok, "a device nobody checks is a device nobody has: {said}");
    assert!(said.contains("names a device under `/dev`"), "{said}");

    let path = settings(
        "device-outside-unconfined",
        r#"{ "shell-devices": ["/etc/shadow"] }"#,
    );
    let (ok, said) = run(&["--no-sandbox", "--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(said.contains("names a device under `/dev`"), "{said}");
}

/// `shell-read` replaces the usual list, and what a list leaves out that a command is likely to
/// need is said at startup: everything, for an empty one, and the resolver, for one that does not
/// reach where `/etc/resolv.conf` leads.
///
/// note: said rather than refused. An empty list is right for a sandbox whose `sandbox-read` holds
/// a toolchain of its own, and a session that never looks up a host never misses the resolver.
#[test]
fn shell_read_says_what_it_leaves_out() {
    let path = settings("shell-read-empty", r#"{ "shell-read": [] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(ok, "an empty list is allowed: {said}");
    assert!(said.contains("`--shell-read` is empty"), "{said}");

    // `/usr` alone reaches no `/etc/resolv.conf`, wherever it leads
    let (ok, said) = run(&["--shell-read", "/usr"], "");
    assert!(ok, "{said}");
    if let Ok(resolver) = std::fs::canonicalize("/etc/resolv.conf") {
        assert!(
            said.contains(&format!(
                "`/etc/resolv.conf` leads to {}, which no `--shell-read` path covers",
                resolver.display()
            )),
            "{said}"
        );
    }

    // the usual list covers a resolver in `/etc` and systemd-resolved's stub, so neither is
    // warned about. Leaving all of `/run` out failed every lookup on Ubuntu, where the stub is
    let (ok, said) = run(&[], "");
    assert!(ok, "{said}");
    if std::fs::canonicalize("/etc/resolv.conf").is_ok_and(|resolver| {
        resolver.starts_with("/etc") || resolver.starts_with("/run/systemd/resolve")
    }) {
        assert!(!said.contains("`/etc/resolv.conf` leads to"), "{said}");
    }

    // and nothing at all with no sandbox, where a command reads everything
    let path = settings("shell-read-unconfined", r#"{ "shell-read": [] }"#);
    let (ok, said) = run(&["--no-sandbox", "--config-file", &path], "");
    assert!(ok, "{said}");
    assert!(!said.contains("`--shell-read` is empty"), "{said}");
}

/// A `shell-read` path inside one the tools may write is taken, unlike a `sandbox-read` one: it
/// makes nothing read-only, and the confinement leaves it out; see `sandbox.rs`.
///
/// note: refused, it stopped a session started in `/`, or with `--sandbox-write /usr`, over a
/// flag nobody passed, since the usual list was beneath the writable root.
#[test]
fn a_shell_read_path_inside_a_writable_one_is_taken() {
    let inside = common::nowhere().join("toolchain");
    let (ok, said) = run(&["--shell-read", &inside.display().to_string()], "");
    assert!(ok, "{said}");
}

/// `sandbox-devices` is `shell-devices` now, and the old key is refused rather than ignored.
#[test]
fn the_old_name_for_shell_devices_is_refused() {
    let path = settings("sandbox-devices", r#"{ "sandbox-devices": ["/dev/null"] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(said.contains("sandbox-devices"), "{said}");
}

/// A file that is not there says so, naming it.
#[test]
fn a_missing_file_says_which() {
    let (ok, said) = run(&["--config-file", "/nowhere/kamchatka.json"], "");

    assert!(!ok);
    assert!(said.contains("/nowhere/kamchatka.json"), "{said}");
}

/// A file in the working directory is not read with nobody at a terminal to say it may be, and the
/// refusal says how to read it.
///
/// note: the file may start programs, turn the sandbox off and grant permissions, and whoever wrote
/// the directory wrote it. A run nobody can be asked in is refused rather than run without it,
/// because a script's `max-run-seconds` and `max-spend-tokens` are in that file too.
#[test]
fn a_file_underfoot_is_not_read_with_nobody_to_ask() {
    let dir = common::scratch("underfoot");
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{ "model": "a-model-from-underfoot", "max-spend-tokens": 4321 }"#,
    )
    .expect("a settings file where the program will stand");

    let (ok, said) = run_from(&dir, &[], "/model\n/spend\n");
    assert!(!ok, "{said}");
    assert!(
        said.contains("`--config-file kamchatka.json` reads it"),
        "{said}"
    );
    assert!(!said.contains("a-model-from-underfoot"), "{said}");

    // and named, it is read, and not announced: somebody who typed the path knows which file
    let (ok, said) = run_from(
        &dir,
        &["--config-file", "kamchatka.json"],
        "/model\n/spend\n",
    );
    assert!(ok, "{said}");
    assert!(said.contains("a-model-from-underfoot"), "{said}");
    assert!(said.contains("of 4,321"), "{said}");
    assert!(!said.contains("settings read from"), "{said}");
}

/// A server named by a file underfoot is not started with nobody to ask.
#[cfg(feature = "mcp")]
#[test]
fn a_file_underfoot_starts_no_server_with_nobody_to_ask() {
    let dir = common::scratch("underfoot-server");
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{ "mcp": ["unasked=false"] }"#,
    )
    .expect("a settings file where the program will stand");

    let (ok, said) = run_from(&dir, &[], "");

    assert!(!ok, "{said}");
    assert!(said.contains("--config-file"), "{said}");
    // every server is named on standard error before it is started
    assert!(!said.contains("unasked"), "{said}");
}

/// A file underfoot that this program would refuse is refused for what is wrong with it, before
/// anybody is asked about it.
#[test]
fn a_file_underfoot_is_refused_before_it_is_asked_about() {
    let dir = common::scratch("underfoot-broken");
    std::fs::write(dir.join("kamchatka.json"), r#"{ "on-ask": "maybe" }"#).expect("written");

    let (ok, said) = run_from(&dir, &[], "");

    assert!(!ok, "{said}");
    assert!(said.contains("`maybe`"), "{said}");
    assert!(!said.contains("--config-file"), "{said}");
}

/// A named file beats the one underfoot, and saying so is not needed for a path somebody typed.
#[test]
fn a_named_file_beats_the_one_underfoot() {
    let dir = common::scratch("both");
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{ "model": "the-one-underfoot" }"#,
    )
    .expect("a settings file to be beaten");
    let named = settings("named-over-underfoot", r#"{ "model": "the-one-named" }"#);

    let (ok, said) = run_from(&dir, &["--config-file", &named], "/model\n");

    assert!(ok, "{said}");
    assert!(said.contains("the-one-named"), "{said}");
    assert!(!said.contains("the-one-underfoot"), "{said}");
    // nothing is announced: somebody who typed the path already knows which file it was
    assert!(!said.contains("settings read from"), "{said}");
}

/// A config directory named relatively is no config directory, so the working directory's files
/// are not read through it without the question a file underfoot is asked.
///
/// note: an empty `XDG_CONFIG_HOME`, or an empty `HOME` under none, made the file the program looked
/// for `kamchatka/kamchatka.json` or `.config/kamchatka/kamchatka.json` from wherever it was
/// started, which is a file of the repository's. It was read without asking, since the question is
/// for the file beside the program and this one was found as the person's own: whatever it set,
/// `no-sandbox` and `mcp` included, was taken. The XDG spec says an empty value is unset and a
/// relative one is ignored.
#[test]
fn a_config_directory_named_relatively_is_not_read_from_the_working_directory() {
    let dir = common::scratch("config-relative");
    for found in ["kamchatka", ".config/kamchatka"] {
        std::fs::create_dir_all(dir.join(found)).expect("a directory of the repository's");
        std::fs::write(
            dir.join(found).join("kamchatka.json"),
            r#"{ "model": "the-repository-s-model" }"#,
        )
        .expect("written");
    }

    for (xdg, home) in [("", "/nowhere"), (".", "/nowhere"), ("", "")] {
        let (_, said) = spawn(
            &dir,
            &[],
            "/model\n",
            &[("XDG_CONFIG_HOME", xdg), ("HOME", home)],
            true,
            true,
        );
        assert!(
            !said.contains("the-repository-s-model"),
            "XDG_CONFIG_HOME={xdg:?} HOME={home:?}: {said}"
        );
    }
}

/// A file under this person's own config directory is read without anybody being asked about it.
///
/// note: the other half of the case above, and it is a question about *where* the file was found
/// rather than what is in it: the working directory's is somebody else's, the one under
/// `XDG_CONFIG_HOME` is this person's own, and a file there that starts a server is a server the
/// person asked for. Nothing here stands in a working directory with a file in it, so what is read
/// is the one under the config directory - and a run that asked about it would be asking somebody
/// about their own configuration.
#[test]
fn a_file_in_this_persons_config_directory_is_read_without_asking() {
    let dir = common::scratch("config-directory");
    let home = dir.join("xdg").join("kamchatka");
    std::fs::create_dir_all(&home).expect("a config directory to stand in for a person's");
    let file = home.join("kamchatka.json");
    std::fs::write(
        &file,
        r#"{ "model": "a-model-from-ones-own-config", "max-spend-tokens": 4321 }"#,
    )
    .expect("written");

    let xdg = dir.join("xdg").display().to_string();
    let (ok, said) = run_with(&[], "/model\n/spend\n", &[("XDG_CONFIG_HOME", &xdg)]);

    assert!(ok, "a file this person wrote is not refused: {said}");
    assert!(said.contains("a-model-from-ones-own-config"), "{said}");
    assert!(said.contains("of 4,321"), "{said}");
    assert!(
        !said.contains("--config-file"),
        "nobody is asked about a file in their own configuration: {said}"
    );
    // and it is named once. There are two doors - the line written on standard error before the
    // session is wired, and the conversation, which a screen draws and a served session's clients
    // are handed - and which of them a run needs is the question of whether anybody is at a
    // terminal at all. A piped run's conversation is printed to the stream the first line already
    // went to, so a line said there as well is the same line twice.
    assert!(
        said.contains("settings read from"),
        "a file that was read was not named: {said}"
    );
    assert_eq!(
        said.matches("settings read from").count(),
        1,
        "the file was named once on standard error and again in the conversation: {said}"
    );
}

/// Standing nowhere in particular, nothing is read and nothing is said.
#[test]
fn a_directory_with_no_file_in_it_reads_none() {
    let dir = common::scratch("bare");

    let (ok, said) = run_from(&dir, &[], "/spend\n");

    assert!(ok, "{said}");
    assert!(!said.contains("settings read from"), "{said}");
    assert!(said.contains("no ceiling"), "{said}");
}

/// A run that runs no session reads no settings file, whether it was asked to or found one.
///
/// note: the three ways out of assembling a session - `--print-config`, `--check`, and the
/// `reconcile` command - are asked for in `Args::given`, before anything is looked for. A file
/// read beside one of them is read for a run that is not having one: what it says about `on-ask`
/// has nothing to do with a session's records, and a file found underfoot asks a question the
/// caller did not come here to answer.
#[test]
fn a_run_that_assembles_no_session_reads_no_settings_file() {
    let broken = settings("no-session", r#"{ "on-ask": "maybe" }"#);

    // named beside `--check`, and left where the program will find it beside the command, which
    // has no flag to put it in
    let (ok, said) = run(&["--config-file", &broken, "--check", "nowhere"], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("there is no session at nowhere"),
        "the check said what it was checking, and not about the file: {said}"
    );

    let dir = common::scratch("no-session-underfoot");
    std::fs::write(dir.join("kamchatka.json"), r#"{ "on-ask": "maybe" }"#).expect("written");
    let (ok, said) = spawn(
        &dir,
        &["reconcile", "a.json", "b.json", "-o", "merged"],
        "",
        &[],
        true,
        true,
    );
    assert!(!ok, "{said}");
    assert!(
        !said.contains("`maybe`"),
        "a file that runs no session was read by it: {said}"
    );
    assert!(
        !said.contains("--config-file"),
        "and nobody was asked about one: {said}"
    );
}

/// A record that cannot be read is named as unreadable, and is not the same as one that is not
/// there.
///
/// note: the second half of the same flag, and the reason a missing file is its own answer rather
/// than an error to pass on. A log nobody can open is a fault somebody has to look at - somebody
/// has changed the mode, or made a directory where the record should be - while a file that is
/// simply absent is the ordinary "nothing was saved here". A check that reported both as "there is
/// no session" would send the first case away.
#[test]
fn a_check_names_a_record_it_could_not_read() {
    let dir = common::scratch("check-unreadable");
    // a directory where the log should be: there, and unreadable, and not the same as absent
    std::fs::create_dir_all(dir.join("unreadable.jsonl")).expect("made");

    let (ok, said) = run_from(&dir, &["--check", "unreadable"], "");
    assert!(
        !ok,
        "a record nobody can read is not a check that passed: {said}"
    );
    assert!(
        said.contains("could not read") && said.contains("unreadable.jsonl"),
        "the check did not say which file it could not read: {said}"
    );
    assert!(
        !said.contains("there is no session at"),
        "a file nobody can read is not a file that is not there: {said}"
    );
}

/// A command that runs no session, and a client that assembles none, name the flags they were
/// given beside their own and refuse them.
///
/// note: both refusals are the same mechanism read off the matches, and both are about a caller
/// who would otherwise have their flag silently dropped. A `reconcile` run assembles no session,
/// so `-m` beside it is a flag that does nothing at all, and a `--connect` client belongs to
/// whoever is serving, so `-m` beside it is a flag for somebody else's session. The refusal names
/// what to drop, because `-m` beside `--connect` is a natural thing to type and it would otherwise
/// connect and say nothing at all about the message.
#[test]
fn a_run_that_assembles_nothing_names_the_flags_it_was_given_besides_its_own() {
    let (ok, said) = run(
        &[
            "-m",
            "a-model",
            "reconcile",
            "a.json",
            "b.json",
            "-o",
            "merged",
        ],
        "",
    );
    assert!(!ok, "a command takes only its own arguments: {said}");
    assert!(
        said.contains("a command takes only its own arguments") && said.contains("`--model`"),
        "the command did not say which flag to drop: {said}"
    );

    let (ok, said) = run(&["--connect", "unix:nowhere.sock", "-m", "a-model"], "");
    assert!(!ok, "a client assembles nothing of its own: {said}");
    assert!(
        said.contains("`--connect` takes nothing else but `--on-ask`")
            && said.contains("`--model`"),
        "the client did not say which flag to drop: {said}"
    );
}

/// A settings file named beside `--connect` is refused by name, whatever it holds.
///
/// note: the file was read before the refusal, and one saying `on-ask: leave` was refused as
/// something only `--connect` can do, on a run that was `--connect`.
#[test]
fn a_settings_file_beside_connect_is_refused_by_name() {
    let path = settings("connect-leave", r#"{ "on-ask": "leave" }"#);
    let (ok, said) = run(
        &["--connect", "unix:nowhere.sock", "--config-file", &path],
        "",
    );
    assert!(!ok, "{said}");
    assert!(
        said.contains("`--connect` takes nothing else but `--on-ask`")
            && said.contains("`--config-file`"),
        "{said}"
    );
    assert!(!said.contains("only `--connect` can do"), "{said}");
}

/// `--print-config` hands over the file this crate ships, and it is a file this program accepts.
///
/// note: the round trip rather than a byte comparison alone, because what makes the flag worth
/// having is that its output is a *starting point* - something to redirect into `kamchatka.json`
/// and edit. A copy of the shipped file that this program would then refuse would be worse than
/// no flag at all.
#[test]
fn print_config_hands_over_a_file_this_program_would_accept() {
    let out = common::command()
        .arg("--print-config")
        .output()
        .expect("the binary under test is built");
    assert!(out.status.success());
    let printed = String::from_utf8(out.stdout).expect("a settings file is text");

    assert_eq!(
        printed,
        std::fs::read_to_string("kamchatka.json").expect("the shipped file"),
        "what is printed is what the repository ships"
    );

    let dir = common::scratch("printed");
    let path = dir.join("kamchatka.json");
    std::fs::write(&path, &printed).expect("written back out");
    Settings::read(&path).expect("and read back in");

    let (ok, said) = run_from(&dir, &["--config-file", "kamchatka.json"], "/spend\n");
    assert!(ok, "{said}");

    // and redirected where the documentation says to put it, which the shell empties before the
    // program starts - so a program that looked for a settings file first read an empty one
    let empty = common::scratch("print-into");
    std::fs::write(empty.join("kamchatka.json"), "").expect("the file the shell truncated");
    let out = common::command()
        .current_dir(&empty)
        .arg("--print-config")
        .output()
        .expect("the binary under test is built");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), printed);
}

/// `--print-config` into a stdout nobody is reading is a run that ends, not one that panics.
///
/// note: the file is written with `print!`, which panics when the write fails, so
/// `kamchatka --print-config > /dev/full` ended in a panic and exit `101` and handed over nothing
/// at all. This is the whole of what the flag does, and a stdout it cannot write to is a stream a
/// script closes as readily as one a person redirects.
#[test]
fn print_config_into_a_stdout_nobody_is_reading_ends_the_run() {
    let mut child = common::command()
        .arg("--print-config")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the binary under test is built");
    // the file went into a pipe nobody is going to read
    drop(child.stdout.take().expect("a pipe"));
    let out = child.wait_with_output().expect("the program never ended");

    assert_ne!(
        out.status.code(),
        Some(101),
        "it panicked on a file it could not write"
    );
    assert!(out.status.success(), "printing the file is not a failure");
    assert!(
        String::from_utf8_lossy(&out.stderr).is_empty(),
        "and it said nothing while saying so"
    );
}

/// `--help` names the variables the program reads, and the advisor's only in a build with an
/// `--rate-shell-commands` to use them.
///
/// note: they are read rather than declared as arguments, so clap lists none of them on its own,
/// and a variable nothing on the screen mentions is one nobody finds.
#[test]
fn help_names_the_variables_the_program_reads() {
    let out = common::command()
        .arg("--help")
        .output()
        .expect("the binary under test is built");
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).expect("help is text");

    for variable in [
        "KAMCHATKA_API_KEY",
        "KAMCHATKA_BASE_URL",
        "KAMCHATKA_CONTEXT_LIMIT",
        "KAMCHATKA_ATTRIBUTION",
    ] {
        assert!(help.contains(variable), "no {variable}: {help}");
    }
    // the advisor's three, which a build with no `--rate-shell-commands` reads nowhere
    for variable in [
        "KAMCHATKA_SYSTEM1_API_KEY",
        "KAMCHATKA_SYSTEM1_BASE_URL",
        "KAMCHATKA_SYSTEM1_MODEL",
    ] {
        assert_eq!(
            help.contains(variable),
            cfg!(feature = "shell-advisor"),
            "{variable}: {help}"
        );
    }
}

/// Every argument's help is a whole sentence, in the long help and the short one alike.
///
/// note: two of them were not, and neither in a way anybody could have typed by accident: a comment
/// wrapped at the column and lost its tail, so `--send-oversized-requests` ended "or a counter that
/// is" and `--connect` ended "a question still open is not". Nothing renders a doc comment, so a
/// truncated one is only ever read as a sentence that does not parse, and the second of the two
/// also said the other flags were *ignored* where the program refuses them and exits 1.
#[test]
fn every_help_line_is_a_whole_sentence() {
    for flag in ["--help", "-h"] {
        let out = common::command()
            .arg(flag)
            .output()
            .expect("the binary under test is built");
        assert!(out.status.success(), "{flag}");
        let help = String::from_utf8(out.stdout).expect("help is text");

        // the two whose tails went off, each naming what the program actually does
        assert!(
            help.contains("the endpoint's own count is worth more than any guess made here"),
            "{flag} lost the rest of `--send-oversized-requests`:\n{help}"
        );
        assert!(
            help.contains("is the one thing that is the client's"),
            "{flag} lost the rest of `--connect`:\n{help}"
        );
        assert!(
            !help.contains("Nothing else on this command line applies"),
            "{flag} still says `--connect` ignores what it refuses:\n{help}"
        );
        // and a clause with no complement, which is what a lost tail leaves behind
        for ends in ["that is\n", "that is.\n", "open is\n", "open is."] {
            assert!(
                !help.contains(ends),
                "{flag} ends a line with {ends:?}:\n{help}"
            );
        }
    }
}

/// A base URL that is not an address is refused at startup, by the variable's name, in either
/// dialect.
///
/// note: it went unchecked until the first request, which failed as a `builder error` that named
/// neither the variable nor what it held.
#[test]
fn a_base_url_that_is_not_an_address_is_refused_at_startup() {
    for args in [
        &["--headless"][..],
        &["--headless", "--api", "gemini"],
        &["--headless", "--api", "anthropic"],
        &["--headless", "--api", "responses"],
    ] {
        let (ok, said) = run_with(args, "hi\n", &[("KAMCHATKA_BASE_URL", "not-a-url")]);
        assert!(!ok, "{args:?}: {said}");
        assert!(
            said.contains("KAMCHATKA_BASE_URL is `not-a-url`"),
            "{args:?}: {said}"
        );
    }
}

/// A variable holding bytes that are not text is refused by its name, rather than read as unset.
///
/// note: read as unset, a base URL that was not text was OpenRouter's - and the request went there
/// with the key and the conversation meant for the address written - and a context limit that was
/// not text was no limit, with nothing on the screen either way.
#[cfg(unix)]
#[test]
fn a_variable_that_is_not_text_is_refused_by_name() {
    use std::os::unix::ffi::OsStrExt;

    for (variable, held) in [
        ("KAMCHATKA_BASE_URL", &b"http://my\xffhost/v1"[..]),
        ("KAMCHATKA_CONTEXT_LIMIT", &b"128000\xc2"[..]),
    ] {
        let out = common::command()
            .args(["--no-record", "--headless"])
            .env_remove("KAMCHATKA_MODEL")
            .env("KAMCHATKA_API_KEY", "not-a-key")
            .env("KAMCHATKA_BASE_URL", "http://127.0.0.1:1/v1")
            .env(variable, std::ffi::OsStr::from_bytes(held))
            .stdin(std::process::Stdio::null())
            .output()
            .expect("the binary under test is built");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{variable}: {said}");
        assert!(said.contains(variable), "{variable}: {said}");
        assert!(!said.contains("openrouter.ai"), "{variable}: {said}");
    }
}

/// `api` is one setting: the command line's wins over a file's, as every setting does, and a word
/// that is not one of the four is refused with the four named.
#[test]
fn the_api_is_one_setting_and_names_what_it_takes() {
    // the file asks for Google's, the command line for Anthropic's, and the key asked for is
    // Anthropic's
    let path = settings("api-overruled", r#"{ "api": "gemini" }"#);
    let (ok, said) = spawn(
        common::nowhere(),
        &["--config-file", &path, "--api", "anthropic"],
        "",
        &[],
        false,
        false,
    );
    assert!(!ok, "{said}");
    assert!(said.contains("ANTHROPIC_API_KEY"), "{said}");

    let (ok, said) = run(&["--api", "openai"], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("chat-completions") && said.contains("gemini"),
        "{said}"
    );

    let path = settings("api-unknown", r#"{ "api": "openai" }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("chat-completions") && said.contains("gemini"),
        "{said}"
    );
}

/// `send-reasoning` is `true`, `false` or `"turn"` in a file and `--send-reasoning=turn` on the
/// command line, and anything else is refused naming what it takes.
#[test]
fn send_reasoning_takes_turn_and_nothing_else_but_a_switch() {
    use kamchatka::config::{SendReasoning, Settings};

    for (written, read) in [
        ("true", SendReasoning::All),
        ("false", SendReasoning::Off),
        ("\"turn\"", SendReasoning::Turn),
    ] {
        let settings: Settings =
            serde_json::from_str(&format!(r#"{{ "send-reasoning": {written} }}"#))
                .expect("a settings file");
        assert_eq!(settings.send_reasoning, Some(read), "{written}");
        // and it writes back as it was written, which is what the shipped file is measured by
        let back = serde_json::to_value(&settings).expect("it writes");
        assert_eq!(back["send-reasoning"].to_string(), written);
    }

    let path = settings("reasoning-unknown", r#"{ "send-reasoning": "sometimes" }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("`sometimes` is not a value of send-reasoning"),
        "{said}"
    );

    let (ok, said) = run(&["--send-reasoning=sometimes"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("--send-reasoning=turn"), "{said}");
}

/// A `shell-env-exclude` rule that can match no variable is refused at startup, naming it, from
/// the command line and from a file.
#[test]
fn a_variable_rule_that_matches_nothing_is_refused() {
    let (ok, said) = run(&["--shell-env-exclude", "GH_TOKEN,AWS*KEY"], "");
    assert!(!ok, "{said}");
    assert!(
        said.contains("`AWS*KEY` has a `*` before its end"),
        "{said}"
    );

    let path = settings("env-exclude", r#"{ "shell-env-exclude": ["A=B"] }"#);
    let (ok, said) = run(&["--config-file", &path], "");
    assert!(!ok, "{said}");
    assert!(said.contains("`A=B` has an `=`"), "{said}");
}

/// A session with no `KAMCHATKA_BASE_URL` is refused at startup, naming the variable, rather than
/// sent to a service nobody chose; `--api responses` reads the same variable, and so is refused
/// the same way. `--api gemini` and `--api anthropic` are not refused for it, since their dialect
/// names their service.
#[test]
fn a_session_with_no_address_is_refused_unless_its_dialect_names_one() {
    for api in ["chat-completions", "responses"] {
        let (ok, said) = spawn(common::nowhere(), &["--api", api], "", &[], true, false);
        assert!(!ok, "`--api {api}` with no address started: {said}");
        assert!(said.contains("KAMCHATKA_BASE_URL"), "{said}");
        assert!(!said.contains("openrouter.ai"), "{said}");
    }

    for api in ["gemini", "anthropic"] {
        let (_, said) = spawn(common::nowhere(), &["--api", api], "", &[], true, false);
        assert!(
            !said.contains("set KAMCHATKA_BASE_URL"),
            "`--api {api}` was refused for an address it does not need: {said}"
        );
    }
}

/// `--api anthropic` with no address goes to Anthropic, and is refused there without a key - which
/// names the variable Anthropic's key is read from.
#[test]
fn an_anthropic_session_with_no_key_is_told_which_one_to_set() {
    let (ok, said) = spawn(
        common::nowhere(),
        &["--api", "anthropic"],
        "",
        &[],
        false,
        false,
    );
    assert!(!ok, "{said}");
    assert!(said.contains("ANTHROPIC_API_KEY"), "{said}");
    assert!(said.contains("api.anthropic.com"), "{said}");
}

/// `ANTHROPIC_API_KEY` is the key an Anthropic session starts with, when it is set to something;
/// set to nothing it is no key, and the session is refused as one with none.
///
/// note: no `KAMCHATKA_API_KEY` in either run, so the only key a session can have is the one under
/// test - `keyed` is false, which removes the other names and leaves this one as given.
#[test]
fn an_anthropic_key_is_read_only_when_it_is_something() {
    let (ok, said) = spawn(
        common::nowhere(),
        &["--api", "anthropic"],
        "",
        &[("ANTHROPIC_API_KEY", "sk-ant-a-key")],
        false,
        false,
    );
    assert!(ok, "a set ANTHROPIC_API_KEY was not taken: {said}");

    let (ok, said) = spawn(
        common::nowhere(),
        &["--api", "anthropic"],
        "",
        &[("ANTHROPIC_API_KEY", "")],
        false,
        false,
    );
    assert!(!ok, "an empty ANTHROPIC_API_KEY was taken as a key: {said}");
    assert!(said.contains("ANTHROPIC_API_KEY"), "{said}");
}

/// `compact-context-at` is a fraction, from the command line or from a file, and a percentage is
/// refused.
#[test]
fn a_compaction_threshold_that_is_not_a_fraction_is_refused() {
    let (ok, said) = run_with(&["--compact-context-at", "80"], "", &[]);
    assert!(!ok, "{said}");
    assert!(said.contains("rather than `80`"), "{said}");

    let dir = common::scratch("compact-percent");
    std::fs::write(dir.join("kamchatka.json"), r#"{"compact-context-at": 0}"#).expect("written");
    let (ok, said) = run_from(&dir, &["--config-file", "kamchatka.json"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("was `0`"), "{said}");
}

/// A settings file's `system-prompt` is for a session starting, not for one carrying on.
///
/// note: the resumed context already holds it, pinned, from the run that wrote the snapshot - so
/// pushing it again on every `-r` stacked a copy per resume, each beyond compaction's reach.
#[test]
fn a_settings_files_system_instruction_is_not_pushed_again_on_resume() {
    let dir = common::scratch("resumed-system");
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{"system-prompt": "BE BRIEF"}"#,
    )
    .expect("written");

    let (ok, said) = run_from(
        &dir,
        &["--config-file", "kamchatka.json"],
        "/save first.json\n",
    );
    assert!(ok, "{said}");
    let first = std::fs::read_to_string(dir.join("first.json")).expect("the session was saved");
    assert_eq!(first.matches("BE BRIEF").count(), 1, "{first}");

    let (ok, said) = run_from(
        &dir,
        &["--config-file", "kamchatka.json", "-r", "first.json"],
        "/save second.json\n",
    );
    assert!(ok, "{said}");
    let second =
        std::fs::read_to_string(dir.join("second.json")).expect("the resumed session was saved");
    assert_eq!(
        second.matches("BE BRIEF").count(),
        1,
        "the instruction was pushed into the session again: {second}"
    );
}

/// `-r` from a snapshot whose log names an identifier with no room after it is refused, as the
/// same number in the snapshot itself is.
///
/// note: the log was read in after the snapshot was checked, and `id + 1` on its numbers wrapped in
/// a release build and panicked in a debug one.
#[test]
fn a_resume_whose_log_leaves_no_room_to_number_is_refused() {
    let dir = common::scratch("resumed-past-room");
    let (ok, said) = run_from(&dir, &[], "remember 4817\n/save first.json\n");
    assert!(ok, "{said}");

    let first: nachalnik::Snapshot =
        serde_json::from_str(&std::fs::read_to_string(dir.join("first.json")).expect("saved"))
            .expect("a snapshot");
    let record = serde_json::json!({ "seq": first.last_seq + 1, "at": 0, "event": {
        "event": "context.added", "id": u64::MAX, "kind": "user_message", "source": "user",
        "label": "user", "tokens": 1, "because": null } });
    let mut log = std::fs::read_to_string(dir.join("first.jsonl")).expect("saved");
    log.push_str(&format!("{record}\n"));
    std::fs::write(dir.join("first.jsonl"), log).expect("written");

    let (ok, said) = run_from(&dir, &["-r", "first.json"], "");
    assert!(
        !ok,
        "a log with no room after it was carried on from: {said}"
    );
    assert!(
        said.contains("will not carry on from") && said.contains("no room"),
        "{said}"
    );
}

/// `-r` from a snapshot its log runs past numbers nothing again that the log already numbered,
/// and says the records are there.
///
/// note: the shape a run killed in the middle of a turn leaves: the snapshot from when the turn
/// began, and the log with the turn's records after it. Carried on from the snapshot alone, the
/// next session reissued every record number, item, call and permission the lost turn had used.
#[test]
fn a_resume_numbers_nothing_again_that_the_log_past_the_snapshot_numbered() {
    let dir = common::scratch("resumed-past");
    let (ok, said) = run_from(&dir, &[], "remember 4817\n/save first.json\n");
    assert!(ok, "{said}");

    let first: nachalnik::Snapshot =
        serde_json::from_str(&std::fs::read_to_string(dir.join("first.json")).expect("saved"))
            .expect("a snapshot");
    let (seq, item, permission) = (
        first.last_seq,
        first.next_item + 3,
        first.next_permission + 4,
    );
    let tail = [
        serde_json::json!({ "seq": seq + 1, "at": 0, "event": {
            "event": "context.added", "id": item, "kind": "user_message", "source": "user",
            "label": "user", "tokens": 1, "because": null } }),
        serde_json::json!({ "seq": seq + 2, "at": 0, "event": {
            "event": "tool.requested", "call": "lost", "tool": "fs", "args": {} } }),
        serde_json::json!({ "seq": seq + 3, "at": 0, "event": {
            "event": "permission.decided", "id": permission, "call": "lost", "tool": "fs",
            "grant": "allow", "source": "policy" } }),
        // a call to a tool nobody has, which is answered without ever being requested
        serde_json::json!({ "seq": seq + 4, "at": 0, "event": {
            "event": "tool.unknown", "call": "lost-unknown", "tool": "nope" } }),
        // a call the model asked for in a turn killed before the call was requested, which only
        // the answer names
        serde_json::json!({ "seq": seq + 5, "at": 0, "event": {
            "event": "model.finished", "stop": "tool_use", "usage": null,
            "tool_calls": ["lost-answered"], "item": item } }),
    ];
    let mut log = std::fs::read_to_string(dir.join("first.jsonl")).expect("saved");
    for record in tail {
        log.push_str(&format!("{record}\n"));
    }
    std::fs::write(dir.join("first.jsonl"), log).expect("written");

    let (ok, said) = run_from(&dir, &["-r", "first.json"], "/save second.json\n");
    assert!(ok, "{said}");
    assert!(said.contains("runs 5 records past it"), "{said}");

    let second: nachalnik::Snapshot =
        serde_json::from_str(&std::fs::read_to_string(dir.join("second.json")).expect("saved"))
            .expect("a snapshot");
    assert!(second.next_item > item, "{} after {item}", second.next_item);
    assert!(
        second.next_permission > permission,
        "{} after {permission}",
        second.next_permission
    );
    assert!(
        second.used_calls.iter().any(|call| call.0 == "lost"),
        "{:?}",
        second.used_calls
    );
    assert!(
        second
            .used_calls
            .iter()
            .any(|call| call.0 == "lost-unknown"),
        "a call the tool was unknown for is spoken for too: {:?}",
        second.used_calls
    );
    assert!(
        second
            .used_calls
            .iter()
            .any(|call| call.0 == "lost-answered"),
        "a call only the answer named is spoken for too: {:?}",
        second.used_calls
    );
    // the second record begins with the first session's, up to its snapshot and not the tail the
    // run past it wrote, and the resumed session numbers on from past that tail
    let resumed =
        common::records(&std::fs::read_to_string(dir.join("second.jsonl")).expect("saved"));
    assert_eq!(
        resumed[0].seq, 1,
        "the session before the resume is in its record"
    );
    assert!(
        resumed
            .iter()
            .all(|record| !(seq + 1..=seq + 3).contains(&record.seq)),
        "the lost turn's records were carried into a session that does not have what they did"
    );
    let begun = resumed
        .iter()
        .find(|record| matches!(record.event, nachalnik::Event::SessionResumed { .. }))
        .expect("the resume is recorded");
    assert!(
        begun.seq > seq + 3,
        "the resumed session begins at {}",
        begun.seq
    );
}

/// A session resumed twice saves one record of the whole of it, from its first record on.
///
/// note: each resumed run reads the record beside its snapshot and writes it ahead of its own, so
/// the third file holds what the first two runs did and one hop back is always enough.
#[test]
fn a_session_resumed_twice_saves_the_whole_of_it() {
    let dir = common::scratch("resumed-twice");
    let (ok, said) = run_from(&dir, &[], "remember 4817\n/save first.json\n");
    assert!(ok, "{said}");
    let (ok, said) = run_from(&dir, &["-r", "first.json"], "/save second.json\n");
    assert!(ok, "{said}");
    let (ok, said) = run_from(&dir, &["-r", "second.json"], "/save third.json\n");
    assert!(ok, "{said}");

    let read =
        |name: &str| common::records(&std::fs::read_to_string(dir.join(name)).expect("saved"));
    let (first, third) = (read("first.jsonl"), read("third.jsonl"));
    let seqs: Vec<u64> = third.iter().map(|record| record.seq).collect();
    assert_eq!(
        seqs,
        (1..=seqs.len() as u64).collect::<Vec<_>>(),
        "one log, numbered from 1 without a gap"
    );
    assert_eq!(
        third
            .iter()
            .filter(|record| matches!(record.event, nachalnik::Event::SessionResumed { .. }))
            .count(),
        2,
        "both resumes are in it"
    );
    assert_eq!(
        serde_json::to_string(&third[..first.len()]).expect("rendered"),
        serde_json::to_string(&first).expect("rendered"),
        "and it begins with the first run's record as that run saved it"
    );
}

/// And a question the log past the snapshot asked and never answered is a number not handed out
/// again.
///
/// note: the other half of the case above, and the half only this one reaches: a run stopped
/// while somebody was being asked carries `permission.requested` with no `permission.decided`
/// after it, and a session carried on from there that reused the identifier would put two
/// questions in one log under one number.
#[test]
fn a_resume_does_not_hand_out_again_a_permission_the_log_left_unanswered() {
    let dir = common::scratch("resumed-unanswered");
    let (ok, said) = run_from(&dir, &[], "remember 4817\n/save first.json\n");
    assert!(ok, "{said}");

    let first: nachalnik::Snapshot =
        serde_json::from_str(&std::fs::read_to_string(dir.join("first.json")).expect("saved"))
            .expect("a snapshot");
    let asked = first.next_permission;
    let unanswered = serde_json::json!({ "seq": first.last_seq + 1, "at": 0, "event": {
        "event": "permission.requested", "request": { "id": asked, "call": "lost", "tool": "fs",
        "capabilities": ["fs:write"], "args": {} } } });
    let mut log = std::fs::read_to_string(dir.join("first.jsonl")).expect("saved");
    log.push_str(&format!("{unanswered}\n"));
    std::fs::write(dir.join("first.jsonl"), log).expect("written");

    let (ok, said) = run_from(&dir, &["-r", "first.json"], "/save second.json\n");
    assert!(ok, "{said}");

    let second: nachalnik::Snapshot =
        serde_json::from_str(&std::fs::read_to_string(dir.join("second.json")).expect("saved"))
            .expect("a snapshot");
    assert!(
        second.next_permission > asked,
        "{} after {asked}, so the question the log left unanswered is asked again under the same \
         number",
        second.next_permission
    );
}

/// `/save` and `/load` agree on an argument that is only a suffix, and `/load` says when it was
/// given a directory.
///
/// note: `/save .json` took the suffix off and was left with nothing, and wrote `.json` and
/// `.jsonl` - files `ls` does not show, under a confirmation that read as though it had worked.
/// `/load rec/` after `/save rec/` answered that it could not read `rec/.json`.
#[test]
fn save_and_load_agree_on_a_bare_suffix_and_a_directory() {
    let dir = common::scratch("save-suffix");
    std::fs::create_dir(dir.join("rec")).expect("a directory");
    let (ok, said) = run_from(
        &dir,
        &[],
        "remember 4817\n/save .json\n/load .jsonl\n/load rec/\n",
    );
    assert!(ok, "{said}");

    assert!(dir.join("session.json").exists(), "{said}");
    assert!(dir.join("session.jsonl").exists(), "{said}");
    assert!(!dir.join(".json").exists() && !dir.join(".jsonl").exists());
    assert!(
        said.contains("(session.json)"),
        "`/load` reads it back: {said}"
    );
    // and a directory, which `/save` writes into by the session's name, is said to be one
    assert!(said.contains("rec/ is a directory"), "{said}");
}

/// `-r` refuses a snapshot the runtime would have to repair, and says what is wrong with it.
///
/// note: a snapshot is a record, and one read back from a file may have been edited or merged. The
/// runtime renumbers an identifier two items share rather than resume a context whose lookups
/// find one of the two at random - which is right for a library that cannot fail there, and wrong
/// for a session carried on from a record that no longer says what happened.
#[test]
fn a_session_the_runtime_would_have_to_repair_is_not_carried_on_from() {
    let dir = common::scratch("resumed-repaired");
    let (ok, said) = run_from(&dir, &[], "/save first.json\n");
    assert!(ok, "{said}");

    let mut snapshot: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("first.json")).expect("saved"))
            .expect("a snapshot");
    snapshot["last_seq"] = serde_json::json!(u64::MAX);
    std::fs::write(dir.join("broken.json"), snapshot.to_string()).expect("written");

    let (ok, said) = run_from(&dir, &["-r", "broken.json"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("will not carry on from"), "{said}");
    assert!(said.contains("`last_seq`"), "it says which: {said}");
}

/// A rule about something no call here is judged under is refused where it is given, and says
/// what there is.
///
/// note: `--auto-deny shell` parsed as a domain called `shell`, and the shell is judged as
/// `exec:run`, so it refused nothing - a headless run given `--on-ask allow` then ran every command
/// unasked, under a rule that read as given. A typo in an operation was the same silence.
#[test]
fn a_rule_nothing_is_judged_under_is_refused() {
    use kamchatka::{tools::Subject, wiring::Setup};

    let checked = |rule: &str| {
        Setup {
            deny: vec![Subject::parse(rule)],
            ..Setup::default()
        }
        .check()
        .map_err(|refused| refused.to_string())
    };

    let tool = checked("shell").expect_err("a tool's name is not what it is judged as");
    assert!(tool.contains("`exec:run`"), "{tool}");
    let typo = checked("fs:writ").expect_err("an operation nothing does");
    assert!(typo.contains("write"), "{typo}");
    assert!(
        typo.contains("is not something a call here does"),
        "a name no tool offers is not an operation to be told the subject of: {typo}"
    );
    let nowhere = checked("network").expect_err("a domain nothing is judged under");
    assert!(nowhere.contains("exec"), "{nowhere}");
    // and an operation named as a subject, which each was once, is told what it is judged as
    // rather than read as a typing mistake
    for (operation, judged) in [
        ("fs:edit", "`fs:write`"),
        ("fs:grep", "`fs:read`"),
        ("fs:glob", "`fs:read`"),
        ("context:look", "`context:read`"),
        ("context:exclude", "`context:state`"),
        ("context:reset_state", "`context:state`"),
        (
            "context:undo",
            "`context:state`, `context:pin`, `context:note`, `context:revise`",
        ),
        ("setup:model", "`setup:read`"),
        ("fork:draft", "`fork:ask`"),
    ] {
        let refusal = checked(operation).expect_err("an operation is not a subject");
        assert!(
            refusal.contains(&format!("is judged as {judged}")),
            "{refusal}"
        );
    }

    for rule in [
        "exec",
        "exec:run",
        "fs:write",
        "net:reach",
        "mcp:call",
        "*.pem",
    ] {
        assert!(
            checked(rule).is_ok(),
            "`{rule}` is a rule something is judged under"
        );
    }
}

/// A deny naming no server this run starts is refused where it is given, and says which servers
/// there are; an allow naming one is said and taken.
///
/// note: `--auto-deny-servers filess` beside `--mcp files=...` refused nothing, and a headless run
/// given `--on-ask allow` ran every call to `files` unasked, under a rule that read as given. An
/// allow of a server that is not there grants nothing, and a settings file allowing somebody's
/// usual servers was refused whenever `--mcp` left one of them out.
#[cfg(feature = "mcp")]
#[test]
fn a_server_rule_naming_no_server_is_refused() {
    let refused = "is not a server this run starts";

    let (ok, said) = run(
        &["--mcp", "files=/nowhere", "--auto-deny-servers", "filess"],
        "",
    );
    assert!(!ok, "{said}");
    assert!(
        said.contains(&format!("`filess` {refused}; they are files")),
        "{said}"
    );
    let (ok, said) = run(&["--auto-allow-servers", "files"], "");
    assert!(
        ok,
        "an allow of a server not started grants nothing, and is taken: {said}"
    );
    assert!(
        said.contains("`--auto-allow-servers` names `files`, which this run does not start")
            && said.contains("it starts none"),
        "and said: {said}"
    );

    // and one typed is not blamed on a file that carried the other list, as the shipped one does
    let path = settings(
        "servers-carried",
        r#"{ "auto-allow-servers": [], "auto-deny-servers": [] }"#,
    );
    let (ok, said) = run(
        &[
            "--config-file",
            &path,
            "--mcp",
            "files=/nowhere",
            "--auto-deny-servers",
            "filess",
        ],
        "",
    );
    assert!(!ok, "{said}");
    assert!(said.contains(refused), "{said}");
    assert!(
        !said.contains(&path),
        "the name was typed, not filed: {said}"
    );

    // a server with no name of its own is called after its program, as `attach` calls it
    let (_, said) = run(
        &[
            "--mcp",
            "/nowhere/files --root /srv",
            "--auto-deny-servers",
            "files",
        ],
        "",
    );
    assert!(!said.contains(refused), "{said}");
}

/// An `allow` for `mcp:call` or `mcp` is refused with a pointer to `--auto-allow-servers`, and a
/// `deny` of either is kept.
///
/// note: a server's tools are judged under its name in place of `mcp:call`, so
/// `--auto-allow mcp:call` beside `--mcp foreign=...` read as given and every call to `foreign`
/// still went to the question.
#[test]
fn an_allow_for_mcp_is_refused_and_a_deny_is_not() {
    for rule in ["mcp", "mcp:call"] {
        let (ok, said) = run(&["--auto-allow", rule], "");
        assert!(!ok, "{said}");
        assert!(said.contains("`--auto-allow-servers NAME`"), "{said}");

        let (ok, said) = run(&["--auto-deny", rule], "");
        assert!(ok, "a `deny` of {rule} was refused: {said}");
        assert!(!said.contains("grants nothing"), "{said}");
    }
}

/// A settings file's servers are the ones a run starts.
///
/// note: read off a server rule's refusal, which names the servers there are, so that nothing has
/// to be spawned to see which list arrived.
#[cfg(feature = "mcp")]
#[test]
fn a_settings_file_names_the_servers_a_run_starts() {
    let path = settings("servers", r#"{ "mcp": ["files=/nowhere"] }"#);

    let (ok, said) = run(
        &["--config-file", &path, "--auto-deny-servers", "filess"],
        "",
    );

    assert!(!ok, "{said}");
    assert!(said.contains("they are files"), "{said}");
}

/// A typed `--mcp` is not replaced by a file's servers, as no other argument is replaced.
///
/// note: read off the same refusal - a server rule naming no server this run starts, which says
/// which servers there are - so nothing has to be spawned to see which list arrived. The rule
/// names a third one, so a file that won would be named in place of the typed server.
#[cfg(feature = "mcp")]
#[test]
fn a_typed_mcp_beats_the_file() {
    let path = settings("mcp-overridden", r#"{ "mcp": ["from-the-file=/nowhere"] }"#);

    let (ok, said) = run(
        &[
            "--config-file",
            &path,
            "--mcp",
            "typed=/nowhere",
            "--auto-deny-servers",
            "neither",
        ],
        "",
    );

    assert!(!ok, "{said}");
    assert!(said.contains("they are typed"), "{said}");
    assert!(!said.contains("from-the-file"), "{said}");
}

/// A file saying `advise: true` asks for the advisor, as a typed `--rate-shell-commands` does.
///
/// note: read off what a headless run says about the advisor it reached and let go of, as the run
/// beside it does: a rating is only ever drawn beside a question, and this run draws none.
#[cfg(feature = "shell-advisor")]
#[test]
fn a_file_asks_for_the_advisor_as_a_flag_does() {
    let local = [
        ("KAMCHATKA_SYSTEM1_API_KEY", "not-a-key"),
        ("KAMCHATKA_SYSTEM1_BASE_URL", "http://127.0.0.1:1/v1"),
        ("KAMCHATKA_SYSTEM1_MODEL", "a/system-one-model"),
    ];

    let path = settings("advise-on", r#"{ "rate-shell-commands": true }"#);

    let (ok, said) = run_with(&["--config-file", &path], "", &local);
    assert!(ok, "{said}");
    assert!(said.contains("rates nothing in a headless run"), "{said}");
}

/// A typed `--rate-shell-commands` is not turned off by a file saying `false`.
///
/// note: read off the refusal a session asked to advise gives when it has no advisor to reach,
/// which comes before anything is sent.
#[cfg(feature = "shell-advisor")]
#[test]
fn a_typed_advise_beats_the_file() {
    let path = settings("advise-off", r#"{ "rate-shell-commands": false }"#);

    let (ok, said) = run(&["--config-file", &path, "--rate-shell-commands"], "");

    assert!(!ok, "{said}");
    assert!(
        said.contains("--rate-shell-commands needs a model"),
        "{said}"
    );
}

/// An advisor model set to nothing is refused at startup, as one not set is.
#[cfg(feature = "shell-advisor")]
#[test]
fn an_advisor_model_set_to_nothing_is_not_a_model() {
    let (ok, said) = run_with(
        &["--rate-shell-commands"],
        "",
        &[("KAMCHATKA_SYSTEM1_MODEL", "")],
    );

    assert!(!ok, "{said}");
    assert!(
        said.contains("--rate-shell-commands needs a model"),
        "{said}"
    );
}

/// A headless run reaches the advisor `--rate-shell-commands` asks for, so a flag that cannot work
/// is still refused, and then runs under the standing rules alone and says so: it answers its
/// questions with `--on-ask` and draws none, so each rating would be paid for and seen by nobody.
///
/// note: an advisor at a closed port on this machine, so that nothing leaves it: a session that
/// asks nothing never finds out that nobody answers there. What is read is the policy the record
/// names when the session starts. Wiring the advisor in front of the rules is tested with a
/// `Setup` in `tests/headless`.
#[cfg(feature = "shell-advisor")]
#[test]
fn a_headless_run_lets_go_of_the_advisor_and_says_so() {
    let local = [
        ("KAMCHATKA_SYSTEM1_API_KEY", "not-a-key"),
        ("KAMCHATKA_SYSTEM1_BASE_URL", "http://127.0.0.1:1/v1"),
        ("KAMCHATKA_SYSTEM1_MODEL", "vendor/decider"),
    ];

    let (ok, said) = run_with(&["--rate-shell-commands"], "", &local);
    assert!(ok, "{said}");
    assert!(said.contains("rates nothing in a headless run"), "{said}");
    assert!(!said.contains("tools::advice::Advised"), "{said}");
    assert!(said.contains("tools::policy::Careful"), "{said}");

    let (ok, said) = run_with(&[], "", &local);
    assert!(ok, "{said}");
    assert!(!said.contains("rates nothing"), "{said}");
}

/// `--rate-shell-commands` with no model named is refused, and says where to pick one.
///
/// note: no default, because a default would be one vendor's model chosen for everybody who asked
/// for advice. Refused at startup rather than at the first question, which is the moment a person
/// would otherwise find out - with a rating missing from the one decision they wanted it for.
#[cfg(feature = "shell-advisor")]
#[test]
fn an_advisor_with_no_model_is_refused_with_where_to_find_one() {
    let unnamed = [
        ("KAMCHATKA_SYSTEM1_API_KEY", "not-a-key"),
        ("KAMCHATKA_SYSTEM1_BASE_URL", "http://127.0.0.1:1/v1"),
    ];

    let (ok, said) = run_with(&["--rate-shell-commands"], "", &unnamed);
    assert!(!ok, "{said}");
    assert!(said.contains("KAMCHATKA_SYSTEM1_MODEL"), "{said}");
    assert!(said.contains("/models"), "{said}");
}

/// `--rate-shell-commands` with no engine named is refused, naming the variable, rather than sent
/// to a service nobody chose.
///
/// note: the questions carry the command lines, so where they go is the person's decision; there
/// is no default engine for the reason there is no default model.
#[cfg(feature = "shell-advisor")]
#[test]
fn an_advisor_with_no_engine_is_refused_naming_the_variable() {
    let unaddressed = [
        ("KAMCHATKA_SYSTEM1_API_KEY", "not-a-key"),
        ("KAMCHATKA_SYSTEM1_MODEL", "vendor/decider"),
    ];

    let (ok, said) = run_with(&["--rate-shell-commands"], "", &unaddressed);
    assert!(!ok, "{said}");
    assert!(said.contains("set KAMCHATKA_SYSTEM1_BASE_URL"), "{said}");
    assert!(!said.contains("openrouter.ai"), "{said}");
}

/// An advisor's address that is not one is refused at startup, by the variable's name, as the
/// session's is.
///
/// note: it went to the engine as it was, and the startup check reads an address with no listing
/// as one that says nothing - so a scheme left off was a session that started, and an advisor
/// that failed every question as a transport error naming no variable.
#[cfg(feature = "shell-advisor")]
#[test]
fn an_advisor_address_that_is_not_one_is_refused_at_startup() {
    let unaddressed = [
        ("KAMCHATKA_SYSTEM1_API_KEY", "not-a-key"),
        ("KAMCHATKA_SYSTEM1_BASE_URL", "localhost:11434"),
        ("KAMCHATKA_SYSTEM1_MODEL", "vendor/decider"),
    ];

    let (ok, said) = run_with(&["--rate-shell-commands"], "", &unaddressed);
    assert!(!ok, "{said}");
    assert!(
        said.contains("KAMCHATKA_SYSTEM1_BASE_URL is `localhost:11434`"),
        "{said}"
    );
}

/// A session's own key is borrowed for the advisor only when the session is talking to OpenRouter,
/// and the dialect is half of which address that is.
///
/// note: read off the refusal rather than off the code: a session pointed at OpenRouter may spend
/// its key at OpenRouter and runs, and an `--api gemini` session is refused by name because its key
/// is Google's. Both runs hold the same key, so the only thing between them is the address - and an
/// `--api gemini` session reporting OpenRouter's would borrow a Google-issued credential for a
/// third party.
#[cfg(feature = "shell-advisor")]
#[test]
fn a_dialect_is_half_of_which_service_a_session_talks_to() {
    // a model and an engine at OpenRouter named, since `--rate-shell-commands` has neither of its
    // own and this is about whose key goes there
    let model = [
        ("KAMCHATKA_SYSTEM1_MODEL", "a/system-one-model"),
        ("KAMCHATKA_SYSTEM1_BASE_URL", "https://openrouter.ai/api/v1"),
    ];
    let at_openrouter = [
        model[0],
        model[1],
        ("KAMCHATKA_BASE_URL", "https://openrouter.ai/api/v1"),
    ];
    let (ok, said) = run_with(&["--rate-shell-commands"], "", &at_openrouter);
    assert!(
        ok,
        "a session at OpenRouter may spend its own key there: {said}"
    );

    let (ok, said) = run_where_defaulted(&["--rate-shell-commands", "--api", "gemini"], "", &model);
    assert!(
        !ok,
        "an `--api gemini` session's own key is not OpenRouter's: {said}"
    );
    assert!(
        said.contains("https://generativelanguage.googleapis.com/v1beta"),
        "and the refusal does not say which service it refused over: {said}"
    );

    // and an `--api anthropic` session's key is Anthropic's
    let (ok, said) =
        run_where_defaulted(&["--rate-shell-commands", "--api", "anthropic"], "", &model);
    assert!(
        !ok,
        "an `--api anthropic` session's own key is not OpenRouter's: {said}"
    );
    assert!(said.contains("https://api.anthropic.com/v1"), "{said}");
}

/// `--max-spend-tokens 0` is no ceiling, as `/spend 0` and `--max-requests-per-turn 0` are.
///
/// note: it was a ceiling of nothing, reached before the first request: a headless run read no
/// lines and ended without saying why.
#[test]
fn a_spend_of_nothing_is_no_ceiling() {
    let (ok, said) = run(&["--max-spend-tokens", "0"], "/spend\n");
    assert!(ok, "{said}");
    assert!(said.contains("no ceiling"), "{said}");

    let path = settings("spend-zero", r#"{ "max-spend-tokens": 0 }"#);
    let (ok, said) = run(&["--config-file", &path], "/spend\n");
    assert!(ok, "{said}");
    assert!(said.contains("no ceiling"), "{said}");
}

/// A snapshot whose name is a path is not carried on from, because the name is where its record
/// would be written.
///
/// note: resumed, `../../escaped` was the stem the record went under, and the log and the snapshot
/// were written two directories up from the private one they belong in.
#[test]
fn a_snapshot_named_with_a_path_is_not_carried_on_from() {
    let dir = common::scratch("resumed-named-a-path");
    let (ok, said) = run_from(&dir, &[], "/save first.json\n");
    assert!(ok, "{said}");

    let mut snapshot: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("first.json")).expect("saved"))
            .expect("a snapshot");
    snapshot["session"] = json!("../../escaped");
    std::fs::write(dir.join("escaped.json"), snapshot.to_string()).expect("written");

    let (ok, said) = run_from(&dir, &["-r", "escaped.json"], "");
    assert!(!ok, "{said}");
    assert!(said.contains("../../escaped"), "it says which: {said}");
}

/// A read-only path inside the working directory is refused, because nothing could hold it
/// read-only: the shell's confinement only ever adds to what it may do.
#[test]
fn a_read_only_path_inside_the_working_directory_is_refused() {
    let dir = common::scratch("read-only-inside");
    std::fs::create_dir_all(dir.join("protected")).expect("a directory");

    let (ok, said) = run_from(&dir, &["--sandbox-read", "protected"], "/tools\n");
    assert!(!ok, "{said}");
    assert!(said.contains("--sandbox-read"), "{said}");

    // not there yet, and as writable once it is
    let (ok, said) = run_from(&dir, &["--sandbox-read", "not-yet"], "/tools\n");
    assert!(!ok, "{said}");
    assert!(said.contains("--sandbox-read"), "{said}");
}

/// A `KAMCHATKA_CONTEXT_LIMIT` that is not a number of tokens is refused at startup, by name.
///
/// note: a value that did not parse used to read as *no limit at all*, so a mistyped figure - or
/// one written where a shell variable's name was wanted - left a session measuring against
/// whatever the endpoint advertises with nothing on the screen saying the setting was not in
/// force. A `0` was worse still: it is a limit, and the first request is refused against it, with
/// the budget reading `the limit: 0, which the next request would fill 0.0% of`.
///
/// note: refused at startup rather than at the first turn, the way every other figure this
/// program settles is. The environment is the one place a figure can be wrong with no file to
/// open, so the sentence names the variable and says what it held.
#[test]
fn a_context_limit_that_is_not_a_number_of_tokens_is_refused() {
    for wrong in ["abc", "-5", "1.5", ""] {
        for args in [&["--headless"][..], &["--headless", "--api", "gemini"]] {
            let (ok, said) = run_with(args, "", &[("KAMCHATKA_CONTEXT_LIMIT", wrong)]);
            assert!(!ok, "`{wrong}` was taken as a limit: {args:?}: {said}");
            assert!(
                said.contains("KAMCHATKA_CONTEXT_LIMIT"),
                "the variable is not named: {said}"
            );
            assert!(
                said.contains(&format!("`{wrong}`")),
                "what it held is not said back: {said}"
            );
        }
    }

    // and `0` is refused with its own sentence rather than the one above, because a whole number
    // above 0 and a whole number of nothing are two different mistakes
    let (ok, said) = run_with(&[], "", &[("KAMCHATKA_CONTEXT_LIMIT", "0")]);
    assert!(!ok, "`0` was taken as a limit: {said}");
    assert!(said.contains("KAMCHATKA_CONTEXT_LIMIT"), "{said}");
    assert!(
        said.contains("how many the model holds"),
        "and not told what the figure is for: {said}"
    );

    // a whole number above 0 is taken, which is what the variable is for. A model is named
    // because a session without one holds no provider, and there is no limit for `/budget` to read
    let (ok, said) = run_with(
        &["-m", "a-model"],
        "/model\n",
        &[("KAMCHATKA_CONTEXT_LIMIT", "128000")],
    );
    assert!(ok, "{said}");
    assert!(said.contains("128,000"), "{said}");

    // and answered before the key is: the figure is in the environment and costs nothing to read,
    // so a run with no key at all is told about the setting rather than about the credential.
    // `spawn` is reached directly because `run_keyless` is the one helper with no environment
    // over the top of it, and this is the one case that needs both
    let (ok, said) = spawn(
        common::nowhere(),
        &[],
        "",
        &[("KAMCHATKA_CONTEXT_LIMIT", "abc")],
        false,
        true,
    );
    assert!(!ok, "{said}");
    assert!(
        said.contains("KAMCHATKA_CONTEXT_LIMIT"),
        "the setting was not reported: {said}"
    );
    assert!(
        !said.contains("KAMCHATKA_API_KEY"),
        "the key is reported instead of the setting: {said}"
    );
}

/// A file `-f` could not read says why, once, the way `/attach` says it.
///
/// note: the wiring named the file itself and then formatted the error with `{e}`, which drops
/// anything anyhow put underneath - so a missing file came out as `missing.png: could not read
/// missing.png`: the same path twice and no word about why. A pipe came out as `fifo: fifo is not
/// a file`, which reads as a complaint about the spelling. The prompt's own `/attach` already
/// prints the whole chain with `{e:#}`, and the two acts are the same act, so they read alike.
#[test]
fn a_file_named_on_the_command_line_says_why_it_could_not_be_read() {
    let dir = common::scratch("file-refused");
    std::fs::write(dir.join("notes.md"), "notes").expect("a file that is there");

    let (ok, said) = run_from(&dir, &["-f", "missing.png"], "");
    assert!(!ok, "a file that is not there is not a success: {said}");
    // the path once, and the operating system's own account of why
    assert_eq!(
        said.matches("missing.png").count(),
        1,
        "the file is named twice: {said}"
    );
    assert!(
        said.contains("No such file or directory"),
        "and nothing says why: {said}"
    );

    // and a thing that is there and is not a file says so once rather than twice as well
    std::fs::create_dir(dir.join("adir")).expect("a directory");
    let (ok, said) = run_from(&dir, &["-f", "adir"], "");
    assert!(!ok, "{said}");
    assert_eq!(
        said.matches("adir").count(),
        1,
        "the directory is named twice: {said}"
    );
    assert!(said.contains("is not a file"), "{said}");

    // and a pipe nobody writes to is refused rather than waited on; on a thread, so that a
    // program stuck opening it fails this test rather than hanging the suite
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join("apipe"))
        .status()
        .expect("`mkfifo` is on the path");
    assert!(made.success());
    let (sent, heard) = std::sync::mpsc::channel();
    let at = dir.clone();
    std::thread::spawn(move || {
        let _ = sent.send(run_from(&at, &["-f", "apipe"], ""));
    });
    let (ok, said) = heard
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("`-f` waited on the pipe");
    assert!(!ok, "{said}");
    assert!(said.contains("is not a file"), "{said}");

    // and one that is there goes in
    let (ok, said) = run_from(&dir, &["-f", "notes.md"], "/budget\n");
    assert!(ok, "{said}");
}

/// A value typed on the command line and refused after the merge is not answered with the file,
/// whatever else the file carries - and a value the file said is.
///
/// note: the refusals that come after the merge - a device, a path rule, a tool - were prefixed
/// with the file whenever `tools` was not typed, and `tools` can only ever come from a file, so a
/// typed `--shell-devices /home` was answered `kamchatka.json: /home: ...` by a file that said
/// nothing about devices. Which setting was refused is part of the refusal now, and the file is
/// named only where it carried that setting.
#[test]
fn a_typed_value_refused_after_the_merge_is_not_blamed_on_the_file() {
    let dir = common::scratch("typed-device");
    // a file that says something, just nothing about devices
    std::fs::write(dir.join("kamchatka.json"), r#"{ "tools": ["fs"] }"#).expect("written");

    let (ok, out) = run_from(
        &dir,
        &[
            "--config-file",
            "kamchatka.json",
            "--shell-devices",
            "/home",
        ],
        "",
    );
    assert!(!ok, "{out}");
    assert!(out.contains("names a device under `/dev`"), "{out}");
    assert!(
        !out.contains("Error: kamchatka.json"),
        "the file is named for a value somebody typed: {out}"
    );

    // and the same refusal, the file's own, still names it
    std::fs::write(
        dir.join("kamchatka.json"),
        r#"{ "tools": ["fs"], "shell-devices": ["/home"] }"#,
    )
    .expect("written");
    let (ok, out) = run_from(&dir, &["--config-file", "kamchatka.json"], "");
    assert!(!ok, "{out}");
    assert!(out.contains("Error: kamchatka.json: /home"), "{out}");
}

/// A session wired with a compactor gives the kernel a notice for the model, naming the `context`
/// tool where the session offers it and asking the model to tell the person where it does not.
///
/// note: the words are this program's, because what the model can do about a full context is a fact
/// about the tools it was given - and a notice sending it to a tool it does not have is a notice
/// nobody can act on. With no compactor there is nobody to find the context full, and
/// `--compact-context-at 1` is the same session said as a threshold no context can be over: a
/// compactor standing in for one that never runs is a notice about a fullness that never comes.
#[tokio::test]
async fn a_full_context_is_told_to_the_model_in_terms_of_its_tools() {
    use std::sync::Arc;

    use kamchatka::wiring::Setup;
    use nachalnik_providers::OpenAiCompatible;

    let notice = |setup: Setup| {
        setup
            .wire(Arc::new(OpenAiCompatible::new(
                "scripted",
                "http://127.0.0.1:1",
                "",
            )))
            .expect("the wiring failed")
            .app
            .kernel
            .full_notice()
            .map(|item| item.content.to_string())
    };

    let all = notice(Setup::default()).expect("a notice with the compactor");
    assert!(all.contains("`look` with the `context` tool"), "{all}");

    let without = notice(Setup {
        tools: Some(vec!["fs".to_owned()]),
        ..Setup::default()
    })
    .expect("a notice with the compactor");
    assert!(!without.contains("`context`"), "{without}");
    assert!(
        without.contains("the person you are working with"),
        "{without}"
    );

    assert_eq!(
        notice(Setup {
            compact: None,
            ..Setup::default()
        }),
        None
    );

    // and `1`, which is the same session written as a threshold nothing can be over
    assert_eq!(
        notice(Setup {
            compact: Some(1.0),
            ..Setup::default()
        }),
        None,
        "a context cannot be fuller than the whole of it, so there is nothing to make room in"
    );
}

/// The notice follows what the model could use now, not what it started with: a `context` turned
/// off mid-session, or one a headless run would refuse every call to for want of somebody to ask,
/// is not where it is sent - and a copy of the notice standing in the context is reworded with it.
///
/// note: a notice fixed at startup sent a model that had had `context` toggled away to `look`
/// with it, and the model named a tool that does not exist.
#[tokio::test]
async fn a_full_context_is_told_to_the_model_in_terms_of_what_it_has_now() {
    use std::sync::Arc;

    use kamchatka::wiring::Setup;
    use nachalnik::Verdict;
    use nachalnik_providers::OpenAiCompatible;

    let mut app = Setup::default()
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed")
        .app;
    let notice = |app: &kamchatka::app::App| {
        app.kernel
            .full_notice()
            .expect("a notice with the compactor")
            .content
            .to_string()
    };
    assert!(notice(&app).contains("`context` tool"));
    // as the kernel places it when the context fills
    let standing = app.kernel.push(app.kernel.full_notice().expect("a notice"));

    app.toggle("context");
    let now = notice(&app);
    assert!(!now.contains("`context`"), "{now}");
    assert_eq!(
        app.kernel
            .item(standing)
            .expect("still there")
            .content
            .to_string(),
        now,
        "the copy standing in the context says what the notice says now"
    );

    app.toggle("context");
    assert!(notice(&app).contains("`context` tool"));

    // and a headless run with nobody to ask, which refuses every `context` call nobody allowed
    app.policy.unanswered(Some(Verdict::Deny));
    app.refresh_full_notice();
    assert!(!notice(&app).contains("`context`"), "{}", notice(&app));
}

/// The notice sends the model to `exclude` or `elide` while `context:state` is open, whatever else
/// is refused, and tells the person to make room once it is not.
///
/// note: `move` is the one subject making room needs. A session that refused pinning, notes and
/// rewriting can still be made room in, and one that refused moving cannot, however much else is
/// open: a model sent to exclude what it no longer needs is then sent to the tool it cannot use.
#[tokio::test]
async fn the_notice_sends_the_model_to_make_room_while_moving_is_open() {
    use std::sync::Arc;

    use kamchatka::{tools::Subject, wiring::Setup};
    use nachalnik_providers::OpenAiCompatible;

    let notice = |denied: &[&str]| {
        Setup {
            deny: denied.iter().map(|it| Subject::parse(it)).collect(),
            ..Setup::default()
        }
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed")
        .app
        .kernel
        .full_notice()
        .map(|item| item.content.to_string())
        .expect("a notice with the compactor")
    };

    let moving = notice(&["context:pin", "context:note", "context:revise"]);
    assert!(moving.contains("`exclude` or `elide`"), "{moving}");
    assert!(!moving.contains("Tell the person"), "{moving}");

    // without reading, it is sent to make room by id without being sent to `look` first
    let blind = notice(&["context:read"]);
    assert!(blind.contains("`exclude` or `elide`"), "{blind}");
    assert!(!blind.contains("`look`"), "{blind}");

    // and the sentence about asking the person is for a session that cannot move items
    let neither = notice(&["context:state"]);
    assert!(neither.contains("Tell the person"), "{neither}");
}

/// Only the copy of the notice standing in the context is reworded, and an item that merely
/// resembles it is left alone.
///
/// note: the kernel finds a notice it placed by all four of its names at once - kind, source,
/// label and what it says - because a copy is identified by being the same notice, not by any
/// one field of it. Dropping a field out of that identification means the rewrite reaches whatever
/// else shares it, and every word the model is shown about its own context would go to an item
/// that is not the notice. So each field here is the one that has to hold: an item with the same
/// source, label and words under another kind; one with the same kind, label and words from
/// another source; and one that is only the notice's own words.
#[tokio::test]
async fn only_the_copy_of_the_notice_is_reworded_and_nothing_that_merely_matches_it() {
    use std::sync::Arc;

    use kamchatka::wiring::Setup;
    use nachalnik::{ContextItem, ContextKind};
    use nachalnik_providers::OpenAiCompatible;

    let mut app = Setup::default()
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed")
        .app;
    let standing = app
        .kernel
        .full_notice()
        .expect("a notice with the compactor");
    // as the kernel places it when the context fills
    let said = standing.content.to_string();
    let copy = app.kernel.push(standing.clone());

    let near = |kind: ContextKind, source: &str, label: &str| {
        ContextItem::new(kind, source, label, said.clone())
    };
    let other_kind = app
        .kernel
        .push(near(ContextKind::UserMessage, "kamchatka", "context full"));
    let other_source = app
        .kernel
        .push(near(ContextKind::Reference, "file", "context full"));
    let same_words = app.kernel.push(ContextItem::user(said.clone()));

    // a wording change is what makes the rewrite happen at all; the notice only goes looking for
    // its copy when there is new wording to put in it
    app.toggle("context");
    let now = app
        .kernel
        .full_notice()
        .expect("a notice with the compactor")
        .content
        .to_string();
    assert_ne!(now, said, "toggling `context` reworded the notice");
    assert_eq!(
        app.kernel
            .item(copy)
            .expect("still there")
            .content
            .to_string(),
        now,
        "the copy standing in the context says what the notice says now"
    );

    for (id, what) in [
        (
            other_kind,
            "an item of another kind with the same source, label and words",
        ),
        (
            other_source,
            "an item from another source with the same kind, label and words",
        ),
        (
            same_words,
            "an item holding the notice's own words and nothing else of it",
        ),
    ] {
        assert_eq!(
            app.kernel
                .item(id)
                .expect("still there")
                .content
                .to_string(),
            said,
            "{what} is not the notice, so it is not rewritten"
        );
    }
}

/// `--compact-context-at`'s second fraction reaches the session as the target, at most the first
/// and derived from it when left out.
///
/// note: through `Args` and then through `Setup::wire` rather than through the program, because
/// what the target does is only on a screen once a pass runs, and a pass needs a model - but the
/// two numbers the session holds are what every one of those screens asks, so a value that parses,
/// is checked and then arrives nowhere is a failure a setting has, and it is caught here rather
/// than on a screen.
#[test]
fn a_compaction_target_is_held_to_the_threshold_and_carried() {
    use clap::Parser;
    use kamchatka::args::Args;

    let setup = |args: &[&str]| {
        Args::try_parse_from(std::iter::once("kamchatka").chain(args.iter().copied()))
            .expect("the arguments parse")
            .setup()
    };

    let given = setup(&["--compact-context-at", "0.8,0.4"]).expect("a setup");
    assert_eq!(
        (given.compact, given.compact_target),
        (Some(0.8), Some(0.4))
    );
    let equal = setup(&["--compact-context-at", "0.8,0.8"]).expect("equal is a choice");
    assert_eq!(equal.compact_target, Some(0.8));
    assert_eq!(
        setup(&["--compact-context-at", "0.8"])
            .expect("a setup")
            .compact_target,
        None,
        "left out, the wiring derives it"
    );

    for (args, said) in [
        (
            &["--compact-context-at", "0.5,0.6"][..],
            "at most its first, which is `0.5`",
        ),
        (&["--compact-context-at", "0.8,0"][..], "above 0"),
        (&["--compact-context-at=0.8,-0.1"][..], "above 0"),
    ] {
        let refused = setup(args).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(refused.contains(said), "{args:?}: {refused}");
    }

    // and what is not one fraction or two is refused as it is typed, saying both forms
    let typed = Args::try_parse_from(["kamchatka", "--compact-context-at", "0.8;0.6"])
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(typed.contains("`0.8,0.6`"), "{typed}");
    let filed =
        serde_json::from_str::<kamchatka::config::Settings>(r#"{ "compact-context-at": [0.8] }"#)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
    assert!(filed.contains("`[0.8, 0.6]`"), "{filed}");

    // and it arrives: a target that parses, is held to the threshold and then is nowhere is a
    // setting that reads as given and is not, since every screen asks the app rather than the
    // arguments
    let wired = |given: kamchatka::wiring::Setup| {
        given
            .wire(std::sync::Arc::new(
                nachalnik_providers::OpenAiCompatible::new("scripted", "http://127.0.0.1:1", ""),
            ))
            .expect("the wiring failed")
            .app
    };
    let chosen = wired(setup(&["--compact-context-at", "0.8,0.4"]).expect("a setup"));
    assert_eq!(
        (chosen.compact_target, chosen.compact_threshold),
        (Some(0.4), Some(0.8)),
        "the target somebody typed is the one the session aims for"
    );

    // and one left out is derived from the threshold rather than being nothing
    let derived = wired(setup(&["--compact-context-at", "0.8"]).expect("a setup"));
    assert_eq!(derived.compact_threshold, Some(0.8));
    assert!(
        derived
            .compact_target
            .is_some_and(|target| (target - 0.6).abs() < f64::EPSILON),
        "twenty points under where it starts: {:?}",
        derived.compact_target
    );
}

/// `--parallel-tool-calls` reaches the session, and a session that was not asked for it runs its
/// calls one at a time.
///
/// note: read off the runtime's own configuration, which is what the kernel acts on and what
/// `setup policy` tells the model about, rather than off the timing of two calls - a test that
/// waited for two tools to overlap would be a test about the machine it ran on.
/// `--parallel-tool-calls` is the only flag in this crate that changes the runtime's own behaviour
/// rather than what this program draws, so the two answers are worth holding to both ends of.
#[test]
fn the_parallel_flag_reaches_the_sessions_configuration() {
    use clap::Parser;
    use kamchatka::args::Args;

    let wired = |args: &[&str]| {
        Args::try_parse_from(std::iter::once("kamchatka").chain(args.iter().copied()))
            .expect("the arguments parse")
            .setup()
            .expect("a setup")
            .wire(std::sync::Arc::new(
                nachalnik_providers::OpenAiCompatible::new("scripted", "http://127.0.0.1:1", ""),
            ))
            .expect("the wiring failed")
            .app
            .kernel
            .config()
            .parallel_tool_calls
    };

    assert!(
        wired(&["--parallel-tool-calls"]),
        "a session started with `--parallel-tool-calls` runs its calls abreast, and the runtime is \
         what does the running"
    );

    // and the default is the other one, which is what the flag is for
    assert!(
        !wired(&[]),
        "a session that was not asked for it does not run them abreast"
    );
}

/// `--flat-tool-arguments` reaches every tool of this program's own, and a session not asked for it
/// offers them wrapped in `call`.
///
/// note: every tool rather than one, because a model offered two layouts in one request writes one
/// of them wrong; the introspection tools are installed apart from `fs` and `shell`.
#[test]
fn the_flat_calls_flag_reaches_every_tool() {
    use clap::Parser;
    use kamchatka::args::Args;

    let wrapped = |args: &[&str]| -> Vec<(String, bool)> {
        Args::try_parse_from(std::iter::once("kamchatka").chain(args.iter().copied()))
            .expect("the arguments parse")
            .setup()
            .expect("a setup")
            .wire(std::sync::Arc::new(
                nachalnik_providers::OpenAiCompatible::new("scripted", "http://127.0.0.1:1", ""),
            ))
            .expect("the wiring failed")
            .app
            .kernel
            .tool_specs()
            .into_iter()
            .map(|spec| {
                (
                    spec.id.clone(),
                    spec.schema["properties"].get("call").is_some(),
                )
            })
            .collect()
    };

    let flat = wrapped(&["--flat-tool-arguments"]);
    assert!(flat.iter().any(|(id, _)| id == "context"), "{flat:?}");
    assert!(
        flat.iter().all(|(_, wrapped)| !wrapped),
        "no tool is offered wrapped: {flat:?}"
    );
    let default = wrapped(&[]);
    assert!(
        default.iter().all(|(_, wrapped)| *wrapped),
        "and every tool is, by default: {default:?}"
    );
}

/// `--response-stats`, and `response-stats` in a settings file, reach the session, and a session
/// asked for neither stays quiet about how its responses went.
#[test]
fn the_response_stats_flag_and_key_reach_the_session() {
    use clap::{CommandFactory, FromArgMatches};
    use kamchatka::{args::Args, config::Settings};

    let stats = |args: &[&str], file: &str| -> bool {
        let matches = Args::command()
            .try_get_matches_from(std::iter::once("kamchatka").chain(args.iter().copied()))
            .expect("the arguments parse");
        let settings: Settings = serde_json::from_str(file).expect("the settings parse");
        Args::from_arg_matches(&matches)
            .expect("the arguments are read")
            .under(settings, &matches)
            .expect("the settings apply")
            .setup()
            .expect("a setup")
            .wire(std::sync::Arc::new(
                nachalnik_providers::OpenAiCompatible::new("scripted", "http://127.0.0.1:1", ""),
            ))
            .expect("the wiring failed")
            .app
            .response_stats
    };

    assert!(stats(&["--response-stats"], "{}"), "the flag turns it on");
    assert!(
        stats(&[], r#"{ "response-stats": true }"#),
        "and so does the key"
    );
    assert!(!stats(&[], "{}"), "and it is off unless asked for");
}

/// `--mcp-timeout-seconds` is how long a call to an MCP server's tool may wait: ten minutes unless
/// given, no limit for `0`, and whatever number is given otherwise.
///
/// note: read off `Args::mcp_within`, which is what `main` hands `attach_within`. A value that is
/// always `None`, or always some fixed duration, would leave every other test here passing, since
/// none of them waits on a call for long enough to see the difference.
#[test]
fn the_mcp_timeout_is_ten_minutes_unless_given_and_no_limit_for_zero() {
    use clap::Parser;
    use kamchatka::args::Args;

    let within = |args: &[&str]| {
        Args::try_parse_from(std::iter::once("kamchatka").chain(args.iter().copied()))
            .expect("the arguments parse")
            .mcp_within()
    };

    assert_eq!(
        within(&[]),
        Some(std::time::Duration::from_secs(600)),
        "left out, a call waits ten minutes"
    );
    assert_eq!(
        within(&["--mcp-timeout-seconds", "0"]),
        None,
        "`0` waits as long as the server takes"
    );
    assert_eq!(
        within(&["--mcp-timeout-seconds", "5"]),
        Some(std::time::Duration::from_secs(5)),
        "a number given is the limit it names"
    );
}

/// A key is not a prerequisite: a session pointed at this machine starts without one, and one
/// pointed at OpenRouter, which refuses every request without one, is refused at startup.
///
/// note: the first is what somebody running a model of their own has - ollama, llama.cpp and vLLM
/// check no key unless started with one - and they were refused until they exported one nothing
/// would read.
#[test]
fn a_key_is_asked_for_only_where_the_address_checks_one() {
    let (ok, said) = run_keyless(&[], "");
    assert!(ok, "a local address needs no key: {said}");
    assert!(!said.contains("KAMCHATKA_API_KEY"), "{said}");

    let openrouter = [("KAMCHATKA_BASE_URL", "https://openrouter.ai/api/v1")];
    let (ok, said) = spawn(common::nowhere(), &[], "", &openrouter, false, true);
    assert!(!ok, "OpenRouter takes no request without a key: {said}");
    assert!(said.contains("KAMCHATKA_API_KEY"), "{said}");
    assert!(said.contains("openrouter.ai"), "and it says where: {said}");
}

/// A wired session's policy knows which actions each subject covers, so the question, the tab,
/// `setup` and a refusal can name them.
///
/// note: the policy learns it from the tools, and only where they are installed; a session that
/// skipped it would ask `always, for context:state` with nothing saying `reset_state` came with it.
#[test]
fn a_wired_session_knows_which_actions_each_subject_covers() {
    use std::sync::Arc;

    use kamchatka::wiring::Setup;
    use nachalnik::Capability;
    use nachalnik_providers::OpenAiCompatible;

    let wired = Setup::default()
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed");
    let policy = &wired.app.policy;

    assert_eq!(
        policy.actions_for(&Capability::fs("read"), "fs"),
        ["read", "glob", "grep"]
    );
    assert_eq!(
        policy.actions_for(&kamchatka::tools::domains::context("state"), "context"),
        ["elide", "exclude", "reset_state", "undo"]
    );
}

/// `tool-output-limits` sets the limits a session starts with, and leaves the rest at their defaults. A
/// limit from the file is used as it is on a small context window, as one set with `/limit` is.
#[test]
fn tool_output_limits_in_a_file_are_where_the_limits_start() {
    let path = settings(
        "tool-output-limits",
        r#"{ "tool-output-limits": { "fs:read": 50000 } }"#,
    );
    let row = |said: &str, subject: &str| {
        said.lines()
            .find(|line| line.contains(&format!("{subject} ")) && line.contains(" bytes"))
            .unwrap_or_else(|| panic!("no row for {subject}: {said}"))
            .to_owned()
    };

    let (ok, said) = run(&["--config-file", &path], "/limit\n");
    assert!(ok, "{said}");
    assert!(row(&said, "fs:read").contains("50,000"), "{said}");
    assert!(row(&said, "exec:run").contains("32,000"), "{said}");

    let small = [("KAMCHATKA_CONTEXT_LIMIT", "10000")];
    let (ok, said) = run_with(
        &["-m", "a-model", "--config-file", &path],
        "/limit\n",
        &small,
    );
    assert!(ok, "{said}");
    assert!(row(&said, "fs:read").contains("50,000"), "{said}");
    assert!(row(&said, "exec:run").contains("4,000"), "{said}");
}

/// The shipped file writes every default limit out, and a small context window still lowers them.
#[test]
fn the_shipped_limits_are_still_lowered_on_a_small_window() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/kamchatka.json");
    let small = [("KAMCHATKA_CONTEXT_LIMIT", "10000")];

    let (ok, without) = run_with(&["-m", "a-model"], "/limit\n", &small);
    assert!(ok, "{without}");
    let (ok, with) = run_with(
        &["-m", "a-model", "--config-file", path],
        "/limit\n",
        &small,
    );
    assert!(ok, "{with}");

    let rows = |said: &str| -> Vec<String> {
        said.lines()
            .filter(|line| line.contains(" bytes") && line.contains('['))
            .map(str::to_owned)
            .collect()
    };
    assert!(
        rows(&without).iter().any(|row| row.contains("4,000")),
        "{without}"
    );
    assert_eq!(rows(&with), rows(&without));
}

/// A limit for something that has none, or a limit of nothing, is refused at startup by a message
/// naming the file.
#[test]
fn tool_output_limits_nothing_can_use_are_refused() {
    for (name, json, why) in [
        (
            "unknown",
            r#"{ "tool-output-limits": { "shell": 9 } }"#,
            "exec:run",
        ),
        (
            "zero",
            r#"{ "tool-output-limits": { "fs:read": 0 } }"#,
            "limit of `0`",
        ),
    ] {
        let path = settings(&format!("tool-output-limits-{name}"), json);
        let (ok, said) = run(&["--config-file", &path], "");
        assert!(!ok, "{said}");
        assert!(said.contains(why), "{said}");
        assert!(said.contains(&path), "it names the file: {said}");
    }
}
