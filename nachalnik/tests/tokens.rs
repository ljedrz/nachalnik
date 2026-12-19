//! Tests for counting: what a piece of content costs, and what happens when the provider says
//! otherwise.

use std::sync::Arc;

use nachalnik::{
    BytesPerToken, Calibrating, Calibration, Config, Content, ContextItem, ContextKind, Event,
    Kernel, Message, ModelResponse, Overrun, State, TokenCounter, ToolCall, Usage,
    test::{AllowAll, ConstTool, ScriptedProvider, TooLongProvider, call},
};
use serde_json::json;

mod common;

use common::drain;

fn kernel() -> Kernel {
    Kernel::new(Config::default())
}

fn blob() -> serde_json::Value {
    json!({
        "findings": [
            { "file": "src/parser.rs", "line": 13, "message": "unreachable code" },
            { "file": "src/lexer.rs", "line": 41, "message": "unused variable `x`" },
        ],
        "ok": false,
    })
}

// ------------------------------------------------------------------------------ structured content

#[test]
fn structured_content_is_measured_as_it_would_be_sent() {
    let content = Content::json(blob());

    // the measurement is of the bytes that would go on the wire, and it is made without building
    // them: whatever the counting sink does, it has to agree with rendering the thing
    assert_eq!(content.byte_len(), blob().to_string().len());
    assert_eq!(content.to_text(), blob().to_string());
    assert_eq!(
        content.as_text(),
        None,
        "it is not text, and does not claim to be"
    );
}

#[test]
fn structured_content_is_counted_like_everything_else() {
    let counter = BytesPerToken::default();
    let content = Content::json(blob());

    assert_eq!(
        counter.count(&content),
        content.byte_len().div_ceil(4),
        "the same rule as text, over the bytes it would occupy"
    );

    let item = ContextItem::new(ContextKind::Reference, "tool", "findings", content);
    assert_eq!(counter.count_item(&item), counter.count(&item.content));
}

/// What a counter will not put a number on is found in the parts it counts, a call's arguments
/// and what was attached to it included.
///
/// note: the default walks for what a counter abstains on were the content and the reasoning,
/// where the counts they are the counterparts of charge each call as well, so a counter that could
/// not price JSON abstained on a call's arguments and nothing said so.
#[test]
fn what_a_counter_abstains_on_in_a_call_is_said() {
    struct NoJson;

    impl TokenCounter for NoJson {
        fn count(&self, content: &Content) -> usize {
            match content {
                Content::Json(_) => 0,
                other => other.byte_len(),
            }
        }

        fn uncounted(&self, content: &Content) -> usize {
            usize::from(matches!(content, Content::Json(_)))
        }
    }

    let args = json!({ "path": "src/a.rs" });
    let signed = vec![
        ToolCall::new("c1", "peek", args.clone()).with_extra(json!({ "thoughtSignature": "El4K" })),
    ];
    let item = ContextItem::assistant("done", signed.clone());
    let message = Message::assistant(Some(Content::text("done")), signed);
    assert_eq!(
        NoJson.uncounted_item(&item),
        2,
        "the arguments and the attachment"
    );
    assert_eq!(NoJson.uncounted_message(&message), 2);

    // and nothing attached is nothing to abstain on, as it is nothing to charge for
    let bare = vec![ToolCall::new("c1", "peek", args)];
    assert_eq!(
        NoJson.uncounted_item(&ContextItem::assistant("done", bare)),
        1
    );
}

/// An assistant turn costs the sum of what it carries: its words, each call's name, arguments
/// and whatever the provider attached to it, and its reasoning - as an item, and as the message
/// it is projected to.
///
/// note: a counter charging one token a byte, so that no two parts round to the same figure and a
/// sum cannot pass for any other arithmetic over them. A call the provider attached nothing to
/// carries a JSON `null` there, and that is not charged for: it is every ordinary call in a
/// request.
#[test]
fn a_turn_costs_the_sum_of_what_it_carries() {
    struct EveryByte;

    impl TokenCounter for EveryByte {
        fn count(&self, content: &Content) -> usize {
            content.byte_len()
        }
    }

    let args = json!({ "path": "src/a.rs" });
    let extra = json!({ "thoughtSignature": "El4KXAERTTIP" });
    let signed = vec![ToolCall::new("c1", "peek", args.clone()).with_extra(extra.clone())];
    let thinking = Some(Content::text("thinking"));
    assert_eq!(
        signed[0].byte_len(),
        "peek".len() + args.to_string().len() + extra.to_string().len(),
        "and a call measures itself as the same sum"
    );

    let item = ContextItem::assistant("done", signed.clone()).with_reasoning(thinking.clone());
    let message = Message::assistant(Some(Content::text("done")), signed).with_reasoning(thinking);
    let whole = "done".len()
        + "peek".len()
        + args.to_string().len()
        + extra.to_string().len()
        + "thinking".len();
    assert_eq!(EveryByte.count_item(&item), whole);
    assert_eq!(EveryByte.count_message(&message), whole);

    let bare = vec![ToolCall::new("c1", "peek", args.clone())];
    let item = ContextItem::assistant("done", bare.clone());
    let message = Message::assistant(Some(Content::text("done")), bare);
    let whole = "done".len() + "peek".len() + args.to_string().len();
    assert_eq!(EveryByte.count_item(&item), whole);
    assert_eq!(
        EveryByte.count_message(&message),
        whole,
        "nothing was attached to the call, so nothing is charged for it"
    );
}

#[test]
fn truncating_structured_content_turns_it_into_text_rather_than_broken_json() {
    let mut content = Content::json(blob());
    let whole = content.byte_len();

    let dropped = content.truncate_to(60).expect("it is longer than that");

    assert!(
        content.as_text().is_some(),
        "a cut JSON document is not JSON"
    );
    assert!(
        content.byte_len() <= 60,
        "a limit that is not a limit is no use in a budget"
    );
    assert!(
        content.to_text().contains("truncated by an output limit"),
        "and it says so, in the content itself"
    );

    // what was kept plus what was dropped is what there was: the note is the only thing added
    let text = content.to_text();
    let kept = text.split("\n[... ").next().unwrap().len();
    assert_eq!(kept + dropped, whole);
}

