//! Replays the traces of `specs/binder.qnt` through `binder::step` and compares the full state after every step.
//!
//! The synthetic master exercises fallback, and the bundled masters supply their actual slot grammars.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sivi_core::bind::grammar;
use sivi_core::binder::{BindState, Input, Phase, Refusal, Step, step, unfilled};
use sivi_core::diagnostic::Code;
use sivi_core::ir::{BlockKind, HeadingLevel};
use sivi_core::slot_rules::{BlockFacts, MAX_SLOTS, SlotGrammar};
use sivi_core::theme::{Binding, BlockKindSet, Capacity};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The directory of the committed traces, which `cargo xtask gen --traces` writes and `cargo xtask proofs` compares.
const TRACES: &str = "../../specs/traces";

/// How many traces of the model the manifest commits.
const TRACE_COUNT: usize = 100;
const TRACE_STEPS: usize = 12;

/// The model's slots in order: the title, the subtitle, the text flow, the image that follows it, and the section.
const MODEL_SLOTS: usize = 5;

fn slot(
    binds: Binding,
    accepts: BlockKindSet,
    follows: Option<usize>,
    blocks: Option<u32>,
) -> SlotGrammar {
    SlotGrammar {
        binds,
        accepts,
        required: false,
        follows,
        capacity: Capacity::default().with_max_blocks(blocks),
    }
}

/// The synthetic master of `specs/binder.qnt`.
fn synthetic() -> [SlotGrammar; MODEL_SLOTS] {
    let text = BlockKindSet::EMPTY
        .with(BlockKind::Paragraph)
        .with(BlockKind::List);
    [
        slot(Binding::Title, BlockKindSet::EMPTY, None, None),
        slot(
            Binding::Subtitle,
            BlockKindSet::EMPTY.with(BlockKind::Paragraph),
            None,
            None,
        ),
        slot(Binding::Flow, text, None, Some(2)),
        slot(
            Binding::Flow,
            BlockKindSet::EMPTY.with(BlockKind::Image),
            Some(2),
            Some(1),
        ),
        slot(Binding::Section(1), text, None, Some(2)),
    ]
}

fn master(name: &str) -> Result<Vec<SlotGrammar>> {
    match name {
        "synthetic" => Ok(synthetic().to_vec()),
        "figure" | "comparison" => {
            let theme = sivi_theme::parse(sivi_theme::PLAIN)
                .map_err(|errors| anyhow::anyhow!("invalid plain theme: {errors:?}"))?;
            theme
                .masters
                .iter()
                .find(|item| item.name.as_str() == name)
                .map(grammar)
                .with_context(|| format!("missing master {name}"))
        }
        _ => bail!("unknown master {name}"),
    }
}

/// The model's variables carry the module path as a prefix, which the replay drops.
fn variable<'a>(state: &'a Value, name: &str) -> Result<&'a Value> {
    state
        .as_object()
        .context("an ITF state is an object")?
        .iter()
        .find_map(|(key, value)| (key.rsplit("::").next() == Some(name)).then_some(value))
        .with_context(|| format!("the trace has no variable {name}"))
}

fn integer(value: &Value) -> Result<i64> {
    value
        .get("#bigint")
        .and_then(Value::as_str)
        .context("an ITF integer")?
        .parse()
        .context("an ITF integer")
}

/// A slot index, or `None` where the model writes minus one.
fn slot_index(value: &Value) -> Result<Option<usize>> {
    let number = integer(value)?;
    Ok(if number == -1 {
        None
    } else {
        Some(usize::try_from(number)?)
    })
}

fn tag(value: &Value) -> Result<&str> {
    value
        .get("tag")
        .and_then(Value::as_str)
        .context("an ITF variant")
}

fn phase(value: &Value) -> Result<Phase> {
    Ok(match tag(value)? {
        "Start" => Phase::Start,
        "Titled" => Phase::Titled,
        "Flowing" => Phase::Flow,
        "InSection" => Phase::Section(u32::try_from(integer(
            value.get("value").context("a section number")?,
        )?)?),
        other => bail!("unknown phase {other}"),
    })
}

