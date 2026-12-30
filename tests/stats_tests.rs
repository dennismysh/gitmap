mod common;

use chrono::{Duration, Local, NaiveDate};
use common::Harness;
use eframe::egui;
use gitmap::analysis::{analyze, Analysis, Period};
use gitmap::scanner::{detect_identity, update_repo};
use gitmap::store::CommitStore;
use std::path::{Path, PathBuf};

const ME: &str = "Test User <test@example.com>";
const CLAUDE: &str = "Claude <noreply@anthropic.com>";
const COPILOT: &str = "Copilot <198982749+Copilot@users.noreply.github.com>";
const SOMEONE: &str = "Someone <else@example.com>";

struct Repo(tempfile::TempDir);

impl Repo {
    fn new() -> Self {
        let repo = Self(tempfile::tempdir().unwrap());
        common::git(repo.path(), &["init"]);
        common::git(repo.path(), &["config", "user.name", "Test User"]);
        common::git(repo.path(), &["config", "user.email", "test@example.com"]);
        repo
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    /// Commit a new file with this many lines.
    fn commit(&self, author: &str, date: &str, file: &str, lines: usize, message: &str) {
        std::fs::write(self.path().join(file), "line\n".repeat(lines)).unwrap();
        common::git(self.path(), &["add", "."]);
        common::git(
            self.path(),
            &["commit", "--author", author, "--date", date, "-m", message],
        );
    }

    fn scan_into(&self, store: &mut CommitStore) {
        let identity = detect_identity(self.path()).unwrap();
        let stats = update_repo(self.path(), &identity, true, store.repo(self.path())).unwrap();
        if let Some(stats) = stats {
            store.set_repo(self.path(), stats);
        }
    }
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn sample() -> (Repo, CommitStore) {
    let repo = Repo::new();
    repo.commit(ME, "2026-03-02T09:00:00-05:00", "a.rs", 500, "Initial commit");
    repo.commit(ME, "2026-03-02T09:30:00-05:00", "b.rs", 10, "feat: add b");
    repo.commit(
        ME,
        "2026-03-03T01:15:00-05:00",
        "c.py",
        30,
        "fix(c): repair c\n\nCo-Authored-By: Claude Opus 4.6 <noreply@anthropic.com>",
    );
    repo.commit(CLAUDE, "2026-03-05T12:00:00Z", "d.rs", 7, "Add d");
    repo.commit(SOMEONE, "2026-03-05T12:00:00Z", "e.rs", 9, "Add e");
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    (repo, store)
}

fn all_time(store: &CommitStore) -> Analysis {
    analyze(store, None, Period::All, day("2026-03-06")).unwrap()
}

#[test]
fn ai_commits_are_counted_apart_from_the_users() {
    let (_repo, store) = sample();
    let a = all_time(&store);
    assert_eq!((a.commits, a.with_ai, a.by_ai), (3, 1, 1));
    // The grid keeps to the user's own commits
    let in_grid: u32 = store.stats().values().map(|day| day.commits).sum();
    assert_eq!(in_grid, a.commits);

    let [claude] = &a.ai_tools[..] else { panic!("{:?}", a.ai_tools) };
    assert_eq!((claude.name, claude.total.made, claude.total.helped), ("Claude", 1, 1));
    assert_eq!(claude.total.insertions, 37);
    let models: Vec<_> = claude.models.iter().map(|(model, _)| model.as_deref()).collect();
    assert_eq!(models, [Some("Opus 4.6"), None]);
}

#[test]
fn ai_commits_from_the_original_of_a_fork_are_left_out() {
    let date = "2026-03-05T12:00:00Z";
    let made = |store: &CommitStore| -> Vec<_> {
        all_time(store).ai_tools.iter().map(|tool| (tool.name, tool.total.made)).collect()
    };
    let repo = Repo::new();
    repo.commit(COPILOT, date, "a.rs", 1, "Add a");
    repo.commit("dependabot[bot] <bot@example.com>", date, "b.rs", 1, "Bump b");
    repo.commit(SOMEONE, date, "c.rs", 1, "Add c");
    common::git(repo.path(), &["branch", "original"]);

    // The fork: work by Claude that the user merges, then more on top
    common::git(repo.path(), &["checkout", "-b", "claude"]);
    repo.commit(CLAUDE, date, "d.rs", 1, "Add d");
    common::git(repo.path(), &["checkout", "-b", "fork", "original"]);
    common::git(repo.path(), &["merge", "--no-ff", "-m", "Merge claude", "claude"]);
    repo.commit(CLAUDE, date, "e.rs", 1, "Add e");
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    assert_eq!(made(&store), [("Claude", 2)]);

    // Later work on the original comes in with a merge
    common::git(repo.path(), &["checkout", "original"]);
    repo.commit(COPILOT, date, "f.rs", 1, "Add f");
    repo.commit(SOMEONE, date, "g.rs", 1, "Add g");
    common::git(repo.path(), &["checkout", "fork"]);
    common::git(repo.path(), &["merge", "-m", "Merge original", "original"]);
    repo.scan_into(&mut store);
    assert_eq!(made(&store), [("Claude", 2)]);
}

#[test]
fn a_named_person_decides_whose_an_ai_commit_is() {
    let date = "2026-03-05T12:00:00Z";
    let repo = Repo::new();
    let by = |person: &str| format!("Work\n\nCo-authored-by: {person}");
    repo.commit(COPILOT, date, "a.rs", 1, &by("test user <1+Test-User@users.noreply.github.com>"));
    repo.commit(COPILOT, date, "b.rs", 1, &by(ME));
    repo.commit(COPILOT, date, "c.rs", 1, "Before the user's first commit");
    repo.commit(COPILOT, date, "d.rs", 1, &by(CLAUDE));
    repo.commit(SOMEONE, date, "e.rs", 1, "Add e");
    repo.commit(ME, date, "f.rs", 1, "Add f");
    repo.commit(COPILOT, date, "g.rs", 1, &by(SOMEONE));
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    // Only the one that names the user
    assert_eq!(all_time(&store).by_ai, 1);

    // GitHub names the account
    common::git(repo.path(), &["config", "user.name", "Test-User"]);
    common::git(repo.path(), &["config", "user.email", "other@example.com"]);
    repo.commit("Test-User <other@example.com>", date, "h.rs", 1, "Add h");
    repo.scan_into(&mut store);
    assert_eq!(all_time(&store).by_ai, 1);
}

#[test]
fn a_teammates_next_commit_does_not_hide_the_users_ai_commits() {
    let date = "2026-03-05T12:00:00Z";
    let repo = Repo::new();
    repo.commit(CLAUDE, date, "a.rs", 1, "Someone's, before the user joined");
    repo.commit(SOMEONE, date, "b.rs", 1, "Add b");
    repo.commit(ME, date, "c.rs", 1, "Add c");
    repo.commit(SOMEONE, date, "d.rs", 1, "Add d");
    repo.commit(CLAUDE, date, "e.rs", 1, "Add e");
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    assert_eq!(all_time(&store).by_ai, 1);
    repo.commit(SOMEONE, date, "f.rs", 1, "Add f");
    repo.scan_into(&mut store);
    assert_eq!(all_time(&store).by_ai, 1);
}

#[test]
fn a_merge_under_another_name_does_not_make_ai_commits_someone_elses() {
    let date = "2026-03-05T12:00:00Z";
    let repo = Repo::new();
    repo.commit(ME, date, "a.rs", 1, "Add a");
    common::git(repo.path(), &["checkout", "-b", "claude"]);
    repo.commit(CLAUDE, date, "b.rs", 1, "Add b");
    common::git(repo.path(), &["checkout", "-"]);
    common::git(repo.path(), &["merge", "--no-ff", "-m", "Merge pull request #1", "claude"]);
    common::git(repo.path(), &["commit", "--amend", "--no-edit", "--author", SOMEONE]);
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    assert_eq!(all_time(&store).by_ai, 1);
}

#[test]
fn current_streak_ends_today_or_yesterday() {
    let (_repo, store) = sample();
    let streak = |today| analyze(&store, None, Period::All, day(today)).unwrap().current_streak;
    assert_eq!(streak("2026-03-03"), 2);
    assert_eq!(streak("2026-03-04"), 2);
    assert_eq!(streak("2026-03-05"), 0);
}

#[test]
fn numbers_come_from_the_users_commits() {
    let (_repo, store) = sample();
    let a = all_time(&store);
    assert_eq!((a.start, a.end), (day("2026-03-02"), day("2026-03-06")));
    // Without the initial commit's lines, as in the grid
    assert_eq!((a.insertions, a.deletions), (40, 0));
    assert_eq!(a.languages, [("Python", 30), ("Rust", 10)]);
    assert_eq!(a.kinds, [("feat", 1), ("fix", 1)]);
    // Monday at 9 and Tuesday at 1, where the author was
    assert_eq!((a.punch_card[0][9], a.punch_card[1][1]), (2, 1));
    assert_eq!((a.sessions, a.session_seconds), (2, 30 * 60));
    assert_eq!(a.longest_streak, Some((2, day("2026-03-02"), day("2026-03-03"))));
    assert_eq!(a.current_streak, 0);
    assert_eq!(a.biggest.unwrap().commit.subject, "fix(c): repair c");
    assert_eq!(a.latest_at_night.unwrap().commit.subject, "fix(c): repair c");
    assert_eq!(a.buckets.iter().map(|bucket| bucket.commits()).sum::<u32>(), 3);
}

#[test]
fn period_and_repo_limit_what_is_counted() {
    let (_repo, store) = sample();
    let later = day("2026-04-01");
    // Its first day is March 3
    let a = analyze(&store, None, Period::Days30, later).unwrap();
    assert_eq!((a.commits, a.previous_commits), (1, Some(2)));
    assert!(analyze(&store, Some(Path::new("/other")), Period::All, later).is_none());
    assert!(analyze(&store, None, Period::Days30, day("2027-01-01")).is_none());
}

#[test]
fn repos_without_own_commits_are_left_out() {
    let repo = Repo::new();
    repo.commit(CLAUDE, "2026-03-05T12:00:00Z", "a.rs", 7, "Add a");
    let mut store = CommitStore::new();
    repo.scan_into(&mut store);
    assert!(analyze(&store, None, Period::All, day("2026-03-06")).is_none());
}

#[test]
fn an_amended_commit_replaces_the_old_one() {
    let (repo, mut store) = sample();
    repo.commit(ME, "2026-03-06T12:00:00Z", "f.rs", 5, "Add f");
    repo.scan_into(&mut store);
    assert_eq!(all_time(&store).commits, 4);
    common::git(repo.path(), &["commit", "--amend", "-m", "fix: f"]);
    repo.scan_into(&mut store);
    let a = all_time(&store);
    assert_eq!((a.commits, a.kinds[0]), (4, ("fix", 2)));
}

#[test]
fn a_store_loaded_from_disk_is_scanned_again() {
    let (repo, store) = sample();
    let file = tempfile::NamedTempFile::new().unwrap();
    store.save_to(file.path()).unwrap();
    let mut loaded = CommitStore::load_from(file.path()).unwrap();
    repo.scan_into(&mut loaded);
    assert_eq!(all_time(&loaded).commits, 3);
}

/// The app with a repo that has a commit from today, showing the stats page.
fn open_stats_page() -> (Repo, Harness) {
    let repo = Repo::new();
    let today = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let earlier = (Local::now() - Duration::days(200)).format("%Y-%m-%dT12:00:00").to_string();
    repo.commit(ME, &earlier, "a.rs", 1, "Initial commit");
    repo.commit(ME, &today, "b.rs", 12, "feat: add b");
    repo.commit(CLAUDE, &today, "c.rs", 7, "Add c");

    let mut harness = Harness::open();
    harness.app.config.tracked_repos = vec![repo.path().to_path_buf()];
    harness.app.rescan_all();
    harness.run_until("repo scanned", |app| common::commits(app) == 2);
    harness.click_text("Stats");
    assert!(harness.app.show_stats);
    harness.width = 780.0;
    harness.height = 4_000.0;
    // Text has to settle before it is measured
    harness.frame();
    (repo, harness)
}

#[test]
fn page_shows_every_section_in_both_layouts() {
    let (_repo, mut harness) = open_stats_page();
    for width in [780.0, 420.0] {
        harness.width = width;
        harness.frame();
        for text in ["Which AI", "Claude", "Punch card", "Rust", "Benford's law", "Eddington number"] {
            assert!(harness.shows(text), "{text} at {width}");
        }
    }
}

#[test]
fn choosing_a_period_changes_the_numbers() {
    let (_repo, mut harness) = open_stats_page();
    assert!(harness.shows("Your commits each week"));
    harness.click_text("30 days");
    assert_eq!(harness.app.stats_state.period, Period::Days30);
    assert!(harness.shows("Your commits each day"));
}

#[test]
fn clicking_a_repo_shows_only_that_one() {
    let (repo, mut harness) = open_stats_page();
    let name = repo.path().file_name().unwrap().to_str().unwrap().to_string();
    harness.click_text(&name);
    assert_eq!(harness.app.stats_state.repo, Some(PathBuf::from(repo.path())));
    harness.click_text("Show all repos");
    assert_eq!(harness.app.stats_state.repo, None);
}

fn commands(output: &egui::FullOutput) -> Vec<egui::ViewportCommand> {
    let viewports = output.viewport_output.values();
    viewports.flat_map(|viewport| viewport.commands.clone()).collect()
}

fn moves_away(commands: &[egui::ViewportCommand]) -> bool {
    commands.iter().any(|command| {
        matches!(command, egui::ViewportCommand::OuterPosition(pos) if pos.x < -5_000.0)
    })
}

#[test]
fn window_shrinks_before_it_moves_off_screen() {
    let (_repo, mut harness) = open_stats_page();
    harness.click_tray_icon();
    let first = commands(&harness.frame());
    assert!(!harness.app.show_stats);
    assert!(first.contains(&egui::ViewportCommand::InnerSize(egui::vec2(420.0, 340.0))));
    // macOS doesn't redraw it off-screen, so it has to stay for a moment
    assert!(!moves_away(&first));
    assert!((0..20).any(|_| moves_away(&commands(&harness.frame()))));
}

#[test]
fn reopening_at_once_keeps_the_window_on_screen() {
    let (_repo, mut harness) = open_stats_page();
    harness.click_tray_icon();
    harness.frame();
    harness.click_tray_icon();
    assert!((0..20).all(|_| !moves_away(&commands(&harness.frame()))));
}

#[test]
fn other_pages_close_without_a_wait() {
    let mut harness = Harness::open();
    harness.click_tray_icon();
    assert!(moves_away(&commands(&harness.frame())));
}

#[test]
fn stats_page_closes_on_back_and_escape() {
    let (_repo, mut harness) = open_stats_page();
    harness.press(egui::Key::Escape);
    assert!(!harness.app.show_stats);
    harness.click_text("Stats");
    assert!(harness.app.show_stats);
    harness.click_text("Back");
    assert!(!harness.app.show_stats);
}