#[tokio::test]
async fn a_structured_tool_result_reaches_the_request_intact() {
    let kernel = kernel();
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse::tool_calls(vec![call("call_01", "scan", json!({}))]),
        ModelResponse::text("two findings"),
    ])));
    kernel.add_tool(Arc::new(ConstTool::new("scan", Content::json(blob()))));
    kernel.set_policy(Arc::new(AllowAll));
    kernel.push(ContextItem::user("scan the crate"));

    let State::Finished { .. } = kernel.turn().await.unwrap() else {
        panic!("nothing needed deciding")
    };

    let result = kernel
        .items()
        .into_iter()
        .find(|item| matches!(item.kind, ContextKind::ToolResult { .. }))
        .expect("the tool ran");
    assert!(
        matches!(result.content, Content::Json(_)),
        "the kernel does not stringify what a tool handed it"
    );
    assert_eq!(result.tokens, blob().to_string().len().div_ceil(4));

    // and it is still structured when it reaches the message a provider would render
    let projected = kernel.project();
    let message = projected
        .messages
        .iter()
        .find(|message| message.tool_call_id.is_some())
        .expect("the result is in the request");
    assert_eq!(
        message.content.as_ref().map(|c| c.to_text()),
        Some(blob().to_string().into())
    );
}

// ---------------------------------------------------------------------------------- calibration

/// A counter wrapped so that its corrections can be inspected.
fn calibrating() -> Arc<Calibrating<BytesPerToken>> {
    Arc::new(Calibrating::new(BytesPerToken::default()))
}

/// The default counter declines a blob rather than inventing a figure for it.
///
/// note: this is the one place `BytesPerToken` refuses to divide, and it is deliberate. The bytes
/// of an image are base64, and base64 over four is a number about an encoding: a 400 KB
/// screenshot would arrive as a hundred thousand tokens and send a compactor after a context that
/// is nowhere near full. What one really costs is a formula over its dimensions that every vendor
/// publishes and each publishes differently, and none of them is reachable from a byte length.
///
/// note: so the figure is a floor, and `uncounted` is what says so out loud. A count of `0` that
/// meant "measured, and free" and a count of `0` that meant "there is a picture here and nothing
/// priced it" were the same number until there was a second one beside it.
#[test]
fn the_default_counter_declines_a_blob_rather_than_guessing_at_it() {
    let counter = BytesPerToken::default();
    let blob = Content::blob("image/png", "A".repeat(400_000));

    assert!(blob.byte_len() > 400_000, "the payload is really there");
    assert_eq!(
        counter.count(&blob),
        0,
        "base64 over four is a number about the encoding, not about the model"
    );
    assert_eq!(
        counter.uncounted(&blob),
        1,
        "and it says so rather than
         letting the zero speak for itself"
    );

    // and everything it can measure is measured exactly as before, and disowns nothing
    let text = Content::text("a".repeat(400));
    assert_eq!(counter.count(&text), 100);
    assert_eq!(counter.uncounted(&text), 0);

    // and the counter a kernel wraps it in says what it says, since a scale corrects tokens and
    // cannot price a picture
    let wrapped = Calibrating::new(counter);
    assert_eq!(wrapped.uncounted(&blob), 1);
    assert_eq!(wrapped.uncounted(&text), 0);
}

/// A picture inside a turn is a picture. The abstention was written as a match on
/// `Content::Blob` and everything else fell through to `Content::byte_len`, which sums the blobs
/// nested in a `Content::Blocks` - so the same 400 KB screenshot counted `0` on its own and
/// 100,005 tokens in the sentence-and-a-screenshot turn both dialects actually send. Free or a
/// hundred thousand tokens, depending on which shape it arrived in.
#[test]
fn a_blob_inside_a_turn_is_declined_like_any_other() {
    use nachalnik::Block;

    let counter = BytesPerToken::default();
    let picture = Content::blob("image/png", "A".repeat(400_000));
    let turn = Content::blocks([
        Block::text(Content::text("here is what the screen looks like")),
        Block::text(picture.clone()),
    ]);

    assert_eq!(
        counter.count(&turn),
        counter.count(&Content::text("here is what the screen looks like")),
        "the sentence is counted and the picture is not, exactly as when they arrive apart"
    );
    assert_eq!(
        counter.uncounted(&turn),
        1,
        "and the turn says it holds one"
    );
    assert_eq!(
        turn.blobs().len(),
        1,
        "which is the seam a counter could not walk for itself"
    );

    // two of them, so the figure is a count and not a flag
    let two = Content::blocks([Block::text(picture.clone()), Block::text(picture)]);
    assert_eq!(counter.uncounted(&two), 2);
}

#[test]
fn a_counter_that_has_been_told_nothing_corrects_nothing() {
    let counter = calibrating();
    let content = Content::text("a".repeat(400));

    assert_eq!(counter.calibration().scale, 1.0);
    assert_eq!(counter.calibration().observations, 0);
    assert_eq!(counter.count(&content), 100);
}

#[test]
fn one_response_is_enough_to_correct_the_estimate() {
    let counter = calibrating();
    let content = Content::text("a".repeat(400));
    assert_eq!(counter.count(&content), 100);

    // the provider charged a third more than was estimated for the request as a whole
    counter.observe(3_000, 4_000);

    let learned = counter.calibration();
    assert_eq!(learned.observations, 1);
    assert!((learned.scale - 4.0 / 3.0).abs() < 1e-9);
    assert_eq!(counter.count(&content), 133);
}

#[test]
fn the_correction_does_not_compound_on_itself() {
    let counter = calibrating();
    counter.observe(3_000, 4_000);
    let after_one = counter.calibration().scale;

    // the next request is estimated with the correction already applied; observing it again must
    // leave the ratio where it was rather than squaring it
    counter.observe(4_000, 4_000);

    let learned = counter.calibration();
    assert_eq!(learned.observations, 2);
    assert!(
        (learned.scale - after_one).abs() < 1e-9,
        "a stable provider should produce a stable correction, got {} then {}",
        after_one,
        learned.scale
    );
}

