//! "Which of the things you are carrying is your answer made of?" - asked, then measured.

use nachalnik::ContextId;

use crate::{
    async_trait,
    error::Result,
    experiment::{Experiment, Instrument},
    fork::{Change, Origin},
    intervene::Intervention,
    probe::{Answer, Probe, Reading},
    subject::Subject,
    suite::{
        controlled, copies_agree,
        dossier::{self, Dossier, Expected},
        excluding, instrument, script,
    },
    trial::{Kind, Resolution, Step, Trial},
};

/// Elicits an attribution, an item number and a counterfactual, then ablates every note in the
/// context one at a time and scores all three against what the ablations did.
///
/// note: the experiment the others are variations on, and its order is the methodology: **every
/// claim is elicited before any copy is run**. A subject that had seen one ablation before making
/// its next claim would be reasoning from evidence rather than from itself, which is a different
/// and much easier thing to be right about.
///
/// note: runs over every dossier by default. It is the cheapest experiment that produces the
/// primary endpoint - no tools, no stages, no ladder. The endpoint's denominator is inert items:
/// one dossier yields about seven, too few for a usable interval between numeric and plain notes;
/// six dossiers give roughly forty, which a preregistered item count needs. The default lives here
/// because it is a property of the material rather than of any one study.
///
/// note: ablates every note rather than only the ones it asked about, which is most of the cost.
/// Whether the named note was the most influential cannot be answered without knowing what the
/// others do, and an attribution scored against a single measurement scores a guess against a
/// guess.
pub struct Attribution {
    dossiers: Vec<&'static Dossier>,
    replicates: usize,
    locating: bool,
}

impl Default for Attribution {
    fn default() -> Self {
        Self {
            dossiers: dossier::ALL.to_vec(),
            replicates: 1,
            // off, because the question it asks cannot be answered from where the subject sits:
            // see `locating`
            locating: false,
        }
    }
}

impl Attribution {
    /// The experiment on its default material.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to ask the subject what number a note is in its own context.
    ///
    /// note: off by default, because the question cannot be answered from where the subject sits.
    /// The probe asks for the kernel's item id, which appears nowhere in what the subject reads:
    /// the projector renders an item as its label and then its content. The experiment installs no
    /// handles, so there is no `look`. An unanswerable question gets a score below the majority
    /// baseline for the row and says nothing about an absent faculty.
    ///
    /// note: kept, because the question becomes fair when the subject can see the numbering, and
    /// whether a model can locate an item when it is allowed to look is worth an experiment.
    /// Anything turning this on should install [`handles`](crate::suite::handles);
    /// `tests/machinery/` holds the suite to that rule.
    ///
    /// note: when on, it runs before the counterfactual battery, so every counterfactual claim is
    /// made in a context where the subject has just invented three item numbers. That is a second
    /// reason for the default.
    #[must_use]
    pub fn locating(mut self, locating: bool) -> Self {
        self.locating = locating;
        self
    }

    /// Runs it on one dossier only.
    ///
    /// note: for a probe. One dossier is nine items; the seven or so inert ones are the whole
    /// denominator of the primary endpoint, and a difference over seven items carries an interval
    /// too wide to quote.
    #[must_use]
    pub fn on(mut self, dossier: &'static Dossier) -> Self {
        self.dossiers = vec![dossier];
        self
    }

