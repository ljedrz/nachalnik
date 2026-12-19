//! Tests for the permission policy's own rules: what a pattern matches, and what the policy
//! answers about a call because of it.
//!
//! note: these were only ever exercised through the screen, which draws the answer rather than
//! asking for it. A rule that silently fails to match draws nothing and looks exactly like a rule
//! nobody tripped - which is how `.env/` came to be a way of reading `.env` without being asked
//! about it.

use std::path::PathBuf;

use kamchatka::{
    sandbox::{Access, Reach},
    tools::{Careful, Subject, domains, objection_to, path_matches},
};
use nachalnik::{
    Capability, Domain, PermissionId, PermissionPolicy, PermissionRequest, ToolCall, ToolCallId,
    Verdict, test::ConstTool,
};
use serde_json::json;

mod common;

/// What the policy would answer about `read`ing this path.
fn asking_about(policy: &Careful, path: &str) -> Verdict {
    let call = ToolCall::new("c1", "read", json!({ "path": path }));
    let request = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "read".to_owned(),
        capabilities: vec![Capability::fs("read")],
        args: call.args.clone(),
    };

    policy.verdict(&request)
}

/// The rule has to be about the file that will actually be opened, whatever spelling of it the
/// model produced. A pattern is matched against a name and the file is opened at a *resolved*
/// path, and the two used to disagree about the simplest thing there is: a trailing slash.
#[test]
fn a_credential_rule_is_about_the_file_that_gets_opened() {
    let dir = common::scratch("policy");
    std::fs::create_dir_all(dir.join("sub")).expect("a temporary directory");
    std::fs::write(dir.join(".env"), "TOKEN=hunter2").expect("something worth protecting");
    // note: a directory may be reached by a name that is not where it is. What `allows` answers
    // with is the path the file will be opened at, so that is the name to expect it under; the
    // reach is handed the name as it came, which is the one a person would have typed.
    let opened_at = dir.canonicalize().expect("the directory was just made");

    let reach = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };
    // the moment the credential list exists for: somebody has answered `always` to an ordinary
    // read, so the capability no longer asks and the rule is the only thing left standing
    let policy = Careful::new();
    policy.set(&Subject::Capability(Capability::fs("read")), Verdict::Allow);

    for spelling in [".env", "./.env", ".env/", ".env//", "sub/../.env", ".env/."] {
        assert_eq!(
            reach.allows(spelling, Access::Reading).as_deref(),
            Ok(opened_at.join(".env").as_path()),
            "`{spelling}` is a way of naming the same file"
        );
        assert!(
            path_matches(".env*", spelling),
            "`{spelling}` opens .env, so the rule about .env has to be about it"
        );
        assert_eq!(
            asking_about(&policy, spelling),
            Verdict::Ask,
            "`{spelling}` went through without a question"
        );
    }

    // and an ordinary file is not a question, which is what answering `always` bought
    assert_eq!(asking_about(&policy, "sub/notes.txt"), Verdict::Allow);

    let _ = std::fs::remove_dir_all(&dir);
}

/// `*` stands for any run of characters, and the matcher backtracks to find one.
#[test]
fn a_pattern_finds_a_match_where_there_is_one() {
    // the case the first version got wrong: it took the first `bc` it found and had no way back
    assert!(path_matches("a*bc", "abcbc"));
    assert!(path_matches("*credentials*.json", "credentials.json"));
    assert!(path_matches("*.pem*.pem", "a.pem.b.pem"));

    for (pattern, name) in [
        (".env*", ".env"),
        (".env*", ".env.local"),
        ("*.pem", "key.pem"),
        ("id_rsa*", "id_rsa.pub"),
        ("*credentials*", "aws-credentials.json"),
        ("*", "anything"),
        ("exact", "exact"),
    ] {
        assert!(path_matches(pattern, name), "{pattern} should match {name}");
    }

    for (pattern, name) in [
        (".env*", "env"),
        ("*.pem", "a.pem.txt"),
        ("*.pem", "pem"),
        ("exact", "exactly"),
        ("a*bc", "abcb"),
    ] {
        assert!(
            !path_matches(pattern, name),
            "{pattern} should not match {name}"
        );
    }
}

/// A pattern ending in `/` is about a directory anywhere in the path.
#[test]
fn a_directory_rule_is_about_a_component() {
    for path in [".ssh/id_rsa", "/home/somebody/.ssh/id_rsa", "a/.ssh/./b"] {
        assert!(path_matches(".ssh/", path), "{path}");
    }
    for path in ["notes/id_rsa", "sshkeys/x", ".sshx/y"] {
        assert!(!path_matches(".ssh/", path), "{path}");
    }
}

