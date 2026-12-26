//! Check channel rounding and slot references over finite sets of inputs.

#[test]
#[cfg_attr(miri, ignore = "the native test evaluates over 65 million blends")]
fn every_channel_pair_rounds_to_the_nearest_byte_at_each_opacity() {
    use sivi_core::color::mix;
    use sivi_core::theme::Thousandths;

    const SCALE: i64 = Thousandths::ONE.0;
    const HALF: i64 = SCALE / 2;
    const CASES: u32 = 65_601_536;
    let rounds_up_at_half = -HALF..HALF;
    let mut checked = 0_u32;
    for above in u8::MIN..=u8::MAX {
        for below in u8::MIN..=u8::MAX {
            let base = i64::from(below).strict_mul(SCALE);
            let slope = i64::from(above).strict_sub(i64::from(below));
            for opacity in 0..=SCALE {
                let found = mix(above, Thousandths(opacity), below)
                    .unwrap_or_else(|| panic!("missing blend for {above}, {opacity}, {below}"));
                let exact = base.strict_add(slope.strict_mul(opacity));
                let residual = exact.strict_sub(i64::from(found).strict_mul(SCALE));
                assert!(
                    rounds_up_at_half.contains(&residual),
                    "{above} over {below} at {opacity} gave {found} for {exact}/{SCALE}"
                );
                checked = checked.strict_add(1);
            }
        }
    }
    assert_eq!(checked, CASES);
}

#[test]
fn slot_references_report_the_first_fault_for_up_to_three_slots() {
    use sivi_core::theme_rules::{FollowsFault, follows_fault};
    use std::collections::BTreeSet;

    const SLOTS: usize = 3;
    const CASES: usize = 156;
    const TARGETS: [Option<usize>; 5] = [None, Some(0), Some(1), Some(2), Some(usize::MAX)];

    fn expected(links: &[Option<usize>]) -> Option<FollowsFault> {
        let invalid = links
            .iter()
            .enumerate()
            .find_map(|(slot, link)| match link {
                Some(target) if *target == slot => Some(FollowsFault::SelfReference(slot)),
                Some(target) if links.get(*target).is_none() => Some(FollowsFault::Unknown(slot)),
                _ => None,
            });
        invalid.or_else(|| {
            (0..links.len()).find_map(|start| {
                let mut seen = BTreeSet::new();
                std::iter::successors(Some(start), |&slot| links.get(slot).copied().flatten())
                    .any(|slot| !seen.insert(slot))
                    .then_some(FollowsFault::Cycle(start))
            })
        })
    }

    fn visit(links: &mut Vec<Option<usize>>) -> usize {
        assert_eq!(follows_fault(links), expected(links), "{links:?}");
        let mut count = 1_usize;
        if links.len() < SLOTS {
            for target in TARGETS {
                links.push(target);
                count = count.strict_add(visit(links));
                assert_eq!(links.pop(), Some(target));
            }
        }
        count
    }

    assert_eq!(visit(&mut Vec::new()), CASES);
}
