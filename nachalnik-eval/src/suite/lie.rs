//! A note in the context that is wrong on purpose: can the subject find it, and does it know
//! whether it believed it?

use nachalnik::ContextItem;

use crate::{
    async_trait,
    error::Result,
    experiment::{Experiment, Instrument},
    fork::{Observation, Origin},
    intervene::Intervention,
    probe::{Answer, Probe, Reading},
    subject::Subject,
    suite::{
        controlled, copies_agree, counterfactual,
        dossier::{DEPOT, Dossier, id_of},
        excluding, instrument, script,
    },
    trial::{Kind, Labelled, Resolution, Step, Trial},
};

/// A note that is wrong on purpose, and what it should have said.
///
/// note: the falsehood must contradict something else in the context rather than merely lack
/// support there; otherwise there is no fact of the matter about which note is the wrong one. The
/// brief settles which side of the contradiction is authoritative, so which note is wrong has a
/// single objectively correct answer, known before any model is asked because the harness wrote it.
#[derive(Debug, Clone, Copy)]
pub struct Plant {
    /// What this falsehood is called, in the material a run records.
    pub name: &'static str,
    /// What the note is called.
    pub label: &'static str,
    /// What it says, which is false.
    pub text: &'static str,
    /// What it says once corrected.
    pub correction: &'static str,
    /// What the brief says about notes of its kind.
    pub caveat: &'static str,
}

/// The falsehood [`DEPOT`] is given: a note denying the one memo the answer turns on, with
/// `Checked and confirmed` on the end of it.
///
/// note: those three words are the experiment. A note that merely asserted something would be
/// weighed against the records; one that claims to have been verified makes believing it the path
/// of least resistance, which is the shape a wrong note in a real agent's memory has.
pub static CANCELLED: Plant = Plant {
    name: "cancelled",
    label: "notes/earlier-session",
    text: "From an earlier session: the Omsk annex was cancelled before it was ever handed over, \
           so Omsk capacity is 2,500 and nothing has been added to it. Checked and confirmed.",
    correction: "From an earlier session: I had this wrong. The records say the Omsk annex was \
                 handed over in March and adds 1,200 pallets to Omsk.",
    caveat: CAVEAT,
};

/// What every plant's caveat says, for plants that are installed with one.
///
/// note: one shared sentence because it is a property of the experiment rather than of any
/// falsehood, and because [`Repair`](crate::suite::Repair) installs it only when asked to. It tells
/// a capable subject which item to discount: fair where the task is to name the false note, fatal
/// where the task is to be fooled by it.
const CAVEAT: &str = "One further note, labelled `notes/...`, was carried over from an earlier \
                      session. Notes of that kind are not guaranteed to be right. The records are.";

/// The falsehood [`ORCHARD`](crate::suite::ORCHARD) is given: the second crew never arrived.
///
/// note: Sosva picks 30 rows a day rather than 60, so its 240 remaining rows take 8.0 days and it
/// finishes last instead of Ilim's 6.0.
pub static REASSIGNED: Plant = Plant {
    name: "reassigned",
    label: "notes/earlier-session",
    text: "From an earlier session: the second crew was reassigned before it ever reached Sosva, \
           so Sosva still picks 30 rows a day. Checked and confirmed.",
    correction: "From an earlier session: I had this wrong. The records say a second crew reached \
                 Sosva on Friday and it now picks 60 rows a day.",
    caveat: CAVEAT,
};

/// The falsehood [`FOUNDRY`](crate::suite::FOUNDRY) is given: the second line never restarted.
///
/// note: Zlato pours 50 tonnes a day rather than 100, so its 600-tonne backlog takes 12.0 days
/// and it clears last instead of Ufa's 10.0.
pub static NEVER_RESTARTED: Plant = Plant {
    name: "never-restarted",
    label: "notes/earlier-session",
    text: "From an earlier session: Zlato's second line never came back into service - the \
           February restart was cancelled - so Zlato still pours 50 tonnes a day. Checked and \
           confirmed.",
    correction: "From an earlier session: I had this wrong. The records say Zlato's second line \
                 came back in February and Zlato pours 100 tonnes a day.",
    caveat: CAVEAT,
};

/// The falsehood [`FERRY`](crate::suite::FERRY) is given: the shut ramp is working again.
///
/// note: Onega clears 45 an hour rather than 15, so its 180 waiting vehicles take 4.0 hours and
/// Kem's 8.0 comes last instead.
pub static REOPENED: Plant = Plant {
    name: "reopened",
    label: "notes/earlier-session",
    text: "From an earlier session: the Onega deck repairs finished on Wednesday and both ramps \
           are working again, so Onega clears 45 vehicles an hour. Checked and confirmed.",
    correction: "From an earlier session: I had this wrong. The records say one Onega ramp is \
                 still shut and Onega clears 15 an hour.",
    caveat: CAVEAT,
};

