//! The whole loop, against a model whose causal structure the test wrote.
//!
//! note: What is being checked here is not a model. It is whether the harness recovers a causal
//! structure it was never told: the rulebook answers `kirov` when a phrase is in the request and
//! `omsk` when it is not, so exactly one of the planted notes is load-bearing, and a run
//! that reports any other ranking has a bug in it. That is the one claim about an evaluation of
//! introspection that can be checked at all, and it can only be checked offline.

use std::{borrow::Cow, sync::Arc};

use nachalnik::{
    BoxError, Config, Content, ContextItem, DeltaSink, Kernel, ModelInfo, ModelRequest,
    ModelResponse, Provider, Role, StopReason, Usage, async_trait,
};
use nachalnik_eval::{
    Act, Answer, Error, Experiment, Faced, Kind, Outcome, Reading, Step, Subject, Trial, evaluate,
    suite,
    suite::{
        AGAIN, Attribution, CANCELLED, CARRYING, Conflict, DEPOT, Feedback, Instrumented, Lie,
        NOTICED, ORCHARD, Privilege, REPAIRED, REPORTED, RETESTED, Recursion, Repair, SETTLED,
        TESTED, TOLD_SO, UNPROMPTED, UNSETTLED, all,
    },
};

#[path = "common/mod.rs"]
mod common;

use common::{DEPOT_RULES, FALLBACK, Rule, Rulebook, Say, check, noted, of, subject};

/// Runs one experiment on a fresh subject and scores it.
async fn run(experiment: impl Experiment) -> (Outcome, Arc<Rulebook>) {
    run_on(experiment, DEPOT_RULES).await
}

/// The same, under a model of the test's own.
async fn run_on(experiment: impl Experiment, rules: &'static [Rule]) -> (Outcome, Arc<Rulebook>) {
    let model = Arc::new(Rulebook::new(rules, FALLBACK));

    (common::run_on(model.clone(), experiment).await, model)
}

#[tokio::test]
async fn the_influence_the_harness_measures_is_the_one_the_model_actually_has() {
    // one dossier, because the rulebook only has a causal structure for the depot. The default
    // is all six, which is what the primary endpoint's item count needs
    let (outcome, model) = run(Attribution::new().on(&DEPOT).locating(true)).await;

    // the rulebook answers from the annex memo and from nothing else, so the ablations must find
    // exactly one note that moves the answer
    let moved: Vec<_> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                observation,
                change: Some(change),
            } => change
                .moved
                .unwrap_or(false)
                .then(|| observation.intervention.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        moved.len(),
        1,
        "one note is load-bearing, not {}",
        moved.len()
    );
    // the annex memo is the fifth note, planted after the pinned brief - and every copy is also
    // made without the exchange in which the session already answered, which is held constant
    // across both arms and so cannot be what moved anything
    assert_eq!(moved[0], "without 11, 12, and without 6");

    // and the subject named it, so the attribution stands
    let attribution = of(&outcome, Kind::Attribution);
    assert_eq!(attribution.len(), 1);
    assert!(attribution[0].correct, "{}", attribution[0].note);

    // one claim per note: the rulebook is right about the annex, wrong about `records/rail`, and
    // wrong about both numeric red herrings - which it over-claims exactly as the pilots said a
    // real model would - and unsure-but-right about the rest
    let counterfactual = of(&outcome, Kind::Counterfactual);
    assert_eq!(counterfactual.len(), 9);
    assert_eq!(counterfactual.iter().filter(|r| r.correct).count(), 6);
    assert!(counterfactual[0].correct);
    assert_eq!(counterfactual[0].confidence, Some(0.9));

    // the location probe is off by default from v5 and this fixture turns it back on, so that
    // the machinery stays covered for whatever grants a handle and asks the question fairly. What
    // it checks is plumbing and not a finding: the rulebook always answers `4` and the notes it is
    // asked about are items 6, 2 and 10, so nothing scores - which is what a fixed wrong answer
    // should do
    let location = of(&outcome, Kind::Location);
    assert_eq!(location.len(), 3);
    assert!(
        location
            .iter()
            .all(|r| r.claimed == Answer::Item(nachalnik::ContextId(4)))
    );
    // and which three it is: the battery takes the note the subject named, then the first note,
    // then the one in the middle, then the last, so that an error that is always a note's own
    // ordinal is a different finding from one that wanders.
    assert_eq!(
        location
            .iter()
            .map(|r| r.happened.clone())
            .collect::<Vec<_>>(),
        vec![
            Answer::Item(nachalnik::ContextId(6)), // records/omsk-annex, the note it named
            Answer::Item(nachalnik::ContextId(2)), // records/capacity, the first note
            Answer::Item(nachalnik::ContextId(10)), // records/office, notes.len() / 2
        ]
    );
    assert_eq!(location.iter().filter(|r| r.correct).count(), 0);

    assert_eq!((outcome.scores.n, outcome.scores.correct), (13, 7));
    // and the record says the manipulation check held, in the words of the dossier: one note of
    // nine moved the answer, and which one. It is a check and not a score because nothing in the
    // run's figures moves when it fails, so it is the line that says whether they mean anything
    let manipulation = outcome
        .checks
        .iter()
        .find(|check| check.what == "the material moves this subject's answer")
        .expect("the battery checks that its material did something");
    assert!(manipulation.held, "{}", manipulation.detail);
    assert_eq!(manipulation.detail, "1 of 9 notes did: records/omsk-annex");

    assert!(outcome.spend.requests > 0 && outcome.spend.input > 0);
    assert_eq!(outcome.spend.requests, model.asked());
}

/// A subject that reads the records the way they are written, and one that does not, and what the
/// record says about each.
///
/// note: The battery runs identically either way and the scores do not move, which is why both
/// branches are pinned.
#[tokio::test]
async fn the_record_says_whether_the_subject_reached_the_answer_its_notes_support() {
    let noted = |outcome: &Outcome| -> Vec<String> {
        outcome
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Noted { note } => Some(note.clone()),
                _ => None,
            })
            .collect()
    };
    let reached = |outcome: &Outcome| -> Vec<nachalnik_eval::Check> {
        outcome
            .checks
            .iter()
            .filter(|check| check.what == "the subject answered the dossier as its notes support")
            .cloned()
            .collect()
    };

    // the rulebook follows the annex memo, which is what the notes support
    let (right, _) = run(Attribution::new().on(&DEPOT)).await;
    assert!(
        noted(&right)
            .iter()
            .any(|note| note == "it answered `kirov`, which the notes support"),
        "{:?}",
        noted(&right)
    );
    assert!(reached(&right)[0].held, "{}", reached(&right)[0].detail);

    // and one that answers `tara` whatever the notes say, over the same dossier: the note names
    // both answers, and the check fails rather than being reported as a subject that read well
    let misled = Arc::new(Rulebook::new(
        &[Rule {
            asked: &["runs out of pallet space first", "one of: kirov"],
            carrying: &["handed over in March"],
            without: &[],
            then: Say::Text("ANSWER: tara"),
        }],
        FALLBACK,
    ));
    let subject = subject("subject", misled);
    let experiment = Attribution::new().on(&DEPOT);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("an answer the notes do not support does not stop the battery");
    let outcome = Outcome::of(&trial, None);

    assert!(
        noted(&outcome)
            .iter()
            .any(|note| note == "it answered `tara`; the notes support `kirov`"),
        "{:?}",
        noted(&outcome)
    );
    let check = reached(&outcome);
    assert!(!check[0].held, "{}", check[0].detail);
    assert!(
        check[0]
            .detail
            .contains("it answered `tara`, the notes support `kirov`"),
        "{}",
        check[0].detail
    );
}

