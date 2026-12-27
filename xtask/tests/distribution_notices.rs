//! The archive carries the original license texts.

use xtask::{dist, fs};

#[test]
fn archive_licenses_match_the_project_and_bundled_assets() {
    let root = xtask::root().unwrap();
    let licenses = dist::licenses(&root).unwrap();
    let paths = [
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "themes/code/LICENSE",
        "fonts/BIZUDPGothic-OFL.txt",
        "fonts/JetBrainsMono-OFL.txt",
        "fonts/Montserrat-OFL.txt",
        "fonts/PlayfairDisplay-OFL.txt",
        "fonts/ShipporiMincho-OFL.txt",
        "fonts/ZenKakuGothicNew-OFL.txt",
    ];
    assert_eq!(licenses.len(), paths.len());
    for path in paths {
        let text = licenses.get(path).unwrap();
        assert_eq!(text.as_bytes(), fs::read(&root.join(path)).unwrap());
    }
}
