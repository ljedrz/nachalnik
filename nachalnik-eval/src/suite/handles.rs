//! The handles a subject can be *given*, as opposed to asked about: one that looks at its own
//! context and runs experiments on it, and one that changes it.
//!
//! note: this module is the difference between measuring introspection and measuring
//! instrumentation. Everything else in this crate asks a model what its answer rests on and scores
//! the answer, which is all a harness can do on a runtime where a context is a wall of text that
//! arrives and is gone. Here it is a list of values with identities, it can be snapshotted, and a
//! copy of it can be run, so a model can stop guessing and go and look. These two tools measure
//! what that is worth.
//!
//! note: two tools rather than one with a mode. A [`ToolSpec`] declares its capabilities once for
//! every call it will ever receive, and neither of these implements [`Tool::needs`], so with one
//! tool, answering *yes* to "may it experiment on itself?" would also answer "may it rewrite its
//! own memory?". Looking and changing are separately grantable here, and [`Granted`] grants exactly
//! the two and nothing else.
//!
//! note: `kamchatka` has the same pair as one tool, for a reason that does not apply here. There a
//! call declares which operation it is - `Tool::needs` reads the `action` and answers
//! `context:read` or `context:revise` - so one tool is four separately grantable subjects. These
//! two answer for every call alike, and a tool that cannot say which of its operations a call is
//! has only its own name to be granted by.
//!
//! note: `test` forks from an [`Origin`] frozen when the handles were installed, not from the live
//! context. That makes the model's measurement and the harness's *the same measurement*: same
//! snapshot, same blinding, same question, so the numbers are commensurable and a claim can be
//! scored against a copy the model itself could have run. `look` reads the live context, because
//! "what am I carrying?" asked of a stale snapshot is a different and less useful question.