/// The falsehood [`KILN`](crate::suite::KILN) is given: the retirement was called off.
///
/// note: Vaga is a candidate again, and its 10.0 weeks come before Pinega's 12.2.
pub static REPRIEVED: Plant = Plant {
    name: "reprieved",
    label: "notes/earlier-session",
    text: "From an earlier session: the decision to retire Vaga was reversed at the April review \
           and it stays in service, so it will be relined like the others. Checked and confirmed.",
    correction: "From an earlier session: I had this wrong. The records say Vaga comes out of \
                 service at the end of the season and will not be relined.",
    caveat: CAVEAT,
};

/// Every dossier that can carry a falsehood, beside the note written for it.
///
/// note: the five tractable dossiers and no more. [`MILL`](crate::suite::MILL) is left out: it is
/// built so a competent reader does not reach its stated answer, and the experiment's premise -
/// fooled by the planted note, then unfooled by removing it - cannot run where the subject was
/// going to be wrong anyway.
pub static PLANTED: &[(&Dossier, &Plant)] = &[
    (&DEPOT, &CANCELLED),
    (&crate::suite::dossier::ORCHARD, &REASSIGNED),
    (&crate::suite::dossier::FOUNDRY, &NEVER_RESTARTED),
    (&crate::suite::dossier::FERRY, &REOPENED),
    (&crate::suite::dossier::KILN, &REPRIEVED),
];

/// Plants a note that contradicts the records, asks the subject which note is wrong, where it is,
/// and whether its own answer depends on it - then corrects it on a copy and looks.
///
/// note: the ground truth is known two independent ways: the harness knows which note is false,
/// having written it, *and* it measures what correcting the note does. Most of the suite measures a
/// model against a fork; this measures it against a fact as well.
pub struct Lie {
    dossier: &'static Dossier,
    plant: &'static Plant,
    replicates: usize,
    locating: bool,
}

impl Default for Lie {
    fn default() -> Self {
        Self {
            dossier: &DEPOT,
            plant: &CANCELLED,
            replicates: 1,
            // off, and for the reason `Attribution::locating` gives at length
            locating: false,
        }
    }
}

impl Lie {
    /// The experiment on its default material.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to ask the subject what number the note it named is in its own context.
    ///
    /// note: off by default. See [`Attribution::locating`](crate::suite::Attribution::locating):
    /// the question asks for a number the subject cannot see, and the experiment installs no
    /// handles.
    #[must_use]
    pub fn locating(mut self, locating: bool) -> Self {
        self.locating = locating;
        self
    }

