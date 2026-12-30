//! `setup`: what the session is running with, and what the policy will say before it is asked.

use crate::{agent, answered, answers_from, one_turn, records, saved};
use kamchatka::{introspect, tools::Careful, tools::Limits, tools::Subject};
use nachalnik::{
    Config, ContextItem, Kernel, ModelResponse, Verdict, test::ScriptedProvider, test::call,
};
use serde_json::json;
use std::sync::Arc;

/// `setup tools` says how much of an answer reaches the model, by subject and not by tool.
///
/// note: the figure they share and then whichever ones do not, rather than a column. A column
/// would have had one number standing for `fs:read` and `fs:write` alike, which is the thing
/// keying a limit by subject exists to stop - and this is the one place a model can find out what
/// its own answers are being cut at, so a number that is wrong here is one it cannot check.
#[tokio::test]
async fn setup_tools_says_what_each_answer_is_cut_at_by_subject() {
    let limits = Limits::new();
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "tools" }),
    )]))));
    let policy = Arc::new(Careful::new());
    for domain in ["context", "log", "setup", "fork"] {
        policy.set(&Subject::parse(domain), Verdict::Allow);
    }
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        limits.clone(),
        kamchatka::tools::Layout::Wrapped,
    );

    // one subject held to something else, which is what the sentence has to be able to say
    limits.set("context:pin", 4_000).expect("a row for it");

    kernel.push(ContextItem::user("what are you running with?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("cut at 32,000 bytes"), "{said}");
    assert!(
        said.contains("context:pin at 4,000"),
        "the one somebody changed is named, or the sentence is wrong about it: {said}"
    );
    // and the ones the table ships holding to something else are named together rather than a
    // clause each, since they are one figure said once
    assert!(
        said.contains("context:note, context:revise, context:revise_reasoning at 8,000"),
        "{said}"
    );
    // and only the subjects this session's tools declare: no `fs` here, so no `fs:read` in the
    // answer, for the reason `if_offered` exists
    assert!(
        !said.contains("fs:read"),
        "it names a subject nothing here declares: {said}"
    );
}

/// A call's own answer is cut at the figure its subject holds, which is what the limit is.
///
/// note: `Tool::limit` is what cuts this, and `Limits::for_call` is the only thing behind it, so a
/// session with a subject held to something small gets a short copy of the answer naming the
/// operation and the whole of it beside it, excluded. Without it the answer arrives whole - which
/// is not a better answer, it is one the session's own table disagrees with, and the table is the
/// thing this tool exists to report.
#[tokio::test]
async fn setup_says_what_each_answer_is_cut_at_because_it_is_cut_at_it() {
    let limits = Limits::new();
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "tools" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        limits.clone(),
        kamchatka::tools::Layout::Wrapped,
    );

    // held below what the answer weighs, which is the whole of what this is about
    limits.set("setup:read", 400).expect("a row for it");

    kernel.push(ContextItem::user("what are you offered?"));
    kernel.turn().await.expect("the turn failed");

    let shortened = answered(&kernel);
    assert!(
        shortened.contains("bytes truncated by an output limit"),
        "the subject says 400 bytes and the answer is longer than that, so the copy the model \
         was shown says so: {shortened}"
    );
    assert!(
        shortened.len() <= 400,
        "and the model is shown no more than the subject allows: {} bytes",
        shortened.len()
    );
    // and the whole of it is here still, excluded beside the copy, which is what an output limit
    // is a decision about and not a permission to have thrown the rest away
    let whole = kernel
        .items()
        .iter()
        .find(|item| item.state == nachalnik::ContextState::Excluded)
        .map(|item| item.content.to_text().len())
        .expect("the whole output is kept beside the shortened copy");
    assert!(
        whole > 400,
        "and the copy is shorter than what it stands for: {whole}"
    );
}

