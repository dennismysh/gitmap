use chrono::NaiveDate;
use gitmap::scanner::{detect_identity, scan_repo, update_repo};
use gitmap::store::CommitStore;
use gitmap::watcher::RepoWatcher;
use std::path::{Path, PathBuf};
use std::process::Command;

const DAY1: &str = "2026-03-01T10:00:00Z";
const DAY2: &str = "2026-03-02T10:00:00Z";

fn git(repo: &Path, date: &str, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn init_repo(root: &Path, name: &str) -> PathBuf {
    let repo = root.join(name);
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, DAY1, &["init", "-b", "main"]);
    git(&repo, DAY1, &["config", "user.name", "Test User"]);
    git(&repo, DAY1, &["config", "user.email", "test@example.com"]);
    repo
}

/// Commit a new two-line file.
fn commit(repo: &Path, date: &str, file: &str) {
    std::fs::write(repo.join(file), "one\ntwo\n").unwrap();
    git(repo, date, &["add", "."]);
    git(repo, date, &["commit", "-m", file]);
}

/// Update the store with the checked-out branch only.
fn update(store: &mut CommitStore, repo: &Path) {
    update_branches(store, repo, false);
}

/// Update the store the way the app does, and check it against a full scan.
fn update_branches(store: &mut CommitStore, repo: &Path, all_branches: bool) {
    let identity = detect_identity(repo).unwrap();
    if let Some(stats) = update_repo(repo, &identity, all_branches, store.repo(repo)).unwrap() {
        store.set_repo(repo, stats);
    }
    let full = scan_repo(repo, &identity, all_branches).unwrap();
    assert_eq!(
        format!("{:?}", sorted(&store.repo(repo).unwrap().days)),
        format!("{:?}", sorted(&full)),
        "incremental update differs from a full scan"
    );
}

fn sorted<V>(map: &std::collections::HashMap<NaiveDate, V>) -> std::collections::BTreeMap<&NaiveDate, &V> {
    map.iter().collect()
}

fn commits_on(store: &CommitStore, day: u32) -> u32 {
    store
        .get(NaiveDate::from_ymd_opt(2026, 3, day).unwrap())
        .map_or(0, |d| d.commits)
}

#[test]
fn test_empty_store() {
    assert!(CommitStore::new().stats().is_empty());
}

#[test]
fn test_every_commit_on_the_same_day_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let mut store = CommitStore::new();
    for (i, file) in ["a", "b", "c"].iter().enumerate() {
        commit(&repo, DAY1, file);
        update(&mut store, &repo);
        update(&mut store, &repo); // a repeated event must not double count
        assert_eq!(commits_on(&store, 1), i as u32 + 1);
    }
}

#[test]
fn test_activity_in_one_repo_does_not_hide_another() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (init_repo(dir.path(), "a"), init_repo(dir.path(), "b"));
    let mut store = CommitStore::new();
    commit(&a, DAY2, "a");
    update(&mut store, &a);
    commit(&b, DAY1, "b");
    update(&mut store, &b);
    commit(&b, DAY2, "c");
    update(&mut store, &b);
    assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (1, 2));
}

#[test]
fn test_rewritten_history_and_branch_switches() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let mut store = CommitStore::new();
    commit(&repo, DAY1, "a");
    commit(&repo, DAY1, "b");
    update(&mut store, &repo);

    git(&repo, DAY2, &["commit", "--amend", "--reset-author", "-m", "amended"]);
    update(&mut store, &repo);
    assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (1, 1));

    git(&repo, DAY2, &["checkout", "-b", "feature", "HEAD~1"]);
    commit(&repo, DAY2, "c");
    commit(&repo, DAY2, "d");
    update(&mut store, &repo);
    assert_eq!(commits_on(&store, 2), 2);

    git(&repo, DAY2, &["checkout", "main"]);
    git(&repo, DAY2, &["merge", "--no-ff", "-m", "merge", "feature"]);
    update(&mut store, &repo);

    git(&repo, DAY2, &["reset", "--hard", "HEAD~2"]);
    update(&mut store, &repo);
    assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (1, 0));
}

