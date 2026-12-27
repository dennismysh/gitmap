//! Failing to save settings must be shown. In its own file because it breaks
//! the config folder that tests in one file share.

mod common;

use common::Harness;

const SAVE_ERROR: &str = "Your settings can't be saved";

#[test]
fn test_save_failure_is_shown_until_saving_works() {
    let mut harness = Harness::with_settings_open();
    // Saving writes here first, and a folder in its place makes that fail
    let blocker = gitmap::config::data_dir().join("config.json.tmp");
    std::fs::create_dir_all(&blocker).unwrap();

    harness.click_text("\u{25C0} Back");
    assert!(harness.shows(SAVE_ERROR), "in the main view");
    harness.app.show_settings = true;
    harness.frame();
    assert!(harness.shows(SAVE_ERROR), "in settings");
    harness.click_text("Try again");
    assert!(harness.shows(SAVE_ERROR), "still failing");

    std::fs::remove_dir(&blocker).unwrap();
    harness.click_text("Try again");
    assert!(!harness.shows(SAVE_ERROR));
}