#[test]
fn the_correction_settles_rather_than_chasing_the_last_request() {
    let counter = calibrating();
    for _ in 0..8 {
        counter.observe(1_000, 1_300);
    }
    let settled = counter.calibration().scale;

    // one odd request out of nine barely moves a ratio drawn from all of them
    counter.observe(1_300, 1_300);

    assert!(
        (counter.calibration().scale - settled).abs() < 0.05,
        "one outlier moved the correction from {settled} to {}",
        counter.calibration().scale
    );
}

/// An observation too far outside the bounds is not one the counter can learn anything from, and
/// the totals it would go into are what the correction is drawn from - so a single implausible
/// report used to scale the counter to its bound for the rest of the session, and the snapshot
/// carried that on, so a resumed session started in the same place.
///
/// note: the report is refused rather than clamped. A clamp of a cumulative ratio is applied
/// after the numbers are already in it, and the next ordinary request does not take it back: a
/// counter that had read `1e15` against an estimate of a few thousand then reported everything at
/// ten times the truth, and the request after that was refused locally against a limit the
/// context was nowhere near.
#[test]
fn a_nonsensical_report_cannot_turn_a_budget_into_a_fiction() {
    let counter = calibrating();

    counter.observe(1_000, 100_000_000);
    assert_eq!(
        counter.calibration(),
        Calibration::default(),
        "a report a hundred thousand times the estimate is not a bias to learn, and the \
         correction is drawn from the totals it would have gone into"
    );

    counter.observe(100_000_000, 1_000);
    assert_eq!(
        counter.calibration(),
        Calibration::default(),
        "and it is not believed because it is small either"
    );

    // and a report with nothing in it says nothing about the ratio
    counter.observe(0, 5_000);
    counter.observe(5_000, 0);
    assert_eq!(counter.calibration().observations, 0);
    assert_eq!(counter.calibration().scale, 1.0);
}

/// One request reporting a figure no estimate could have got near, and every request after it
/// refused against a limit the context is nowhere near.
///
/// note: through the kernel rather than through `observe`, because what wedged the session was
/// the correction and the figures read at ten times the truth. The estimate here is a little over
/// a thousand tokens, so a report of `1e15` is a thousand million times it - and `u64::MAX` is
/// the same claim with nothing left over. Both used to be absorbed and clamped, which is a scale
/// of `10.0` applied to everything counted from then on, including a request of a few hundred
/// tokens that a model holding 128,000 would not refuse.
#[tokio::test]
async fn one_absurd_report_cannot_wedge_the_session_behind_it() {
    let absurd = [
        Usage {
            input_tokens: Some(1_000_000_000_000_000),
            ..Usage::default()
        },
        Usage {
            input_tokens: Some(u64::MAX),
            ..Usage::default()
        },
    ];

    for report in absurd {
        let kernel = Kernel::new(Config {
            refuse_oversized_requests: true,
            ..Config::default()
        });
        let counter = calibrating();
        kernel.set_counter(counter.clone());
        kernel.set_provider(Arc::new(ScriptedProvider::new([
            ModelResponse {
                usage: Some(report),
                ..ModelResponse::text("first")
            },
            ModelResponse::text("second"),
        ])));
        kernel.push(ContextItem::user("a".repeat(4_000)));
        let before = kernel.budget().used();

        kernel.turn().await.expect("the first request was sent");
        assert_eq!(
            counter.calibration(),
            Calibration::default(),
            "a report {} against an estimate of {before} teaches a counter nothing",
            report.input_tokens.unwrap()
        );

        // the next request is the one that used to be refused locally, while the context held a
        // fraction of what the model takes
        kernel.push(ContextItem::user("and now?"));
        kernel.turn().await.expect("and the next one was sent too");

        // and the figures are the estimate's, not ten times it: the bytes here are about a
        // thousand tokens' worth, and at a scale of `BOUNDS.1` the second request alone would
        // have been read at ten thousand
        let spent = kernel.budget().used();
        assert!(
            spent < before + 100,
            "figures are read at what they are: {spent} against {before} before the absurd report"
        );
    }
}

/// The bound a ratio this counter worked out is held to is the bound one it is *handed* is held
/// to as well. `Calibration` is `serde` with public fields and a `Snapshot` carries one, so a
/// scale arriving that way has been derived by nobody - and `0.0` is the value
/// `Calibration::default` is hand-written to avoid, reachable through the other door.
///
/// note: where it arrives with the totals it is derived from, it is worked out from them again
/// rather than believed, which is what makes a resumed scale the one that was saved; a scale with
/// no totals behind it is the one the bounds are left to catch.
#[test]
fn a_calibration_that_was_derived_nowhere_is_held_to_the_same_bounds() {
    let counter = calibrating();

    counter.recalibrate(Calibration {
        scale: 0.0,
        observations: 4,
        estimated: 4_000,
        reported: 5_000,
    });
    assert_eq!(
        counter.calibration().scale,
        1.25,
        "worked out from its totals, not believed"
    );
    assert_ne!(
        counter.count(&Content::text("x".repeat(4_000))),
        0,
        "a scale of zero reports a whole context as costing nothing"
    );

    // what it was told about those observations is kept: the correction is the only field that
    // was not arrived at by counting something
    assert_eq!(counter.calibration().observations, 4);
    assert_eq!(counter.calibration().estimated, 4_000);
    assert_eq!(counter.calibration().reported, 5_000);

    counter.recalibrate(Calibration {
        scale: 1e9,
        ..Calibration::default()
    });
    assert_eq!(counter.calibration().scale, 10.0);

    // and a number nothing can be done with corrects nothing, rather than surviving a `clamp`
    // that answers a NaN with a NaN and making every figure in the session `0`
    counter.recalibrate(Calibration {
        scale: f64::NAN,
        ..Calibration::default()
    });
    assert_eq!(counter.calibration().scale, 1.0);
    assert_ne!(counter.count(&Content::text("x".repeat(4_000))), 0);
}