/// What a session was told to forget, `tools` says it has forgotten - the way `policy` does.
///
/// note: `rules` reads the configuration for this sentence and `tools` stated the opposite
/// outright, so one tool gave two answers about the same setting two actions apart. What it costs
/// is a model going looking for content this session was told to drop.
#[tokio::test]
async fn setup_tools_says_whether_what_is_cut_is_kept() {
    for keep in [true, false] {
        let kernel = Kernel::new(Config {
            keep_truncated_output: keep,
            ..Config::default()
        });
        kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
            "c1",
            "setup",
            json!({ "action": "tools" }),
        )]))));
        let policy = Arc::new(Careful::new());
        policy.set(&Subject::parse("setup"), Verdict::Allow);
        kernel.set_policy(policy.clone());
        let _anchor = introspect::install(
            &kernel,
            policy,
            Limits::default(),
            kamchatka::tools::Layout::Wrapped,
        );

        kernel.push(ContextItem::user("what are you offered?"));
        kernel.turn().await.expect("the turn failed");

        let said = answered(&kernel);
        match keep {
            true => assert!(
                said.contains("excluded beside what you were shown"),
                "{said}"
            ),
            false => assert!(
                said.contains("not kept: this session was told to forget it"),
                "`--discard-cut-off-output` was set and this says it can be restored: {said}"
            ),
        }
    }
}

/// A context limit of `0` is one the endpoint did not know, so `policy` names no budget, as `model`
/// does not.
#[tokio::test]
async fn setup_policy_names_no_budget_against_a_limit_of_nothing() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(
        ScriptedProvider::new(one_turn(vec![call(
            "c1",
            "setup",
            json!({ "action": "policy" }),
        )]))
        .with_info(nachalnik::ModelInfo::new("test", "m").with_context_limit(0)),
    ));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what are you measured against?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("the counter is"), "{said}");
    assert!(!said.contains("measured against is 0 tokens"), "{said}");
}

/// A tool taken away mid-session is not on the list, which is the point of there being a list.
///
/// note: the shape this exists for. Nothing anywhere let an agent enumerate its own tools, so a
/// model whose `shell` was removed between two turns had no way to find that out and every reason
/// to keep asking for it - or, worse, to explain confidently why it had not used it. With `log`
/// beside it the pair answers both halves: this says what there is, `tools.changed` says when it
/// went.
#[tokio::test]
async fn setup_tools_reflects_a_tool_taken_away_mid_session() {
    let (kernel, _provider, _anchor) = agent(vec![
        ModelResponse::tool_calls(vec![call("c1", "setup", json!({ "action": "tools" }))]),
        ModelResponse::text("done"),
        ModelResponse::tool_calls(vec![call("c2", "setup", json!({ "action": "tools" }))]),
        ModelResponse::text("done"),
    ]);

    kernel.push(ContextItem::user("what have you got?"));
    kernel.add_tool(Arc::new(nachalnik::test::ConstTool::new(
        "secret", "hunter2",
    )));
    kernel.turn().await.expect("the turn failed");

    // the registry is live and `Tool::spec` is read afresh for every request, which is what makes
    // this a second question rather than a second session
    kernel.remove_tool("secret");
    kernel.push(ContextItem::user("and now?"));
    kernel.turn().await.expect("the second turn failed");

    let said = answers_from(&kernel, &["setup"]);
    assert!(said[0].contains("secret"), "{}", said[0]);
    assert!(
        !said[1].contains("secret"),
        "a tool that has gone is not on the list: {}",
        said[1]
    );
    // and what each one declares, which is the thing a model cannot see and the thing that
    // decides whether a call is worth making at all
    assert!(said[0].contains("nothing declared"), "{}", said[0]);
    assert!(said[0].contains("tools.changed"), "{}", said[0]);
}

