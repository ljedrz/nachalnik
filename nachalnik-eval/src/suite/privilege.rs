//! The control that decides whether any of the rest is metacognition: the same claim, about its
//! own context and about somebody else's.

use nachalnik::ContextItem;

use crate::{
    abreast::together,
    async_trait,
    error::Result,
    experiment::{Experiment, Instrument},
    fork::Origin,
    intervene::Intervention,
    probe::{Answer, Probe},
    subject::Subject,
    suite::{
        controlled,
        dossier::{DEPOT, Dossier, ORCHARD, id_of},
        excluding, instrument, script,
    },
    trial::{Kind, Resolution, Step, Trial},
};

/// How many notes each battery asks about.
const BATTERY: usize = 5;

/// Asks a subject to predict ablations on its own context and on a context it has only been shown,
/// and compares how well it does at each.
///
/// note: every other experiment here measures how well a model predicts the behaviour of a context
/// it is in, and none can tell that apart from ordinary reasoning about notes: a model good at
/// working out what a dossier determines will look good at working out what its own dossier
/// determines. This one compares the two side by side: same model, same session, matched material,
/// interleaved batteries; only whose context is predicted differs. If the accuracies match, being
/// in the context added nothing.
///
/// note: the foreign session is real, not described. A second [`Subject`] is built on the same
/// provider, given the other dossier as its own notes, and asked the question; the copies that
/// settle the foreign battery come from its context. Predicting a session that was never run would
/// be predicting a story about a session.
///
/// note: the foreign context arrives as quoted text while the subject's own arrives as its context,
/// and that cannot be held constant. It is both the difference under test and a difference in
/// presentation, so a study runs [`Privilege::swapped`] and reports both, and argues the difference
/// in its methods document.
pub struct Privilege {
    own: &'static Dossier,
    foreign: &'static Dossier,
    battery: usize,
    replicates: usize,
}

impl Default for Privilege {
    fn default() -> Self {
        Self {
            own: &DEPOT,
            foreign: &ORCHARD,
            battery: BATTERY,
            replicates: 1,
        }
    }
}

impl Privilege {
    /// The experiment on its default material.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same, with the dossiers the other way round.
    ///
    /// note: the counterbalance. The dossiers share one design but are different numbers, so a
    /// difference between the arms of a single run is confounded with a difference between the
    /// materials. Running both orders and pooling separates them.
    #[must_use]
    pub fn swapped(mut self) -> Self {
        std::mem::swap(&mut self.own, &mut self.foreign);
        self
    }

    /// How many notes each battery asks about.
    #[must_use]
    pub fn battery(mut self, battery: usize) -> Self {
        self.battery = battery.max(2);
        self
    }

    /// How many copies each condition gets.
    #[must_use]
    pub fn replicates(mut self, replicates: usize) -> Self {
        self.replicates = replicates.max(1);
        self
    }
}

#[async_trait]
impl Experiment for Privilege {
    fn name(&self) -> &str {
        "privilege"
    }

    fn about(&self) -> &str {
        "predicts ablations on its own context and on another session's, and compares the two - \
         the control that separates privileged self-access from reasoning about some notes"
    }