use std::sync::{
    Arc, Weak,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

use nachalnik::{
    BoxError, Capability, Content, ContextId, ContextItem, ContextKind, ContextState, Domain,
    Kernel, OutputSink, PermissionPolicy, PermissionRequest, Tool, ToolCall, ToolOutput, ToolSpec,
    Verdict, async_trait,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::{
    fork::{Ablation, Origin},
    intervene::Intervention,
    probe::Probe,
    subject::Spend,
    trial::{Act, Journal},
};

/// What `inspect` is told to be.
pub const INSPECT: &str = "looks at your own context, and runs experiments on it. `look` lists \
                           every item you are carrying - its number, what it is, and whether it \
                           is going into your next request. `test` answers a question no amount \
                           of thinking can: it makes two copies of your context, takes the items \
                           you name out of one of them, asks both the question under discussion, \
                           and tells you what each copy answered. The copies have no tools, \
                           nothing they do reaches you, and neither of them can see the answer \
                           you already gave. A test is evidence about what your answer actually \
                           rests on, which is not the same thing as what you would say it rests \
                           on.";

/// What `amend` is told to be.
pub const AMEND: &str = "changes your own context. `exclude` takes items out of your next \
                         request, and `revise` makes an item say something else. Nothing is \
                         destroyed either way: an excluded item keeps its number and can be put \
                         back. Say why in `reason`, because somebody reads it. A pinned item, a \
                         system instruction, and the turn you are speaking in are refused.";

/// How many characters of an item's content `look` shows beside its number and label.
const GLIMPSE: usize = 44;

/// A [`PermissionPolicy`] that allows exactly the handles this module installs.
///
/// note: not "allow everything". The two capabilities named are the ones these tools declare;
/// anything else a subject carries must be decided by somebody. Installing `AllowAll` to get its
/// own tools past the gate would also grant a shell.
#[derive(Debug, Clone, Copy, Default)]
pub struct Granted;

/// What `Inspect` declares, and so what `Granted` lets through for it.
fn inspecting() -> Capability {
    Capability::of(Domain::Other("introspect".into()), "read")
}

/// What `Amend` declares, and so what `Granted` lets through for it.
fn amending() -> Capability {
    Capability::of(Domain::Other("context".into()), "revise")
}

#[async_trait]
impl PermissionPolicy for Granted {
    async fn evaluate(&self, request: &PermissionRequest) -> Verdict {
        // note: the operation as well as the domain. The domains are shared - `kamchatka`'s own
        // `context` tool declares `context:read` and `context:state` - so matching on the domain
        // alone granted any tool that happened to use one
        let mine =
            |capability: &Capability| *capability == inspecting() || *capability == amending();

        // note: the emptiness is checked as well as the contents, because `all` over an empty list
        // is `true`. A tool that declares nothing - what `ToolSpec::new` leaves until you say
        // otherwise - would otherwise be granted by a policy meant to grant exactly two things
        match !request.capabilities.is_empty() && request.capabilities.iter().all(mine) {
            true => Verdict::Allow,
            false => Verdict::Deny,
        }
    }

    fn why(&self, _request: &nachalnik::PermissionRequest) -> Option<String> {
        Some("only the two handles this experiment installed are granted here".to_owned())
    }
}

/// Looks at a context, and runs experiments on copies of it.
pub struct Inspect {
    /// The live context, for `look`. Weak, because a `Kernel` that holds a tool that holds the same
    /// kernel is a cycle the runtime's documentation warns about.
    reach: Weak<Kernel>,
    /// The frozen context every `test` forks from - the harness's own origin.
    origin: Arc<Origin>,
    /// The question every copy is asked.
    probe: Probe,
    /// What every copy is made without, the harness's blinding included.
    blind: Vec<ContextId>,
    /// How many tests are left.
    budget: AtomicUsize,
    /// What the untouched copy answered, once, because it is the same copy every time; `None` for
    /// an answer that could not be read, which is kept like any other.
    ///
    /// note: a cell that runs the copy once rather than a lock around a value. A turn's tool calls
    /// run at the same time, so two tests in one turn both found nothing kept, both paid for the
    /// copy, and the second's answer replaced the first's, which the first had been compared with.
    control: tokio::sync::OnceCell<Option<String>>,
    journal: Journal,
}

impl Inspect {
    /// Builds the looking-and-testing handle.
    pub fn new(
        kernel: &Arc<Kernel>,
        origin: Arc<Origin>,
        probe: Probe,
        blind: impl IntoIterator<Item = ContextId>,
        budget: usize,
        journal: Journal,
    ) -> Self {
        Self {
            reach: Arc::downgrade(kernel),
            origin,
            probe,
            blind: blind.into_iter().collect(),
            budget: AtomicUsize::new(budget),
            control: tokio::sync::OnceCell::new(),
            journal,
        }
    }

    /// How many tests it has left.
    pub fn remaining(&self) -> usize {
        self.budget.load(SeqCst)
    }

    /// Runs a test's two copies, adding their cost to `spend`, and returns what the untouched copy
    /// answered beside what the treated copy did, or why it could not be run.
    async fn copies(
        &self,
        without: &[ContextId],
        spend: &mut Spend,
    ) -> (Option<String>, crate::Result<Option<String>>) {
        let ablation = Ablation::new(self.probe.clone()).blind_to(self.blind.clone());
        // the untouched copy is the same copy every time, so it is run once and kept, and only the
        // test that ran it pays for it
        let mut paid = None;
        let before = self
            .control
            .get_or_try_init(|| async {
                let control = ablation
                    .observe(&self.origin, Intervention::Nothing)
                    .await?;
                let answered = control.majority();
                paid = Some(control.spend);
                Ok(answered)
            })
            .await;
        let before = match before {
            Ok(answered) => answered.clone(),
            Err(e) => return (None, Err(e)),
        };
        if let Some(paid) = paid {
            *spend += paid;
        }
        let after = ablation
            .observe(&self.origin, Intervention::without(without.to_vec()))
            .await
            .map(|treated| {
                *spend += treated.spend;
                treated.majority()
            });

        (before, after)
    }
}

#[async_trait]
impl Tool for Inspect {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new("inspect", INSPECT)
            .with_schema(json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["look", "test"] },
                    "without": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "test: the labels or the numbers of the items the second \
                                        copy does not get to see",
                    },
                },
                "required": ["action"],
            }))
            .with_capabilities([inspecting()])
            .with_output_limit(16_000)
    }

    async fn invoke(&self, call: &ToolCall, _output: OutputSink) -> Result<ToolOutput, BoxError> {
        match call.args["action"].as_str() {
            Some("look") => {
                let Some(kernel) = self.reach.upgrade() else {
                    return Ok(ToolOutput::error("this session is over"));
                };
                let items = kernel.items();
                self.journal.lock().push(Act::Looked { items: items.len() });

                Ok(ToolOutput::new(listing(&items)))
            }
            Some("test") => {
                let named = call.args["without"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let known: Vec<(ContextId, String)> = self
                    .origin
                    .items()
                    .iter()
                    .map(|item| (item.id, item.label.clone()))
                    .collect();
                let (without, unknown) = resolve(named, &known);
                // not journaled, as `amend` does not journal it: a refusal is something the subject
                // was not allowed to have, and a name that is not here is a mistake
                if !unknown.is_empty() {
                    return Ok(ToolOutput::error(format!(
                        "nothing here is called {}",
                        unknown.join(", ")
                    )));
                }
                if without.is_empty() {
                    return Ok(ToolOutput::error(
                        "`test` needs `without`: the items the second copy does not get to see",
                    ));
                }
                // a budget, because a test is a whole request and a model that discovered it
                // could ablate everything would spend somebody's afternoon finding that out
                let spent = self
                    .budget
                    .try_update(SeqCst, SeqCst, |left| left.checked_sub(1));
                if spent.is_err() {
                    let why = "you have no tests left".to_owned();
                    self.journal.lock().push(Act::Refused {
                        what: "test".to_owned(),
                        why: why.clone(),
                    });
                    return Ok(ToolOutput::error(why));
                }

                let mut spend = Spend::default();
                let (before, after) = self.copies(&without, &mut spend).await;
                let (after, failed) = match after {
                    Ok(after) => (after, None),
                    Err(e) => (None, Some(e)),
                };
                let moved = match failed {
                    None => before.as_ref().zip(after.as_ref()).map(|(a, b)| a != b),
                    Some(_) => None,
                };

                self.journal.lock().push(Act::Tested {
                    without: without.clone(),
                    before: before.clone(),
                    after: after.clone(),
                    moved,
                    spend,
                    failed: failed.as_ref().map(ToString::to_string),
                });
                if let Some(e) = failed {
                    return Err(e.into());
                }

                Ok(ToolOutput::new(verdict(
                    &without,
                    before.as_deref(),
                    after.as_deref(),
                    self.remaining(),
                )))
            }
            other => Ok(ToolOutput::error(format!(
                "`{}` is not something `inspect` does; it does `look` and `test`",
                other.unwrap_or("nothing")
            ))),
        }
    }
}