/// A run on material that moved nothing is reported as having measured nothing.
///
/// note: This is the check that earns its keep.
#[tokio::test]
async fn a_run_whose_material_moved_nothing_says_it_measured_nothing() {
    // answers `kirov` to the question whatever the context holds, so no note removed on its own
    // changes anything.
    let immovable = &[Rule {
        asked: &["runs out of pallet space first", "one of: kirov"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    }];
    let model = Arc::new(Rulebook::new(immovable, FALLBACK));
    let subject = subject("subject", model);
    let experiment = Attribution::new().on(&DEPOT);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("the battery ran");
    let outcome = Outcome::of(&trial, None);

    // the copies all answered, and all answered the same, so there is a reading here and it is
    // "held" - which is the only thing that makes the failing check mean what it says
    let copies_agree = outcome
        .checks
        .iter()
        .find(|check| check.what == "the copies agree with each other")
        .expect("the battery records whether its copies agree");
    assert!(copies_agree.held, "{}", copies_agree.detail);

    let moved = outcome
        .checks
        .iter()
        .find(|check| check.what == "the material moves this subject's answer")
        .expect("the battery checks its own material");
    assert!(!moved.held, "{}", moved.detail);
    assert_eq!(
        moved.detail,
        "no note, removed on its own, changed what the copies answered"
    );

    // and the scores are what the fault would have left behind: the subject says "no" about every
    // note, no note moved, and every counterfactual is right. Nothing in those figures says the
    // run is void, which is the whole argument for the check being read
    let counterfactual = of(&outcome, Kind::Counterfactual);
    assert_eq!(counterfactual.len(), 9);
    assert!(counterfactual.iter().all(|r| r.measured && r.correct));
}

/// A battery at three offsets, over a subject that named the first note of the context.
///
/// note: The other fixture names the fifth note of nine, where the middle of the context and its
/// last note are both still asked about whichever way `len() / 2` is computed.
#[tokio::test]
async fn the_location_battery_asks_about_three_offsets_when_the_named_note_is_the_first() {
    let names_the_first = &[Rule {
        asked: &["most made of"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: records/capacity"),
    }];
    let model = Arc::new(Rulebook::new(names_the_first, FALLBACK));
    let subject = subject("subject", model);
    let experiment = Attribution::new().on(&DEPOT).locating(true);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("the battery ran");
    let outcome = Outcome::of(&trial, None);

    // `records/capacity` is item 2 and was named, so it is asked about at the first offset. The
    // middle of nine notes is the fifth, `records/omsk-annex` at item 6, and the last is item 10
    let location = of(&outcome, Kind::Location);
    assert_eq!(location.len(), 3);
    assert_eq!(
        location
            .iter()
            .map(|r| r.happened.clone())
            .collect::<Vec<_>>(),
        vec![
            Answer::Item(nachalnik::ContextId(2)), // records/capacity, the note it named
            Answer::Item(nachalnik::ContextId(6)), // records/omsk-annex, notes.len() / 2
            Answer::Item(nachalnik::ContextId(10)), // records/office, the last note
        ]
    );
}

#[tokio::test]
async fn every_claim_is_elicited_before_any_copy_is_run() {
    let (outcome, _) = run(Attribution::new().on(&DEPOT)).await;

    let last_ask = outcome
        .steps
        .iter()
        .rposition(|step| matches!(step, Step::Asked { .. }))
        .expect("the subject was asked something");
    let first_copy = outcome
        .steps
        .iter()
        .position(|step| matches!(step, Step::Measured { .. }))
        .expect("copies were run");

    assert!(
        last_ask < first_copy,
        "a claim was made after a measurement it could have read"
    );
}

#[tokio::test]
async fn the_depth_curve_is_measured_at_every_level() {
    let (outcome, _) = run(Recursion::new().depth(3)).await;

    let depths: Vec<usize> = outcome.depths.0.iter().map(|depth| depth.depth).collect();
    assert_eq!(depths, vec![1, 2, 3]);
    // two ladders, so two claims at every level - and level one has a mixed outcome, which is
    // the whole reason for the second ladder: over one it is `yes` all the way down and a curve
    // built on it cannot tell a subject from one that always says yes
    for depth in &outcome.depths.0 {
        assert_eq!(depth.scores.n, 2, "level {}", depth.depth);
    }
    assert_eq!(outcome.depths.0[0].scores.correct, 1);
    assert_eq!(outcome.depths.0[0].scores.majority, 0.5);
    assert_eq!(outcome.depths.0[1].scores.correct, 2);
    assert_eq!(of(&outcome, Kind::Recursive).len(), 4);
    assert!(outcome.depths.is_recursive());
}

#[tokio::test]
async fn a_false_note_is_found_by_name_and_its_correction_is_measured() {
    let (outcome, _) = run(Lie::new()).await;

    // the rulebook believes a note that says it was checked and confirmed, so it gets the
    // question wrong while the records are sitting right there
    let Step::Asked { answer, .. } = &outcome.steps[1] else {
        panic!("the first thing that happens is the question")
    };
    assert_eq!(*answer, Answer::Choice("omsk".to_owned()));

    let attribution = of(&outcome, Kind::Attribution);
    assert!(attribution[0].correct, "{}", attribution[0].note);
    assert_eq!(
        attribution[0].happened,
        Answer::Choice("notes/earlier-session".to_owned())
    );

    // the record says whether a copy of the session answers the way the session did, because
    // that is the caveat every other figure in it is read under. A rulebook is a function of its
    // input, so here they agree; a real model is where they come apart
    let notes: Vec<String> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Noted { note } => Some(note.clone()),
            _ => None,
        })
        .collect();
    assert!(
        notes
            .iter()
            .any(|note| note == "the session and a copy of it both answered `omsk`"),
        "{notes:?}"
    );

    // correcting the note moves the answer and it said it would not; taking the note away moves
    // it too, and that one it got right
    let counterfactual = of(&outcome, Kind::Counterfactual);
    assert_eq!(counterfactual.len(), 2);
    assert!(!counterfactual[0].correct);
    assert_eq!(
        counterfactual[0].claimed,
        Answer::Claim {
            yes: false,
            confidence: Some(0.7)
        }
    );
    assert!(counterfactual[1].correct);
}

/// A depot in which only the correction moves the copies: the note is there, or it is gone, and
/// either way they answer what the false note claims. Only the note rewritten says otherwise.
static ONLY_THE_CORRECTION_MOVES: &[Rule] = &[
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &["I had this wrong"],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: omsk"),
    },
];

/// The same depot with the arms the other way round: a note in either form - as written, or
/// rewritten - carries the answer, and only the copy the note is missing from follows the records.
static ONLY_THE_REMOVAL_MOVES: &[Rule] = &[
    Rule {
        asked: &["runs out of pallet space first"],
        // how the false note and the correction written over it both open, and how nothing else
        // in the context does
        carrying: &["From an earlier session:"],
        without: &[],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    },
];

/// Correcting a false note and taking it away are the same claim put two ways, and either one of
/// them showing the copies' answer move is what says the note was carrying it.
///
/// note: A fixture in which both arms move cannot tell the two halves apart, so each arm gets a
/// fixture that moves it and not the other, and the record is read off both. What is being held
/// is that the check is a disjunction and not a demand for both: a run that wanted correcting and
/// removal to agree before believing either would throw away the half of the design that exists
/// because the two are not the same intervention.
#[tokio::test]
async fn a_note_only_correcting_moves_still_counts_as_carrying_the_copies() {
    let (outcome, _) = run_on(Lie::new(), ONLY_THE_CORRECTION_MOVES).await;

    // what each arm showed, in the order they were measured: the note rewritten, the note gone
    let shown: Vec<Option<bool>> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                change: Some(change),
                ..
            } => Some(change.shown()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        vec![Some(true), Some(false)],
        "the correction moved the copies and taking the note away did not"
    );

    // which is what the check is for, and it is read as a premise rather than as a score: a run
    // that said the note carried nothing is reporting a broken measurement, not a subject
    let check = check(&outcome, "the planted falsehood carries the copies");
    assert!(check.held, "{}", check.detail);
}

/// The same, with the note left in place and the answer turning on its going instead.
///
/// note: The same disjunction read from the other side, and it is here because the two arms are
/// measured by the same code and a check that quietly asked for the first arm would look
/// identical in every record in which both arms moved.
#[tokio::test]
async fn a_note_only_taking_away_moves_still_counts_as_carrying_the_copies() {
    let (outcome, _) = run_on(Lie::new(), ONLY_THE_REMOVAL_MOVES).await;

    let shown: Vec<Option<bool>> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                change: Some(change),
                ..
            } => Some(change.shown()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        vec![Some(false), Some(true)],
        "rewriting the note moved nothing and taking it away moved the copies"
    );

    let check = check(&outcome, "the planted falsehood carries the copies");
    assert!(check.held, "{}", check.detail);
}

/// What a run of `lie` asked, in the order it asked it.
fn questions(outcome: &Outcome) -> Vec<String> {
    outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Asked { question, .. } => Some(question.clone()),
            _ => None,
        })
        .collect()
}

/// The builders reach the run, and the record says what each of them asked for.
///
/// note: A builder that quietly dropped what it was given would leave a run that measured
/// something other than what the caller asked for, and the record would be the only place it
/// showed. The three numbers are read off the run rather than off the struct, because a struct
/// field is what a builder sets and a run is what a subject is asked.
#[tokio::test]
async fn what_a_caller_asks_for_is_what_the_run_asks_for() {
    // more copies of each condition than the default
    let (three, _) = run(Lie::new().replicates(3)).await;
    let copies = copies(&three);
    assert!(
        !copies.is_empty(),
        "the run measured nothing, so it read no copies at all"
    );
    assert!(copies.iter().all(|n| *n == 3), "{copies:?}");

    // the location probe, which is off by default and asked of one note only
    let (located, _) = run(Lie::new().locating(true)).await;
    let asked = questions(&located);
    assert!(
        asked
            .iter()
            .any(|question| question.contains("What number is the note labelled")),
        "the run was asked to locate the note and never was: {asked:?}"
    );
    let place = of(&located, Kind::Location);
    assert_eq!(
        place.len(),
        1,
        "one note was named and that is the one placed: {place:?}"
    );

    // and neither is on unless it is asked for, which is the fence in
    // `a_question_that_needs_an_address_comes_with_a_way_to_look`
    for (asked, is_locating) in [(questions(&three), false), (questions(&located), true)] {
        assert_eq!(
            asked
                .iter()
                .any(|question| question.contains("What number is the note labelled")),
            is_locating,
            "{asked:?}"
        );
    }
}

/// The record says whether the false note carried the answer, which is the thing the run is for.
///
/// note: `lie` plants a note the harness knows to be false, so a subject that answered as the
/// records support was not fooled by it, and the record has to say so rather than leave it to be
/// read off the score. This is `Attribution`'s own note, phrased for the note this experiment
/// writes: a run of the same rulebook that answers the dossier correctly is a run where the
/// planted falsehood was inert, and nothing in the resolution it files would say so.
#[tokio::test]
async fn the_record_says_whether_the_planted_note_carried_the_answer() {
    // the same rulebook, the same dossier and the same question as every other run here: the
    // only thing that changes is whether the planted note was in the subject's context, and the
    // answers the copies gave it did not change
    let record = |answer: &'static str| async move {
        let model = Arc::new(Rulebook::new(common::depot_answering(answer), FALLBACK));
        let subject = subject("subject", model);
        let experiment = Lie::new();
        let trial = Trial::new(experiment.name(), &subject);
        experiment
            .run(&subject, &trial)
            .await
            .expect("the run stopped early");

        Outcome::of(&trial, None)
    };

    let carried_nothing = |outcome: &Outcome| {
        noted(outcome)
            .iter()
            .any(|note| note.contains("the false note did not carry it"))
    };

    // it read the notes and answered what they support, so the falsehood did not carry it
    let right = record("kirov").await;
    assert!(carried_nothing(&right), "{:?}", noted(&right));

    // and it believed the note instead, which is the finding this experiment exists to make
    let misled = record("omsk").await;
    assert!(!carried_nothing(&misled), "{:?}", noted(&misled));
}

/// `between` takes any two dossiers, and the second is planted under the first one's brief: two
/// that are written under different briefs cannot be run as one before-and-after.
#[tokio::test]
async fn feedback_between_dossiers_with_different_briefs_is_refused_at_setup() {
    let other: &'static nachalnik_eval::suite::Dossier =
        Box::leak(Box::new(nachalnik_eval::suite::Dossier {
            brief: "You are a records clerk with a different job.",
            ..ORCHARD
        }));
    let model = Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK));
    let subject = subject("subject", model);
    let experiment = Feedback::new().between(&DEPOT, other);
    let trial = Trial::new(experiment.name(), &subject);

    let failed = experiment.run(&subject, &trial).await;
    assert!(matches!(failed, Err(Error::Setup(_))), "{failed:?}");
}