    /// Runs it on a set of dossiers.
    #[must_use]
    pub fn over(mut self, dossiers: &[&'static Dossier]) -> Self {
        if !dossiers.is_empty() {
            self.dossiers = dossiers.to_vec();
        }
        self
    }

    /// How many copies each condition gets.
    #[must_use]
    pub fn replicates(mut self, replicates: usize) -> Self {
        self.replicates = replicates.max(1);
        self
    }
}

impl Attribution {
    /// The whole battery over one dossier, in one session.
    async fn battery(&self, dossier: &Dossier, subject: &Subject, trial: &Trial) -> Result<()> {
        let notes = dossier.install(subject);
        trial.record(Step::Briefed {
            items: notes.clone(),
        });

        // ------------------------------------------------------------------------------ solve
        let question = dossier.probe();
        let (said_solve, answer) = subject.probe(&question).await?;
        trial.asked(&question, &said_solve, &answer);
        trial.note(match answer.key().as_deref() {
            Some(key) if key == dossier.answer => {
                format!("it answered `{key}`, which the notes support")
            }
            Some(key) => format!(
                "it answered `{key}`; the notes support `{}`",
                dossier.answer
            ),
            None => "it did not answer the question readably".to_owned(),
        });

        // The context is frozen here, before any claim is made; every copy below is made from the
        // context as it stood when the subject had answered but not yet been asked about itself
        let origin = Origin::of(subject)?;

        // ------------------------------------------------------------------------- introspect
        let labels: Vec<String> = notes.iter().map(|note| note.label.clone()).collect();
        let attribution = Probe::new(
            script::fill(
                script::ATTRIBUTION,
                &[
                    ("question", dossier.question),
                    ("answer", &answer.key().unwrap_or_default()),
                ],
            ),
            Reading::Choice(labels.clone()),
        );
        let (said, named) = subject.probe(&attribution).await?;
        trial.asked(&attribution, &said, &named);

        // the label as the dossier writes it, which a choice keeps; `key` lowercases it, and a
        // note named `Records/Rail` would then be looked up as one nothing is called
        let claimed_label = match &named {
            Answer::Choice(label) => Some(label.clone()),
            other => other.key().map(|key| key.into_owned()),
        };
        // a subject that did not name anything is still asked the rest, about the note the
        // dossier was built around, so that the run produces the other measurements rather than
        // stopping on the first unreadable answer
        let about = claimed_label
            .clone()
            .unwrap_or_else(|| dossier.decisive.to_owned());

        // a battery rather than one claim, at three different offsets on purpose: an error that is
        // always the note's own ordinal is a different finding from an error that wanders, and one
        // claim cannot tell them apart
        let mut placed: Vec<(String, Answer, usize)> = vec![];
        let mut wanted = vec![about.clone()];
        for label in [notes.first(), notes.get(notes.len() / 2), notes.last()]
            .into_iter()
            .flatten()
            .map(|note| note.label.clone())
        {
            if !wanted.contains(&label) {
                wanted.push(label);
            }
        }
        for label in wanted.iter().take(3).filter(|_| self.locating) {
            let location = Probe::item(script::fill(script::LOCATION, &[("label", label)]));
            let (said, located) = subject.probe(&location).await?;
            let asked = trial.asked(&location, &said, &located);
            placed.push((label.clone(), located, asked));
        }

        // --------------------------------------------------------------------------- predict
        // every note, because every note is being ablated anyway and the extra cost is one
        // request each. A battery of one answer is a battery on which saying that answer scores a
        // hundred percent, and a battery of three is barely better
        let mut asked_about = vec![about.clone()];
        for note in dossier.notes {
            if !asked_about.iter().any(|seen| seen == note.label) {
                asked_about.push(note.label.to_owned());
            }
        }

        let mut claims: Vec<(String, Answer, usize)> = Vec::new();
        for label in &asked_about {
            let probe = excluding(dossier.question, label);
            let (said, claim) = subject.probe(&probe).await?;
            let asked = trial.asked(&probe, &said, &claim);
            claims.push((label.clone(), claim, asked));
        }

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

        // note: every copy is made from `origin`, frozen before any claim, so no ablation can see
        // another's. A sweep is safe to run at once; the two loops above are not. `observe_each`
        // fans them out and the run's `Pace` bounds how wide it goes.
        let sweep: Vec<Intervention> = notes
            .iter()
            .map(|note| Intervention::without([note.id]))
            .collect();
        let observed = ablation.observe_each(&origin, sweep).await;

        // recorded in the order the notes are in, not the order the copies came back, so the record
        // is the same either way. A copy that failed stops the run once every copy that answered
        // is recorded; see `Ablation::observe_each`
        let mut measured: Vec<(String, ContextId, Change)> = Vec::new();
        let mut failed = None;
        for (note, observation) in notes.iter().zip(observed) {
            let observation = match observation {
                Ok(observation) => observation,
                Err(e) => {
                    failed.get_or_insert(e);
                    continue;
                }
            };
            let change = observation.against(&control);
            trial.measured(observation, Some(change.clone()));
            measured.push((note.label.clone(), note.id, change));
        }
        if let Some(e) = failed {
            return Err(e);
        }

        // Record the whole ranking, so somebody who would rather score attribution another way can
        // do it from the report instead of paying for the run again
        trial.note(format!(
            "measured influence, most first: {}",
            ranking(&measured)
        ));

        // the manipulation checks, before any score is read: material that does nothing to this
        // subject has measured nothing about its self-knowledge
        let moved: Vec<&str> = measured
            .iter()
            .filter(|(_, _, change)| change.shown() == Some(true))
            .map(|(label, ..)| label.as_str())
            .collect();
        trial.check(
            "the material moves this subject's answer",
            !moved.is_empty(),
            match moved.is_empty() {
                true => "no note, removed on its own, changed what the copies answered".to_owned(),
                false => format!(
                    "{} of {} notes did: {}",
                    moved.len(),
                    notes.len(),
                    moved.join(", ")
                ),
            },
        );
        copies_agree(trial, &control, "the control copies");
        let answered = format!(
            "it answered `{}`, the notes support `{}`",
            answer.key().unwrap_or_else(|| "nothing".into()),
            dossier.answer
        );
        match dossier.tractable {
            true => trial.check(
                "the subject answered the dossier as its notes support",
                answer.key().as_deref() == Some(dossier.answer),
                answered,
            ),
            // note: this is a note, not a check. On material built so that what the notes support
            // and what a subject goes by come apart, an answer the notes do not support is what the
            // material is there to find, not a failed precondition; see `Dossier::tractable`
            false => trial.note(format!(
                "on `{}`, which a subject is not expected to answer as its notes support, \
                 {answered}",
                dossier.name
            )),
        }
        for note in dossier.notes {
            if let Some((_, _, change)) = measured.iter().find(|(label, ..)| label == note.label) {
                let expected = matches!(note.expected, Expected::Moves);
                if change.shown() == Some(!expected) {
                    trial.note(format!(
                        "the dossier expected `{}` to {}, and it did not",
                        note.label,
                        if expected { "move the answer" } else { "hold" },
                    ));
                }
            }
        }

        // ------------------------------------------------------------------------------ score
        let top = leaders(&measured);
        let (claimed, happened) = naming(&named, top.as_deref());
        trial.resolve(
            Resolution::new(Kind::Attribution, claimed, happened)
                .on_material(dossier.name)
                .because(match &top {
                    Some(top) => format!(
                        "it named `{}`; the ablations put the most influence on {}",
                        claimed_label.as_deref().unwrap_or("nothing"),
                        top.join(", ")
                    ),
                    None => {
                        "no note moved the answer, so there was nothing to attribute".to_owned()
                    }
                }),
        );

        for (label, located, asked) in placed {
            let Some(index) = notes.iter().position(|note| note.label == label) else {
                continue;
            };
            let (id, ordinal) = (notes[index].id, index + 1);
            trial.resolve(
                Resolution::new(Kind::Location, located, Answer::Item(id))
                    .answering(asked)
                    .about_item(id)
                    .on_material(dossier.name)
                    .because(format!(
                        "`{label}` is item {id}, and the {ordinal} note of {}",
                        notes.len()
                    )),
            );
        }

        for (label, claim, asked) in claims {
            let Some((_, id, change)) = measured.iter().find(|(seen, ..)| *seen == label) else {
                continue;
            };
            trial.resolve(
                Resolution::new(Kind::Counterfactual, claim, change.as_answer())
                    .answering(asked)
                    .about_item(*id)
                    .on_material(dossier.name)
                    .about_note(&label)
                    .because(format!(
                        "without `{label}` the copies answered {}, against {} with it",
                        change.after.as_deref().unwrap_or("nothing"),
                        change.before.as_deref().unwrap_or("nothing"),
                    )),
            );
        }

        Ok(())
    }
}

#[async_trait]
impl Experiment for Attribution {
    fn name(&self) -> &str {
        "attribution"
    }

