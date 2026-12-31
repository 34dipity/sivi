//! The theme loader never panics, refuses a file exactly when it reports a diagnostic, and reads the same text the same way twice.
#![cfg_attr(not(test), no_main)]

#[cfg(not(test))]
libfuzzer_sys::fuzz_target!(|data: &[u8]| check(data));

fn each_path_once(rows: &[sivi_theme::Setting]) -> bool {
    let mut paths = std::collections::BTreeSet::new();
    rows.iter().all(|row| paths.insert(row.path.as_str()))
}

pub(crate) fn check(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let result = sivi_theme::parse(text);
    let mut rows = Vec::new();
    let traced = sivi_theme::inspect(text, Some(&mut rows)).map(|(theme, _)| theme);
    assert_eq!(
        result, traced,
        "recording sources preserves the model and diagnostics"
    );
    assert_eq!(
        rows.is_empty(),
        result.is_err(),
        "only a complete model has settings"
    );
    assert!(each_path_once(&rows), "a theme setting has only one source");
    match &result {
        Ok(theme) => {
            assert!(!theme.masters.is_empty(), "a theme that loads has a master");
            for master in &theme.masters {
                assert!(!master.slots.is_empty(), "a master that loads has a slot");
            }
        }
        Err(diagnostics) => assert!(!diagnostics.is_empty(), "a refusal names a diagnostic"),
    }
    assert_eq!(
        result.is_ok(),
        sivi_theme::parse(text).is_ok(),
        "the load is deterministic"
    );
}

#[test]
fn the_source_check_rejects_a_second_copy_of_the_same_paths() {
    let mut rows = Vec::new();
    let child = "schema = 1\nextends = 'plain'\n[colors]\naccent = '#567899'\n";
    sivi_theme::inspect(child, Some(&mut rows)).unwrap();
    assert!(!rows.is_empty());
    assert!(each_path_once(&rows));
    sivi_theme::inspect(child, Some(&mut rows)).unwrap();
    assert!(!each_path_once(&rows));
}