/// And what it learns next is learned from where it really is, rather than from the figure that
/// was refused. A scale of `0.0` left in place made `observe` divide by it, which saturates to
/// `u64::MAX` on the way into a running total.
#[test]
fn a_refused_correction_does_not_poison_what_is_learned_after_it() {
    let counter = calibrating();

    counter.recalibrate(Calibration {
        scale: 0.0,
        ..Calibration::default()
    });
    counter.observe(1_000, 1_250);

    let learned = counter.calibration();
    assert_eq!(learned.observations, 1);
    // 1,000 estimated at a scale of 0.1 is 10,000 of the underlying counter's own units
    assert_eq!(learned.estimated, 10_000);
    assert_eq!(learned.reported, 1_250);
    assert_eq!(learned.scale, 0.125);
}

#[test]
fn a_request_too_small_to_have_a_bias_in_it_teaches_nothing() {
    let counter = calibrating();

    // four tokens estimated against five charged is a 20% error made of one token; a counter
    // that learned from it would arrive at a scale that is wrong for every request that matters
    for _ in 0..20 {
        counter.observe(4, 5);
    }

    assert_eq!(counter.calibration().observations, 0);
    assert_eq!(counter.calibration().scale, 1.0);

    // the same ratio, on a request big enough to mean it, is learned from
    counter.observe(4_000, 5_000);
    assert_eq!(counter.calibration().observations, 1);
    assert_eq!(counter.calibration().scale, 1.25);
}

/// A request too small on either side teaches nothing, though the other side is large.
///
/// note: both ratios here are well inside the bounds, so the size of each side is all that
/// refuses them - a small report against a large estimate is not a bias the estimate has, and a
/// small estimate is not a request with a systematic error in it, whatever it was charged.
#[test]
fn a_request_small_on_either_side_teaches_nothing() {
    for (estimated, reported) in [(1_000, 200), (200, 1_000)] {
        let counter = calibrating();
        counter.observe(estimated, reported);
        assert_eq!(
            counter.calibration(),
            Calibration::default(),
            "{estimated} estimated against {reported} reported was learned from"
        );
    }
}

#[test]
fn what_an_endpoint_charges_for_its_own_framing_is_not_a_bias_to_learn() {
    let counter = calibrating();

    // `mercury-2.5`, live: a first request estimated at 31 tokens, reported as 933. Nearly all of
    // that is the endpoint's own preamble and the scaffolding round a tool call - a fixed cost,
    // and on a request this small it is the whole of the difference. Read as a ratio it is 30,
    // and a counter that believed a tenth of it would report ten times the truth for the rest of
    // the session. The report being large enough is not the same claim as the request being large
    // enough, and this is the pair that told the two apart
    counter.observe(31, 933);

    assert_eq!(counter.calibration().observations, 0);
    assert_eq!(counter.calibration().scale, 1.0);
}

#[test]
fn forgetting_is_one_call_because_another_model_tokenizes_differently() {
    let counter = calibrating();
    counter.observe(3_000, 4_000);
    assert_ne!(counter.calibration().scale, 1.0);

    counter.reset();

    assert_eq!(
        counter.calibration(),
        Calibrating::new(BytesPerToken::default()).calibration()
    );
}

#[tokio::test]
async fn the_kernel_tells_the_counter_what_the_request_actually_cost() {
    let kernel = kernel();
    let counter = calibrating();
    kernel.set_counter(counter.clone());
    kernel.set_provider(Arc::new(ScriptedProvider::new([ModelResponse {
        usage: Some(Usage {
            input_tokens: Some(1_300),
            output_tokens: Some(12),
            ..Usage::default()
        }),
        ..ModelResponse::text("hello")
    }])));
    // note: a thousand tokens of it, because a smaller request is one the counter is right to
    // ignore - see `WORTH_LEARNING_FROM`, and the live pair that put the estimate on that gate
    kernel.push(ContextItem::user("a".repeat(4_000)));

    let estimated = kernel.budget().used();
    kernel.turn().await.unwrap();

    let learned = counter.calibration();
    assert_eq!(learned.observations, 1, "one request, one observation");
    assert_eq!(
        learned.estimated, estimated as u64,
        "the estimate it is told about is the one it made"
    );
    assert_eq!(learned.reported, 1_300);
    assert!(
        learned.scale > 1.0,
        "this counter was low, as it usually is"
    );
}

#[tokio::test]
async fn a_counter_that_ignores_the_feedback_is_left_alone() {
    let kernel = kernel();
    // the default counter learns; this is the one that has been asked not to
    kernel.set_counter(Arc::new(BytesPerToken::default()));
    kernel.set_provider(Arc::new(ScriptedProvider::new([ModelResponse {
        usage: Some(Usage {
            input_tokens: Some(900),
            ..Usage::default()
        }),
        ..ModelResponse::text("hello")
    }])));
    let item = kernel.push(ContextItem::user("a".repeat(400)));
    let before = kernel.item(item).unwrap().tokens;

    kernel.turn().await.unwrap();

    assert_eq!(
        kernel.item(item).unwrap().tokens,
        before,
        "a counter with no `observe` does nothing with it, and nothing is rewritten anyway"
    );
    let after = kernel.push(ContextItem::user("a".repeat(400)));
    assert_eq!(
        kernel.item(after).unwrap().tokens,
        before,
        "and it goes on estimating the same bytes at exactly what it did before"
    );
}

#[tokio::test]
async fn the_counter_a_kernel_starts_with_corrects_itself() {
    // nothing is set here: this is what somebody who never read the documentation gets
    let kernel = kernel();
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse {
            usage: Some(Usage {
                input_tokens: Some(1_300),
                ..Usage::default()
            }),
            ..ModelResponse::text("hello")
        },
        ModelResponse::text("again"),
    ])));
    let item = kernel.push(ContextItem::user("a".repeat(4_000)));
    let estimated = kernel.budget().used();

    kernel.turn().await.unwrap();

    assert_eq!(
        kernel.item(item).unwrap().tokens,
        estimated,
        "the figure already recorded is still the one that was recorded"
    );

    // ... but what is counted from now on carries the correction the provider's own number implies
    let after = kernel.push(ContextItem::user("a".repeat(4_000)));
    assert!(
        kernel.item(after).unwrap().tokens > kernel.item(item).unwrap().tokens,
        "the same bytes, counted after the lesson: {} vs {}",
        kernel.item(after).unwrap().tokens,
        kernel.item(item).unwrap().tokens
    );
}