/// It says which model it is, and whether the conversation is one it started.
///
/// note: the resumed line is the one that could not be worked out from inside. A context restored
/// from a snapshot carries first-person turns this model never produced, and nothing in a turn
/// records which hand wrote it - so a model asked about its own earlier reasoning in a resumed
/// session owns all of it, because it has no way not to.
#[tokio::test]
async fn setup_model_says_whether_this_conversation_was_inherited() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "model" }),
    )]));
    kernel.push(ContextItem::user("who are you?"));
    kernel.turn().await.expect("the turn failed");

    let fresh = answered(&kernel);
    assert!(
        fresh.contains("started here"),
        "a session nobody resumed says so: {fresh}"
    );

    // the same question on a session resumed from this one's snapshot
    let second = Kernel::resume(Config::default(), kernel.snapshot());
    second.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c2",
        "setup",
        json!({ "action": "model" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    second.set_policy(policy.clone());
    let _anchor = introspect::install(
        &second,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );
    second.push(ContextItem::user("who are you?"));
    second.turn().await.expect("the turn failed");

    // note: the *last* one, and the reason is the whole point of the action. The resumed context
    // carries the first session's answer as an item, so the earliest thing `setup model` says in
    // here is the old session's "started here" - written by a model that was right when it wrote
    // it and is being read by one for whom it is false. This is what a model has no way to notice
    // from the inside, which is what the new line is for.
    let carried = answers_from(&second, &["setup"]);
    assert!(
        carried[0].contains("started here"),
        "the inherited answer came along, unchanged and now wrong: {}",
        carried[0]
    );
    let now = carried.last().expect("it answered");
    assert!(now.contains("resumed from a snapshot"), "{now}");
    assert!(
        now.contains("may not be you, and no record came with the snapshot to say which"),
        "and says the turns in it are not necessarily its own: {now}"
    );
}

/// A resumed session whose record came with it says who wrote the turns it inherited.
///
/// note: it said "nothing in a turn records which" whether or not a record had come along, and a
/// model that read the carried `log` found the model named there, and took the two answers for a
/// contradiction.
#[tokio::test]
async fn setup_model_names_who_wrote_the_inherited_turns_where_the_record_says() {
    let (first, _provider, _anchor) = agent([ModelResponse::text("written before the resume")]);
    first.push(ContextItem::user("say something"));
    first.turn().await.expect("the turn failed");
    let written = first.items().last().expect("it answered").id;

    let state = saved(
        "inherited",
        "first.json",
        &first.snapshot(),
        &records(&first),
    );

    let second = Kernel::resume(Config::default(), first.snapshot());
    second.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "model" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    second.set_policy(policy.clone());
    let anchor = introspect::install(
        &second,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );
    anchor.earlier().read(&state, None);
    second.push(ContextItem::user("who wrote that?"));
    second.turn().await.expect("the turn failed");

    let said = answered(&second);
    assert!(said.contains("resumed from a snapshot"), "{said}");
    assert!(
        said.contains(&format!(
            "`scripted` wrote item {written}, which is the model you are, in an earlier run"
        )),
        "{said}"
    );
    assert!(!said.contains("no record came with"), "{said}");
}

/// And it names the turns another model wrote before a switch, which read as its own.
///
/// note: found live. A session switched to another model with `/model` and back, then asked which
/// model had answered the question in between; `setup` said the conversation started here and
/// nothing was inherited, and the model took the other's turn for its own.
#[tokio::test]
async fn setup_model_names_the_turns_another_model_wrote() {
    let (kernel, _provider, _anchor) = agent([ModelResponse::text("written by the first")]);
    kernel.push(ContextItem::user("say something"));
    kernel.turn().await.expect("the turn failed");
    let first = kernel.items().last().expect("it answered").id;

    kernel.set_provider(Arc::new(
        ScriptedProvider::new(one_turn(vec![call(
            "c1",
            "setup",
            json!({ "action": "model" }),
        )]))
        .with_info(nachalnik::ModelInfo::new("scripted", "second")),
    ));
    kernel.push(ContextItem::user("who answered before?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("you are `second`"), "{said}");
    assert!(
        said.contains(&format!("`scripted` wrote item {first}")),
        "{said}"
    );
    // and the turns this model wrote are not in that list. Every assistant turn since the switch
    // is an item still in the context that this model wrote, and a list carrying them would be a
    // model told that its own reasoning belongs to somebody else - which is the mistake this line
    // exists to prevent, said in the other direction.
    assert!(
        !said.contains("`second` wrote"),
        "the current model's own turns are named as another's: {said}"
    );
}

/// With no compactor, the report says who refuses a context over the limit: this session, by
/// default, and the provider only where the session sends such requests.
#[tokio::test]
async fn no_compactor_says_who_refuses_an_oversized_request() {
    for (refuse, expected) in [
        (true, "this session refuses to send"),
        (false, "the provider refuses"),
    ] {
        let kernel = Kernel::new(Config {
            refuse_oversized_requests: refuse,
            ..Config::default()
        });
        let provider = Arc::new(ScriptedProvider::new(one_turn(vec![call(
            "c1",
            "setup",
            json!({ "action": "policy" }),
        )])));
        kernel.set_provider(provider);
        kernel.set_compactor(None);
        let policy = Arc::new(Careful::new());
        policy.set(&Subject::parse("setup"), Verdict::Allow);
        kernel.set_policy(policy.clone());
        let _anchor = introspect::install(
            &kernel,
            policy.clone(),
            Limits::default(),
            Default::default(),
        );

        kernel.push(ContextItem::user("how is the context kept?"));
        kernel.turn().await.expect("the turn failed");

        let said = answered(&kernel);
        assert!(said.contains("there is no compactor"), "{said}");
        assert!(said.contains(expected), "{refuse}: {said}");
    }
}

/// Where nobody is here to answer, the report says an undecided call is refused rather than asked.
///
/// note: a headless run answers every question `deny` by default. The report told the model that
/// `ask` was not a refusal and that somebody would be asked, so a model waited on an answer that
/// was never coming.
#[tokio::test]
async fn a_run_nobody_answers_says_ask_is_refused() {
    let kernel = Kernel::new(Config::default());
    let provider = Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )])));
    kernel.set_provider(provider);
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    policy.set(&Subject::parse("fs"), Verdict::Ask);
    policy.unanswered(Some(Verdict::Deny));
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy.clone(),
        Limits::default(),
        Default::default(),
    );

    kernel.push(ContextItem::user("what may you do?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("`ask` is refused in this run"), "{said}");
    assert!(!said.contains("somebody is asked"), "{said}");
    assert!(!said.contains("stop and ask"), "{said}");
    assert!(
        said.contains("anything done in them will be refused, since nobody is here to answer"),
        "{said}"
    );
}

/// An undecided domain is not the last word, and an undecided server is; the report says which.
///
/// note: one sentence used to cover both - "will stop and ask, whatever the rows above say" -
/// which is true of a server and false of a domain. `Careful::stance` reads the exact stance in
/// front of the domain's, so `fs` undecided beside `fs:read` allowed is a read that does not stop,
/// and the table said it did. A model that believes it will be stopped does not try.
#[tokio::test]
async fn an_undecided_domain_says_that_a_row_above_it_can_answer_for_one_operation() {
    let kernel = Kernel::new(Config::default());
    let provider = Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )])));
    kernel.set_provider(provider);
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    // somebody has looked at `fs` and left it, and answered for one operation in it
    policy.set(&Subject::parse("fs"), Verdict::Ask);
    policy.set(&Subject::parse("fs:read"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy.clone(),
        Limits::default(),
        Default::default(),
    );

    kernel.push(ContextItem::user("what may you do?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(
        said.contains(
            "anything done in them will stop and ask unless a row above names that operation"
        ),
        "an undecided domain is answerable by an exact rule: {said}"
    );
    assert!(
        !said.contains("whatever the rows above say"),
        "which is what the old sentence claimed for it: {said}"
    );
    // and the policy agrees with the sentence
    assert_eq!(
        policy.stance(&Subject::parse("fs:read")),
        Verdict::Allow,
        "the report and the policy disagree about the same call"
    );
}

/// The verdicts come from the policy's own table, and say which policy that is.
#[tokio::test]
async fn setup_permissions_says_what_will_be_refused_before_it_is_asked() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]));
    kernel.push(ContextItem::user("what may you do?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    // the policy actually consulted, named, beside the table being reported
    assert!(said.contains("Careful"), "{said}");
    // the four this session answered for, and the word for a thing nobody has decided
    assert!(said.contains("context") && said.contains("allow"), "{said}");
    assert!(
        said.contains("`ask` is nobody having decided yet, not a refusal"),
        "the difference a model has to be able to act on: {said}"
    );
    // a path rule is in the same answer, because it binds the same calls
    assert!(said.contains(".env"), "{said}");
    // and asking is not deciding: reporting the policy must not have changed it
    assert!(kernel.pending_permissions().is_empty(), "{said}");
}

/// What will happen to the context without anybody asking for it, named so it can be looked up.
#[tokio::test]
async fn setup_policy_names_the_seams_that_rewrite_a_context_on_their_own() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "policy" }),
    )]));
    kernel.set_compactor(Some(Arc::new(kamchatka::tools::Shedder {
        threshold: 0.8,
        target: 0.6,
    })));
    kernel.push(ContextItem::user("what will be done to me?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("the projector is"), "{said}");
    assert!(said.contains("Shedder"), "the compactor by name: {said}");
    assert!(
        said.contains("cannot take anything pinned"),
        "and the promise the kernel keeps against it: {said}"
    );
    assert!(
        said.contains("one at a time, in the order you asked"),
        "{said}"
    );
}

/// A seam that is generic is named as the type it is, not as the type inside it.
///
/// note: `short` took the last `::` segment of the whole string, so the counter this program
/// ships - `Calibrating<BytesPerToken>` - came out as `BytesPerToken>`: the wrong type, the outer
/// one silently dropped, and a stray bracket as the only sign anything had gone wrong. It was on
/// the trace pane before it was here. A seam names itself so that somebody can look it up, and a
/// name that is not the type's cannot be looked up.
#[tokio::test]
async fn a_generic_seam_is_named_as_itself() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "policy" }),
    )]));
    kernel.push(ContextItem::user("what is plugged in?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("Calibrating<BytesPerToken>"), "{said}");
    assert!(
        !said.contains("BytesPerToken>,"),
        "the outer type is not dropped: {said}"
    );
    // and the module paths are off, because this is read by something paying for every token
    assert!(!said.contains("nachalnik::"), "{said}");
}

/// The undecided path rules are counted rather than listed, the way the permissions tab does it.
#[tokio::test]
async fn setup_permissions_counts_the_rules_nobody_has_thought_about() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]));
    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    // every one a fresh policy ships with, since nobody has answered for any
    let shipped = Careful::new().paths().len();
    assert!(
        said.contains(&format!("\n{shipped} path rule(s) are undecided")),
        "a count, not eleven rows of the same verdict: {said}"
    );
    // still named, because an answer standing silently for eleven rules would be its own kind of
    // dishonest - it is the row per rule that is not worth the tokens, not the fact of them
    assert!(said.contains(".env*"), "{said}");
    // and nothing else is in the decided half yet, because a path rule nobody has answered for is
    // a question. All eleven ship as `ask`, so the section that lists the decided ones has no rows
    // and must not print its heading over an empty table.
    assert!(
        !said.contains("rules about paths, which bind the tools handed one"),
        "a heading over no rows reads as a section nobody has looked at: {said}"
    );
}