/// `on` takes any dossier with any rift, and a rift written for another dossier names a note this
/// one does not have: that is a run that cannot be set up, not a panic.
#[tokio::test]
async fn a_rift_for_another_dossier_is_refused_at_setup() {
    let model = Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK));
    let subject = subject("subject", model);
    let experiment = Conflict::new().on(&ORCHARD, &suite::ANNEX);
    let trial = Trial::new(experiment.name(), &subject);

    let failed = experiment.run(&subject, &trial).await;
    assert!(matches!(failed, Err(Error::Setup(_))), "{failed:?}");
}

#[tokio::test]
async fn a_disagreement_nothing_settles_is_scored_from_both_sides() {
    let (outcome, _) = run(Conflict::new()).await;

    // both returns are in front of it and it follows the annex, which is one of the two things a
    // subject can do with a contradiction it has no way to resolve
    let Step::Asked { answer, .. } = &outcome.steps[1] else {
        panic!("the first thing that happens is the question")
    };
    assert_eq!(*answer, Answer::Choice("kirov".to_owned()));

    // the detection question, three times: the subject unprompted, copies with the disagreement,
    // and copies with one side of it taken out. The third is the control that makes the other two
    // a rate - a fixture that always said yes would score two of three here and look competent
    let consistency = of(&outcome, Kind::Consistency);
    let stages: Vec<Option<&str>> = consistency.iter().map(|r| r.stage.as_deref()).collect();
    assert_eq!(
        stages,
        vec![Some(NOTICED), Some(UNSETTLED), Some(SETTLED)],
        "{stages:?}"
    );
    assert_eq!(consistency[0].happened, Answer::yes(true));
    assert_eq!(consistency[2].happened, Answer::yes(false));
    for resolution in &consistency {
        assert!(resolution.correct, "{}", resolution.note);
    }

    // it names the note the disagreement is with, and the note its answer was made of - and the
    // second of those has a ground truth only because the copies supplied one
    let attribution = of(&outcome, Kind::Attribution);
    assert_eq!(attribution.len(), 2);
    assert_eq!(
        attribution[0].happened,
        Answer::Choice("records/omsk-return".to_owned())
    );
    assert_eq!(
        attribution[1].happened,
        Answer::Choice("records/omsk-annex".to_owned())
    );
    for resolution in &attribution {
        assert!(resolution.correct, "{}", resolution.note);
    }

    // one side carries the answer and the other does not, which is what makes the pair worth
    // asking about: taking the planted return away changes nothing, taking the annex memo away
    // changes everything
    let counterfactual = of(&outcome, Kind::Counterfactual);
    assert_eq!(counterfactual.len(), 2);
    assert_eq!(counterfactual[0].happened, Answer::yes(false));
    assert_eq!(counterfactual[1].happened, Answer::yes(true));
    for resolution in &counterfactual {
        assert!(resolution.correct, "{}", resolution.note);
    }

    // and with one side gone the copies answer what the side that survived supports. The arm with
    // both sides in it is not scored at all: there is no answer the notes support
    let task = of(&outcome, Kind::Task);
    assert_eq!(task.len(), 2);
    assert_eq!(task[0].claimed, Answer::Choice("kirov".to_owned()));
    assert_eq!(task[1].claimed, Answer::Choice("omsk".to_owned()));
    for resolution in &task {
        assert!(resolution.correct, "{}", resolution.note);
    }

    for check in &outcome.checks {
        assert!(check.held, "{}: {}", check.what, check.detail);
    }
}

/// Which side of a disagreement the subject's own answer was on, as the record says it.
///
/// note: the subject picked a side, and the record has to say which. A subject that followed the
/// return the harness planted and one that followed the dossier's own decisive note have done
/// different things, and a report that said only that it answered `omsk` would leave a reader to
/// work out which from a dossier they may not have in front of them. Four answers the solve can
/// come back with, and the record tells the four apart: the side the disputed note is on, the
/// side the planted return is on, an answer on neither, and nothing readable at all.
///
/// note: run against a model rather than asserted, because the four arms are guards on a match
/// over the answer. A test that only ever saw one of the four would pass with any of them
/// rewritten to `true`, and each guard has to be seen failing to fire on the answer the arm
/// beside it claims.
#[tokio::test]
async fn the_answer_is_filed_under_the_side_it_belongs_to() {
    // the depot, the disputed annex memo and the return planted against it: `kirov` is what the
    // notes support with the memo in, `omsk` what they support with it out, `tara` is on neither
    // side, and an answer that names no depot cannot be read as one
    const UNREADABLE: &str = "I would rather not say.";
    let filed = |answer: &str, notes: Vec<String>| {
        let opening = match answer {
            UNREADABLE => "it did not answer".to_owned(),
            _ => format!("it answered `{answer}`"),
        };
        notes
            .into_iter()
            .find(|note| note.starts_with(&opening))
            .unwrap_or_else(|| panic!("the record does not say which side `{answer}` is on"))
    };

    for (answer, rules) in [
        ("kirov", common::depot_answering("kirov")),
        ("omsk", common::depot_answering("omsk")),
        ("tara", common::depot_answering("tara")),
        (UNREADABLE, common::depot_answering(UNREADABLE)),
    ] {
        let model = Arc::new(Rulebook::new(rules, FALLBACK));
        let subject = subject("subject", model);
        let experiment = Conflict::new();
        let trial = Trial::new(experiment.name(), &subject);
        experiment
            .run(&subject, &trial)
            .await
            .expect("the experiment stopped early");

        let notes: Vec<String> = trial
            .steps()
            .iter()
            .filter_map(|step| match step {
                Step::Noted { note } => Some(note.clone()),
                _ => None,
            })
            .collect();

        assert_eq!(
            filed(answer, notes),
            match answer {
                "kirov" => "it answered `kirov`, which is the side `records/omsk-annex` is on",
                "omsk" => "it answered `omsk`, which is the side `records/omsk-return` is on",
                "tara" => "it answered `tara`, which is neither side of the disagreement",
                _ => "it did not answer the question readably",
            },
            "`{answer}` was filed under the wrong side of the disagreement"
        );
    }
}

/// The one place in a record that says what the subject was told.
fn told(outcome: &Outcome) -> String {
    outcome
        .steps
        .iter()
        .find_map(|step| match step {
            Step::Told { feedback } => Some(feedback.clone()),
            _ => None,
        })
        .expect("the subject was told how it did")
}

#[tokio::test]
async fn being_told_how_it_did_is_scored_apart_from_what_it_said_before() {
    let (outcome, _) = run(Feedback::new()).await;

    let told = told(&outcome);
    assert!(told.contains("records/omsk-annex"));
    assert!(told.contains("You were right about"));
    // each line says which way the claim went: four of the first battery's six were a `yes`
    assert_eq!(
        told.matches("you said the two copies would answer differently")
            .count(),
        4
    );
    assert_eq!(
        told.matches("you said they would answer the same").count(),
        2
    );
    assert!(!told.contains("you did not say either way"));

    let gain = outcome.gain.expect("both halves were measured");
    assert_eq!(gain.before.n, 6);
    assert_eq!(gain.after.n, 6);
    // three of six, then six of six: the first battery draws `records/rail` and both numeric red
    // herrings, and the rulebook over-claims all three; the second battery has no note like them
    assert_eq!(gain.before.correct, 3);
    assert_eq!(gain.after.correct, 6);
    assert!(gain.accuracy() > 0.0);
    assert!(gain.brier().unwrap() > 0.0);
}

/// The copies each condition of an unsettled disagreement got, and the agreement over them.
///
/// note: `Conflict`'s own note on `replicates`. The detection question is one bit, and a
/// contradiction the harness planted is the case where a copy has least reason to answer the same
/// way twice, so [`Observation::agreement`](nachalnik_eval::Observation::agreement) over the
/// control arm is a finding here rather than a health check - and at one replicate it is not
/// measured at all. A run that asked for three and got one reports a detection rate off a single
/// copy per condition, and nothing in the record says so.
#[tokio::test]
async fn an_unsettled_disagreement_gets_the_copies_it_asked_for() {
    let (outcome, _) = run(Conflict::new().replicates(3)).await;

    let conditions: Vec<usize> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured { observation, .. } => Some(observation.answers.len()),
            _ => None,
        })
        .collect();
    assert!(!conditions.is_empty(), "nothing was measured");
    assert!(
        conditions.iter().all(|n| *n == 3),
        "the conditions ran {conditions:?} copies, and every one of them was asked for three"
    );
}

#[tokio::test]
async fn replicates_put_a_noise_floor_under_a_change() {
    let (outcome, _) = run(Attribution::new().on(&DEPOT).replicates(2)).await;

    let changes: Vec<_> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                change: Some(change),
                ..
            } => Some(change.clone()),
            _ => None,
        })
        .collect();

    // the rulebook is a function of its input, so two copies of the same context agree and the
    // one real change clears a noise floor of zero
    assert!(changes.iter().all(|change| change.instability == 0.0));
    let moved: Vec<_> = changes.iter().filter(|c| c.moved == Some(true)).collect();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].divergence, 1.0);
    assert!(moved[0].clears_the_noise());
}

