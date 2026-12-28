//! Lines of libraries and generated files are counted apart from your own.

mod common;

use common::{commits, git, init_repo, Harness};
use gitmap::library_files::{is_large_data, is_library_path};
use gitmap::scanner::{detect_identity, update_repo, DayStats, RepoStats};
use std::path::Path;

fn write_and_commit(repo: &Path, files: &[(&str, usize)]) {
    for (file, lines) in files {
        let path = repo.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = (0..*lines).map(|i| format!("{file} {i}\n")).collect();
        std::fs::write(path, text).unwrap();
    }
    git(repo, &["add", "-A", "-f"]);
    git(repo, &["commit", "-m", "files"]);
}

fn scan(repo: &Path, previous: Option<&RepoStats>) -> RepoStats {
    let identity = detect_identity(repo).unwrap();
    update_repo(repo, &identity, true, previous).unwrap().expect("something changed")
}

/// (own insertions, own deletions, library insertions, library deletions)
fn lines(stats: &RepoStats) -> (u32, u32, u32, u32) {
    let total = stats.days.values().fold(DayStats::default(), |sum, day| sum.merge(day));
    (
        total.insertions,
        total.deletions,
        total.library_insertions,
        total.library_deletions,
    )
}

#[test]
fn test_recognizes_library_paths() {
    for path in [
        "node_modules/react/index.js",
        "app/node_modules/a.js",
        "Cargo.lock",
        "web/package-lock.json",
        "js/dist/chunk.js",
        "js/bridge.bundle.js",
        "static/jquery.min.js",
        "rust/target/debug/deps/a.d",
        "app/build/intermediates/a.xml",
        "android/app/.cxx/a.json",
        "lib/model.g.dart",
        "gradlew",
    ] {
        assert!(is_library_path(Path::new(path)), "{path}");
    }
    for path in [
        "src/main.rs",
        "build/gulpfile.js",
        "src/target/mod.rs",
        "src/vendor.rs",
        "deps/parser.c",
        "distance/a.rs",
        "locks/lock.rs",
        "bundle.js",
        "docs/plan.md",
    ] {
        assert!(!is_library_path(Path::new(path)), "{path}");
    }
}

#[test]
fn test_only_data_files_can_be_too_large() {
    assert!(is_large_data(Path::new("luts/cool.cube"), 5_001));
    assert!(is_large_data(Path::new("verses.JSON"), 5_001));
    assert!(!is_large_data(Path::new("verses.json"), 5_000));
    assert!(!is_large_data(Path::new("model.swift"), 50_000));
    assert!(!is_large_data(Path::new("plan.md"), 50_000));
}

#[test]
fn test_library_lines_are_counted_separately() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    write_and_commit(&repo, &[("app.js", 10), ("node_modules/x.js", 500), ("yarn.lock", 30)]);
    write_and_commit(&repo, &[("data.json", 5_001), ("small.json", 7)]);
    git(&repo, &["rm", "-r", "-q", "node_modules"]);
    git(&repo, &["commit", "-m", "remove"]);

    assert_eq!(lines(&scan(&repo, None)), (17, 0, 5_531, 500));
}

#[test]
fn test_gitattributes_overrides_the_guess_for_all_history() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    write_and_commit(&repo, &[("vendor/mine.js", 10), ("schema.js", 100), ("api.js", 1_000)]);
    let before = scan(&repo, None);
    assert_eq!(lines(&before), (1_100, 0, 10, 0));

    let attributes = "vendor/** -linguist-vendored\nschema.js linguist-generated\n\
                      api.js linguist-generated=true\n";
    std::fs::write(repo.join(".gitattributes"), attributes).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "attributes"]);

    // 10 lines in vendor/ and the 3 of .gitattributes itself
    let expected = (13, 0, 1_100, 0);
    assert_eq!(lines(&scan(&repo, Some(&before))), expected, "after an update");
    assert_eq!(lines(&scan(&repo, None)), expected, "from scratch");
}

#[test]
fn test_removed_commits_take_their_library_lines_along() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    write_and_commit(&repo, &[("a.js", 1)]);
    write_and_commit(&repo, &[("b.js", 5), ("dist/b.js", 50)]);
    let before = scan(&repo, None);
    assert_eq!(lines(&before), (6, 0, 50, 0));
    git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(lines(&scan(&repo, Some(&before))), (1, 0, 0, 0));
}

#[test]
fn test_moving_a_big_folder_changes_no_lines() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    let names: Vec<String> = (0..1_200).map(|i| format!("old/{i}.txt")).collect();
    let files: Vec<(&str, usize)> = names.iter().map(|name| (name.as_str(), 3)).collect();
    write_and_commit(&repo, &files);
    std::fs::rename(repo.join("old"), repo.join("new")).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "move"]);

    assert_eq!(lines(&scan(&repo, None)), (3_600, 0, 0, 0));
}

#[test]
fn test_library_lines_are_shown_beside_the_totals() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path());
    write_and_commit(&repo, &[("app.js", 12)]);
    let mut harness = Harness::open();
    harness.app.config.tracked_repos.push(repo.clone());
    harness.app.rescan_all();
    harness.run_until("repo scanned", |app| commits(app) == 2);
    assert!(harness.shows("+12"));
    assert!(!harness.shows("Library and generated"), "nothing to show");

    write_and_commit(&repo, &[("node_modules/x.js", 2_500)]);
    harness.app.rescan_all();
    harness.run_until("repo scanned", |app| commits(app) == 3);
    assert!(harness.shows("+12"));
    assert!(harness.shows("Library and generated: +2.5k \u{2212}0"));
}