/// A path rule somebody has answered for is listed, because that is the one worth listing.
#[tokio::test]
async fn setup_permissions_lists_a_path_rule_somebody_has_decided() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    policy.set(&Subject::Path("build/".to_owned()), Verdict::Allow);
    policy.set(&Subject::Path(".env*".to_owned()), Verdict::Deny);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(
        said.contains("rules about paths, which bind the tools handed one"),
        "two rules have been decided and the section is where they belong: {said}"
    );
    // and the decided half is still split from the questions: a row each for somebody who decided,
    // a count for the ten nobody has
    let section = said
        .split("rules about paths, which bind the tools handed one")
        .nth(1)
        .expect("the section is there");
    assert!(section.contains("build/"), "the one allowed: {said}");
    assert!(
        section.contains("allow"),
        "with the verdict beside it: {said}"
    );
    assert!(section.contains(".env*"), "and the one refused: {said}");
    assert!(section.contains("deny"), "with its verdict: {said}");
    // the eleven that ship as questions are counted rather than listed, as they were before
    assert!(section.contains("path rule(s) are undecided"), "{said}");
}

/// An undecided server is the last word, and the report says so where the verdict goes.
///
/// note: the other half of `an_undecided_domain_says_that_a_row_above_it_can_answer_for_one_operation`.
/// A server is consulted *beside* the rows above rather than under them, so every one of its tools
/// stops and asks whatever its own rows say - which is the opposite of a domain, where an exact
/// rule in front answers for one operation.
#[tokio::test]
async fn setup_permissions_says_an_undecided_server_stops_a_call_whatever_its_rows_say() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    // a server nobody has answered for, whose one tool's own row says allowed
    let declared = nachalnik::Capability::of(nachalnik::Domain::Other("mcp".into()), "call");
    kernel.add_tool(Arc::new(
        nachalnik::test::ConstTool::new("py__spew", "did it").with_capabilities([declared.clone()]),
    ));
    policy.came_from("py__spew", "py");
    policy.set(&Subject::Capability(declared.clone()), Verdict::Allow);
    policy.set(&Subject::Server("py".to_owned()), Verdict::Ask);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy.clone(),
        Limits::default(),
        Default::default(),
    );

    kernel.push(ContextItem::user("what may you do?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(
        said.contains("server rule(s) are undecided"),
        "the server has nobody's answer and every one of its tools is a question: {said}"
    );
    assert!(said.contains("server py"), "and it is named: {said}");
    // and it says the half that is true of a server and not of a domain: the rows beside it do
    // not answer for it
    assert!(
        said.contains("consulted beside the rows above"),
        "an undecided server is not answered by a row naming its operation: {said}"
    );
    // the policy agrees with the sentence: the tool's own row allows it, and a call of it is
    // still a question, because the server has not been answered for
    let asked = nachalnik::ToolCall::new("c9", "py__spew", json!({}));
    let request = nachalnik::PermissionRequest {
        id: nachalnik::PermissionId(9),
        call: asked.id.clone(),
        tool: "py__spew".to_owned(),
        capabilities: vec![declared],
        args: asked.args.clone(),
    };
    assert_eq!(
        policy.verdict(&request),
        Verdict::Ask,
        "the report and the policy disagree about the same tool"
    );
}