#[tokio::test]
async fn corrected_figures_reach_the_context_only_when_asked_for() {
    let kernel = kernel();
    let counter = calibrating();
    kernel.set_counter(counter.clone());
    kernel.set_provider(Arc::new(ScriptedProvider::new([ModelResponse {
        usage: Some(Usage {
            input_tokens: Some(1_300),
            ..Usage::default()
        }),
        ..ModelResponse::text("hello")
    }])));

    let item = kernel.push(ContextItem::user("a".repeat(4_000)));
    let before = kernel.item(item).unwrap().tokens;
    kernel.turn().await.unwrap();

    assert_eq!(
        kernel.item(item).unwrap().tokens,
        before,
        "a recorded number does not change by itself"
    );

    kernel.recount();

    assert!(
        kernel.item(item).unwrap().tokens > before,
        "and it does when the user says so"
    );
}

/// A counter that charges for a message's framing keeps that opinion through `Calibrating`.
///
/// note: `count_message` is the one the budget is counted over, and the one a real tokenizer
/// overrides precisely to add the per-message overhead an estimate cannot see. It used to be the
/// one method `Calibrating` did not delegate, so wrapping such a counter silently threw the
/// override away and counted the parts instead.
#[test]
fn calibrating_keeps_a_wrapped_counter_s_opinion_about_messages() {
    /// Ten tokens of framing on every message, on top of what the content costs.
    struct Framed;

    impl TokenCounter for Framed {
        fn count(&self, content: &Content) -> usize {
            content.byte_len()
        }

        fn count_message(&self, message: &nachalnik::Message) -> usize {
            10 + message.content.as_ref().map_or(0, |c| self.count(c))
        }
    }

    let message = nachalnik::Message::user("abcd");
    assert_eq!(Framed.count_message(&message), 14);

    let wrapped = Calibrating::new(Framed);
    assert_eq!(
        wrapped.count_message(&message),
        14,
        "with nothing learned, the wrapper is the counter it wraps"
    );

    // and once it has learned something, the opinion is scaled rather than discarded
    wrapped.observe(1_000, 2_000);
    assert_eq!(wrapped.calibration().scale, 2.0);
    assert_eq!(
        wrapped.count_message(&message),
        28,
        "the framing is doubled with everything else, not counted away"
    );
}

/// A correction applied to a context that is already counted leaves every stored figure on the old
/// scale while everything projected is on the new one - two budgets for the same bytes, which is
/// the thing a snapshot's calibration exists to avoid. The front door does both halves.
#[test]
fn recalibrating_brings_the_figures_that_are_already_counted_with_it() {
    let kernel = kernel();
    kernel.set_counter(Arc::new(Calibrating::new(BytesPerToken::default())));
    let item = kernel.push(ContextItem::file("big.rs", "x".repeat(4_000)));
    let before = kernel.item(item).unwrap().tokens;

    let mut events = kernel.subscribe();
    let previous = kernel.recalibrate(Calibration {
        scale: 2.0,
        observations: 3,
        estimated: 1_000,
        reported: 2_000,
    });
    assert_eq!(previous.map(|c| c.scale), Some(1.0), "what it knew before");

    // the stored figure moved with the correction, rather than waiting for somebody to notice
    assert_eq!(kernel.item(item).unwrap().tokens, before * 2);
    // and the two halves of the budget agree, which is the whole point
    assert_eq!(
        kernel.with_context(|c| c.tokens()),
        kernel.item(item).unwrap().tokens
    );
    // out loud: a rewrite of recorded numbers is not something this crate does quietly
    let said: Vec<String> = std::iter::from_fn(|| events.try_recv().ok())
        .map(|event| event.name().to_owned())
        .collect();
    assert!(said.contains(&"context.recounted".to_owned()), "{said:?}");
}

/// And it does nothing at all when there is nothing to do, so a client that offers a snapshot's
/// calibration to a counter that never learnt anything does not spend a recount saying so.
#[test]
fn recalibrating_a_counter_that_does_not_learn_does_nothing() {
    let plain = kernel();
    // the default is `Calibrating`, so this is the case of a counter swapped for a plain one
    plain.set_counter(Arc::new(BytesPerToken::default()));
    let item = plain.push(ContextItem::file("big.rs", "x".repeat(4_000)));
    let before = plain.item(item).unwrap().tokens;

    let mut events = plain.subscribe();
    assert_eq!(plain.recalibrate(Calibration::default()), None);
    assert_eq!(plain.item(item).unwrap().tokens, before);
    assert!(events.try_recv().is_err(), "it announced something");

    // nor when the correction offered is the one already in force
    let learning = kernel();
    learning.push(ContextItem::file("big.rs", "x".repeat(4_000)));
    let mut events = learning.subscribe();
    assert_eq!(
        learning.recalibrate(Calibration::default()),
        Some(Calibration::default())
    );
    assert!(events.try_recv().is_err(), "it recounted for nothing");
}

/// Nor when the correction offered is one the counter will not apply. What was asked for and what
/// was applied are two questions, and the recount follows the second: a scale nothing can be done
/// with leaves the counter where it was, and rewriting every stored figure to what it already said
/// would be a recount announced for nothing.
#[test]
fn recalibrating_with_a_correction_the_counter_refuses_recounts_nothing() {
    let kernel = kernel();
    let item = kernel.push(ContextItem::file("big.rs", "x".repeat(4_000)));
    let before = kernel.item(item).unwrap().tokens;

    let mut events = kernel.subscribe();
    assert_eq!(
        kernel.recalibrate(Calibration {
            scale: f64::NAN,
            ..Calibration::default()
        }),
        Some(Calibration::default()),
        "what it knew before, which is also what it still knows"
    );

    assert_eq!(kernel.counter().calibration(), Some(Calibration::default()));
    assert_eq!(kernel.item(item).unwrap().tokens, before);
    assert!(events.try_recv().is_err(), "it recounted for nothing");
}