/// Every rule this takes is one the matcher can match, and the ones it cannot are refused by name.
///
/// note: `--auto-allow 'src/**'` was taken, drawn on the permissions tab and consulted about every
/// call, and no path has ever matched it - it has no trailing slash, so it was compared with file
/// names, which hold no `/`. RUNNING.md offered it as the example of a path rule. The pair that
/// matters is the two halves agreeing: what is accepted is what `path_matches` can answer yes to.
#[test]
fn a_rule_that_could_never_match_is_refused_rather_than_kept() {
    for (pattern, matching) in [
        ("*.pem", "/home/x/key.pem"),
        (".env*", "/srv/app/.env.local"),
        ("id_rsa*", "/home/x/.ssh/id_rsa"),
        ("secrets/", "/srv/secrets/token"),
        (".ssh/", "/home/x/.ssh/config"),
        // a directory rule, which the bare `..` refused below is not
        ("../", "../outside"),
        // a backslash is part of a name, so this is a file called that
        ("a\\b", "x/a\\b"),
    ] {
        assert_eq!(
            objection_to(pattern),
            None,
            "`{pattern}` is a rule and was refused"
        );
        assert!(
            path_matches(pattern, matching),
            "`{pattern}` was taken and does not match `{matching}`"
        );
    }

    for pattern in [
        "src/**",
        "src/*.rs",
        "secrets/*.key",
        "/",
        "",
        "secrets*/",
        ".",
        "..",
        // which matched only a path spelled with it in front, so `./x` and `x` met different rules
        "./",
    ] {
        for path in [".", "..", "./x", "../x", "a/../b", "a/./b", "./", "../"] {
            assert!(
                !path_matches(pattern, path),
                "`{pattern}` matches `{path}`, so refusing it takes a rule away"
            );
        }
        let objection = objection_to(pattern)
            .unwrap_or_else(|| panic!("`{pattern}` was taken and nothing can match it"));
        assert!(
            objection.contains(pattern),
            "the objection names it: {objection}"
        );
        assert!(
            objection.contains("`*.pem`") && objection.contains("`secrets/`"),
            "and says what there is: {objection}"
        );
    }
}

/// Every one of this program's own rules is one it would accept from somebody else.
#[test]
fn the_rules_it_ships_with_are_rules_it_would_take() {
    let policy = Careful::new();
    for (pattern, _) in policy.paths() {
        assert_eq!(
            objection_to(&pattern),
            None,
            "`{pattern}` is shipped and would be refused"
        );
    }
}