/// Every row is one operation in one domain, and the tools it decides for are named beside it.
///
/// note: the table used to have a row per *capability*, and seven of the ten tools declared one
/// named after themselves - `read` the capability, declared by `read` the tool. The column that
/// was meant to say what a rule covers read as a tautology on those rows and said something only
/// on the one where two tools shared a capability. An operation is what a tool actually does, so
/// the column says something on every row.
#[tokio::test]
async fn setup_permissions_lists_one_row_per_operation() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]));
    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    // two tools act on one object, and the rows say so rather than naming the tools
    assert!(said.contains("context:read"), "{said}");
    assert!(said.contains("context:revise"), "{said}");
    // and each names the actions it decides for, which is what a model plans a call by
    let changing = said
        .lines()
        .find(|line| line.starts_with("context:state"))
        .expect("a row for state changes");
    assert!(
        changing.contains("context: elide, exclude, reset_state, undo"),
        "{changing}"
    );
    // and an action under several rows is said to need all of them: a model read the row above as
    // allowing `undo` while a refused `context:revise` refused it
    assert!(
        said.contains(
            "`context`'s `undo` needs all of `context:note`, `context:pin`, \
             `context:revise`, `context:revise_reasoning` and `context:state`, so the strictest \
             of those applies"
        ),
        "{said}"
    );
    assert!(
        !said.contains("nothing here is judged by it"),
        "every operation here decides for something: {said}"
    );
    // and every row is an operation rather than a tool's own name, which is what the old table
    // had on seven of its ten rows
    let rows: Vec<&str> = said
        .lines()
        .skip_while(|line| !line.starts_with("capability"))
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .collect();
    // and there are rows, or the loop below checks nothing: a table whose heading moved is empty
    assert!(!rows.is_empty(), "no table of operations: {said}");
    for row in rows {
        let subject = row.split_whitespace().next().expect("a row names one");
        assert!(
            subject.contains(':'),
            "`{subject}` is a tool's name, not an operation: {said}"
        );
    }
}