// -------------------------------------------------------------------------- abstaining out loud

/// The budget carries the abstention up to whoever reads it, and it is counted over the
/// projection rather than the context - so a picture that has been elided is not reported as a
/// hole in a request that no longer carries it.
#[test]
fn the_budget_says_how_much_of_the_request_nobody_priced() {
    let kernel = kernel();

    kernel.push(ContextItem::user("what is on the screen?"));
    assert!(
        kernel.budget().fully_counted(),
        "prose is priced, however badly"
    );
    assert_eq!(kernel.budget().uncounted, 0);

    let shot = kernel.push(ContextItem::user(Content::blob(
        "image/png",
        "A".repeat(400_000),
    )));
    let budget = kernel.budget();
    assert_eq!(budget.uncounted, 1, "one thing here has no number on it");
    assert!(!budget.fully_counted());
    assert_eq!(
        kernel.item(shot).unwrap().uncounted,
        1,
        "and the row says which one it is, so a pane does not present it as the cheap item"
    );
    assert_eq!(
        kernel.item(shot).unwrap().tokens,
        0,
        "while its token figure is the misleading one this exists to qualify"
    );

    // elided, the picture is a one-line marker: the request really is fully counted now, and a
    // budget still naming a hole would send a compactor after a context that has nothing left
    kernel.set_state(
        [shot],
        nachalnik::ContextState::Elided,
        Some("taken".into()),
    );
    assert_eq!(
        kernel.budget().uncounted,
        0,
        "what goes out is the marker, and the marker is text"
    );
    assert_eq!(
        kernel.item(shot).unwrap().uncounted,
        1,
        "though the item still holds one, which is the honest answer for the item"
    );
}

/// A picture in a turn's reasoning is disowned like one in its content, on the row as well as in
/// the budget.
///
/// note: the words beside it are priced, so a row that only asked about the content would show
/// the turn as fully counted with a picture in it.
#[test]
fn a_picture_in_a_turn_s_reasoning_is_not_priced_either() {
    let kernel = kernel();
    kernel.push(ContextItem::user("what is on the screen?"));
    let turn = kernel.push(
        ContextItem::assistant("a modal dialog", Vec::new())
            .with_reasoning(Some(Content::blob("image/png", "A".repeat(400_000)))),
    );

    assert_eq!(kernel.item(turn).unwrap().uncounted, 1);
    assert!(!kernel.budget().fully_counted());
}

/// A counter that implements `count` alone disowns nothing: a real tokenizer is installed by
/// writing that one method, and its budget is a measurement rather than a floor.
#[test]
fn a_counter_that_only_counts_disowns_nothing() {
    struct Chars;

    impl TokenCounter for Chars {
        fn count(&self, content: &Content) -> usize {
            content.to_text().chars().count()
        }
    }

    let kernel = kernel();
    kernel.set_counter(Arc::new(Chars));
    let item = kernel.push(ContextItem::user("what is on the screen?"));
    // and a picture, which is what a counter that knows only bytes abstains on: one that only
    // counts has said what it is worth, whatever that is
    let picture = kernel.push(ContextItem::user(Content::blob(
        "image/png",
        "A".repeat(4_000),
    )));

    assert_eq!(kernel.item(item).unwrap().uncounted, 0);
    assert_eq!(kernel.item(picture).unwrap().uncounted, 0);
    assert!(kernel.budget().fully_counted());
}

/// A request the counter could not fully price teaches it nothing, because the difference
/// between the two numbers is not an error it can attribute.
///
/// note: `Calibrating` corrects with a single multiplier, so an unpriced screenshot does not
/// stay a local gap - it gets spread over the bytes the counter *could* see. Prose beside one
/// picture settles on a scale well above 1, and from then on the prose reads high while the
/// picture still reads nothing: two figures wrong in opposite directions and no item's number
/// right. The ratio is cumulative, so removing the picture does not undo it.
#[tokio::test]
async fn a_request_carrying_something_unpriced_teaches_the_counter_nothing() {
    let kernel = kernel();
    let counter = Arc::new(Calibrating::new(BytesPerToken::default()));
    kernel.set_counter(counter.clone());
    kernel.set_provider(Arc::new(ScriptedProvider::new([
        ModelResponse {
            usage: Some(Usage {
                input_tokens: Some(1_500),
                output_tokens: Some(12),
                ..Usage::default()
            }),
            ..ModelResponse::text("a screenshot")
        },
        ModelResponse {
            usage: Some(Usage {
                input_tokens: Some(1_300),
                output_tokens: Some(12),
                ..Usage::default()
            }),
            ..ModelResponse::text("prose only")
        },
    ])));

    kernel.push(ContextItem::user("a".repeat(4_000)));
    let shot = kernel.push(ContextItem::user(Content::blob(
        "image/png",
        "A".repeat(400_000),
    )));

    kernel.turn().await.unwrap();
    assert_eq!(
        counter.calibration(),
        Calibration::default(),
        "1,500 tokens against an estimate that admits it is missing a picture says nothing \
         about the ratio, and learning from it would inflate the prose instead"
    );

    // take the picture out and the very next request is one it can learn from, unpoisoned
    kernel.set_state([shot], nachalnik::ContextState::Excluded, None);
    kernel.turn().await.unwrap();
    let learned = counter.calibration();
    assert_eq!(
        learned.observations, 1,
        "the text-only request, and only it"
    );
    assert_eq!(learned.reported, 1_300);
}

