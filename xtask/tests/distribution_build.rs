//! The distribution task accepts only targets covered by the archive checks.

use xtask::distribution_target;

#[test]
fn only_the_four_archive_targets_round_trip() {
    for tuple in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-pc-windows-msvc",
    ] {
        let target = distribution_target(tuple).unwrap();
        assert_eq!(target.to_string(), tuple);
    }
    for other in [
        "",
        "host-tuple",
        "x86_64-unknown-linux-gnu",
        "x86_64-apple-darwin",
    ] {
        distribution_target(other).unwrap_err();
    }
}