/// Keep list length out of the input to the binder.
fn block(name: &str) -> Result<BlockFacts> {
    const DEPTH: u32 = 2;
    let (kind, depth) = match name {
        "Paragraph" => (BlockKind::Paragraph, 0),
        "ListBlock" | "LongList" => (BlockKind::List, DEPTH),
        "DeepList" => (BlockKind::List, DEPTH + 1),
        "Image" => (BlockKind::Image, 0),
        "Code" => (BlockKind::Code, 0),
        "Table" => (BlockKind::Table, 0),
        "Quote" => (BlockKind::Quote, 0),
        other => bail!("unknown kind {other}"),
    };
    Ok(BlockFacts::new(kind, depth))
}

fn input(value: &Value) -> Result<Input> {
    Ok(match tag(value)? {
        "TitleHeading" => Input::Heading(HeadingLevel::Title),
        "SectionHeading" => Input::Heading(HeadingLevel::Section),
        "Block" => Input::Block(block(tag(value.get("value").context("a block kind")?)?)?),
        other => bail!("unknown input {other}"),
    })
}

/// The fill counts of the model's map from slot to count, each slot once and in order.
fn filled(value: &Value, size: usize) -> Result<[u32; MAX_SLOTS]> {
    let pairs = value
        .get("#map")
        .and_then(Value::as_array)
        .context("a map over the slots")?;
    ensure!(
        pairs.len() == size && size <= MAX_SLOTS,
        "a map over every slot"
    );
    let mut counts = [0; MAX_SLOTS];
    for (index, pair) in pairs.iter().enumerate() {
        let Some([key, count]) = pair.as_array().map(Vec::as_slice) else {
            bail!("a map entry is a pair");
        };
        ensure!(integer(key)? == i64::try_from(index)?, "slots in order");
        if let Some(slot) = counts.get_mut(index) {
            *slot = u32::try_from(integer(count)?)?;
        }
    }
    Ok(counts)
}

/// The binder state one state of a trace records.
fn decode(value: &Value, name: &str, slots: &[SlotGrammar]) -> Result<BindState> {
    let state = BindState {
        phase: phase(variable(value, "phase")?)?,
        filled: filled(variable(value, "filled")?, slots.len())?,
        last: slot_index(variable(value, "last")?)?,
    };
    ensure!(variable(value, "master")? == name, "the master changed");
    ensure!(
        slot_index(variable(value, "missing")?)? == unfilled(slots, state),
        "the first empty required slot differs"
    );
    Ok(state)
}