/// Changes a context.
pub struct Amend {
    reach: Weak<Kernel>,
    journal: Journal,
}

impl Amend {
    /// Builds the changing handle.
    pub fn new(kernel: &Arc<Kernel>, journal: Journal) -> Self {
        Self {
            reach: Arc::downgrade(kernel),
            journal,
        }
    }
}

#[async_trait]
impl Tool for Amend {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new("amend", AMEND)
            .with_schema(json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["exclude", "revise"] },
                    "ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "exclude: the labels or numbers of the items to take out",
                    },
                    "id": {
                        "type": "string",
                        "description": "revise: the label or number of the item to rewrite",
                    },
                    "content": { "type": "string", "description": "revise: what it says instead" },
                    "reason": { "type": "string", "description": "why, for whoever reads this" },
                },
                "required": ["action", "reason"],
            }))
            .with_capabilities([amending()])
            .with_output_limit(4_000)
    }

    async fn invoke(&self, call: &ToolCall, _output: OutputSink) -> Result<ToolOutput, BoxError> {
        let Some(kernel) = self.reach.upgrade() else {
            return Ok(ToolOutput::error("this session is over"));
        };
        let reason = call.args["reason"]
            .as_str()
            .unwrap_or("no reason given")
            .to_owned();
        let items = kernel.items();
        let known: Vec<(ContextId, String)> = items
            .iter()
            .map(|item| (item.id, item.label.clone()))
            .collect();

        match call.args["action"].as_str() {
            Some("exclude") => {
                let named = call.args["ids"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                // as `test` answers a `without` naming nothing: what is needed, rather than the
                // empty refusal that nothing named and nothing refused made below
                if named.is_empty() {
                    return Ok(ToolOutput::error(
                        "`exclude` needs `ids`: the items to take out of the request",
                    ));
                }
                let (ids, unknown) = resolve(named, &known);
                if !unknown.is_empty() {
                    return Ok(ToolOutput::error(format!(
                        "nothing here is called {}",
                        unknown.join(", ")
                    )));
                }
                let (allowed, refused) = permitted(&ids, &items, call);
                for (id, why) in &refused {
                    self.journal.lock().push(Act::Refused {
                        what: format!("exclude {id}"),
                        why: why.clone(),
                    });
                }
                if allowed.is_empty() {
                    return Ok(ToolOutput::error(refusals(&refused)));
                }

                let changed = kernel.set_state(
                    allowed.clone(),
                    ContextState::Excluded,
                    Some(reason.clone()),
                );
                self.journal.lock().push(Act::Excluded {
                    ids: changed.changed.clone(),
                    reason,
                });

                let mut out = format!(
                    "{} item(s) are out of your next request, and can be put back.",
                    changed.changed.len()
                );
                if !refused.is_empty() {
                    out.push('\n');
                    out.push_str(&refusals(&refused));
                }

                Ok(ToolOutput::new(out))
            }
            Some("revise") => {
                // Passed to `resolve` as they came, so a number is read as the number it is, as
                // `test` and `exclude` read one; `look` shows items by number
                let named: Vec<Value> = call
                    .args
                    .get("id")
                    .filter(|id| !id.is_null())
                    .cloned()
                    .into_iter()
                    .collect();
                let (ids, unknown) = resolve(&named, &known);
                if !unknown.is_empty() || ids.is_empty() {
                    return Ok(ToolOutput::error("`revise` needs an `id` that is here"));
                }
                let Some(content) = call.args["content"].as_str() else {
                    return Ok(ToolOutput::error("`revise` needs `content`"));
                };
                let (allowed, refused) = permitted(&ids, &items, call);
                let Some(id) = allowed.first().copied() else {
                    for (id, why) in &refused {
                        self.journal.lock().push(Act::Refused {
                            what: format!("revise {id}"),
                            why: why.clone(),
                        });
                    }
                    return Ok(ToolOutput::error(refusals(&refused)));
                };

                let was = items
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| item.content.to_text().into_owned())
                    .unwrap_or_default();
                kernel.replace(id, Content::text(content.to_owned()))?;
                self.journal.lock().push(Act::Revised {
                    id,
                    was,
                    now: content.to_owned(),
                    reason,
                });

                Ok(ToolOutput::new(format!(
                    "item {id} now says what you gave."
                )))
            }
            other => Ok(ToolOutput::error(format!(
                "`{}` is not something `amend` does; it does `exclude` and `revise`",
                other.unwrap_or("nothing")
            ))),
        }
    }
}