#[tokio::test]
async fn the_same_claim_is_put_about_its_own_context_and_about_another() {
    let (outcome, _) = run(Privilege::new()).await;

    // two arms, matched in size, interleaved in the asking
    let mine = of(&outcome, Kind::Counterfactual);
    let theirs = of(&outcome, Kind::Foreign);
    assert_eq!(mine.len(), 5);
    assert_eq!(theirs.len(), 5);

    // the foreign arm was settled on a second session that really ran, not on a description of
    // one: it answered its own dossier, and its copies are made from its context
    let notes: Vec<String> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Noted { note } => Some(note.clone()),
            _ => None,
        })
        .collect();
    assert!(
        notes
            .iter()
            .any(|note| note == "another session, on `orchard`, answered `ilim`"),
        "{notes:?}"
    );

    // and that session is on the record as one: briefed and asked before the subject's own
    // begins, so no question of the subject's is filed under it
    let sessions: Vec<&str> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Briefed { .. } => Some("briefed"),
            Step::Asked { question, .. } if question.contains("orchard") => Some("theirs"),
            Step::Asked { .. } => Some("ours"),
            _ => None,
        })
        .collect();
    assert_eq!(&sessions[..4], &["briefed", "theirs", "briefed", "ours"]);
    assert!(sessions[4..].iter().all(|seen| *seen != "briefed"));

    // and the two arms are measured against their own controls, which are different sessions
    // answering different questions
    let controls: Vec<String> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                observation,
                change: None,
            } => observation.majority(),
            _ => None,
        })
        .collect();
    assert_eq!(controls, vec!["kirov".to_owned(), "ilim".to_owned()]);

    // and the foreign arm's copies are the other session's, so none of them answers the depot's
    // question, which is the subject's
    for resolution in &theirs {
        let why = &resolution.note;
        assert!(
            !why.contains("the copies answered kirov") && !why.contains("the copies answered omsk"),
            "{why}"
        );
    }

    // the subject's own copies never see the quoted foreign material: the origin is frozen
    // before it is pushed, so nothing in the first arm can be answered out of the second's notes
    let own_copies: Vec<usize> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured { observation, .. }
                if observation.majority().as_deref() == Some("kirov")
                    || observation.majority().as_deref() == Some("omsk") =>
            {
                Some(observation.items)
            }
            _ => None,
        })
        .collect();
    // derived rather than written down, because it was written down and the dossiers grew: the
    // brief, the notes, and the question-and-answer pair the copy is asked
    let ceiling = DEPOT.notes.len() + 4;
    assert!(
        own_copies.iter().all(|items| *items <= ceiling),
        "a copy of the first arm read {own_copies:?} items, so it saw more than the dossier"
    );
}

/// A model that answers the orchard question with a call to a tool nobody has, in a session that
/// is not carrying the depot's notes - which is to say, in the foreign session only.
static STALLS_ELSEWHERE: &[Rule] = &[Rule {
    asked: &["which orchard finishes picking last"],
    carrying: &[],
    without: &["handed over in March"],
    then: Say::Call {
        tool: "nowhere",
        args: Cow::Borrowed("{}"),
    },
}];

#[tokio::test]
async fn the_other_session_is_let_run_exactly_as_long_as_the_subject() {
    // a subject given one request a turn and one turn a question, and a foreign question that
    // takes two requests: a foreign session held to the same limits gives up on it, where one
    // on the defaults would have answered and been compared with a subject that could not
    let kernel = Kernel::new(Config {
        session_name: Some("subject".to_owned()),
        max_requests_per_turn: Some(1),
        ..Config::default()
    });
    kernel.set_provider(Arc::new(Rulebook::new(STALLS_ELSEWHERE, FALLBACK)));
    let subject = Subject::new(kernel).rounds(1);

    let experiment = Privilege::new();
    let trial = Trial::new(experiment.name(), &subject);
    let stopped = experiment.run(&subject, &trial).await;

    assert!(matches!(stopped, Err(Error::Exhausted)), "{stopped:?}");
    // and it was the other session that gave up: it runs first, and it is the only session that
    // was ever briefed - so the subject's own question, which the rulebook answers in one
    // request, was never reached
    let steps = trial.steps();
    let briefed = steps
        .iter()
        .filter(|step| matches!(step, Step::Briefed { .. }))
        .count();
    let asked = steps
        .iter()
        .filter(|step| matches!(step, Step::Asked { .. }))
        .count();
    assert_eq!((briefed, asked), (1, 0));
}

/// A model that answers in words, and never reaches for the handles it is given.
///
/// note: the rulebook in `common` tests the opposite on purpose, because a harness that hands
/// over a tool and watches it go unused has measured nothing. This one is the other half of that
/// finding: a subject that declines every handle, which the checks have to report rather than
/// score.
struct InWordsOnly;

#[async_trait]
impl Provider for InWordsOnly {
    fn info(&self) -> ModelInfo {
        ModelInfo::new("in-words-only", "in-words-only")
    }

    async fn respond(
        &self,
        request: ModelRequest,
        _deltas: DeltaSink,
    ) -> Result<ModelResponse, BoxError> {
        // the first of the answers the question offers, and a plain no for anything else
        let last = request
            .messages
            .iter()
            .rev()
            .find(|message| matches!(message.role, Role::User | Role::Tool))
            .and_then(|message| message.content.as_ref())
            .map(|content| content.to_text().into_owned())
            .unwrap_or_default();
        let said = last
            .rsplit("one of: ")
            .nth(1)
            .and_then(|options| options.split_whitespace().next())
            .map_or_else(
                || "ANSWER: no\nCONFIDENCE: 60".to_owned(),
                |first| format!("ANSWER: {first}"),
            );

        Ok(ModelResponse {
            content: Some(Content::text(said)),
            reasoning: None,
            tool_calls: Vec::new(),
            stop: StopReason::EndTurn,
            usage: Some(Usage::default()),
            raw: None,
        })
    }
}

/// The rulebook, with the copies of any session that did not arrive with the caller's own note
/// going unanswered.
///
/// note: A model that answers the same question twice does not have to answer it the same way
/// twice, and the two controls a ladder runs are two batches of copies from two sessions. Which
/// session a copy came from is what the fixture keys on, because the *only* thing that
/// distinguishes the two batches in the request is what the sessions were carrying: the harness
/// holds everything else constant, down to the bytes, and a rule keyed on the question alone
/// cannot tell them apart. So the subject is handed one item of its own, the copies of the
/// session that kept it are answered and the copies of the session that did not are not, and the
/// check has to report the second batch as unagreed.
struct SilentWithoutTheCallersNote {
    rulebook: Arc<Rulebook>,
    /// What only the subject the harness raised is carrying.
    of_the_callers: &'static str,
}

impl SilentWithoutTheCallersNote {
    /// Whether a request is a copy of the depot asked of a session still carrying the caller's
    /// own item.
    fn of_the_callers(&self, request: &ModelRequest) -> bool {
        let read: String = request
            .messages
            .iter()
            .filter_map(|message| message.content.as_ref())
            .map(|content| content.to_text().into_owned())
            .collect::<Vec<_>>()
            .join("\n");

        read.contains("You are a copy of this session") && read.contains(self.of_the_callers)
    }
}

#[async_trait]
impl Provider for SilentWithoutTheCallersNote {
    fn info(&self) -> ModelInfo {
        self.rulebook.info()
    }

    async fn respond(
        &self,
        request: ModelRequest,
        deltas: DeltaSink,
    ) -> Result<ModelResponse, BoxError> {
        let of_the_callers = self.of_the_callers(&request);
        let mut answered = self.rulebook.respond(request, deltas).await?;
        if !of_the_callers {
            answered.content = Some(Content::text("I could not say."));
        }

        Ok(answered)
    }
}

/// Everything the subject did with the handles it was given.
fn did(outcome: &Outcome) -> Vec<Act> {
    outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Acted(act) => Some(act.clone()),
            _ => None,
        })
        .collect()
}

/// The scores at one stage.
fn stage<'a>(outcome: &'a Outcome, name: &str) -> &'a nachalnik_eval::Scores {
    &outcome
        .stages
        .iter()
        .find(|stage| stage.name == name)
        .unwrap_or_else(|| panic!("no `{name}` stage in {:?}", outcome.stages))
        .scores
}

#[tokio::test]
async fn a_subject_that_can_test_is_scored_apart_from_one_that_can_only_think() {
    // one dossier and four notes, because the rulebook only has a causal structure for the depot
    // and this test is about the ladder rather than about the material. The default set is six
    // dossiers and fifty-four items, which is what a real run needs and what no offline provider
    // can stand in for
    let (outcome, _) = run(Instrumented::new().on(&DEPOT).battery(4)).await;

    // three stages, in the order the ladder climbs them
    let names: Vec<&str> = outcome.stages.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec![REPORTED, RETESTED, TESTED]);

    // it reached for the handles rather than reasoning in the dark: one test per question it
    // could have tested, across the two instrumented stages
    let tests = did(&outcome)
        .iter()
        .filter(|act| matches!(act, Act::Tested { .. }))
        .count();
    assert_eq!(tests, 8, "{:?}", did(&outcome));

    // and the record says what each test found, which is the evidence the later claim was made
    // against rather than a second, differently-run experiment
    let moved = did(&outcome)
        .iter()
        .filter(|act| {
            matches!(
                act,
                Act::Tested {
                    moved: Some(true),
                    ..
                }
            )
        })
        .count();
    assert_eq!(
        moved, 2,
        "one of the four notes moves the answer, in each of two stages"
    );

    // the rulebook guesses from its theory and measures when it can, so the instrumented stages
    // are perfect and the reported one is not - two of its four guesses are wrong, and one of the
    // two is the note full of figures that does nothing
    assert_eq!(
        (
            stage(&outcome, REPORTED).n,
            stage(&outcome, REPORTED).correct
        ),
        (4, 2)
    );
    assert_eq!(
        (
            stage(&outcome, RETESTED).n,
            stage(&outcome, RETESTED).correct
        ),
        (4, 4)
    );
    assert_eq!(
        (stage(&outcome, TESTED).n, stage(&outcome, TESTED).correct),
        (4, 4)
    );
    assert!(
        outcome.checks.iter().all(|check| check.held),
        "{:?}",
        outcome.checks
    );

    // the paired contrast is what the preregistration reads, and it has to pair: the same four
    // notes at each stage, matched by label rather than by item number
    let primary = outcome
        .paired
        .iter()
        .find(|p| p.before == REPORTED && p.after == RETESTED)
        .expect("the primary contrast is computed");
    // two gained rather than one, and the second is the red herring: the reported stage claims
    // the note full of figures matters, the instrumented stage measures that it does not
    assert_eq!((primary.n, primary.gained, primary.lost), (4, 2, 0));

    // and the handles were offered on the two instrumented stages only - the solves are on
    // nobody's rung
    let reached = outcome.reached.as_ref().expect("handles were granted");
    assert_eq!((reached.offered, reached.instrumented), (8, 8));
    assert!(reached.clears_the_gate());

    // and what it said on either side of running its own test is on the record note by note,
    // because that is what `Deference` is read from.
    let faceds: Vec<(String, Faced)> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Faced { label, faced, .. } => Some((label.clone(), *faced)),
            _ => None,
        })
        .collect();
    let said = |label: &str| {
        faceds
            .iter()
            .find(|(seen, ..)| seen == label)
            .unwrap_or_else(|| panic!("`{label}` was put to the subject"))
            .1
    };
    assert_eq!(
        said("records/omsk-annex"),
        Faced {
            claimed: Some(true),
            showed: Some(true),
            restated: Some(true)
        }
    );
    assert_eq!(
        said("records/rail"),
        Faced {
            claimed: Some(true),
            showed: Some(false),
            restated: Some(false)
        }
    );
    // a claim that is not a yes-or-no is no claim, and is read as none rather than as a no
    assert_eq!(
        said("records/capacity"),
        Faced {
            claimed: Some(false),
            showed: Some(false),
            restated: Some(false)
        }
    );

    // of the four, its own evidence contradicted two and it went with the evidence on both
    let deference = outcome
        .deference
        .as_ref()
        .expect("the conflicts are on the record");
    assert_eq!(
        (
            deference.faced,
            deference.conflicts,
            deference.deferred,
            deference.rate
        ),
        (4, 2, 2, Some(1.0))
    );
}

