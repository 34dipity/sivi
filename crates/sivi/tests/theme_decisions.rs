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