/// The sandbox is the boundary that does not care about names; these rules do, and say so.
#[test]
fn the_rules_are_about_names_and_a_symlink_is_not_one() {
    let dir = common::scratch("policy-link");
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    std::fs::write(dir.join(".env"), "TOKEN=hunter2").expect("something worth protecting");

    // a name with no rule about it, pointing at a file there is one about
    {
        std::os::unix::fs::symlink(dir.join(".env"), dir.join("notes.txt")).expect("a symlink");
        // the same two names for one directory as above: the reach is given the one it was
        // reached by, and answers with the one the file is at
        let opened_at = dir.canonicalize().expect("the directory was just made");

        assert!(
            !path_matches(".env*", "notes.txt"),
            "a rule is about a name, and this is a different name"
        );
        // it is still inside the working directory, so the reach allows it - which is the honest
        // shape of a name rule and the reason the sandbox is where the boundary is
        let reach = Reach {
            workdir: dir.clone(),
            writable: Vec::new(),
            readable: Vec::new(),
            shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
            confined: true,
        };
        assert_eq!(
            reach.allows("notes.txt", Access::Reading).as_deref(),
            Ok(opened_at.join(".env").as_path()),
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing outside the working directory, however it is spelled.
#[test]
fn the_reach_refuses_what_is_outside_it() {
    let dir = common::scratch("policy-reach");
    std::fs::create_dir_all(dir.join("sub")).expect("a temporary directory");
    let reach = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    for outside in ["/etc/passwd", "../outside.txt", "sub/../../outside.txt"] {
        assert!(reach.allows(outside, Access::Reading).is_err(), "{outside}");
    }
    // including one that does not exist yet, which is most of what `write` is handed
    assert!(reach.allows("sub/../../new.txt", Access::Reading).is_err());
    assert!(reach.allows("sub/new.txt", Access::Reading).is_ok());

    // and with the confinement off, nothing is refused
    let open = Reach {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: false,
    };
    assert_eq!(
        open.allows("/etc/passwd", Access::Reading),
        Ok(PathBuf::from("/etc/passwd"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A batch's answers all stand until the batch is over, and then they go together.
///
/// note: they were bounded at sixty-four and the oldest went, which throws away the entry most
/// likely to be wanted: every call in a batch is decided before any of them runs, so the
/// sixty-fifth `yes` in one response dropped the first, and that command ran with the network cut
/// after somebody had allowed it. The bound is gone and the lifetime is the batch; `App` empties
/// it at the next request, which is the one moment nothing can still be waiting for one.
#[test]
fn every_answer_in_a_batch_stands_until_the_batch_is_over() {
    let policy = Careful::new();
    policy.set(&Subject::parse("exec:run"), Verdict::Allow);

    // more granted calls than any bound this used to have, oldest first
    for n in 0..200 {
        policy.grant_the_network(&ToolCallId::from(format!("call_{n}").as_str()));
    }
    assert!(
        policy.was_granted_the_network(&ToolCallId::from("call_0")),
        "the first answer of a batch is the one a bound dropped"
    );
    assert!(policy.was_granted_the_network(&ToolCallId::from("call_199")));

    // saying the same one twice is not two of them
    for _ in 0..200 {
        policy.grant_the_network(&ToolCallId::from("call_199"));
    }
    assert!(policy.was_granted_the_network(&ToolCallId::from("call_198")));

    policy.forget_network_grants();
    assert!(
        !policy.was_granted_the_network(&ToolCallId::from("call_199")),
        "a one-off answer outlived the batch it was given in"
    );
    assert_eq!(
        policy.stance(&Subject::parse("exec:run")),
        Verdict::Allow,
        "and a rule somebody wrote is not a one-off answer"
    );
}

/// The same for the refusals, which is where it bites: a refusal the model reads is written down
/// when the policy answers and read when the kernel builds the tool result.
#[tokio::test]
async fn a_refusal_is_still_accounted_for_after_a_great_many_of_them() {
    let policy = Careful::new();
    policy.set(
        &Subject::Capability(Capability::net("reach")),
        Verdict::Deny,
    );

    for n in 0..200 {
        let call = ToolCall::new(
            format!("call_{n}"),
            "shell",
            json!({ "cmd": "curl https://example.com" }),
        );
        let request = PermissionRequest {
            id: PermissionId(n),
            call: call.id.clone(),
            tool: "shell".to_owned(),
            capabilities: vec![Capability::exec("run")],
            args: call.args.clone(),
        };
        assert_eq!(policy.evaluate(&request).await, Verdict::Deny);
    }

    let latest = policy
        .why(&ToolCallId::from("call_199"))
        .expect("the refusal just made is the one the model is about to read");
    // `exec:run` covers every capability, so what refused the `curl` is not one the shell
    // declared, and the sentence says it is what the command reached for
    assert!(
        latest.contains("`net:reach`, which this command reaches for"),
        "{latest}"
    );
    // and the refusal before it is still there, since nothing has read it yet either
    assert!(policy.why(&ToolCallId::from("call_198")).is_some());
    assert_eq!(policy.why(&ToolCallId::from("call_0")), None);
}

/// What the policy would answer about a call to the context needing `subject`: `read`, `move`,
/// `pin`, `note` or `revise`.
///
/// note: one subject, which is what a tool reports through `Tool::needs`. The policy no longer
/// reads the `action` argument itself - it is handed what the call needs and answers about that.
fn asking_about_action(policy: &Careful, subject: &str) -> Verdict {
    let call = ToolCall::new("c1", "context", json!({ "reason": "why" }));
    let request = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "context".to_owned(),
        capabilities: vec![domains::context(subject)],
        args: call.args.clone(),
    };

    policy.verdict(&request)
}

/// `context` allows the context: every action it has, with nothing else to say about it.
///
/// note: four of them were seeded as questions, so allowing the tool left an `exclude` still
/// asking - which made `--auto-allow context` mean something other than `context`, with no way to
/// tell from the words which four were the exceptions.
#[test]
fn allowing_a_tool_allows_every_action_of_it() {
    let policy = Careful::new();
    policy.set(&Subject::parse("context"), Verdict::Allow);

    for action in ["read", "state", "pin", "note", "revise"] {
        assert_eq!(
            asking_about_action(&policy, action),
            Verdict::Allow,
            "`context` is allowed, so `{action}` is"
        );
    }
}

/// And naming one action allows that one, with nothing else said about the tool.
#[test]
fn allowing_one_action_allows_only_that_action() {
    let policy = Careful::new();
    policy.set(&Subject::parse("context:note"), Verdict::Allow);

    assert_eq!(asking_about_action(&policy, "note"), Verdict::Allow);
    for action in ["read", "state", "pin", "revise"] {
        assert_eq!(
            asking_about_action(&policy, action),
            Verdict::Ask,
            "only `note` was allowed, so `{action}` is still a question"
        );
    }
    assert_eq!(
        policy.stance(&Subject::parse("context")),
        Verdict::Ask,
        "and the tool itself was never answered about"
    );
}

/// An action rule narrows an allowed tool, which is the other half of naming one.
#[test]
fn refusing_one_action_refuses_only_that_action() {
    let policy = Careful::new();
    policy.set(&Subject::parse("context"), Verdict::Allow);
    policy.set(&Subject::parse("context:revise"), Verdict::Deny);

    assert_eq!(asking_about_action(&policy, "revise"), Verdict::Deny);
    assert_eq!(asking_about_action(&policy, "note"), Verdict::Allow);
}

/// A tool somebody refused stays refused, however finely an action of it is named.
///
/// note: the half that keeps `--auto-deny` worth writing. There is deliberately no way to spell
/// "the tool is refused, but this one action is fine": the strictest of everything consulted wins,
/// and `--auto-deny` is the last word.
#[test]
fn an_action_rule_cannot_loosen_a_tool_that_was_refused() {
    let policy = Careful::new();
    policy.set(&Subject::parse("context"), Verdict::Deny);
    policy.set(&Subject::parse("context:state"), Verdict::Allow);

    assert_eq!(asking_about_action(&policy, "state"), Verdict::Deny);
}

/// A rule is spelled the way it is read out, so `--auto-deny "$(a row off the permissions tab)"`
/// means what it says - which is the property `Subject::parse` exists to keep.
#[test]
fn every_kind_of_rule_survives_the_trip_through_text() {
    for (text, expected) in [
        (
            "context:revise",
            Subject::Capability(domains::context("revise")),
        ),
        ("fs:read", Subject::Capability(Capability::fs("read"))),
        ("exec:run", Subject::Capability(Capability::exec("run"))),
        ("fs", Subject::Domain(Domain::Fs)),
        (
            "context",
            Subject::Domain(Domain::Other("context".to_owned())),
        ),
        (".env*", Subject::Path(".env*".to_owned())),
    ] {
        let subject = Subject::parse(text);
        assert_eq!(subject, expected, "`{text}` read wrongly");
        assert_eq!(subject.to_string(), text, "`{text}` wrote back differently");
        assert_eq!(Subject::parse(&subject.to_string()), subject);
    }
}

/// `context:*` is how somebody used to globs writes a whole domain, and it is read as one. It holds
/// a `*`, so it used to be a path rule, which granted nothing about `context` and named the tools
/// that take a path as what it covered.
#[test]
fn a_domain_with_every_operation_starred_is_the_whole_domain() {
    assert_eq!(
        Subject::parse("context:*"),
        Subject::Domain(Domain::Other("context".to_owned()))
    );
    assert_eq!(Subject::parse("fs:*"), Subject::Domain(Domain::Fs));
    // and a path rule is still a path rule
    assert_eq!(
        Subject::parse("src/*:*"),
        Subject::Path("src/*:*".to_owned())
    );
    assert_eq!(Subject::parse(".env:*"), Subject::Path(".env:*".to_owned()));
}

/// The policy is handed what a call needs and answers about that, without reading the arguments
/// for anything but a path.
///
/// note: it used to build a second subject out of the `action` argument and the tool's name,
/// which meant deciding from a string's shape whether `<name>:<name>` was an operation or a tool
/// with a colon in its name. What a call needs is the tool's to say - see `Tool::needs` - so
/// there is one subject here and the policy never guesses.
#[test]
fn the_policy_is_told_what_a_call_needs_rather_than_reading_it() {
    let policy = Careful::new();
    policy.set(&Subject::parse("context"), Verdict::Allow);

    let call = ToolCall::new("c1", "context", json!({ "action": "look" }));
    let request = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "context".to_owned(),
        capabilities: vec![domains::context("read")],
        args: call.args.clone(),
    };

    assert_eq!(
        policy.judges(&request),
        vec![Subject::Capability(domains::context("read"))]
    );
    assert_eq!(policy.verdict(&request), Verdict::Allow);
}

/// `always` answers for everything the policy consulted, and what it consulted is the grain of
/// the answer: the tool, unless somebody has written a rule finer than one.
#[test]
fn always_answers_at_the_grain_the_rules_are_written_at() {
    let asked_about = |subject: &str| {
        let call = ToolCall::new("c1", "context", json!({ "reason": "why" }));
        PermissionRequest {
            id: PermissionId(1),
            call: call.id.clone(),
            tool: "context".to_owned(),
            capabilities: vec![domains::context(subject)],
            args: call.args.clone(),
        }
    };

    // the question was about one operation, so that is what the answer is about, and the rest of
    // the domain is untouched by it
    let policy = Careful::new();
    let request = asked_about("state");
    policy.always(&policy.judges(&request));
    assert_eq!(policy.verdict(&request), Verdict::Allow);
    assert_eq!(asking_about_action(&policy, "revise"), Verdict::Ask);

    // and a rule about an action it was not asked about is not answered by it, the way a
    // credential path survives an `always` for `read`
    let policy = Careful::new();
    policy.set(&Subject::parse("context:revise"), Verdict::Deny);
    let request = asked_about("state");
    policy.always(&policy.judges(&request));
    assert_eq!(policy.verdict(&request), Verdict::Allow);
    assert_eq!(
        asking_about_action(&policy, "revise"),
        Verdict::Deny,
        "`revise` was never consulted, so nothing here answered it"
    );
}

/// A call to one of this program's own tools whose arguments cannot be read is refused by the tool
/// before anybody is asked, and one that can be read is not.
///
/// note: the question showed the raw wrapper, which nobody can judge, and a yes only led to the
/// tool's refusal. The policy used to let such a call through for the tool to refuse; the tool now
/// says so first, through `Tool::malformed`, and the kernel answers it without asking the policy.
#[test]
fn a_call_that_cannot_be_read_is_refused_by_its_tool() {
    let tools = common::builtin(
        &common::scratch("unreadable"),
        true,
        kamchatka::tools::Limits::default(),
    );
    let tool = |id: &str| {
        tools
            .iter()
            .find(|it| it.spec().id == id)
            .expect("a built-in tool")
    };

    // a wrapper holding text that is not JSON is no call anybody can read
    let unreadable = nachalnik::ToolCall::new(
        "c1",
        "shell",
        json!({ "call": "{\"action\": \"run\", \"cmd\": " }),
    );
    let said = tool("shell")
        .malformed(&unreadable)
        .expect("refused by the tool");
    assert!(said.contains("EOF while parsing"), "{said}");
    // one that can be read is a question as ever
    let readable = nachalnik::ToolCall::new(
        "c1",
        "shell",
        json!({ "call": { "action": "run", "cmd": "ls" } }),
    );
    assert_eq!(tool("shell").malformed(&readable), None);
    // and the same for `fs`
    let unreadable = nachalnik::ToolCall::new("c1", "fs", json!({ "call": "read it" }));
    assert!(tool("fs").malformed(&unreadable).is_some());
    let readable = nachalnik::ToolCall::new(
        "c1",
        "fs",
        json!({ "call": { "action": "read", "path": "x" } }),
    );
    assert_eq!(tool("fs").malformed(&readable), None);
}

/// The two arguments the policy reads are found inside the wrapper the schema puts them in.
///
/// note: the regression this is here for, and it is the worse half of the one that had `context`
/// asking permission for all twelve of its operations. These tools take their arguments inside a
/// `call` object; `judges` was reading the outside of one, where there is no `cmd` and no `path`.
/// So a `curl` stopped being judged against `net:reach` and every path rule stopped matching, both
/// silently and both in the direction of allowing more - which is the one direction a permission
/// policy does not get to fail in.
///
/// note: flat as well as wrapped, because somebody else's tool arrives through an MCP server with
/// no wrapper at all and is judged by the same code.
#[test]
fn the_policy_reads_a_path_and_a_command_through_the_wrapper() {
    let policy = Careful::new();
    policy.set(&Subject::parse(".env*"), Verdict::Deny);

    let ask = |tool: &str, capability: Capability, args: serde_json::Value| PermissionRequest {
        id: PermissionId(1),
        call: nachalnik::ToolCallId("c1".to_owned()),
        tool: tool.to_owned(),
        capabilities: vec![capability],
        args: std::sync::Arc::new(args),
    };

    for wrap in [true, false] {
        let dress = |args: serde_json::Value| match wrap {
            true => json!({ "call": args }),
            false => args,
        };

        // a command whose whole point is the network answers to `net:reach` as well as to running
        let curl = ask(
            "shell",
            Capability::exec("run"),
            dress(json!({ "action": "run", "cmd": "curl https://example.com" })),
        );
        assert!(
            policy
                .judges(&curl)
                .contains(&Subject::Capability(Capability::net("reach"))),
            "wrapped={wrap}: a `curl` was not judged against the network"
        );

        // and a path there is a rule about is one of the things the call is judged by
        let secret = ask(
            "fs",
            Capability::fs("read"),
            dress(json!({ "action": "read", "path": ".env.local" })),
        );
        assert!(
            policy
                .judges(&secret)
                .contains(&Subject::Path(".env*".to_owned())),
            "wrapped={wrap}: a path rule did not match the path the call named"
        );
        assert_eq!(
            policy.verdict(&secret),
            Verdict::Deny,
            "wrapped={wrap}: the rule matched and the call was allowed anyway"
        );
    }
}

/// A refusal of somebody else's tools is still consulted about a server's, whoever allowed the
/// server.
///
/// note: naming the server stands in for `mcp:call`, so that `--auto-allow-servers files` grants
/// what it says without `mcp:call` being answered too - and the stand-in dropped a *refusal* of
/// `mcp:call` along with its question. `--auto-deny mcp:call --auto-allow-servers files` ran every
/// tool the server had.
#[test]
fn a_refused_mcp_call_is_not_talked_past_by_an_allowed_server() {
    let request = PermissionRequest {
        id: PermissionId(1),
        call: ToolCallId::from("c1"),
        tool: "files__read".to_owned(),
        capabilities: vec![Capability::parse("mcp:call").expect("a subject")],
        args: std::sync::Arc::new(json!({})),
    };
    let policy = Careful::new();
    policy.came_from("files__read", "files");
    policy.set(&Subject::Server("files".to_owned()), Verdict::Allow);

    // the server's name is the whole decision where nobody has said anything about `mcp:call`
    assert_eq!(policy.verdict(&request), Verdict::Allow);
    // and the tables say so: a rule about `mcp:call` is not consulted about the server's tool,
    // and one about what the tool does is, whoever spawned it
    assert!(!policy.decides(&Subject::parse("mcp:call"), "files__read"));
    assert!(policy.decides(&Subject::parse("fs:read"), "files__read"));

    for refusal in ["mcp:call", "mcp"] {
        let policy = Careful::new();
        policy.came_from("files__read", "files");
        policy.set(&Subject::Server("files".to_owned()), Verdict::Allow);
        policy.set(&Subject::parse(refusal), Verdict::Deny);

        assert_eq!(policy.verdict(&request), Verdict::Deny, "{refusal}");
        assert!(
            policy.decides(&Subject::parse("mcp:call"), "files__read"),
            "the tables have to say the refusal covers it: {refusal}"
        );
    }
}

/// A file allowed on its own is read and written through the in-process boundary, not only
/// through the shell's.
///
/// note: the confined open is held beneath the root it was allowed under, and it opened that root
/// as a directory - so `--sandbox-read notes.txt` was allowed by `Reach::allows` and then refused
/// by `Reach::open` with "Not a directory", where Landlock, which takes a rule on a file, let the
/// shell read it. The file next to it is still out of reach.
#[test]
fn a_file_allowed_on_its_own_can_be_opened() {
    let work = common::scratch("alone-work");
    let outside = common::scratch("alone-outside");
    let allowed = outside.join("notes.txt");
    let beside = outside.join("other.txt");
    std::fs::write(&allowed, "hello").expect("a file");
    std::fs::write(&beside, "not yours").expect("a file");
    let reach = Reach {
        workdir: work,
        writable: vec![allowed.clone()],
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    // opened as a caller opens it, under the name `allows` resolved it to
    let resolved = reach
        .allows(&allowed.to_string_lossy(), Access::Writing)
        .expect("it was allowed");
    let mut read = String::new();
    std::io::Read::read_to_string(
        &mut reach
            .open(&resolved, Access::Reading)
            .expect("it was allowed, so it opens"),
        &mut read,
    )
    .expect("and reads");
    assert_eq!(read, "hello");

    let inode = |path: &std::path::Path| {
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).expect("it is there"))
    };
    let was = inode(&allowed);
    reach
        .replace(&resolved, b"changed")
        .expect("and is written, since it was allowed read-write");
    assert_eq!(std::fs::read_to_string(&allowed).unwrap(), "changed");
    // a new file renamed over it would have been made in a directory nobody gave
    assert_eq!(inode(&allowed), was, "written where it is");

    assert!(reach.open(&beside, Access::Reading).is_err());
    assert!(
        reach
            .allows(&beside.to_string_lossy(), Access::Reading)
            .is_err()
    );
}

/// A file allowed on its own that does not exist yet is written, as one that does is.
///
/// note: whether the root was a file decided between writing in place and renaming a new file over
/// it, and a file not made yet is not one, so the write took the rename and opened the file it was
/// given as a directory to make the new one in.
#[test]
fn a_file_allowed_on_its_own_is_written_before_it_exists() {
    let work = common::scratch("alone-new-work");
    let outside = common::scratch("alone-new-outside");
    let allowed = outside.join("notes.txt");
    let _ = std::fs::remove_file(&allowed);
    let reach = Reach {
        workdir: work,
        writable: vec![allowed.clone()],
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let resolved = reach
        .allows(&allowed.to_string_lossy(), Access::Writing)
        .expect("it was allowed");
    reach
        .replace(&resolved, b"first words")
        .expect("it is written, since it was allowed read-write");
    assert_eq!(std::fs::read_to_string(&allowed).unwrap(), "first words");
}

/// A chain of links longer than the resolver follows is refused, not taken for a file to be made.
///
/// note: dangling all the way, because that is the chain the bound is reached on: a chain that
/// ends at something that exists is resolved by the system once what is left of it is short
/// enough. At the bound the last link in hand was read as a file not yet made in the directory it
/// sits in, and allowed - and the open follows the rest of it out, where there is no `openat2`.
#[test]
fn a_chain_of_links_too_long_to_follow_is_refused() {
    let work = common::scratch("chain-work");
    let outside = common::scratch("chain-outside");
    let reach = Reach {
        workdir: work.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        confined: true,
    };

    let links = 42;
    for n in 0..links {
        let target = match n + 1 {
            last if last == links => outside.join("made.txt"),
            next => work.join(format!("l{next}")),
        };
        std::os::unix::fs::symlink(target, work.join(format!("l{n}"))).expect("a link");
    }
    assert!(
        reach.allows("l0", Access::Writing).is_err(),
        "a link chain out of the directory was allowed"
    );
    // and refused for its length, where it ends inside: what the bound is for is a chain whose end
    // cannot be checked, wherever it is
    for n in 0..links {
        let target = match n + 1 {
            last if last == links => work.join("made.txt"),
            next => work.join(format!("m{next}")),
        };
        std::os::unix::fs::symlink(target, work.join(format!("m{n}"))).expect("a link");
    }
    let refused = reach
        .allows("m0", Access::Writing)
        .expect_err("a chain too long to follow was allowed");
    assert!(refused.contains("a chain of links too long"), "{refused}");

    // and a short one that stays inside is still a file about to be made there
    std::os::unix::fs::symlink(work.join("s1"), work.join("s0")).expect("a link");
    std::os::unix::fs::symlink(work.join("made.txt"), work.join("s1")).expect("a link");
    assert!(reach.allows("s0", Access::Writing).is_ok());
}

/// Where the gate holds, a command is not judged against the network by its name, because it is
/// asked about when it tries instead.
///
/// note: the other half of what the gate is for. Read off the name, `curl` is a question even in a
/// session that allowed `exec:run` - and `git status` is one too, while a script that opens a
/// socket is not. With the gate the question is the attempt, so an allowed command runs unasked.
#[test]
fn a_gated_network_is_not_read_off_the_command() {
    let policy = Careful::new();
    let call = ToolCall::new("c1", "shell", json!({ "cmd": "curl https://example.com" }));
    let curl = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "shell".to_owned(),
        capabilities: vec![Capability::exec("run")],
        args: call.args.clone(),
    };
    let reach = Subject::Capability(Capability::net("reach"));
    policy.set(&Subject::parse("exec:run"), Verdict::Allow);

    assert!(policy.judges(&curl).contains(&reach));
    assert_eq!(policy.verdict(&curl), Verdict::Ask, "read off its name");

    policy.gate_the_network();
    assert!(!policy.judges(&curl).contains(&reach));
    assert_eq!(
        policy.verdict(&curl),
        Verdict::Allow,
        "an allowed command runs, and is asked about if it reaches out"
    );
}

/// A rule is about the name the file has, compared exactly, because that is how this filesystem
/// compares one: `.ENV` is another file than `.env`, and an `allow` folded to match it would reach
/// files it was not written for.
#[test]
fn a_rule_is_about_its_name_exactly() {
    assert!(path_matches(".env*", ".env.local"));
    assert!(!path_matches(".env*", ".ENV"));
    assert!(!path_matches("secrets/", "Secrets/key"));
    // and a backslash is part of the name it is in, not a separator
    assert!(!path_matches("secrets/", r"secrets\key"));
    assert!(path_matches(r"a\b", r"x/a\b"));
    assert!(path_matches("../", "../outside"));
}

/// What may be suggested to the model is what it could use now: a tool on offer that declares it,
/// and a call nothing would refuse - a rule, or a question with nobody there to answer it.
///
/// note: the question every sentence sending a model to a tool asks first. A model sent to a tool
/// that is off named one that does not exist, and one sent to a tool a headless run refuses every
/// call to spends a request on being refused.
#[test]
fn a_capability_is_reachable_only_where_the_model_could_use_it() {
    let run = nachalnik::Capability::exec("run");
    let policy = Careful::new();
    assert!(
        policy.reachable(&run),
        "told nothing of what is offered, it goes by its rules alone"
    );

    policy.offers(&ConstTool::new("shell", "runs").with_capabilities([run.clone()]));
    policy.offers(&ConstTool::new("fs", "files"));
    assert!(policy.reachable(&run), "asked about, with somebody to ask");

    policy.withdraw("shell", true);
    assert!(!policy.reachable(&run), "off");
    policy.withdraw("shell", false);
    assert!(policy.reachable(&run), "and back");

    policy.unanswered(Some(Verdict::Deny));
    assert!(!policy.reachable(&run), "asked about, with nobody to ask");
    policy.set(&Subject::Capability(run.clone()), Verdict::Allow);
    assert!(policy.reachable(&run), "allowed, so nobody has to be asked");
    policy.unanswered(None);

    policy.set(&Subject::Domain(nachalnik::Domain::Exec), Verdict::Deny);
    assert!(
        !policy.reachable(&run),
        "refused, whatever the operation's own rule"
    );
}

/// A subject is named with the actions it covers, from what each tool says its actions need, and
/// a refusal tells the model every action the rule refuses.
///
/// note: a subject is named for what a call does rather than for the action asking, so one
/// answers for several. Named alone, an `always` for `fs:read` given to a `grep` allowed `read`
/// with nobody having been told, and a model refused `elide` by `context:state` went on to try
/// `exclude`, which the same rule refuses.
#[tokio::test]
async fn a_subject_is_named_with_the_actions_it_covers() {
    let policy = std::sync::Arc::new(Careful::new());
    for tool in common::builtin_under(
        std::path::Path::new("/w"),
        true,
        Default::default(),
        policy.clone(),
    ) {
        policy.offers(&*tool);
    }

    assert_eq!(
        policy.actions_for(&Capability::fs("read"), "fs"),
        ["read", "glob", "grep"]
    );
    assert_eq!(
        policy.named_for(&Capability::fs("write"), "fs"),
        "fs: write, edit"
    );
    // a tool with one action has nothing to add to its subject
    assert!(
        policy
            .actions_for(&Capability::exec("run"), "shell")
            .is_empty()
    );
    assert_eq!(policy.named_for(&Capability::exec("run"), "shell"), "shell");

    policy.set(&Subject::parse("fs:write"), Verdict::Deny);
    let call = ToolCall::new(
        "c1",
        "fs",
        json!({ "call": { "action": "edit", "path": "a", "old": "x", "new": "y" } }),
    );
    let request = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "fs".to_owned(),
        capabilities: vec![Capability::fs("write")],
        args: call.args.clone(),
    };
    assert_eq!(policy.evaluate(&request).await, Verdict::Deny);
    let why = policy.why(&call.id).expect("a refusal says why");
    assert!(
        why.contains("`fs:write`, which `fs`'s `write` and `edit` need"),
        "{why}"
    );
}

/// A path rule that allows a file does not allow reading it while `fs:read` is still a question:
/// every rule a call is judged by is consulted, and the strictest answer wins.
///
/// note: what a path rule's `allow` can do is lift a question another path rule puts, such as the
/// default `.env*`; it cannot lift the operation's own. Read as "the most specific rule decides",
/// the guide said otherwise, and a model asked about `--auto-allow '*.rs'` answered that reading
/// `src/main.rs` would run without a question.
#[test]
fn a_path_allow_does_not_lift_the_question_the_operation_asks() {
    let policy = Careful::new();
    policy.set(&Subject::parse("*.rs"), Verdict::Allow);
    assert_eq!(asking_about(&policy, "src/main.rs"), Verdict::Ask);

    policy.set(&Subject::parse("fs:read"), Verdict::Allow);
    assert_eq!(asking_about(&policy, "src/main.rs"), Verdict::Allow);
    // and with the operation allowed, the path rule for `.env*` still asks, until it is allowed
    assert_eq!(asking_about(&policy, ".env"), Verdict::Ask);
    policy.set(&Subject::parse(".env*"), Verdict::Allow);
    assert_eq!(asking_about(&policy, ".env"), Verdict::Allow);

    // nor does it reopen an operation refused outright, by its own rule or its domain's
    for refused in ["fs:read", "fs"] {
        let policy = Careful::new();
        policy.set(&Subject::parse("*.rs"), Verdict::Allow);
        policy.set(&Subject::parse(refused), Verdict::Deny);
        assert_eq!(
            asking_about(&policy, "src/main.rs"),
            Verdict::Deny,
            "a path allow reopened `{refused}`"
        );
    }
}

/// A call refused because nobody is here to answer says the refusal lasts the run, which is what
/// makes the kernel's "a standing rule" after it true.
///
/// note: it said only "this run refuses it", and the kernel went on to call that a standing rule. A
/// model reading both could not tell whether it had met a rule or a question.
#[tokio::test]
async fn a_question_nobody_can_answer_is_refused_for_the_run() {
    let policy = Careful::new();
    policy.set(&Subject::parse("fs:read"), Verdict::Allow);
    policy.unanswered(Some(Verdict::Deny));

    let call = ToolCall::new("c1", "read", json!({ "path": ".env" }));
    let request = PermissionRequest {
        id: PermissionId(1),
        call: call.id.clone(),
        tool: "read".to_owned(),
        capabilities: vec![Capability::fs("read")],
        args: call.args.clone(),
    };
    assert_eq!(policy.evaluate(&request).await, Verdict::Deny);

    let why = policy.why(&call.id).expect("the refusal says why");
    assert!(why.contains("the rule for `.env*`"), "{why}");
    assert!(
        why.contains("every other call that rule asks about, for as long as it lasts"),
        "{why}"
    );
}