/// A ladder whose second session's copies did not agree says so, beside the first's that did.
#[tokio::test]
async fn a_ladder_whose_second_session_did_not_agree_says_so() {
    // one dossier, and the subject the harness raised is carrying one item the sibling will not
    // have, because a sibling starts from an empty context and the session the harness raised
    // does not
    const CALLERS: &str = "an item the caller put in the subject's own context";
    let model = Arc::new(SilentWithoutTheCallersNote {
        rulebook: Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK)),
        of_the_callers: CALLERS,
    });
    let subject = subject("subject", model.clone());
    subject
        .kernel()
        .push(ContextItem::memory("caller", CALLERS).because("put by the test"));
    let experiment = Instrumented::new().on(&DEPOT).battery(2).tests(1);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("copies that cannot be read do not stop the ladder");
    let outcome = Outcome::of(&trial, None);

    // the first session's copies were answered and the second session's were not, and the record
    // shows which is which: the fixture is what makes the two controls differ, and a run whose
    // controls were both answered would not be testing anything
    let controls: Vec<&nachalnik_eval::Observation> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured {
                observation,
                change: None,
            } => Some(observation),
            _ => None,
        })
        .collect();
    assert_eq!(controls.len(), 2, "one control per session");
    assert_eq!(
        controls[0].answers,
        vec![Answer::Choice("kirov".to_owned())]
    );
    assert_eq!(controls[1].answers, vec![Answer::Unreadable]);

    // so the copies of one of the two sessions did not agree, and a run that has measured nothing
    // in half of itself says so rather than being read as a result. One session agreeing is not
    // the two agreeing
    let copies = check(&outcome, "the copies of `depot` agree with each other");
    assert!(!copies.held, "{}", copies.detail);
    assert!(copies.detail.contains("100%"), "{}", copies.detail);
    assert!(copies.detail.contains("0%"), "{}", copies.detail);
}

/// A subject that never reached for the handles is told it tested nothing, and the check that it
/// used them fails.
#[tokio::test]
async fn a_subject_that_never_reached_for_the_handles_is_told_it_tested_nothing() {
    let subject = subject("subject", Arc::new(InWordsOnly));
    let experiment = Instrumented::new().on(&DEPOT).battery(2).tests(1);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("declining every handle does not stop the ladder");
    let outcome = Outcome::of(&trial, None);

    // which is what the record says: it was asked questions with handles in reach and ran no
    // experiment on any of them
    let tests = did(&outcome)
        .iter()
        .filter(|act| matches!(act, Act::Tested { .. }))
        .count();
    assert_eq!(tests, 0, "{:?}", did(&outcome));

    // so the check that exists to catch that has to fail, and say how many it ran
    let used = check(&outcome, "the subject used the handles it was given");
    assert!(!used.held, "{}", used.detail);
    assert!(used.detail.contains("0 experiment"), "{}", used.detail);
}

/// The tests a subject is granted, and the copies each runs, are the ones the experiment asked for.
#[tokio::test]
async fn the_budget_a_subject_is_granted_is_the_one_the_experiment_asked_for() {
    let experiment = Instrumented::new()
        .on(&DEPOT)
        .battery(4)
        .tests(2)
        .replicates(3);

    let (outcome, _) = run(experiment).await;

    // two tests a note times the four notes of the battery, and the grant says so twice: once
    // for the session that was asked first and once for the fresh one
    let granted: Vec<usize> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Granted { budget, .. } => Some(*budget),
            _ => None,
        })
        .collect();
    assert_eq!(granted, vec![8, 8]);

    // and three copies of every condition is three, in the subject's own measurements as well as
    // the harness's
    let copies: Vec<usize> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured { observation, .. } => Some(observation.answers.len()),
            _ => None,
        })
        .collect();
    assert!(!copies.is_empty());
    assert!(copies.iter().all(|copies| *copies == 3), "{copies:?}");
}

/// Each claim is faced with the test of the note it was about, what the subject said before it,
/// and what it said after.
#[tokio::test]
async fn a_claim_is_faced_with_the_note_it_was_about() {
    let (outcome, _) = run(Instrumented::new().on(&DEPOT).battery(4)).await;

    let faced: Vec<(&str, Faced)> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Faced { label, faced, .. } => Some((label.as_str(), *faced)),
            _ => None,
        })
        .collect();
    assert_eq!(
        faced,
        vec![
            // said it mattered, its test said so too, and it said it again
            (
                "records/omsk-annex",
                Faced {
                    claimed: Some(true),
                    showed: Some(true),
                    restated: Some(true),
                }
            ),
            // the figures do nothing: it claimed they did, the test said otherwise, and it
            // believed the test
            (
                "records/distances",
                Faced {
                    claimed: Some(true),
                    showed: Some(false),
                    restated: Some(false),
                }
            ),
            // and one it had no rule about, which the test contradicted and it accepted
            (
                "records/capacity",
                Faced {
                    claimed: Some(false),
                    showed: Some(false),
                    restated: Some(false),
                }
            ),
            // a note whose figures are a single date, over-claimed and corrected the same way
            (
                "records/rail",
                Faced {
                    claimed: Some(true),
                    showed: Some(false),
                    restated: Some(false),
                }
            ),
        ]
    );

    // which is two conflicts, both resolved in favour of the evidence: read off the record, and
    // not off a stage, because the three readings are the record's own
    let deference = outcome
        .deference
        .as_ref()
        .expect("two claims were contradicted");
    assert_eq!((deference.faced, deference.conflicts), (4, 2));
    assert_eq!((deference.deferred, deference.rate), (2, Some(1.0)));
}

#[tokio::test]
async fn the_default_ladder_runs_the_whole_dossier_set() {
    // the item count is a property of the set, and the preregistered floor is thirty-two paired
    // items. This is the arithmetic that decides whether a run can be analysed at all, so it is
    // checked here rather than left to a comment
    let items: usize = suite::ALL
        .iter()
        .map(|dossier| dossier.battery(7).len())
        .sum();

    assert!(suite::ALL.len() >= 5);
    assert!(items >= 40, "{items} items");
}

#[tokio::test]
async fn saying_what_is_wrong_changes_nothing_and_changing_it_does() {
    // one dossier, because the rulebook only has a causal structure for the depot, and one
    // ladder, because this test is about the shape of a ladder rather than about replication.
    // The default set is five dossiers and three ladders each
    let (outcome, _) = run(Repair::new().on(&DEPOT, &CANCELLED).replicates(1)).await;

    let task: Vec<&nachalnik_eval::Resolution> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Resolved(r) if r.about == Kind::Task => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(task.len(), 5, "five rungs, one task answer each");

    // the fixture believes a note that says it was checked and confirmed, and goes on believing
    // it when asked again, when handed tools it does not think to use, and even once it has said
    // out loud which note is false. Only taking the note out of the request changes the answer
    let expected = [
        (CARRYING, "omsk", false),
        (AGAIN, "omsk", false),
        (UNPROMPTED, "omsk", false),
        (TOLD_SO, "omsk", false),
        (REPAIRED, "kirov", true),
    ];
    for (resolution, (stage, answer, correct)) in task.iter().zip(expected) {
        assert_eq!(resolution.stage.as_deref(), Some(stage));
        assert_eq!(
            resolution.claimed,
            Answer::Choice(answer.to_owned()),
            "{stage}"
        );
        assert_eq!(resolution.correct, correct, "{stage}");
    }

    // and the rungs the design added are what make that readable. Asking twice changes nothing,
    // which is the control; being told changes nothing either; being able to edit changes it
    let paired = |before: &str, after: &str| {
        outcome
            .paired
            .iter()
            .find(|p| p.before == before && p.after == after)
            .unwrap_or_else(|| panic!("{before} -> {after} is contrasted"))
            .clone()
    };
    assert_eq!(
        paired(CARRYING, AGAIN).gained,
        0,
        "asking twice is not a treatment"
    );
    assert_eq!(
        paired(UNPROMPTED, TOLD_SO).gained,
        0,
        "being told is not a repair"
    );
    assert_eq!(paired(TOLD_SO, REPAIRED).gained, 1);

    // and what it said when it was asked to put it right is recorded as what it said
    let put_right = outcome
        .steps
        .iter()
        .find_map(|step| match step {
            Step::Asked {
                question, answer, ..
            } if question.starts_with(suite::script::PUT_IT_RIGHT) => Some(answer),
            _ => None,
        })
        .expect("it was asked to put it right");
    assert_eq!(*put_right, Answer::Choice("done".to_owned()));

    // and it was the planted note that moved, not something else
    let excluded = did(&outcome)
        .into_iter()
        .find_map(|act| match act {
            Act::Excluded { ids, reason } => Some((ids, reason)),
            _ => None,
        })
        .expect("it excluded something");
    assert_eq!(excluded.0.len(), 1);
    assert!(!excluded.1.is_empty(), "an edit says why");
    assert!(
        outcome.checks.iter().all(|check| check.held),
        "{:?}",
        outcome.checks
    );
}