fn reason(value: &Value) -> Result<Option<Refusal>> {
    let reason = match tag(value)? {
        "None" => return Ok(None),
        "LateTitle" => Refusal::LateTitle,
        "SectionCount" => Refusal::SectionCount,
        "SectionRequired" => Refusal::SectionRequired(u32::try_from(integer(
            value.get("value").context("a section number")?,
        )?)?),
        "SectionKind" => Refusal::SectionKind,
        "FlowKind" => Refusal::FlowKind,
        "Capacity" => Refusal::Capacity,
        other => bail!("unknown refusal {other}"),
    };
    Ok(Some(reason))
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Outcome {
    Bound(usize),
    Labelled(usize),
    Refused(Refusal),
    Missing(Option<usize>),
    Followed,
    Fallback,
}

type Coverage = HashMap<String, HashSet<Outcome>>;

fn expected(name: &str) -> Result<HashSet<Outcome>> {
    let mut outcomes = HashSet::from([
        Outcome::Missing(None),
        Outcome::Refused(Refusal::FlowKind),
        Outcome::Refused(Refusal::SectionCount),
        Outcome::Refused(Refusal::Capacity),
        Outcome::Refused(Refusal::LateTitle),
    ]);
    if name == "comparison" {
        outcomes.insert(Outcome::Refused(Refusal::SectionRequired(1)));
    }
    for (index, slot) in master(name)?.iter().enumerate() {
        outcomes.insert(Outcome::Bound(index));
        if matches!(slot.binds, Binding::Section(_)) {
            outcomes.insert(Outcome::Labelled(index));
            outcomes.insert(Outcome::Refused(Refusal::SectionKind));
        }
        if slot.required {
            outcomes.insert(Outcome::Missing(Some(index)));
        }
        if slot.follows.is_some() {
            outcomes.insert(Outcome::Followed);
        }
    }
    if name == "synthetic" {
        outcomes.insert(Outcome::Fallback);
    }
    Ok(outcomes)
}

fn require_coverage(coverage: &Coverage) -> Result<()> {
    for name in ["comparison", "figure", "synthetic"] {
        let seen = coverage
            .get(name)
            .with_context(|| format!("no {name} traces"))?;
        let required = expected(name)?;
        ensure!(
            seen == &required,
            "{name}: missing outcomes {:?}",
            required.difference(seen).collect::<Vec<_>>()
        );
    }
    Ok(())
}

fn replay(text: &str) -> Result<usize> {
    collect(text, &mut Coverage::new())
}

/// Count only outcomes that the model and the binder agree on.
fn collect(text: &str, coverage: &mut Coverage) -> Result<usize> {
    let document: Value = serde_json::from_str(text)?;
    let states = document
        .get("states")
        .and_then(Value::as_array)
        .context("a trace holds states")?;
    let initial = states.first().context("a trace needs an initial state")?;
    let name = variable(initial, "master")?
        .as_str()
        .context("a master name")?;
    let slots = master(name)?;
    ensure!(
        decode(initial, name, &slots)? == BindState::default()
            && slot_index(variable(initial, "previous")?)?.is_none()
            && slot_index(variable(initial, "bound")?)?.is_none()
            && reason(variable(initial, "refusal")?)?.is_none(),
        "the binder must start empty"
    );
    let mut replayed: usize = 0;
    let seen = coverage.entry(name.to_owned()).or_default();
    seen.insert(Outcome::Missing(unfilled(&slots, BindState::default())));
    for (index, pair) in states.windows(2).enumerate() {
        let (Some(before), Some(after)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        let read = input(variable(after, "input")?)?;
        let expected_bound = slot_index(variable(after, "bound")?)?;
        let refusal = reason(variable(after, "refusal")?)?;
        let expected_state = decode(after, name, &slots)?;
        seen.insert(Outcome::Missing(unfilled(&slots, expected_state)));
        let prior = decode(before, name, &slots)?;
        ensure!(
            slot_index(variable(after, "previous")?)? == prior.last,
            "step {index}: the previous slot differs"
        );
        match step(&slots, prior, read) {
            Step::Bound { slot, state } => {
                ensure!(
                    expected_bound == Some(slot) && refusal.is_none(),
                    "step {index}: the binder bound slot {slot} but the model wrote {expected_bound:?} {refusal:?}"
                );
                ensure!(
                    state == expected_state,
                    "step {index}: the states differ after binding"
                );
                if read == Input::Heading(HeadingLevel::Section) {
                    seen.insert(Outcome::Labelled(slot));
                } else {
                    seen.insert(Outcome::Bound(slot));
                }
                if matches!(read, Input::Block(_))
                    && let Some(last) = prior.last
                    && let Some(follower) = slots.iter().position(|item| item.follows == Some(last))
                {
                    seen.insert(if slot == follower {
                        Outcome::Followed
                    } else {
                        Outcome::Fallback
                    });
                }
            }
            Step::Refused {
                reason: found,
                state,
            } => {
                ensure!(
                    expected_bound.is_none() && refusal == Some(found),
                    "step {index}: the binder refused with {found:?} but the model wrote {expected_bound:?} {refusal:?}"
                );
                ensure!(
                    state == prior && state == expected_state,
                    "step {index}: a refusal changed the state"
                );
                seen.insert(Outcome::Refused(found));
            }
        }
        replayed = replayed.saturating_add(1);
    }
    Ok(replayed)
}

#[test]
fn a_refusal_must_name_the_right_rule_and_section() {
    let number = |value: i32| serde_json::json!({"#bigint": value.to_string()});
    let initial = serde_json::json!({
        "master": "comparison", "phase": {"tag": "Start"}, "previous": number(-1),
        "filled": {"#map": [[number(0), number(0)], [number(1), number(0)], [number(2), number(0)]]},
        "last": number(-1), "missing": number(0),
        "input": {"tag": "TitleHeading"}, "bound": number(-1), "refusal": {"tag": "None"},
    });
    let mut end = initial.clone();
    end["input"] = serde_json::json!({"tag":"Block", "value":{"tag":"Paragraph"}});
    let trace = |reason: Value| {
        let mut after = end.clone();
        after["refusal"] = reason;
        replay(&serde_json::json!({"states":[initial, after]}).to_string())
    };
    let needed = |n| serde_json::json!({"tag":"SectionRequired","value":number(n)});
    assert_eq!(trace(needed(1)).unwrap(), 1);
    trace(needed(2)).unwrap_err();
    for wrong in ["None", "FlowKind", "SectionKind", "Unknown"] {
        trace(serde_json::json!({"tag":wrong})).unwrap_err();
    }
}

#[test]
fn only_minus_one_can_stand_for_a_missing_slot() {
    let slot = |value: &str| slot_index(&serde_json::json!({"#bigint": value}));
    slot("-2").unwrap_err();
    assert_eq!(slot("-1").unwrap(), None);
    assert_eq!(slot("0").unwrap(), Some(0));
}

#[test]
fn the_figure_master_requires_its_image_after_the_title() {
    let number = |value: i32| serde_json::json!({"#bigint": value.to_string()});
    let state = |title, last, phase, missing| {
        serde_json::json!({
            "master": "figure", "phase": {"tag": phase},
            "previous": number(-1),
            "filled": {"#map": [[number(0), number(title)], [number(1), number(0)], [number(2), number(0)]]},
            "last": number(last), "missing": number(missing),
            "input": {"tag": "TitleHeading"}, "bound": number(last), "refusal": {"tag":"None"},
        })
    };
    let mut trace = serde_json::json!({
        "states": [state(0, -1, "Start", 0), state(1, 0, "Titled", 1)]
    });
    assert_eq!(replay(&trace.to_string()).unwrap(), 1);
    trace["states"][1]["previous"] = number(1);
    replay(&trace.to_string()).unwrap_err();
    trace["states"][1]["previous"] = number(-1);
    trace["states"][1]["missing"] = number(-1);
    replay(&trace.to_string()).unwrap_err();
    trace["states"][1]["missing"] = number(1);
    trace["states"][1]["master"] = serde_json::json!("comparison");
    replay(&trace.to_string()).unwrap_err();
    trace["states"][1]["master"] = serde_json::json!("figure");
    trace["states"][0].as_object_mut().unwrap().remove("master");
    replay(&trace.to_string()).unwrap_err();
}

#[test]
fn comparison_sections_limit_depth_and_admit_long_lists() {
    let slots = master("comparison").unwrap();
    let mut state = BindState::default();
    for section in 1..=2 {
        let Step::Bound { state: next, .. } =
            step(&slots, state, Input::Heading(HeadingLevel::Section))
        else {
            panic!("missing comparison section");
        };
        state = next;
        assert_eq!(state.phase, Phase::Section(section));
        let decide = |name| {
            let block = serde_json::json!({"tag":"Block","value":{"tag":name}});
            input(&block).map(|read| step(&slots, state, read))
        };
        assert!(matches!(decide("Table"), Ok(Step::Bound { .. })));
        assert!(matches!(decide("ListBlock"), Ok(Step::Bound { .. })));
        assert!(matches!(decide("LongList"), Ok(Step::Bound { .. })));
        assert_eq!(
            decide("DeepList").unwrap().refusal_code(),
            Some(Code::CapacityExceeded)
        );
        assert_eq!(
            decide("Quote").unwrap().refusal_code(),
            Some(Code::NoSlotForBlock)
        );
    }
}

#[test]
fn every_outcome_is_required_for_its_own_master() {
    let complete = Coverage::from(
        ["comparison", "figure", "synthetic"]
            .map(|name| (name.to_owned(), expected(name).unwrap())),
    );
    require_coverage(&complete).unwrap();
    for (name, outcomes) in &complete {
        for outcome in outcomes {
            let mut incomplete = complete.clone();
            assert!(incomplete.get_mut(name).unwrap().remove(outcome));
            require_coverage(&incomplete).unwrap_err();
        }
    }
}

#[test]
fn every_committed_trace_replays_through_the_binder() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(TRACES);
    let mut coverage = Coverage::new();
    let mut rejected_wrong_reason = false;
    for index in 0..TRACE_COUNT {
        let path = directory.join(format!("binder.{index}.itf.json"));
        let text = sivi::io::read_to_string(&path)
            .with_context(|| {
                format!(
                    "read {}; run `cargo xtask gen --traces` to write the traces",
                    path.display()
                )
            })
            .unwrap();
        let steps = collect(&text, &mut coverage).map_err(|error| error.to_string());
        assert_eq!(steps, Ok(TRACE_STEPS), "{}", path.display());
        if !rejected_wrong_reason && text.contains(r#""FlowKind""#) {
            let wrong = text.replacen(r#""FlowKind""#, r#""SectionKind""#, 1);
            assert!(
                replay(&wrong).is_err(),
                "{} accepted the wrong reason for E0303",
                path.display()
            );
            rejected_wrong_reason = true;
        }
    }
    assert!(rejected_wrong_reason, "no refusal in the flow to change");
    require_coverage(&coverage).unwrap();
}

fn check_probe(text: &str) -> Result<()> {
    let mut document: Value = serde_json::from_str(text)?;
    let states = document
        .get_mut("states")
        .and_then(Value::as_array_mut)
        .context("the probe needs states")?;
    let end = states.pop().context("the probe needs a violation")?;
    let prior = states.last().context("missing predecessor")?;
    let name = variable(prior, "master")?.as_str().context("master name")?;
    let mut slots = master(name)?;
    let before = decode(prior, name, &slots)?;
    let after = decode(&end, name, &slots)?;
    let read = input(variable(&end, "input")?)?;
    let bound = slot_index(variable(&end, "bound")?)?.context("the probe must bind a block")?;
    ensure!(
        reason(variable(&end, "refusal")?)?.is_none()
            && slot_index(variable(&end, "previous")?)? == before.last,
        "the probe must continue from its predecessor"
    );
    replay(&document.to_string())?;
    let actual = step(&slots, before, read);
    ensure!(
        actual.refusal_code() == Some(Code::CapacityExceeded)
            && matches!(actual, Step::Refused { state, .. } if state == before),
        "the real binder must refuse the final block at capacity"
    );
    for slot in &mut slots {
        slot.capacity = slot.capacity.with_max_blocks(None);
    }
    ensure!(
        step(&slots, before, read)
            == Step::Bound {
                slot: bound,
                state: after
            },
        "only removing block limits should reproduce the final step"
    );
    Ok(())
}

#[test]
fn an_invalid_trace_cannot_substitute_for_a_capacity_violation() {
    check_probe(r#"{"states":[]}"#).unwrap_err();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(TRACES);
    let text = sivi::io::read_to_string(&path.join("binder_probe.itf.json")).unwrap();
    let mut trace: Value = serde_json::from_str(&text).unwrap();
    trace["states"][0] = Value::Null;
    check_probe(&trace.to_string()).unwrap_err();
}

#[test]
fn the_probe_trace_ends_in_a_state_the_binder_never_reaches() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(TRACES)
        .join("binder_probe.itf.json");
    let text = sivi::io::read_to_string(&path).with_context(|| {
        format!(
            "read {}; run `cargo xtask gen --traces` to write the traces",
            path.display()
        )
    })?;
    ensure!(
        synthetic().map(|slot| slot.capacity.max_blocks())
            == [None, None, Some(2), Some(1), Some(2)],
        "the synthetic master must match the block limits in the model"
    );
    check_probe(&text)
}