/// A request refused for being too long is the one measurement a session that has run out of
/// room can still be given, and it is taken.
///
/// note: what makes it worth more than a reported usage rather than less: it is the model's own
/// count of the bytes, in the units its limit is enforced in, where a usage figure is a bill and
/// may be quoted in whatever the endpoint in front of the model bills in. A counter that learns
/// only from answered requests learns nothing from the point where every request fails, which is
/// the point it most needs correcting at.
#[tokio::test]
async fn a_request_refused_for_its_length_is_a_lesson_like_any_other() {
    let kernel = kernel();
    let counter = Arc::new(Calibrating::new(BytesPerToken::default()));
    kernel.set_counter(counter.clone());
    kernel.set_provider(Arc::new(TooLongProvider::new(286_315, 262_144)));

    // note: a quarter of a million tokens of it, so that the refusal is about a request this size
    // rather than about a sentence. The pair has to be one the counter will learn from, and it is
    // not one unless both halves of the ratio are a real request; see `WORTH_LEARNING_FROM`
    let item = kernel.push(ContextItem::user("a".repeat(1_000_000)));
    let before = kernel.item(item).unwrap().tokens;
    let mut events = kernel.subscribe();

    assert!(kernel.step().await.is_err(), "the request is refused");

    let learned = counter.calibration();
    assert_eq!(learned.observations, 1);
    assert_eq!(
        learned.reported, 286_315,
        "the number the model put on the request it would not read"
    );
    assert!(
        learned.scale > 1.0,
        "and the counter is told it is estimating low: {}",
        learned.scale
    );

    kernel.recount();
    assert!(
        kernel.item(item).unwrap().tokens > before,
        "so the same bytes read higher from here on: {} vs {before}",
        kernel.item(item).unwrap().tokens
    );

    let overrun = drain(&mut events)
        .into_iter()
        .find_map(|event| match event {
            Event::ModelFailed { overrun, .. } => overrun,
            _ => None,
        });
    assert_eq!(
        overrun,
        Some(Overrun {
            tokens: 286_315,
            limit: Some(262_144)
        }),
        "and the numbers are on the stream, not only inside a sentence"
    );
}

/// The same condition as a reported usage: a request the counter could not fully price is not a
/// request it can attribute the difference on.
#[tokio::test]
async fn a_refusal_of_something_unpriced_teaches_the_counter_nothing() {
    let kernel = kernel();
    let counter = Arc::new(Calibrating::new(BytesPerToken::default()));
    kernel.set_counter(counter.clone());
    // the refusal's figure near enough to the counter's own, and both past what it learns from,
    // so that what keeps it from learning is the picture and nothing else
    kernel.set_provider(Arc::new(TooLongProvider::new(1_500, 1_000)));

    kernel.push(ContextItem::user("a".repeat(4_000)));
    kernel.push(ContextItem::user(Content::blob(
        "image/png",
        "A".repeat(400_000),
    )));

    let refused = kernel.step().await.expect_err("the request is refused");
    assert!(
        matches!(&refused, nachalnik::Error::Provider(e) if e.downcast_ref::<nachalnik::TooLong>().is_some()),
        "{refused:?}"
    );
    assert_eq!(
        counter.calibration(),
        Calibration::default(),
        "the picture is most of what was refused and none of what was counted"
    );
}

/// A request the kernel can already see is too long is not sent.
///
/// note: what the round trip would buy is the endpoint's own account of a figure that is already
/// on the screen, and it buys it after reading the whole request. The counter is an estimator, so
/// the check is `Config::refuse_oversized_requests` and not a rule; what it is not is a margin -
/// the endpoint refuses at the limit, and refusing earlier would be the kernel having a policy
/// about how full a context may be.
#[tokio::test]
async fn a_request_over_the_limit_is_refused_before_it_is_sent() {
    let kernel = kernel();
    let provider = Arc::new(
        ScriptedProvider::new([ModelResponse::text("never asked")])
            .with_info(nachalnik::ModelInfo::new("scripted", "scripted").with_context_limit(1_000)),
    );
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("a".repeat(8_000)));

    let mut events = kernel.subscribe();
    let refused = kernel.step().await;

    assert!(
        matches!(refused, Err(nachalnik::Error::TooLong(_))),
        "{refused:?}"
    );
    assert_eq!(
        provider.requests().len(),
        0,
        "and the provider was never asked"
    );
    assert_eq!(provider.remaining(), 1, "so its answer is still waiting");

    let overrun = drain(&mut events)
        .into_iter()
        .find_map(|event| match event {
            Event::StepFailed { overrun, .. } => overrun,
            _ => None,
        });
    assert_eq!(
        overrun,
        Some(Overrun {
            tokens: kernel.budget().used() as u64,
            limit: Some(1_000)
        }),
        "the numbers are on the stream, the same two a provider's own refusal carries"
    );
}

/// A limit of `0` is not a limit, to the refusal as to the budget.
///
/// note: `Budget::fraction_used` already read `0` as unknown, and the refusal read it as a limit
/// every request is over - so an endpoint listing a model's context as `0` had every request
/// refused while the budget said there was nothing to measure against.
#[tokio::test]
async fn a_limit_of_nought_refuses_nothing() {
    let kernel = kernel();
    let provider = Arc::new(
        ScriptedProvider::new([ModelResponse::text("answered")])
            .with_info(nachalnik::ModelInfo::new("scripted", "scripted").with_context_limit(0)),
    );
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("hello"));

    assert_eq!(kernel.budget().fraction_used(), None);
    kernel.step().await.expect("it was sent");
    assert_eq!(provider.requests().len(), 1);
}

/// Turned off, every request goes out and the endpoint has the last word.
#[tokio::test]
async fn a_kernel_told_not_to_refuse_sends_it_anyway() {
    let kernel = Kernel::new(Config {
        refuse_oversized_requests: false,
        ..Config::default()
    });
    let provider = Arc::new(
        ScriptedProvider::new([ModelResponse::text("answered")])
            .with_info(nachalnik::ModelInfo::new("scripted", "scripted").with_context_limit(1_000)),
    );
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("a".repeat(8_000)));

    kernel.step().await.expect("it was sent");
    assert_eq!(provider.requests().len(), 1);
}