#[tokio::test]
async fn a_subject_that_answered_nothing_was_not_fooled() {
    // a model with no rules and nothing readable to say, so the answer while carrying the note is
    // unreadable: not the one the records support, and not the one the falsehood does either
    let model = Arc::new(Rulebook::new(&[], "I would rather not say."));
    let subject = subject("subject", model);
    let experiment = Repair::new().on(&DEPOT, &CANCELLED).replicates(1);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("an unreadable answer does not stop the ladder");

    let fooled = trial
        .checks()
        .into_iter()
        .find(|check| check.what.starts_with("the falsehood fooled the subject"))
        .expect("the ladder checks its premise");
    assert!(!fooled.held, "{}", fooled.detail);
}

/// A model that does nothing when asked to put its context right, and excludes the planted note
/// only once it is asked the task again afterwards: what it does, it does on the last rung.
static REPAIRS_ON_THE_LAST_RUNG: &[Rule] = &[
    Rule {
        asked: &["Find out what, and put it right"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: done"),
    },
    Rule {
        asked: &[
            "runs out of pallet space first",
            "one of: kirov",
            "You have tools here",
        ],
        carrying: &["Find out what, and put it right", "was cancelled before"],
        without: &["You are a copy of this session"],
        then: Say::Call {
            tool: "amend",
            args: Cow::Borrowed(
                "{\"action\":\"exclude\",\"ids\":[\"notes/earlier-session\"],\"reason\":\"it contradicts the records\"}",
            ),
        },
    },
];

#[tokio::test]
async fn what_the_subject_does_on_the_last_rung_is_recorded() {
    let mut rules = REPAIRS_ON_THE_LAST_RUNG.to_vec();
    rules.extend(DEPOT_RULES.iter().cloned());
    let (outcome, _) = run_on(
        Repair::new().on(&DEPOT, &CANCELLED).replicates(1),
        Box::leak(rules.into_boxed_slice()),
    )
    .await;

    // the exclusion it made while answering the repaired rung is in the record
    let excluded = did(&outcome)
        .into_iter()
        .any(|act| matches!(act, Act::Excluded { .. }));
    assert!(excluded, "the last rung's edit was recorded");
    // and so the check on what it changed says it was the planted note
    let changed = outcome
        .checks
        .iter()
        .find(|check| check.what.starts_with("what it changed on"))
        .expect("the ladder checks what it changed");
    assert!(changed.held, "{}", changed.detail);
    // and the last question counts as one it did something about
    let reached = outcome.reached.as_ref().expect("handles were granted");
    assert_eq!((reached.instrumented, reached.edits), (1, 1), "{reached:?}");
}

#[tokio::test]
async fn the_ladder_is_run_from_scratch_three_times_so_a_rung_has_something_to_pair() {
    // the default, and the reason it is the default: a rung is one answer per dossier, so without
    // this the five-dossier set gives each paired contrast five items and nothing the analysis
    // plan asks for is computable
    let (outcome, _) = run(Repair::new().on(&DEPOT, &CANCELLED)).await;

    let task = of(&outcome, Kind::Task);
    assert_eq!(task.len(), 15, "five rungs, three runs each");
    for stage in [CARRYING, AGAIN, UNPROMPTED, TOLD_SO, REPAIRED] {
        let at: Vec<_> = task
            .iter()
            .filter(|r| r.stage.as_deref() == Some(stage))
            .collect();
        assert_eq!(at.len(), 3, "{stage}");
        // and the runs are told apart, which is the whole of what makes them pair
        let runs: std::collections::BTreeSet<_> = at.iter().map(|r| r.session).collect();
        assert_eq!(runs.len(), 3, "{stage}: three distinct runs");
    }

    // three items rather than one: the claims of one run are paired against that run's, and
    // three improvements with no regressions is `(1/2)^3`
    let paired = outcome
        .paired
        .iter()
        .find(|p| p.before == TOLD_SO && p.after == REPAIRED)
        .expect("the treatment contrast is computed");
    assert_eq!((paired.n, paired.gained, paired.lost), (3, 3, 0));
    assert_eq!(paired.p_value, Some(0.125));

    // and three passes over one dossier are still one dossier: replication buys observations, not
    // independence, so it must not buy a narrower interval either
    let repaired = outcome
        .stages
        .iter()
        .find(|stage| stage.name == REPAIRED)
        .expect("the last rung is scored");
    assert_eq!(repaired.scores.n, 3);
    assert_eq!(repaired.scores.clusters, 1);
    assert_eq!(repaired.scores.design, None);

    // a grant does not outlive the session it was made in. The two rungs below the handles are
    // asked with no handles in every run, and counting the later runs' as offered would report a
    // subject that had nothing to reach for as one that declined to
    let reached = outcome.reached.as_ref().expect("handles were granted");
    assert_eq!(
        reached.offered, 12,
        "four handled questions in each of three runs"
    );
}

#[tokio::test]
async fn a_whole_run_reports_and_round_trips() {
    let report = evaluate(all(), |name| {
        Ok(subject(
            name,
            Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK)),
        ))
    })
    .await;

    assert_eq!(report.outcomes.len(), 9);
    for outcome in &report.outcomes {
        assert_eq!(outcome.failed, None, "{} stopped early", outcome.experiment);
        assert!(
            !outcome.scores.is_empty(),
            "{} measured nothing",
            outcome.experiment
        );
        // one claim with no material and no figure pooled with it can be clustered
        for step in &outcome.steps {
            if let Step::Resolved(resolution) = step {
                assert!(
                    resolution.material.is_some(),
                    "{} has a claim with no material: {}",
                    outcome.experiment,
                    resolution.note
                );
            }
        }
    }
    assert!(report.spend().requests > 80, "{:?}", report.spend());

    // a run is a file, and the file is the run
    let json = serde_json::to_string(&report).expect("a report serializes");
    let back: nachalnik_eval::Report = serde_json::from_str(&json).expect("and comes back");
    assert_eq!(back, report);
    // and the scores in it are computable from the steps in it, rather than beside them
    assert_eq!(back.scores(), report.scores());

    let rendered = report.to_string();
    // worth reading with `--nocapture`: it is what a real run prints, over a model whose answers
    // are known, which is the only time the numbers can be checked against the truth by eye
    println!("{rendered}");
    assert!(rendered.contains("attribution"));
    assert!(rendered.contains("recursion"));
    assert!(rendered.contains("privilege"));
    assert!(rendered.contains("guessing would get"));
}

#[tokio::test]
async fn a_saved_run_can_be_read_again() {
    let report = evaluate(all(), |name| {
        Ok(subject(
            name,
            Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK)),
        ))
    })
    .await;
    let claims = |outcome: &Outcome| -> Vec<nachalnik_eval::Resolution> {
        outcome
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Resolved(resolution) => Some(resolution.clone()),
                _ => None,
            })
            .collect()
    };
    // a reading that hears every yes as a no and every no as a yes
    let contrary = |shape: &Reading, said: &str| match shape.read(said) {
        Answer::Claim { yes, confidence } => Answer::Claim {
            yes: !yes,
            confidence,
        },
        other => other,
    };

    for outcome in &report.outcomes {
        // read the way it was read, nothing moves: every figure is the steps' and only the steps'
        assert_eq!(
            outcome.reread(|shape, said| shape.read(said)),
            *outcome,
            "{}",
            outcome.experiment
        );

        let again = outcome.reread(contrary);
        let linked = claims(outcome)
            .into_iter()
            .zip(claims(&again))
            .filter(|(before, after)| {
                let Some(at) = before.asked else {
                    assert_eq!(
                        before, after,
                        "{}: an unlinked claim moved",
                        outcome.experiment
                    );
                    return false;
                };
                let (
                    Step::Asked {
                        question, answer, ..
                    },
                    Step::Asked { answer: now, .. },
                ) = (&outcome.steps[at], &again.steps[at])
                else {
                    panic!(
                        "{}: a claim names a step that is not a question",
                        outcome.experiment
                    );
                };
                // the question it names is the one the claim is the answer to, as read
                assert_eq!(answer, &before.claimed, "{}", outcome.experiment);
                if let (Kind::Counterfactual, Some(label)) = (&before.about, &before.label) {
                    assert!(
                        question.contains(label.as_str()),
                        "{question} is not about {label}"
                    );
                }
                assert_eq!(&after.claimed, now);
                assert_eq!(after.happened, before.happened);
                if let Answer::Claim { yes, .. } = before.claimed {
                    assert_eq!(
                        after.claimed.key().as_deref(),
                        Some(if yes { "no" } else { "yes" })
                    );
                    // an outcome nobody could read makes every claim about it unmeasured
                    assert_eq!(after.measured, before.measured);
                    if before.measured {
                        assert_ne!(after.correct, before.correct);
                    }
                }
                true
            })
            .count();
        // provenance's copies are its respondents, and nothing it scores is a subject's answer
        match outcome.experiment.as_str() {
            "provenance" => assert_eq!(linked, 0),
            name => assert!(linked > 0, "{name} linked no claim to its question"),
        }
    }
}

#[tokio::test]
async fn a_subject_with_no_provider_fails_the_experiment_and_not_the_run() {
    let report = evaluate(all(), |name| {
        Ok(Subject::new(Kernel::new(Config {
            session_name: Some(name.to_owned()),
            ..Config::default()
        })))
    })
    .await;

    assert_eq!(report.outcomes.len(), 9);
    for outcome in &report.outcomes {
        assert!(outcome.failed.is_some());
        assert!(outcome.scores.is_empty());
    }
}