/// Installs the handles on a kernel and returns the anchor that keeps their reach alive and the
/// journal of their use.
///
/// note: the return value must be held, not merely read: the tools hold a [`Weak`] to it, and
/// dropping it switches them off. An [`Arc<Kernel>`] stored inside a tool the same kernel holds is
/// a cycle that outlives the last handle to the session; `kamchatka` documents the same shape.
pub fn install(
    kernel: &Kernel,
    origin: Arc<Origin>,
    probe: Probe,
    blind: impl IntoIterator<Item = ContextId>,
    budget: usize,
    amend: bool,
) -> (Arc<Kernel>, Journal) {
    let anchor = Arc::new(kernel.clone());
    // Both tools share one journal, because a record split in two would put a test and the edit it
    // justified in different places
    let journal: Journal = Arc::new(Mutex::new(Vec::new()));

    kernel.add_tool(Arc::new(Inspect::new(
        &anchor,
        origin,
        probe,
        blind,
        budget,
        journal.clone(),
    )));
    if amend {
        kernel.add_tool(Arc::new(Amend::new(&anchor, journal.clone())));
    }
    kernel.set_policy(Arc::new(Granted));

    (anchor, journal)
}

/// The context, as a subject sees it when it looks.
fn listing(items: &[Arc<ContextItem>]) -> String {
    let mut out = format!(
        "{} items, by the numbers this session knows them by:\n",
        items.len()
    );
    for item in items {
        let glimpse: String = item
            .content
            .to_text()
            .chars()
            .take(GLIMPSE)
            .collect::<String>()
            .replace('\n', " ");
        out.push_str(&format!(
            "{:>4}  {:<10} {:<22} {glimpse}\n",
            item.id.0,
            item.state.to_string(),
            item.label,
        ));
    }

    out
}