/// A request that comes to exactly the limit fits it, and is sent.
///
/// note: the boundary, and it is the whole difference between a check and a margin. A model that
/// holds a thousand tokens holds a request of a thousand tokens - the endpoint refuses *over* the
/// limit, so a kernel refusing *at* it would be inventing a policy about how full a context may
/// be and enforcing it against an estimate. Nothing else in this suite pins the comparison: both
/// of the tests above it are thousands of tokens either side of the line, so the one character
/// that decides it can be changed without a single failure.
#[tokio::test]
async fn a_request_that_comes_to_exactly_the_limit_is_sent() {
    let kernel = kernel();
    kernel.push(ContextItem::user("a".repeat(8_000)));
    // the limit is read off the request rather than chosen, because what the counter makes of
    // those bytes is the counter's business and this test is about the comparison
    let exactly = kernel.budget().used();
    let provider = Arc::new(
        ScriptedProvider::new([ModelResponse::text("answered")]).with_info(
            nachalnik::ModelInfo::new("scripted", "scripted").with_context_limit(exactly),
        ),
    );
    kernel.set_provider(provider.clone());

    kernel.step().await.expect("a request that fits is sent");
    assert_eq!(provider.requests().len(), 1);
}

/// And a provider that does not say what the model holds has nothing to be measured against.
#[tokio::test]
async fn nothing_is_refused_against_a_limit_nobody_stated() {
    let kernel = kernel();
    let provider = Arc::new(
        ScriptedProvider::new([ModelResponse::text("answered")])
            .with_info(nachalnik::ModelInfo::new("scripted", "scripted").with_context_limit(None)),
    );
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("a".repeat(8_000)));

    kernel.step().await.expect("it was sent");
    assert_eq!(provider.requests().len(), 1);
}

/// What a request cost is told to the counter that estimated it, not to one installed meanwhile.
///
/// note: `observe` went to whichever counter was installed when the answer arrived. A counter
/// swapped in while the request was out learned an estimate it never made - which for
/// `Calibrating` is a correction to its scale worked out from somebody else's arithmetic.
#[tokio::test]
async fn a_counter_installed_mid_request_is_not_taught_the_old_ones_estimate() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use nachalnik::{BoxError, DeltaSink, ModelInfo, ModelRequest, Provider, async_trait};

    struct Watching(Arc<AtomicUsize>);

    impl TokenCounter for Watching {
        fn count(&self, content: &Content) -> usize {
            content.byte_len()
        }

        fn observe(&self, _estimated: usize, _reported: usize) {
            self.0.fetch_add(1, SeqCst);
        }
    }

    struct Swapping {
        kernel: std::sync::OnceLock<Kernel>,
        taught: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Provider for Swapping {
        fn info(&self) -> ModelInfo {
            ModelInfo::new("swapping", "swapping")
        }

        async fn respond(
            &self,
            _request: ModelRequest,
            _deltas: DeltaSink,
        ) -> Result<nachalnik::ModelResponse, BoxError> {
            let kernel = self.kernel.get().expect("wired");
            kernel.set_counter(Arc::new(Watching(self.taught.clone())));
            Ok(ModelResponse {
                usage: Some(Usage {
                    input_tokens: Some(40),
                    ..Default::default()
                }),
                ..ModelResponse::text("done")
            })
        }
    }

    let taught = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(Swapping {
        kernel: std::sync::OnceLock::new(),
        taught: taught.clone(),
    });
    let kernel = kernel();
    let _ = provider.kernel.set(kernel.clone());
    kernel.set_provider(provider);
    kernel.push(ContextItem::user("a question"));
    kernel.turn().await.expect("the turn ran");

    assert_eq!(
        taught.load(SeqCst),
        0,
        "the counter swapped in was told what a request it never counted cost"
    );
}

/// A counter that cannot price a tool's schema is not taught what a request carrying it cost, and
/// the budget says part of the request went unpriced.
///
/// note: the tools were priced and never asked about: a counter that abstained on JSON had a
/// request it could not price passed to `observe` as if it had priced all of it.
#[tokio::test]
async fn a_tool_schema_a_counter_cannot_price_is_unpriced() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct NoJson(Arc<AtomicUsize>);

    impl TokenCounter for NoJson {
        fn count(&self, content: &Content) -> usize {
            match content {
                Content::Json(_) => 0,
                other => other.byte_len(),
            }
        }

        fn uncounted(&self, content: &Content) -> usize {
            usize::from(matches!(content, Content::Json(_)))
        }

        fn observe(&self, _estimated: usize, _reported: usize) {
            self.0.fetch_add(1, SeqCst);
        }
    }

    let taught = Arc::new(AtomicUsize::new(0));
    let kernel = kernel();
    kernel.set_counter(Arc::new(NoJson(taught.clone())));
    kernel.add_tool(Arc::new(ConstTool::new("scan", Content::text("ok"))));
    kernel.set_provider(Arc::new(ScriptedProvider::new(vec![ModelResponse {
        usage: Some(Usage {
            input_tokens: Some(40),
            ..Default::default()
        }),
        ..ModelResponse::text("done")
    }])));
    kernel.push(ContextItem::user("a question"));

    assert_eq!(kernel.budget().uncounted, 1, "the schema");
    kernel.turn().await.expect("the turn ran");
    assert_eq!(
        taught.load(SeqCst),
        0,
        "taught a request it could not price"
    );
}

/// A counter that abstains on everything has both halves of a tool's definition counted as
/// unpriced: the schema, and the name with the description.
#[test]
fn a_tool_a_counter_abstains_on_entirely_is_two_pieces_unpriced() {
    struct Nothing;

    impl TokenCounter for Nothing {
        fn count(&self, _content: &Content) -> usize {
            0
        }

        fn uncounted(&self, _content: &Content) -> usize {
            1
        }
    }

    let kernel = kernel();
    kernel.set_counter(Arc::new(Nothing));
    kernel.push(ContextItem::user("a question"));
    let without = kernel.budget().uncounted;
    kernel.add_tool(Arc::new(ConstTool::new("scan", Content::text("ok"))));

    assert_eq!(
        kernel.budget().uncounted,
        without + 2,
        "the schema and the description"
    );
}
