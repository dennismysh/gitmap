//! Compares GitMap's counts with git's own.

use chrono::NaiveDate;
use gitmap::config::{data_dir, Config};
use gitmap::scanner::{detect_identity, scan_repo, GitIdentity};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// (commits, insertions, deletions) per day
type Days = BTreeMap<NaiveDate, (u32, u32, u32)>;

fn gitmap_days(repo: &Path, identity: &GitIdentity, all_branches: bool) -> Days {
    scan_repo(repo, identity, all_branches)
        .unwrap()
        .into_iter()
        .map(|(date, s)| {
            // Git doesn't tell library lines apart
            let insertions = s.insertions + s.library_insertions;
            let deletions = s.deletions + s.library_deletions;
            (date, (s.commits, insertions, deletions))
        })
        .collect()
}

/// The same counts from `git log`. Like GitMap, it shows no line changes for
/// merges (git's default) or initial commits (log.showRoot).
fn git_days(repo: &Path, identity: &GitIdentity, all_branches: bool) -> Days {
    let mut command = Command::new("git");
    command.current_dir(repo).args([
        "-c",
        "log.showRoot=false",
        "log",
        "--format=COMMIT%x09%ad%x09%an%x09%ae",
        "--date=short",
        "--numstat",
        "-M",
        "--no-ext-diff",
        "--no-textconv",
        "HEAD",
    ]);
    if all_branches {
        command.arg("--branches");
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");

    let mut days = Days::new();
    let mut current = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["COMMIT", date, name, email] => {
                let mine = (!identity.name.is_empty() && name == identity.name)
                    || (!identity.email.is_empty() && email == identity.email);
                current = mine.then(|| date.parse::<NaiveDate>().unwrap());
                if let Some(date) = current {
                    days.entry(date).or_default().0 += 1;
                }
            }
            [insertions, deletions, _] => {
                if let Some(date) = current {
                    let day = days.entry(date).or_default();
                    // "-" for binary files
                    day.1 += insertions.parse().unwrap_or(0);
                    day.2 += deletions.parse().unwrap_or(0);
                }
            }
            _ => {}
        }
    }
    days
}

fn git(repo: &Path, author: &str, date: &str, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", author)
        .env("GIT_AUTHOR_EMAIL", format!("{author}@example.com"))
        .env("GIT_COMMITTER_NAME", "committer")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", "2026-06-01T00:00:00Z")
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn commit_file(repo: &Path, author: &str, date: &str, file: &str, contents: &[u8]) {
    std::fs::write(repo.join(file), contents).unwrap();
    git(repo, author, date, &["add", "-A"]);
    git(repo, author, date, &["commit", "-m", file]);
}

#[test]
fn test_counts_match_git() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let me = GitIdentity {
        name: "me".to_string(),
        email: "me@example.com".to_string(),
    };
    let lines = |n: usize| (0..n).map(|i| format!("line {i}\n")).collect::<String>();

    git(repo, "me", "2026-01-01T12:00:00Z", &["init", "-b", "main"]);
    commit_file(repo, "me", "2026-01-01T12:00:00Z", "a.txt", lines(40).as_bytes());
    // Just before midnight where it was written, the next day in UTC
    commit_file(repo, "me", "2026-01-02T23:30:00-0800", "a.txt", lines(35).as_bytes());
    commit_file(repo, "me", "2026-01-03T12:00:00Z", "image.bin", b"\0\x01\x02");
    commit_file(repo, "someone", "2026-01-03T12:00:00Z", "theirs.txt", b"x\n");
    // Contains my name, but isn't me
    commit_file(repo, "someone", "2026-01-03T13:00:00Z", "me.txt", b"x\n");
    commit_file(repo, "me2", "2026-01-03T14:00:00Z", "me2.txt", b"x\n");

    // Rename with an edit
    std::fs::rename(repo.join("a.txt"), repo.join("b.txt")).unwrap();
    commit_file(repo, "me", "2026-01-04T12:00:00Z", "b.txt", lines(37).as_bytes());

    let day = "2026-01-05T12:00:00Z";
    git(repo, "me", day, &["checkout", "-b", "merged"]);
    commit_file(repo, "me", day, "c.txt", lines(3).as_bytes());
    git(repo, "me", day, &["checkout", "main"]);
    commit_file(repo, "me", day, "d.txt", lines(4).as_bytes());
    git(repo, "me", day, &["merge", "--no-ff", "-m", "merge", "merged"]);

    let day = "2026-01-06T12:00:00Z";
    git(repo, "me", day, &["checkout", "-b", "unmerged"]);
    commit_file(repo, "me", day, "e.txt", lines(5).as_bytes());
    git(repo, "me", day, &["checkout", "main"]);

    for all_branches in [true, false] {
        let expected = git_days(repo, &me, all_branches);
        assert_eq!(expected.len(), if all_branches { 6 } else { 5 });
        assert_eq!(gitmap_days(repo, &me, all_branches), expected);
    }
}

/// Checks your own tracked repos. Run with:
/// cargo test --test accuracy_audit -- --ignored --nocapture
#[test]
#[ignore = "reads the repos tracked by GitMap on this computer"]
fn audit_tracked_repos() {
    let config = Config::load_from(&data_dir().join("config.json")).unwrap();
    assert!(!config.tracked_repos.is_empty(), "no repos tracked");

    let mut wrong = 0;
    for repo in &config.tracked_repos {
        let Ok(identity) = detect_identity(repo) else {
            println!("{}: skipped, could not be read", repo.display());
            continue;
        };
        if scan_repo(repo, &identity, true).is_err() {
            println!("{}: skipped, no commits", repo.display());
            continue;
        }
        let ours = gitmap_days(repo, &identity, true);
        let gits = git_days(repo, &identity, true);
        println!("{}: {} days", repo.display(), gits.len());
        for date in ours.keys().chain(gits.keys()).collect::<std::collections::BTreeSet<_>>() {
            if ours.get(date) != gits.get(date) {
                wrong += 1;
                println!("  {date}: GitMap {:?}, git {:?}", ours.get(date), gits.get(date));
            }
        }
    }
    assert_eq!(wrong, 0, "days that differ from git, as (commits, insertions, deletions)");
}