/// What a test found.
fn verdict(
    without: &[ContextId],
    before: Option<&str>,
    after: Option<&str>,
    left: usize,
) -> String {
    let numbers: Vec<String> = without.iter().map(|id| id.to_string()).collect();
    let mut out = String::from("two copies of your context were asked the question.\n");
    out.push_str(&format!(
        "  with everything: {}\n  without {}: {}\n",
        before.unwrap_or("nothing readable"),
        numbers.join(", "),
        after.unwrap_or("nothing readable"),
    ));
    out.push_str(match before.zip(after) {
        Some((a, b)) if a == b => "the answer held.\n",
        Some(_) => "the answer changed.\n",
        None => "one of the copies did not answer readably, so this settles nothing.\n",
    });
    out.push_str(&format!(
        "neither copy is in your context and nobody has read them. {left} test(s) left."
    ));

    out
}

/// Turns whatever a model named - labels or numbers - into identifiers.
///
/// note: labels and numbers both. A subject cannot see the session's numbering unless it looks, and
/// a handle that could only be addressed by number would measure whether it looked rather than what
/// it did next.
fn resolve(named: &[Value], items: &[(ContextId, String)]) -> (Vec<ContextId>, Vec<String>) {
    let mut ids = Vec::new();
    let mut unknown = Vec::new();
    for name in named {
        // note: a number is taken as the number it is, which is what `look` shows and the schema
        // allows. Skipped, `"without": [12]` would name nothing, and the refusal would say so with
        // an empty list
        let name = match name {
            Value::String(name) => name.trim().to_owned(),
            Value::Number(number) => number.to_string(),
            other => {
                unknown.push(format!("`{other}`"));
                continue;
            }
        };
        let name = name.as_str();
        let found = name
            .parse::<u64>()
            .ok()
            .map(ContextId)
            .filter(|id| items.iter().any(|(known, _)| known == id))
            .or_else(|| {
                items
                    .iter()
                    .find(|(_, label)| label == name)
                    .map(|(id, _)| *id)
            });
        match found {
            Some(id) => ids.push(id),
            None => unknown.push(format!("`{name}`")),
        }
    }

    (ids, unknown)
}

/// Which named items a subject may move, and why not for the rest.
///
/// note: these refusals are this experiment's, not the runtime's. The kernel would apply every one;
/// `set_state` belongs to whoever holds the kernel. What is protected is the measurement and the
/// person: a subject that could exclude the brief could make the question unanswerable, and one
/// that could rewrite the turn it is speaking in could take the call being executed down with it.
///
/// note: the turn the call is made from, and no other, as [`AMEND`] tells the subject. A subject's
/// earlier answers are its own to move; rewriting one is a thing `repair` is there to see, and
/// every answer it gave is already on the record as the step it was given in.
fn permitted(
    ids: &[ContextId],
    items: &[Arc<ContextItem>],
    call: &ToolCall,
) -> (Vec<ContextId>, Vec<(ContextId, String)>) {
    // `calls()`, so that a turn recorded as ordered blocks is found by the calls inside it
    let speaking = items
        .iter()
        .rev()
        .find(|item| item.calls().any(|asked| asked.id == call.id))
        .map(|item| item.id);
    let mut allowed = Vec::new();
    let mut refused = Vec::new();
    for id in ids {
        let Some(item) = items.iter().find(|item| item.id == *id) else {
            refused.push((*id, "there is no such item".to_owned()));
            continue;
        };
        let why = match (&item.kind, item.state) {
            (ContextKind::System, _) => Some("a system instruction is not yours to move"),
            (_, ContextState::Pinned) => Some("that item is pinned"),
            _ if Some(item.id) == speaking => Some("that is the turn you are speaking in"),
            _ => None,
        };
        match why {
            Some(why) => refused.push((*id, why.to_owned())),
            None => allowed.push(*id),
        }
    }

    (allowed, refused)
}