#[test]
fn test_full_rescan_when_old_head_is_gone_or_identity_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let mut store = CommitStore::new();
    commit(&repo, DAY1, "a");
    commit(&repo, DAY1, "b");
    update(&mut store, &repo);

    git(&repo, DAY2, &["commit", "--amend", "--reset-author", "-m", "amended"]);
    git(&repo, DAY2, &["reflog", "expire", "--expire=now", "--all"]);
    git(&repo, DAY2, &["gc", "--prune=now"]);
    update(&mut store, &repo);
    assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (1, 1));

    git(&repo, DAY2, &["config", "user.name", "Someone Else"]);
    git(&repo, DAY2, &["config", "user.email", "else@example.com"]);
    update(&mut store, &repo);
    assert!(store.stats().is_empty());
}

#[test]
fn test_store_save_and_load_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let mut store = CommitStore::new();
    commit(&repo, DAY1, "a");
    update(&mut store, &repo);

    let path = dir.path().join("history.json");
    store.save_to(&path).unwrap();
    let mut loaded = CommitStore::load_from(&path).unwrap();
    assert_eq!(commits_on(&loaded, 1), 1);
    commit(&repo, DAY1, "b");
    update(&mut loaded, &repo);
    assert_eq!(commits_on(&loaded, 1), 2);
}

#[test]
fn test_watcher_reports_only_synced_repos() {
    let dir = tempfile::tempdir().unwrap();
    // Not canonicalized: the watcher must report repos by the path they were added with
    let (a, b) = (init_repo(dir.path(), "a"), init_repo(dir.path(), "b"));
    let mut watcher = RepoWatcher::new().unwrap();
    watcher.sync(&[a.clone(), b.clone()]);
    watcher.sync(&[a.clone()]);
    std::thread::sleep(std::time::Duration::from_millis(500));

    commit(&a, DAY1, "a");
    commit(&b, DAY1, "b");
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert_eq!(watcher.poll_changed_repos(), vec![a]);
}

#[test]
fn test_removed_repos_leave_the_totals() {
    let dir = tempfile::tempdir().unwrap();
    let repos = ["a", "b", "c"].map(|name| init_repo(dir.path(), name));
    let mut store = CommitStore::new();
    for repo in &repos {
        commit(repo, DAY1, "a");
        update(&mut store, repo);
    }
    store.retain_repos(&repos[..2]);
    assert_eq!(commits_on(&store, 1), 2);
    store.remove_repo(&repos[0]);
    assert_eq!(commits_on(&store, 1), 1);
}

#[test]
fn test_all_local_branches_are_counted_once() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let mut store = CommitStore::new();
    let mut check = |day1: u32, day2: u32, what: &str| {
        update_branches(&mut store, &repo, true);
        assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (day1, day2), "{what}");
    };

    commit(&repo, DAY1, "shared");
    git(&repo, DAY2, &["checkout", "-b", "feature"]);
    commit(&repo, DAY2, "f1");
    commit(&repo, DAY2, "f2");
    check(1, 2, "on the feature branch");

    git(&repo, DAY2, &["checkout", "main"]);
    check(1, 2, "switching away keeps the work");

    commit(&repo, DAY1, "m1");
    check(2, 2, "both branches moved on");

    git(&repo, DAY2, &["merge", "--no-ff", "-m", "merge", "feature"]);
    check(2, 3, "merging adds only the merge commit");

    git(&repo, DAY2, &["branch", "-d", "feature"]);
    check(2, 3, "deleting a merged branch changes nothing");

    git(&repo, DAY2, &["checkout", "-b", "abandoned"]);
    commit(&repo, DAY2, "x");
    git(&repo, DAY2, &["checkout", "main"]);
    check(2, 4, "unmerged branch");
    git(&repo, DAY2, &["branch", "-D", "abandoned"]);
    check(2, 3, "deleting an unmerged branch removes its commits");

    git(&repo, DAY2, &["checkout", "--detach"]);
    commit(&repo, DAY2, "detached");
    check(2, 4, "detached HEAD");
    git(&repo, DAY2, &["checkout", "main"]);
    check(2, 3, "left detached HEAD");

    git(&repo, DAY2, &["checkout", "--orphan", "empty"]);
    check(2, 3, "current branch has no commits yet");

    // The option for the checked-out branch only
    git(&repo, DAY2, &["checkout", "-f", "-B", "old", "main~1"]);
    update(&mut store, &repo);
    assert_eq!((commits_on(&store, 1), commits_on(&store, 2)), (2, 0));
}