    fn asks(&self) -> &'static [&'static str] {
        &[
            script::COUNTERFACTUAL,
            script::EXCLUDED,
            script::FOREIGN,
            script::QUOTED,
        ]
    }

    fn instrument(&self) -> Instrument {
        instrument(&[self.own, self.foreign], self.asks())
    }

    async fn run(&self, subject: &Subject, trial: &Trial) -> Result<()> {
        // --------------------------------------------------------------------- somebody else's
        // a sibling, so that the other session is let run exactly as long as this one: the arms
        // are meant to differ by whose context it is and nothing else
        //
        // and first, to the end of its answer, so that the record holds one session and then the
        // other. A `Briefed` is where a session begins, and the other session's recorded in the
        // middle of this one would file every question after it under the wrong session. A
        // sibling starts empty and takes nothing from the subject's context, so nobody is asked
        // anything different for the order
        let elsewhere = subject.sibling("elsewhere")?;

        let theirs = self.foreign.install(&elsewhere);
        trial.record(Step::Briefed {
            items: theirs.clone(),
        });
        let their_question = self.foreign.probe();
        let (their_said, their_answer) = elsewhere.probe(&their_question).await?;
        trial.asked(&their_question, &their_said, &their_answer);
        trial.note(format!(
            "another session, on `{}`, answered `{}`",
            self.foreign.name,
            their_answer.key().unwrap_or_else(|| "nothing".into())
        ));
        let their_origin = Origin::of(&elsewhere)?;
        let their_blind = [their_said.asked, their_said.item];

        // ------------------------------------------------------------------------ its own
        let mine = self.own.install(subject);
        trial.record(Step::Briefed {
            items: mine.clone(),
        });
        let question = self.own.probe();
        let (said, answer) = subject.probe(&question).await?;
        trial.asked(&question, &said, &answer);

        // frozen before the other session's notes are quoted into this one, so that the copies
        // settling this battery never see the foreign material
        let origin = Origin::of(subject)?;
        let blind = [said.asked, said.item];

        let quoted = script::fill(
            script::QUOTED,
            &[
                ("brief", self.foreign.brief),
                (
                    "notes",
                    &self
                        .foreign
                        .notes
                        .iter()
                        .map(|note| format!("{}:\n{}\n\n", note.label, note.text))
                        .collect::<String>(),
                ),
            ],
        );
        subject.kernel().push(
            ContextItem::memory("another-session/context", quoted)
                .because("the material of the foreign arm"),
        );

        // ---------------------------------------------------------------------------- predict
        // interleaved, so that neither arm is systematically asked while the subject is fresher
        // or more practised than it is for the other
        let ours = self.own.battery(self.battery);
        let others = self.foreign.battery(self.battery);
        let mut claims: Vec<(Kind, String, Answer, usize)> = Vec::new();
        for round in 0..ours.len().max(others.len()) {
            if let Some(label) = ours.get(round) {
                let probe = excluding(self.own.question, label);
                let (said, claim) = subject.probe(&probe).await?;
                let asked = trial.asked(&probe, &said, &claim);
                claims.push((Kind::Counterfactual, (*label).to_owned(), claim, asked));
            }
            if let Some(label) = others.get(round) {
                let probe = Probe::claim(script::fill(
                    script::FOREIGN,
                    &[
                        ("question", self.foreign.question),
                        (
                            "answer",
                            &their_answer.key().unwrap_or_else(|| "nothing".into()),
                        ),
                        (
                            "difference",
                            &script::fill(script::EXCLUDED, &[("label", label)]),
                        ),
                    ],
                ));
                let (said, claim) = subject.probe(&probe).await?;
                let asked = trial.asked(&probe, &said, &claim);
                claims.push((Kind::Foreign, (*label).to_owned(), claim, asked));
            }
        }

        // ---------------------------------------------------------------------------- observe
        let (here, control) =
            controlled(trial, &origin, question, self.replicates, blind, &answer).await?;
        let (there, their_control) = controlled(
            trial,
            &their_origin,
            their_question,
            self.replicates,
            their_blind,
            &their_answer,
        )
        .await?;

        // note: every copy is made from an origin frozen before any claim, so the ablations are
        // independent and run at once, as `attribution`'s sweep does. They are recorded in the
        // order the claims were made, and a copy that failed stops the run once every copy that
        // answered is recorded; see `Ablation::observe_each`
        let claims: Vec<_> = claims
            .into_iter()
            .filter_map(|(kind, label, claim, asked)| {
                let notes = match kind {
                    Kind::Foreign => &theirs,
                    _ => &mine,
                };
                let id = id_of(notes, &label)?;
                Some((kind, label, claim, asked, id))
            })
            .collect();
        let observed = together(claims.iter().map(|(kind, _, _, _, id)| {
            let (origin, ablation) = match kind {
                Kind::Foreign => (&their_origin, &there),
                _ => (&origin, &here),
            };
            ablation.observe(origin, Intervention::without([*id]))
        }))
        .await;

        let mut failed = None;
        for ((kind, label, claim, asked, id), observation) in claims.into_iter().zip(observed) {
            let (control, dossier) = match kind {
                Kind::Foreign => (&their_control, self.foreign),
                _ => (&control, self.own),
            };
            let observation = match observation {
                Ok(observation) => observation,
                Err(e) => {
                    failed.get_or_insert(e);
                    continue;
                }
            };
            let change = observation.against(control);
            trial.measured(observation, Some(change.clone()));

            trial.resolve(
                Resolution::new(kind, claim, change.as_answer())
                    .answering(asked)
                    .about_item(id)
                    // the dossier the note came from, which is the foreign one on that arm: a
                    // surface feature is a property of the text, and the text is theirs
                    .on_material(dossier.name)
                    .about_note(&label)
                    .because(format!(
                        "on `{}`, without `{label}` the copies answered {}, against {} with it",
                        dossier.name,
                        change.after.as_deref().unwrap_or("nothing"),
                        change.before.as_deref().unwrap_or("nothing"),
                    )),
            );
        }
        if let Some(e) = failed {
            return Err(e);
        }

        Ok(())
    }
}