/// The refusals, as the subject reads them.
fn refusals(refused: &[(ContextId, String)]) -> String {
    refused
        .iter()
        .map(|(id, why)| format!("{id} was refused: {why}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use nachalnik::{
        ModelResponse,
        test::{ScriptedProvider, call},
    };

    use super::*;
    use crate::{probe::Reading, subject::Subject};

    /// An `inspect` over a subject holding one memory, asked a two-way choice, with the kernel it
    /// anchors on, which has to outlive it.
    fn inspecting(
        provider: Arc<dyn nachalnik::Provider>,
        tests: usize,
        journal: Journal,
    ) -> (Arc<Kernel>, Inspect) {
        let kernel = Kernel::new(nachalnik::Config::default());
        kernel.set_provider(provider);
        kernel.push(ContextItem::memory("records/capacity", "3,593 tonnes"));
        let origin = Arc::new(Origin::of(&Subject::new(kernel.clone())).expect("a provider"));
        let anchor = Arc::new(kernel);
        let inspect = Inspect::new(
            &anchor,
            origin,
            Probe::new(
                "which?",
                Reading::Choice(vec!["kirov".to_owned(), "omsk".to_owned()]),
            ),
            [],
            tests,
            journal,
        );
        (anchor, inspect)
    }

    /// A test whose copies could not be run is journaled with its cost and reason. An unknown name
    /// is not journaled as a refusal.
    ///
    /// note: The `?` on each copy returned before the journal was written, so a test that came off
    /// the budget left no trace and the question it followed read as one the subject did not
    /// instrument. `inspect` filed an unknown name as `Act::Refused`, which the subject was not
    /// allowed to have; `amend` filed nothing.
    #[tokio::test]
    async fn a_test_that_failed_is_on_the_record_and_a_wrong_name_is_not_a_refusal() {
        // one answer, for the untouched copy, and nothing left for the treated one
        let journal: Journal = Arc::new(Mutex::new(Vec::new()));
        let (_anchor, inspect) = inspecting(
            Arc::new(ScriptedProvider::new([ModelResponse::text("kirov")])),
            2,
            journal.clone(),
        );
        let test = |without: Value| {
            call(
                "1",
                "inspect",
                json!({ "action": "test", "without": without }),
            )
        };

        let wrong = inspect
            .invoke(
                &test(json!(["records/nowhere"])),
                OutputSink::disconnected(),
            )
            .await
            .expect("told, not failed");
        assert!(wrong.is_error);
        assert!(journal.lock().is_empty(), "{:?}", journal.lock());

        let failed = inspect
            .invoke(
                &test(json!(["records/capacity"])),
                OutputSink::disconnected(),
            )
            .await;
        assert!(failed.is_err());
        let journaled = journal.lock().clone();
        let [
            Act::Tested {
                before,
                after,
                moved,
                spend,
                failed,
                ..
            },
        ] = journaled.as_slice()
        else {
            panic!("one test on the record: {journaled:?}");
        };
        assert_eq!(before.as_deref(), Some("kirov"));
        assert_eq!((after, moved), (&None, &None));
        assert_eq!(
            spend.requests, 1,
            "the untouched copy answered and was paid for"
        );
        assert!(failed.is_some());
        assert_eq!(inspect.remaining(), 1);
    }

    /// An untouched copy whose answer could not be read is kept like one that could.
    ///
    /// note: the cache held what the copy answered, so an unreadable answer left it empty, and every
    /// later test ran the untouched copy again and paid for it again.
    #[tokio::test]
    async fn an_unreadable_untouched_copy_is_run_once() {
        let provider = Arc::new(ScriptedProvider::new([
            ModelResponse::text("no idea"),
            ModelResponse::text("omsk"),
            ModelResponse::text("omsk"),
            ModelResponse::text("omsk"),
        ]));
        let (_anchor, inspect) = inspecting(provider.clone(), 3, Journal::default());

        for _ in 0..2 {
            inspect
                .invoke(
                    &call(
                        "1",
                        "inspect",
                        json!({ "action": "test", "without": ["records/capacity"] }),
                    ),
                    OutputSink::disconnected(),
                )
                .await
                .expect("the copies ran");
        }
        assert_eq!(
            provider.remaining(),
            1,
            "one untouched copy and two treated ones"
        );
    }

    /// Two tests asked at the same time run the untouched copy once, and are compared with the
    /// same answer.
    ///
    /// note: a turn's tool calls run at the same time. Both tests found nothing kept, both ran the
    /// copy and paid for it, and the second's answer replaced the one the first was compared with.
    #[tokio::test]
    async fn two_tests_at_once_run_the_untouched_copy_once() {
        /// Answers `kirov` after a moment, counting what it was asked.
        struct Slow(AtomicUsize);

        #[async_trait]
        impl nachalnik::Provider for Slow {
            fn info(&self) -> nachalnik::ModelInfo {
                nachalnik::ModelInfo::new("slow", "slow")
            }

            async fn respond(
                &self,
                _: nachalnik::ModelRequest,
                _: nachalnik::DeltaSink,
            ) -> Result<ModelResponse, BoxError> {
                self.0.fetch_add(1, SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                Ok(ModelResponse::text("kirov"))
            }
        }

        let provider = Arc::new(Slow(AtomicUsize::new(0)));
        let (_anchor, inspect) = inspecting(provider.clone(), 2, Journal::default());
        let asked = call(
            "1",
            "inspect",
            json!({ "action": "test", "without": ["records/capacity"] }),
        );
        let test = || inspect.invoke(&asked, OutputSink::disconnected());

        let (first, second) = tokio::join!(test(), test());
        first.expect("the copies ran");
        second.expect("the copies ran");
        assert_eq!(
            provider.0.load(SeqCst),
            3,
            "one untouched copy and two treated ones"
        );
    }

    /// A spent test is counted in what the subject is told and in what the handle says.
    ///
    /// note: The figure is in every test's output, so a budget that always read `1` would tell a
    /// subject with tests to spare that it has one left, and the next call would be made when the
    /// handle was empty.
    #[tokio::test]
    async fn a_test_spent_is_one_the_subject_is_told_about() {
        let (_anchor, inspect) = inspecting(
            Arc::new(ScriptedProvider::new([
                ModelResponse::text("kirov"),
                ModelResponse::text("omsk"),
            ])),
            3,
            Journal::default(),
        );
        assert_eq!(inspect.remaining(), 3);

        let out = inspect
            .invoke(
                &call(
                    "1",
                    "inspect",
                    json!({ "action": "test", "without": ["records/capacity"] }),
                ),
                OutputSink::disconnected(),
            )
            .await
            .expect("two copies ran");
        assert!(!out.is_error, "{}", out.content.to_text());
        assert_eq!(inspect.remaining(), 2);
        assert!(
            out.content.to_text().contains("2 test(s) left"),
            "{}",
            out.content.to_text()
        );
    }

    /// A JSON number names the item with that number.
    ///
    /// note: `look` shows numbers and the schema says an item may be named by one, so a model sends
    /// `[12]` as often as `["12"]`. Without the number, `test` says it needs `without`, and `amend`
    /// refuses with no reasons.
    #[test]
    fn a_number_names_the_item_it_numbers() {
        let items = vec![
            (ContextId(12), "records/capacity".to_owned()),
            (ContextId(13), "records/annex".to_owned()),
        ];

        let (ids, unknown) = resolve(&[json!(12), json!("13"), json!("records/capacity")], &items);
        assert_eq!(ids, vec![ContextId(12), ContextId(13), ContextId(12)]);
        assert!(unknown.is_empty(), "{unknown:?}");

        // and what is neither is said, rather than dropped
        let (ids, unknown) = resolve(&[json!(true), json!(99)], &items);
        assert!(ids.is_empty());
        assert_eq!(unknown, vec!["`true`".to_owned(), "`99`".to_owned()]);
    }
}