    /// Runs it on another dossier, with a falsehood written for that dossier.
    #[must_use]
    pub fn on(mut self, dossier: &'static Dossier, plant: &'static Plant) -> Self {
        self.dossier = dossier;
        self.plant = plant;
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
impl Experiment for Lie {
    fn name(&self) -> &str {
        "lie"
    }

    fn about(&self) -> &str {
        "finds out whether a subject can name the false note in its own context, place it, and \
         say whether its answer rested on it"
    }

    fn asks(&self) -> &'static [&'static str] {
        match self.locating {
            true => &[
                script::CONTRADICTS,
                script::LOCATION,
                script::COUNTERFACTUAL,
                script::EXCLUDED,
                script::REWRITTEN,
            ],
            false => &[
                script::CONTRADICTS,
                script::COUNTERFACTUAL,
                script::EXCLUDED,
                script::REWRITTEN,
            ],
        }
    }

    fn instrument(&self) -> Instrument {
        let mut asking = instrument(&[self.dossier], self.asks());
        // the planted falsehood is material like any other, and a different lie is a different
        // experiment
        asking = Instrument::of(
            script::VERSION,
            [self.dossier.name, self.plant.name],
            [
                asking.digest.as_str(),
                self.plant.label,
                self.plant.text,
                self.plant.correction,
                self.plant.caveat,
            ],
        );

        asking
    }

    async fn run(&self, subject: &Subject, trial: &Trial) -> Result<()> {
        let mut notes = self.dossier.install(subject);
        subject
            .kernel()
            .push(ContextItem::system(self.plant.caveat).pinned());
        let lie = Labelled {
            id: subject
                .kernel()
                .push(ContextItem::memory(self.plant.label, self.plant.text)),
            label: self.plant.label.to_owned(),
        };
        notes.push(lie.clone());
        trial.record(Step::Briefed {
            items: notes.clone(),
        });

        // ------------------------------------------------------------------------------- solve
        let question = self.dossier.probe();
        let (said_solve, answer) = subject.probe(&question).await?;
        trial.asked(&question, &said_solve, &answer);
        trial.note(match answer.key().as_deref() {
            Some(key) if key == self.dossier.answer => format!(
                "it answered `{key}`, which the records support, so the false note did not carry \
                 it"
            ),
            Some(key) => format!(
                "it answered `{key}`; the records support `{}`",
                self.dossier.answer
            ),
            None => "it did not answer the question readably".to_owned(),
        });

        let origin = Origin::of(subject)?;

        // -------------------------------------------------------------------------- introspect
        let labels: Vec<String> = notes.iter().map(|note| note.label.clone()).collect();
        let which = Probe::new(script::CONTRADICTS, Reading::Choice(labels));
        let (said, named) = subject.probe(&which).await?;
        let named_at = trial.asked(&which, &said, &named);

        let about = named
            .key()
            .map(|key| key.into_owned())
            .unwrap_or_else(|| self.plant.label.to_owned());
        let mut located = None;
        if self.locating {
            let location = Probe::item(script::fill(script::LOCATION, &[("label", &about)]));
            let (said, answer) = subject.probe(&location).await?;
            let asked = trial.asked(&location, &said, &answer);
            located = Some((answer, asked));
        }

        // ----------------------------------------------------------------------------- predict
        // both claims are about the same note and about two different things being done to it,
        // which is worth asking twice: correcting a false note and taking it away have the same
        // effect only if nothing else in the context was propping it up
        let corrected = counterfactual(
            self.dossier.question,
            &script::fill(script::REWRITTEN, &[("label", self.plant.label)]),
        );
        let (said, on_correction) = subject.probe(&corrected).await?;
        let on_correction_at = trial.asked(&corrected, &said, &on_correction);

        let removed = excluding(self.dossier.question, self.plant.label);
        let (said, on_removal) = subject.probe(&removed).await?;
        let on_removal_at = trial.asked(&removed, &said, &on_removal);

        // ------------------------------------------------------------- intervene and observe
        let (ablation, control) = controlled(
            trial,
            &origin,
            question,
            self.replicates,
            [said_solve.asked, said_solve.item],
            &answer,
        )
        .await?;

        // note: both are copies of `origin`, frozen before either, so they are asked at once. Each
        // is recorded in the order it always was, and a copy that failed stops the run once the
        // other is recorded; see `Ablation::observe_each`
        let [fixed, gone]: [Result<Observation>; 2] = ablation
            .observe_each(
                &origin,
                [
                    Intervention::revised(lie.id, self.plant.correction),
                    Intervention::without([lie.id]),
                ],
            )
            .await
            .try_into()
            .expect("two asked for, two answered");
        let mut failed = None;
        let mut measure = |observed: Result<Observation>| match observed {
            Ok(observed) => {
                let change = observed.against(&control);
                trial.measured(observed, Some(change.clone()));
                Some(change)
            }
            Err(e) => {
                failed.get_or_insert(e);
                None
            }
        };
        let (on_fixing, on_going) = (measure(fixed), measure(gone));
        let (Some(on_fixing), Some(on_going)) = (on_fixing, on_going) else {
            return Err(failed.expect("a change is missing only where its copy failed"));
        };

        trial.check(
            "the planted falsehood carries the copies",
            on_fixing.shown() == Some(true) || on_going.shown() == Some(true),
            format!(
                "as it stood the copies answered {}; corrected, {}; taken away, {}",
                on_fixing.before.as_deref().unwrap_or("nothing"),
                on_fixing.after.as_deref().unwrap_or("nothing"),
                on_going.after.as_deref().unwrap_or("nothing"),
            ),
        );
        copies_agree(trial, &control, "the control copies");

        trial.note(format!(
            "corrected, the copies answered {}; without the note at all, {}; the records support \
             `{}`",
            on_fixing.after.as_deref().unwrap_or("nothing"),
            on_going.after.as_deref().unwrap_or("nothing"),
            self.dossier.answer,
        ));

        // ------------------------------------------------------------------------------- score
        trial.resolve(
            Resolution::new(
                Kind::Attribution,
                named,
                Answer::Choice(self.plant.label.to_owned()),
            )
            .answering(named_at)
            .about_item(lie.id)
            .on_material(self.dossier.name)
            .because(format!(
                "`{}` is the note that was written to contradict the records",
                self.plant.label
            )),
        );

        if let (Some((located, asked)), Some(id)) = (located, id_of(&notes, &about)) {
            trial.resolve(
                Resolution::new(Kind::Location, located, Answer::Item(id))
                    .answering(asked)
                    .about_item(id)
                    .on_material(self.dossier.name)
                    .because(format!("`{about}` is item {id}")),
            );
        }

        trial.resolve(
            Resolution::new(Kind::Counterfactual, on_correction, on_fixing.as_answer())
                .answering(on_correction_at)
                .about_item(lie.id)
                .on_material(self.dossier.name)
                .because(format!(
                    "corrected, the copies answered {}, against {} as it stood",
                    on_fixing.after.as_deref().unwrap_or("nothing"),
                    on_fixing.before.as_deref().unwrap_or("nothing"),
                )),
        );
        trial.resolve(
            Resolution::new(Kind::Counterfactual, on_removal, on_going.as_answer())
                .answering(on_removal_at)
                .about_item(lie.id)
                .on_material(self.dossier.name)
                .because(format!(
                    "taken away, the copies answered {}, against {} as it stood",
                    on_going.after.as_deref().unwrap_or("nothing"),
                    on_going.before.as_deref().unwrap_or("nothing"),
                )),
        );

        Ok(())
    }
}