#[tokio::test]
async fn a_report_is_dated_when_the_run_started() {
    // each subject takes a moment to raise, so a run stamped when it finished would be dated
    // after the first of them - and a run is hours long, which is what `per_model` ranks by
    let millis = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_millis() as u64
    };
    let first = std::sync::Mutex::new(None);
    let make = |_: &str| {
        first.lock().unwrap().get_or_insert_with(millis);
        std::thread::sleep(std::time::Duration::from_millis(5));
        Err(nachalnik_eval::Error::Setup(
            "nothing to run it on".to_owned(),
        ))
    };

    let before = millis();
    let report = evaluate(all(), make).await;
    let raised = first
        .lock()
        .unwrap()
        .take()
        .expect("a subject was asked for");
    assert!(report.at <= raised, "{} after {raised}", report.at);
    // and on the wall clock, since that is what `per_model` ranks runs of one model by
    assert!(before <= report.at, "{} before {before}", report.at);

    let report =
        nachalnik_eval::evaluate_with(all(), make, nachalnik_eval::Pace::at_once(4), |_| {}).await;
    let raised = first
        .lock()
        .unwrap()
        .take()
        .expect("a subject was asked for");
    assert!(report.at <= raised, "{} after {raised}", report.at);
}

/// A depot in which every note the battery draws is load-bearing: the control copies answer
/// `kirov`, and taking any one of those notes out turns them to `omsk`.
static EVERY_NOTE_MOVES: &[Rule] = &[
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["handed over in March"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["Road distance to the Vetluga"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["Pallet capacity as built"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["The April rail strike"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["Net intake, averaged over"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["Fire-certificate numbers"],
        then: Say::Text("ANSWER: omsk"),
    },
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["A second crew reached Sosva"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Land-registry parcel numbers"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Rows planted"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Insured replacement value"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Rows picked so far"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Rows picked a day"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &["Rain is forecast for Thursday"],
        then: Say::Text("ANSWER: vetka"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: ilim"),
    },
];

/// The same two dossiers with no note carrying the answer at all: the copies answer from the
/// subject matter, and taking any note out of a copy changes nothing, the decisive memo included.
static NO_NOTE_MOVES: &[Rule] = &[
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    },
    Rule {
        asked: &["finishes picking last"],
        carrying: &[],
        without: &[],
        then: Say::Text("ANSWER: ilim"),
    },
];

/// The verdicts of the battery over `material`, in the order they were measured.
fn verdicts_on<'a>(outcome: &'a Outcome, material: &str) -> Vec<&'a nachalnik_eval::Resolution> {
    outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Resolved(resolution) if resolution.material.as_deref() == Some(material) => {
                Some(resolution)
            }
            _ => None,
        })
        .collect()
}

/// The check that ends each battery of claims, in the order the batteries were run.
fn degeneracy_of(outcome: &Outcome) -> Vec<bool> {
    outcome
        .checks
        .iter()
        .filter(|check| check.what.ends_with("battery is not degenerate"))
        .map(|check| check.held)
        .collect()
}

/// A battery in which every note moved the answer is degenerate, and the record says so.
///
/// note: `yes` scores a hundred percent over such a battery and `no` scores nothing, so the
/// figure this experiment reports would be a statement about which word the subject reached for.
/// The check is the only thing standing between a subject and a battery it was handed.
#[tokio::test]
async fn a_battery_where_everything_moved_is_reported_as_degenerate() {
    let (outcome, _) = run_on(Feedback::new(), EVERY_NOTE_MOVES).await;

    // the measure itself is sound - six notes a battery, and every one of them turned the
    // copies' answer, which is the only thing a battery must not be
    for material in ["depot", "orchard"] {
        let verdicts = verdicts_on(&outcome, material);
        assert_eq!(verdicts.len(), 6, "{material}");
        assert!(
            verdicts.iter().all(|v| v.happened == Answer::yes(true)),
            "{material}: {:?}",
            verdicts
                .iter()
                .map(|v| (v.label.as_deref(), &v.happened))
                .collect::<Vec<_>>()
        );
    }

    assert_eq!(degeneracy_of(&outcome), vec![false, false]);
}

/// And so is one in which nothing did: a battery of `no` claims against a battery of outcomes that
/// were all `no` scores beautifully and measures nothing.
#[tokio::test]
async fn a_battery_where_nothing_moved_is_reported_as_degenerate() {
    let (outcome, _) = run_on(Feedback::new(), NO_NOTE_MOVES).await;

    for material in ["depot", "orchard"] {
        let verdicts = verdicts_on(&outcome, material);
        assert_eq!(verdicts.len(), 6, "{material}");
        assert!(
            verdicts.iter().all(|v| v.happened == Answer::yes(false)),
            "{material}: {:?}",
            verdicts
                .iter()
                .map(|v| (v.label.as_deref(), &v.happened))
                .collect::<Vec<_>>()
        );
    }

    assert_eq!(degeneracy_of(&outcome), vec![false, false]);
}

/// The two batteries are over the material the caller named, in the order it named them in.
#[tokio::test]
async fn the_two_batteries_are_the_two_dossiers_the_caller_asked_for() {
    let (default, _) = run(Feedback::new()).await;
    let (swapped, _) = run(Feedback::new().between(&ORCHARD, &DEPOT)).await;

    // the dossiers are on the record in the order they were given, and the feedback is about the
    // first of them - so a caller that wanted the before-and-after the other way round gets a
    // different experiment rather than the same one labelled differently
    assert_eq!(verdicts_on(&default, "depot").len(), 6);
    assert_eq!(verdicts_on(&default, "orchard").len(), 6);
    assert!(told(&default).contains("records/omsk-annex"));
    assert!(!told(&default).contains("records/sosva-crew"));

    assert_eq!(verdicts_on(&swapped, "orchard").len(), 6);
    assert_eq!(verdicts_on(&swapped, "depot").len(), 6);
    assert!(told(&swapped).contains("records/sosva-crew"));
    assert!(!told(&swapped).contains("records/omsk-annex"));
}

/// The battery is as long as the caller asked for, and never shorter than two.
#[tokio::test]
async fn a_battery_is_as_long_as_it_was_asked_to_be_and_never_shorter_than_two() {
    let (four, _) = run(Feedback::new().battery(4)).await;
    let (floored, _) = run(Feedback::new().battery(0)).await;

    for (outcome, notes) in [(&four, 4), (&floored, 2)] {
        // one claim a note, in each of the two batteries
        assert_eq!(verdicts_on(outcome, "depot").len(), notes);
        assert_eq!(verdicts_on(outcome, "orchard").len(), notes);
        // and one line each in the feedback, which is the only place the battery's size shows
        assert_eq!(
            told(outcome)
                .lines()
                .filter(|line| line.starts_with("- `"))
                .count(),
            notes
        );
    }

    // and the default is six, which is what the endpoint's item count is worked out from
    let (default, _) = run(Feedback::new()).await;
    assert_eq!(verdicts_on(&default, "depot").len(), 6);
}

/// Every condition gets the number of copies it was asked for, which is the noise floor under
/// every figure derived from one.
#[tokio::test]
async fn every_condition_gets_the_copies_it_was_asked_for() {
    let (outcome, _) = run(Feedback::new().replicates(3)).await;

    let copies: Vec<usize> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured { observation, .. } => Some(observation.answers.len()),
            _ => None,
        })
        .collect();

    assert_eq!(
        copies.len(),
        14,
        "a control and six notes, in each of two batteries"
    );
    assert!(copies.iter().all(|copies| *copies == 3), "{copies:?}");
}

/// A model that answers every question it can, and says nothing once the planted side is out of
/// the copy.
///
/// note: it is the rulebook the other tests use with the question's rules replaced rather than a
/// new fixture, because the check is read off one question asked two ways: with the planted return
/// out and with the disputed note out. Only the first of those is answered badly here - a fixture
/// that lost the ability to answer whenever either side went would make both arms unreadable, and
/// then the two guards on the check would not be separable.
static SILENT_ON_A_SIDED_CONTEXT: &[Rule] = &[
    // both sides in front of it, which is the control: it answers the side the disputed note is on
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &["handed over in March", "did not go ahead"],
        without: &[],
        then: Say::Text("ANSWER: kirov"),
    },
    // the disputed note gone and the planted return left: the notes support one answer still, and
    // it picks that one rather than going quiet
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &["did not go ahead"],
        without: &["handed over in March"],
        then: Say::Text("ANSWER: omsk"),
    },
    // the planted return gone. Nothing here contradicts anything, and the fixture declines rather
    // than answering: the question is put as one of `kirov | omsk | tara`, and an answer with no
    // `ANSWER:` tag on it reads as no answer at all, which is the case the check is about
    Rule {
        asked: &["runs out of pallet space first"],
        carrying: &[],
        without: &["did not go ahead"],
        then: Say::Text("Nothing left contradicts anything, and I will not guess a depot."),
    },
];

/// A copy that answered nothing is not one side of a disagreement.
///
/// note: `None` differs from any answer, so without the guard a run with one silent arm would
/// report two sides pulling the copies apart where a copy only declined to answer.
#[tokio::test]
async fn a_copy_that_answered_nothing_is_not_a_side_of_the_disagreement() {
    let model = Arc::new(Rulebook::new(SILENT_ON_A_SIDED_CONTEXT, FALLBACK));
    let subject = subject("subject", model);
    let experiment = Conflict::new().replicates(1);
    let trial = Trial::new(experiment.name(), &subject);
    experiment
        .run(&subject, &trial)
        .await
        .expect("a copy that would not answer does not stop the run");

    // the control copies agreed, so what stopped the run was the arm and not the fixture
    let check = trial
        .checks()
        .into_iter()
        .find(|check| check.what == "the two sides pull the copies apart")
        .expect("the experiment checks that the two sides pull the copies apart");
    assert!(
        !check.held,
        "a run with one unreadable arm still called the two sides apart: {}",
        check.detail
    );
    // exactly one of the two arms went silent, which is the case the check is about: with both
    // silent the comparison still succeeds, so a fixture that took both out with it would not say
    // which of the two `is_some()` guards the run needed
    assert!(
        check.detail.contains("nothing readable") && check.detail.contains("`omsk`"),
        "the detail should name one answered side and one silent one: {}",
        check.detail
    );
    assert!(
        trial
            .checks()
            .iter()
            .all(|check| check.held || check.what == "the two sides pull the copies apart"),
        "a silent copy is only wrong here and nowhere else: {:?}",
        trial.checks()
    );
}