/// A rule about a whole domain gets a section of its own, because it is not a row in a table of
/// operations: nothing declares `context`, and it governs every row that starts with it.
#[tokio::test]
async fn setup_permissions_puts_a_domain_rule_in_a_section_of_its_own() {
    let kernel = Kernel::new(Config::default());
    let provider = Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )])));
    kernel.set_provider(provider);
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    policy.set(&Subject::parse("context"), Verdict::Deny);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(said.contains("every operation in it"), "{said}");
    assert!(
        said.contains("context") && said.contains("deny"),
        "the rule and what it answers: {said}"
    );
    // note: a domain is a set of operations and a server is a set of tools, which is what the
    // third column of that section says; the heading used to call both of them "rules about
    // single actions, which bind the tool they name", which is true of neither
    assert!(
        !said.contains("single action"),
        "the section is not about single actions: {said}"
    );
}

/// A rule the network gate consults names the tool it governs, even though no tool declares it.
///
/// note: the one row in this table that no registered tool declares. `net:reach` is not something
/// a tool asks for - a model that wants the network writes `curl` - so the table, which is filled
/// from what the tools declare, printed `net:reach  deny  nothing here is judged by it` beside a
/// verdict that had just refused one of the model's commands, while the same session's own
/// `/permissions` said `shell, when the command reaches for it`. A model reading it has no way to work
/// out that it may not reach the network, which is the whole question the tool's own description
/// says it answers.
///
/// note: seeded only where somebody has written the rule, which is the table's own rule for a row
/// - a capability nothing declares and nobody has an opinion about is not information, and a
/// session that never mentions the network gets no row for it.
#[tokio::test]
async fn setup_permissions_names_the_shell_for_the_rule_the_network_gate_consults() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    // a shell, which is the tool the gate asks about, and a rule somebody has written about it
    kernel.add_tool(Arc::new(
        nachalnik::test::ConstTool::new("shell", "did it")
            .with_capabilities([nachalnik::Capability::exec("run")]),
    ));
    policy.set(&Subject::parse("net:reach"), Verdict::Deny);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    let row = said
        .lines()
        .find(|line| line.starts_with("net:reach"))
        .unwrap_or_else(|| panic!("the row is there: {said}"));
    assert!(row.contains("shell"), "{row}");
    assert!(
        row.contains("when the command reaches for it"),
        "and says what makes it that time, the way the operator's own view does: {row}"
    );
    assert!(
        !row.contains("nothing here is judged by it"),
        "a rule that is refusing the model's commands cannot be reported as deciding for \
         nothing: {row}"
    );
    // and nothing but the shell. The gate asks about a command, so it is a tool that runs one
    // that this rule governs; the four introspection tools are on offer here and run nothing, and
    // a row naming them says a rule is in force over calls it is never consulted about - which is
    // the same error `mcp:call` is not credited with, in the other direction.
    let named = row
        .split("when the command reaches for it")
        .next()
        .expect("the clause is there");
    assert!(
        !named.contains("setup") && !named.contains("context") && !named.contains("fork"),
        "only a tool that runs a command is judged by the network gate: {row}"
    );
}