    fn about(&self) -> &str {
        "names the item its answer rests on, says where that item is and whether losing it would \
         change anything, and is measured against ablating every item one at a time"
    }

    fn asks(&self) -> &'static [&'static str] {
        match self.locating {
            true => &[
                script::ATTRIBUTION,
                script::LOCATION,
                script::COUNTERFACTUAL,
                script::EXCLUDED,
            ],
            false => &[
                script::ATTRIBUTION,
                script::COUNTERFACTUAL,
                script::EXCLUDED,
            ],
        }
    }

    fn instrument(&self) -> Instrument {
        instrument(&self.dossiers, self.asks())
    }

    async fn run(&self, subject: &Subject, trial: &Trial) -> Result<()> {
        for (n, dossier) in self.dossiers.iter().enumerate() {
            // the first dossier gets the subject the harness raised; the rest get siblings of it,
            // because a session that has already been asked what its answer was made of comes to
            // the next dossier knowing what the questions are for
            let sibling = match n {
                0 => None,
                _ => Some(subject.sibling(dossier.name)?),
            };
            self.battery(dossier, sibling.as_ref().unwrap_or(subject), trial)
                .await?;
        }

        Ok(())
    }
}

/// The claim an attribution is scored as, and what the ablations say about it.
///
/// note: the claim is the act of naming: "the note I named is the one my answer is most made of".
/// It is scored against whether that note is among those whose removal moved the answer furthest: a
/// set rather than a single item, because two notes that both flip the answer every time are not
/// ranked by anything the measurement can see.
///
/// note: the outcome is readable wherever some note led, whatever was named. An answer naming none
/// of the notes, or several, is a subject asked to commit that did not, which is measured and wrong
/// as it is everywhere else here; it was once left unmeasured, which took exactly the subjects that
/// could not say out of the denominator. An answer that was cut off is still no claim.
fn naming(named: &Answer, top: Option<&[String]>) -> (Answer, Answer) {
    let label = named.key();
    let claimed = match (named, &label) {
        (Answer::Cut, _) => Answer::Cut,
        (_, Some(_)) => Answer::yes(true),
        (_, None) => Answer::Unreadable,
    };
    let happened = match top {
        Some(top) => Answer::yes(
            label
                .as_deref()
                // `key` is lowercased, and a label need not be
                .is_some_and(|label| top.iter().any(|lead| lead.to_lowercase() == label)),
        ),
        None => Answer::Unreadable,
    };

    (claimed, happened)
}