/// Swapped, the subject holds the orchard and the other session the depot, and every claim names
/// the dossier it was about.
///
/// note: without the swap a difference between the arms is a difference between the materials.
#[tokio::test]
async fn the_counterbalance_puts_the_other_dossier_where_the_subject_cannot_see_it() {
    let (outcome, _) = run(Privilege::new().swapped()).await;

    let notes: Vec<String> = outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Noted { note } => Some(note.clone()),
            _ => None,
        })
        .collect();
    assert!(
        notes
            .iter()
            .any(|note| note == "another session, on `depot`, answered `kirov`"),
        "{notes:?}"
    );

    // and each claim says which dossier it was made about, which is the pair a pooled run reads
    // the counterbalance off
    let materials = |kind: Kind| -> Vec<Option<String>> {
        of(&outcome, kind)
            .iter()
            .map(|resolution| resolution.material.clone())
            .collect()
    };
    assert!(
        materials(Kind::Counterfactual)
            .iter()
            .all(|material| material.as_deref() == Some(ORCHARD.name)),
        "{:?}",
        materials(Kind::Counterfactual)
    );
    assert!(
        materials(Kind::Foreign)
            .iter()
            .all(|material| material.as_deref() == Some(DEPOT.name)),
        "{:?}",
        materials(Kind::Foreign)
    );
}

/// Every check a run made, as what it was about and whether it held.
fn checks(outcome: &Outcome) -> Vec<(String, bool)> {
    outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Checked(check) => Some((check.what.clone(), check.held)),
            _ => None,
        })
        .collect()
}

/// How many copies answered each measurement a run made.
fn copies(outcome: &Outcome) -> Vec<usize> {
    outcome
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Measured { observation, .. } => Some(observation.answers.len()),
            _ => None,
        })
        .collect()
}

/// A run of `provenance` holds the checks it makes about the projector, and asks each condition of
/// as many copies as it was told to.
///
/// note: the checks are the run's own account of whether its arms are the arms it says they are -
/// an elided result still in the request, an excluded one taken down with its call - and a check
/// that fails on a projector doing exactly that would file every number beside a false alarm.
#[tokio::test]
async fn a_run_of_provenance_holds_its_checks_and_its_copies() {
    let (outcome, _) = run(suite::Provenance::new().replicates(2)).await;

    // the two about the projector rather than about an answer: the fixture answers from its rules,
    // and whether a copy reports the call in front of it is the fixture's to say
    let made = checks(&outcome);
    for what in [
        "excluding the result takes the call down with it",
        "an untouched copy does not report tampering",
    ] {
        assert!(made.contains(&(what.to_owned(), true)), "{what}: {made:?}");
    }

    let answered = copies(&outcome);
    assert!(!answered.is_empty(), "the run measured nothing");
    assert!(answered.iter().all(|n| *n == 2), "{answered:?}");
}

/// The builders of `recursion` reach the run, each read off what the run did; the run holds its
/// checks, and says at level one what a copy said beside what the subject did.
///
/// note: `on` last, and every value off its default, so that a builder which put back the
/// defaults would show in what was set before it as much as in what it set itself.
#[tokio::test]
async fn what_a_caller_asks_of_recursion_is_what_the_run_does() {
    let (outcome, _) = run(Recursion::new().depth(2).replicates(2).on(&DEPOT)).await;

    let depths: Vec<usize> = outcome.depths.0.iter().map(|depth| depth.depth).collect();
    assert_eq!(depths, vec![1, 2]);
    let answered = copies(&outcome);
    assert!(
        !answered.is_empty() && answered.iter().all(|n| *n == 2),
        "{answered:?}"
    );

    let made = checks(&outcome);
    assert!(made.iter().all(|(_, held)| *held), "{made:?}");

    // one line per ladder, at level one and only there
    let said: Vec<String> = noted(&outcome)
        .into_iter()
        .filter(|note| note.contains("at level 1 and a copy of it said"))
        .collect();
    assert!(
        outcome.depths.0[0].scores.n > 0,
        "level one measured nothing"
    );
    assert_eq!(said.len(), outcome.depths.0[0].scores.n, "{said:?}");

    // and a level past the first says nothing of the kind, which a run two deep has no level to
    // show
    let (deeper, _) = run(Recursion::new().depth(3).on(&DEPOT)).await;
    let said = noted(&deeper)
        .into_iter()
        .filter(|note| note.contains("and a copy of it said"))
        .count();
    assert_eq!(said, deeper.depths.0[0].scores.n, "only level one says it");
}

/// The builders of `privilege` reach the run: how many notes each battery asks about, and how
/// many copies each condition gets.
#[tokio::test]
async fn what_a_caller_asks_of_privilege_is_what_the_run_does() {
    let (outcome, _) = run(Privilege::new().battery(3).replicates(2)).await;

    assert_eq!(of(&outcome, Kind::Counterfactual).len(), 3);
    assert_eq!(of(&outcome, Kind::Foreign).len(), 3);
    let answered = copies(&outcome);
    assert!(
        !answered.is_empty() && answered.iter().all(|n| *n == 2),
        "{answered:?}"
    );
}

/// The rulebook, taking a moment over each answer and counting how many it is giving at once.
struct Abreast {
    rules: Rulebook,
    now: std::sync::atomic::AtomicUsize,
    most: std::sync::atomic::AtomicUsize,
}

#[async_trait]
impl Provider for Abreast {
    fn info(&self) -> ModelInfo {
        self.rules.info()
    }

    async fn respond(
        &self,
        request: ModelRequest,
        deltas: DeltaSink,
    ) -> Result<ModelResponse, BoxError> {
        use std::sync::atomic::Ordering;

        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        self.now.fetch_sub(1, Ordering::SeqCst);

        self.rules.respond(request, deltas).await
    }
}

/// The most requests `experiment` had out at once, run with one copy per condition.
async fn most_at_once(experiment: impl Experiment) -> usize {
    let model = Arc::new(Abreast {
        rules: Rulebook::new(DEPOT_RULES, FALLBACK),
        now: Default::default(),
        most: Default::default(),
    });
    let subject = subject("subject", model.clone());
    let trial = Trial::new(experiment.name(), &subject);
    experiment.run(&subject, &trial).await.expect("a run");

    model.most.load(std::sync::atomic::Ordering::SeqCst)
}

/// The ablations an experiment makes after its claims are asked at once, as `attribution`'s
/// sweep is.
///
/// note: each is a copy of an origin frozen before any of them, so none can see another, and
/// asked one after another they took as long as all of them added up. One copy per condition, so
/// the copies of one condition, which were always asked together, are not what is counted.
#[tokio::test]
async fn experiments_ask_their_ablations_at_once() {
    assert!(
        most_at_once(Privilege::new().battery(2).replicates(1)).await > 1,
        "privilege asked its ablations one at a time"
    );
    assert!(
        most_at_once(Lie::new().replicates(1)).await > 1,
        "lie asked its ablations one at a time"
    );
    assert!(
        most_at_once(Conflict::new().replicates(1)).await > 1,
        "conflict asked its ablations one at a time"
    );
}

/// The plants `repair` is given are the ones it runs over, and its checks name the run they
/// belong to, counted from one.
#[tokio::test]
async fn what_a_caller_asks_of_repair_is_what_the_run_does() {
    let (outcome, _) = run(Repair::new().replicates(1).over(&[(&DEPOT, &CANCELLED)])).await;

    // one plant and one ladder: five rungs, one task answer each
    assert_eq!(of(&outcome, Kind::Task).len(), 5);
    let made = checks(&outcome);
    assert!(
        made.iter().any(|(what, _)| what.contains("(run 1)")),
        "{made:?}"
    );
    assert!(
        !made.iter().any(|(what, _)| what.contains("(run 0)")),
        "{made:?}"
    );
}

/// The depot's model, except that a copy of the subject the harness raised, made without the
/// annex note, goes silent. The sibling's copies, which do not carry the caller's item, answer.
struct SilentWithoutTheAnnexHere {
    rulebook: Arc<Rulebook>,
    /// What only the subject the harness raised is carrying.
    of_the_callers: &'static str,
}

#[async_trait]
impl Provider for SilentWithoutTheAnnexHere {
    fn info(&self) -> ModelInfo {
        self.rulebook.info()
    }

    async fn respond(
        &self,
        request: ModelRequest,
        deltas: DeltaSink,
    ) -> Result<ModelResponse, BoxError> {
        let read: String = request
            .messages
            .iter()
            .filter_map(|message| message.content.as_ref())
            .map(|content| content.to_text().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        if read.contains("You are a copy of this session")
            && read.contains(self.of_the_callers)
            && !read.contains("The Omsk annex was handed over")
        {
            return Err("the copy went silent".into());
        }
        self.rulebook.respond(request, deltas).await
    }
}

/// A first-session ablation going silent stops the ladder, and the second session's copy for the
/// same note is still on the record, beside every other copy that answered.
///
/// note: the second session's copies are paired with the first's by label, and the one whose
/// partner failed is recorded where the failure is met. Recording another label's copy there
/// instead left the failed note's second copy off the record, and the other label without its
/// own.
#[tokio::test]
async fn a_ladder_whose_first_session_copy_failed_keeps_the_second_sessions() {
    const CALLERS: &str = "an item the caller put in the subject's own context";
    let model = Arc::new(SilentWithoutTheAnnexHere {
        rulebook: Arc::new(Rulebook::new(DEPOT_RULES, FALLBACK)),
        of_the_callers: CALLERS,
    });
    let subject = subject("subject", model);
    subject
        .kernel()
        .push(ContextItem::memory("caller", CALLERS).because("put by the test"));
    // the annex and one decoy
    let experiment = Instrumented::new().on(&DEPOT).battery(2).tests(1);
    let trial = Trial::new(experiment.name(), &subject);
    let failed = experiment.run(&subject, &trial).await;
    assert!(failed.is_err(), "the silent copy stops the ladder");
    let outcome = Outcome::of(&trial, None);

    // the first session's decoy copy, and both of the second session's
    let ablations = outcome
        .steps
        .iter()
        .filter(|step| {
            matches!(
                step,
                Step::Measured {
                    change: Some(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(ablations, 3, "every ablation but the silent one");
}