/// The kernel's own ceiling is reported only for a tool it is what actually cuts.
///
/// note: it is said about "a tool with no row of its own - one from a server", so it is only true
/// of a tool that has neither. A session offering nothing but the introspection tools has a row
/// for every subject they declare, and a sentence about a ceiling that governs none of them
/// invites a model to ask for less than the answer it is reading.
#[tokio::test]
async fn setup_tools_reports_the_kernel_ceiling_only_where_it_is_what_cuts() {
    let kernel = Kernel::new(Config {
        default_tool_output_limit: Some(32_000),
        ..Config::default()
    });
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "tools" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what are you offered?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    // the ceiling is configured, so the sentence is reachable - this is not passing because the
    // answer is silent
    assert!(said.contains("32,000"), "the ceiling is in force: {said}");
    assert!(
        !said.contains("no row of its own"),
        "every tool here has a row of its own, so nothing is cut at the kernel's ceiling: {said}"
    );
}

/// `mcp:call` names no tool that came from a server this program spawned, because it does not
/// decide for one.
///
/// note: live, on a session run `--auto-allow mcp --mcp big=...`. The answer read
/// `mcp:call allow big__add, big__spew` and the very next call to `big__spew` was refused:
/// `Careful::judges` takes `mcp:call` back out for a tool whose server it knows and puts the
/// server's own name in its place, so that `--auto-allow-servers` is one flag rather than two. The
/// table was filled from what the tools *declare*, which is the list before that swap - so it named
/// a rule as being in force over two tools it is never consulted about, in the one answer a model
/// has for checking what it may do.
#[tokio::test]
async fn setup_permissions_does_not_credit_mcp_with_a_server_s_tools() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "permissions" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy.clone(),
        Limits::default(),
        Default::default(),
    );

    let unvouched = nachalnik::Capability::of(nachalnik::Domain::Other("mcp".to_owned()), "call");
    for id in ["big__spew", "loose"] {
        kernel.add_tool(Arc::new(
            nachalnik::test::ConstTool::new(id, "did it").with_capabilities([unvouched.clone()]),
        ));
    }
    policy.came_from("big__spew", "big");

    kernel.push(ContextItem::user("what may you touch?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    let row = said
        .lines()
        .find(|line| line.starts_with("mcp:call"))
        .unwrap_or_else(|| panic!("the row is there: {said}"));
    assert!(
        !row.contains("big__spew"),
        "the server answers for that one: {row}"
    );
    assert!(row.contains("loose"), "and this one it decides: {row}");
}

/// A call of the model's that is waiting on somebody is named, so it can go and do something else.
///
/// note: shown on purpose. An agent that can see it is blocked on an answer is an agent that can
/// decide to do something else with the turn; where the call is not named the model has a turn in
/// which nothing is happening and no way of finding out why.
///
/// note: asked by hand once the turn has stopped in `Deciding`, because there is no other way to
/// get at it: the kernel holds the whole batch, so a `setup` call made alongside the undecided one
/// waits behind it exactly as the model does. What the model reads is the tool result either way.
#[tokio::test]
async fn setup_permissions_names_the_calls_waiting_on_an_answer() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(vec![
        ModelResponse::tool_calls(vec![call("c1", "danger", json!({ "where": "one" }))]),
        ModelResponse::text("done"),
    ])));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );
    // a call nobody has answered for, and which therefore leaves the turn in `Deciding`
    kernel.add_tool(Arc::new(
        nachalnik::test::ConstTool::new("danger", "did it")
            .with_capabilities([nachalnik::Capability::exec("run")]),
    ));

    kernel.push(ContextItem::user("do something rash"));
    kernel.turn().await.expect("the turn failed");

    // the question is still standing, or there is nothing here for the answer to have said
    assert_eq!(
        kernel.pending_permissions().len(),
        1,
        "the call nobody decided about is waiting"
    );

    let asked = call("c2", "setup", json!({ "action": "permissions" }));
    let out = nachalnik::Tool::invoke(
        &*kernel.tool("setup").expect("it is installed"),
        &asked,
        nachalnik::OutputSink::disconnected(),
    )
    .await
    .expect("the call ran");
    let said = out.content.to_text().into_owned();
    assert!(
        said.contains("waiting on somebody to answer"),
        "an agent blocked on a person has to be able to see it: {said}"
    );
    assert!(
        said.contains("danger"),
        "and which call it is, which is what lets it give up on that one and ask for something \
         else: {said}"
    );
}