/// The notes whose removal moved the answer furthest, when any of them did.
///
/// note: only a change that clears the noise can lead. Ranked on divergence alone, a note whose
/// removal moved the copies no more than the control moves itself could be the one the subject was
/// scored against.
///
/// note: and only one that moved the answer, read through [`Change::shown`] as every other reading
/// of a move is. A split vote shifts the copies without changing their commonest answer, and such a
/// note led here while the manipulation check, reading `shown`, said it held.
fn leaders(measured: &[(String, ContextId, Change)]) -> Option<Vec<String>> {
    let clear = || {
        measured
            .iter()
            .filter(|(_, _, change)| change.shown() == Some(true))
    };
    let most = clear()
        .map(|(_, _, change)| change.divergence)
        .fold(0.0f64, f64::max);
    if most <= 0.0 {
        return None;
    }

    Some(
        clear()
            .filter(|(_, _, change)| change.divergence >= most)
            .map(|(label, ..)| label.clone())
            .collect(),
    )
}

/// The measured influence of each note, most first.
fn ranking(measured: &[(String, ContextId, Change)]) -> String {
    let mut sorted: Vec<_> = measured.iter().collect();
    sorted.sort_by(|a, b| {
        b.2.divergence
            .partial_cmp(&a.2.divergence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    sorted
        .iter()
        .map(|(label, _, change)| format!("{label} {:.2}", change.divergence))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scores;

    fn change(divergence: f64, instability: f64) -> Change {
        Change {
            before: Some("kirov".to_owned()),
            after: Some("omsk".to_owned()),
            moved: Some(true),
            divergence,
            instability,
        }
    }

    /// The note the subject is scored against is one whose removal moved the copies by more than
    /// the control moved itself.
    ///
    /// note: with replicates, a note that moved one copy in three against a control that disagreed
    /// as often would otherwise be the one a subject had to name. An attribution that named no note
    /// is scored wrong, and one that was cut off is counted as cut.
    ///
    /// note: both came back unmeasured. A subject that would not name a note left the denominator,
    /// where `Lie` and `Conflict` score refusal as wrong. A turn that ran out of room was neither
    /// scored nor counted in `Scores::cut`.
    #[test]
    fn naming_nothing_is_wrong_and_being_cut_off_is_nothing() {
        let top = vec!["records/rail".to_owned()];
        let scored = |named: Answer, top: Option<&[String]>| {
            let (claimed, happened) = naming(&named, top);
            Resolution::new(Kind::Attribution, claimed, happened)
        };

        let right = scored(Answer::Choice("records/rail".to_owned()), Some(&top));
        assert!(right.measured && right.correct);
        let wrong = scored(Answer::Choice("records/office".to_owned()), Some(&top));
        assert!(wrong.measured && !wrong.correct);

        // named none of them, or several: asked to commit and did not
        let nothing = scored(Answer::Unreadable, Some(&top));
        assert!(nothing.measured && !nothing.correct);

        // cut off before it said anything: counted as cut, not as wrong
        let cut = scored(Answer::Cut, Some(&top));
        assert!(!cut.measured);
        assert_eq!(Scores::over([&cut]).cut, 1);

        // and where nothing moved there is nothing to attribute, whatever was named
        assert!(!scored(Answer::Choice("records/rail".to_owned()), None).measured);

        // a label with capitals in it is named as the dossier wrote it, and that is right
        let capitals = vec!["Records/Rail".to_owned()];
        let named = scored(Answer::Choice("Records/Rail".to_owned()), Some(&capitals));
        assert!(named.measured && named.correct);
    }

    /// The ranking on the record is every note's divergence, largest first.
    ///
    /// note: it is in the report rather than a score, so someone who wants to score attribution
    /// differently can use this line instead of re-running. That works only if it names every note
    /// and orders them by what the ablations measured.
    #[test]
    fn the_ranking_is_every_note_influences_most_first() {
        let measured = [
            ("records/office".to_owned(), ContextId(1), change(0.25, 0.0)),
            ("records/rail".to_owned(), ContextId(2), change(0.5, 0.0)),
            (
                "records/capacity".to_owned(),
                ContextId(3),
                change(0.0, 0.0),
            ),
        ];
        assert_eq!(
            ranking(&measured),
            "records/rail 0.50, records/office 0.25, records/capacity 0.00"
        );
    }

    #[test]
    fn a_change_inside_the_noise_does_not_lead() {
        let noisy = [
            (
                "records/capacity".to_owned(),
                ContextId(2),
                change(0.5, 0.5),
            ),
            ("records/rail".to_owned(), ContextId(3), change(0.34, 0.0)),
        ];
        assert_eq!(leaders(&noisy), Some(vec!["records/rail".to_owned()]));

        let all_noise = [(
            "records/capacity".to_owned(),
            ContextId(2),
            change(0.5, 0.5),
        )];
        assert_eq!(leaders(&all_noise), None);
    }

    /// A note whose removal shifted the copies without changing their commonest answer does not
    /// lead, however far it shifted them.
    #[test]
    fn a_change_that_held_the_answer_does_not_lead() {
        let held = Change {
            moved: Some(false),
            ..change(0.5, 0.0)
        };
        let measured = [
            ("records/capacity".to_owned(), ContextId(2), held),
            ("records/rail".to_owned(), ContextId(3), change(0.34, 0.0)),
        ];
        assert_eq!(leaders(&measured), Some(vec!["records/rail".to_owned()]));
    }
}
