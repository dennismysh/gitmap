use gitmap::scan_worker::{ScanMessage, ScanWorker};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn commit(repo: &Path) {
    git(repo, &["commit", "--allow-empty", "-m", "commit"]);
}

fn init_repo(root: &Path, name: &str) -> PathBuf {
    let repo = root.join(name);
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init"]);
    git(&repo, &["config", "user.name", "Test User"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    commit(&repo);
    repo
}

/// Collect results up to the next Idle as (repo, total commits).
fn results(worker: &ScanWorker) -> (Vec<(PathBuf, Option<u32>)>, Vec<PathBuf>) {
    let (mut scanned, mut discovered) = (Vec::new(), Vec::new());
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        match worker.try_recv() {
            Some(ScanMessage::Scanned { repo, stats }) => {
                scanned.push((repo, stats.map(|s| s.days.values().map(|d| d.commits).sum())))
            }
            Some(ScanMessage::Discovered { repos, .. }) => discovered.extend(repos),
            Some(ScanMessage::Idle) => return (scanned, discovered),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    panic!("worker never became idle");
}

#[test]
fn test_rescan_then_live_updates() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (init_repo(dir.path(), "a"), init_repo(dir.path(), "b"));
    let worker = ScanWorker::new();

    worker.rescan_all(vec![a.clone(), b.clone()], vec![], true);
    assert_eq!(results(&worker).0, [(a.clone(), Some(1)), (b, Some(1))]);

    commit(&a);
    worker.scan(&a);
    assert_eq!(results(&worker).0, [(a.clone(), Some(2))]);

    worker.scan(&a);
    assert_eq!(results(&worker).0, [], "unchanged repo sends nothing");

    // A full rescan always reports, even for repos it already knew
    worker.rescan_all(vec![a.clone()], vec![], true);
    assert_eq!(results(&worker).0, [(a, Some(2))]);
}

#[test]
fn test_unreadable_repo() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let worker = ScanWorker::new();
    worker.rescan_all(vec![repo.clone()], vec![], true);
    results(&worker);

    std::fs::remove_dir_all(&repo).unwrap();
    worker.scan(&repo);
    assert_eq!(results(&worker).0, [], "keeps earlier stats");
    worker.rescan_all(vec![repo.clone()], vec![], true);
    assert_eq!(results(&worker).0, [(repo, None)]);
}

#[test]
fn test_rescan_all_discovers_repos() {
    let dir = tempfile::tempdir().unwrap();
    let repo = init_repo(dir.path(), "a");
    let worker = ScanWorker::new();
    worker.rescan_all(vec![], vec![dir.path().to_path_buf()], true);
    assert_eq!(results(&worker), (vec![], vec![repo]));
}

#[test]
fn test_new_rescan_replaces_queued_work() {
    let dir = tempfile::tempdir().unwrap();
    let repos: Vec<_> = (0..20).map(|i| init_repo(dir.path(), &i.to_string())).collect();
    let worker = ScanWorker::new();
    for _ in 0..50 {
        worker.rescan_all(repos.clone(), vec![], true);
    }
    let scanned = results(&worker).0;
    assert!(scanned.len() < 20 * 50, "redundant rescans were not skipped");
    // The final rescan still covers every repo
    assert_eq!(
        scanned[scanned.len() - 20..].iter().map(|(r, _)| r).collect::<Vec<_>>(),
        repos.iter().collect::<Vec<_>>()
    );
}