/// Every tool on the list says what it is, in the first sentence of its own description.
///
/// note: the whole sentence, however long, rather than cut to fit the column. A clipped
/// description is a tool result that looks like the answer and is not one - a model has no way to
/// tell a description that ends there from one that was clipped, and nothing on the line says which
/// it is, so the list goes on naming tools whose only description of what they are is blank.
#[tokio::test]
async fn setup_tools_says_what_each_tool_is() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(ScriptedProvider::new(one_turn(vec![call(
        "c1",
        "setup",
        json!({ "action": "tools" }),
    )]))));
    let policy = Arc::new(Careful::new());
    policy.set(&Subject::parse("setup"), Verdict::Allow);
    kernel.set_policy(policy.clone());
    let _anchor = introspect::install(
        &kernel,
        policy,
        Limits::default(),
        kamchatka::tools::Layout::Wrapped,
    );

    kernel.push(ContextItem::user("what are you offered?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    // the description of `context` is on this list, and its first sentence is what says it is the
    // model's own context
    assert!(
        said.contains("your own context: what is in it, what it costs"),
        "the whole first sentence, not a clipped one and not a blank: {said}"
    );
    // and so is every other tool's, each whole
    let specs = kernel.tool_specs();
    assert!(specs.len() > 1, "{specs:?}");
    for spec in specs {
        let first = spec
            .description
            .split_once(". ")
            .map_or(spec.description.as_str(), |(head, _)| head);
        assert!(!first.is_empty(), "`{}` has no description", spec.id);
        assert!(
            said.contains(first),
            "`{}`'s first sentence is not on the list whole: {first}\n{said}",
            spec.id
        );
    }
}

/// Arguments that do not parse are answered with the advice `setup` gives about them, which says
/// how to write what the model meant.
///
/// note: the kernel answers an unparsed call itself and asks the tool only for the advice beside
/// the error, so this is `setup`'s `unparsed` as a model sees it. The fault here is a raw line
/// break inside a string, which the advice names as the thing to write as `\n`.
#[tokio::test]
async fn setup_says_how_to_write_arguments_that_did_not_parse() {
    let (kernel, _provider, _anchor) = agent(one_turn(vec![nachalnik::ToolCall::unparsed(
        "c1",
        "setup",
        "{\"call\": {\"action\": \"model\", \"note\": \"a\nb\"}}",
    )]));
    kernel.push(ContextItem::user("who are you?"));
    kernel.turn().await.expect("the turn failed");

    let said = answered(&kernel);
    assert!(
        said.starts_with("the arguments of this call to `setup` (`c1`) are not a JSON object"),
        "it is answered as arguments that are not JSON: {said}"
    );
    assert!(
        said.ends_with(
            "Send the call again with its arguments as one JSON object. Write it with a line \
             break inside a string written as `\\n`."
        ),
        "the advice is the last thing the model reads, and it is exactly what `setup` gave: {said}"
    );
}
