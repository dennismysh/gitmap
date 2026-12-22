use chrono::NaiveDate;
use git2::{Oid, Repository};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayStats {
    pub commits: u32,
    pub insertions: u32,
    pub deletions: u32,
}

impl DayStats {
    pub fn merge(&self, other: &DayStats) -> DayStats {
        DayStats {
            commits: self.commits + other.commits,
            insertions: self.insertions + other.insertions,
            deletions: self.deletions + other.deletions,
        }
    }
}

/// Daily stats for one repo, plus what they were computed from, so a later
/// scan can apply only the difference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoStats {
    head: String,
    pub identity: GitIdentity,
    pub days: HashMap<NaiveDate, DayStats>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitIdentity {
    pub name: String,
    pub email: String,
}

impl GitIdentity {
    /// Whether neither a name nor an email is set, so no commit can match.
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.email.is_empty()
    }

    /// Whether a commit by this author belongs to this identity.
    fn matches(&self, name: &str, email: &str) -> bool {
        (!self.name.is_empty() && self.name == name)
            || (!self.email.is_empty() && self.email == email)
    }
}

/// Detect the git user.name and user.email configured for a repo.
pub fn detect_identity(repo_path: &Path) -> Result<GitIdentity, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let config = repo.config()?;
    let name = config.get_string("user.name").unwrap_or_default();
    let email = config.get_string("user.email").unwrap_or_default();
    Ok(GitIdentity { name, email })
}

/// Bring a repo's stats up to date with its current HEAD.
///
/// Returns `None` if nothing changed since `previous`. Otherwise only commits
/// that became reachable or unreachable since then are visited, so the result
/// always equals a full scan, including after a rebase or branch switch.
pub fn update_repo(
    repo_path: &Path,
    identity: &GitIdentity,
    previous: Option<&RepoStats>,
) -> Result<Option<RepoStats>, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let head = repo.head()?.peel_to_commit()?.id();

    let previous = previous.filter(|p| p.identity == *identity);
    if previous.is_some_and(|p| p.head == head.to_string()) {
        return Ok(None);
    }

    // The old HEAD may have been garbage collected; fall back to a full scan.
    let days = match previous.and_then(|p| apply_head_change(&repo, identity, p, head).ok()) {
        Some(days) => days,
        None => collect_stats(&repo, identity, head, None)?,
    };

    Ok(Some(RepoStats {
        head: head.to_string(),
        identity: identity.clone(),
        days,
    }))
}

fn apply_head_change(
    repo: &Repository,
    identity: &GitIdentity,
    previous: &RepoStats,
    head: Oid,
) -> Result<HashMap<NaiveDate, DayStats>, git2::Error> {
    let old_head = Oid::from_str(&previous.head)?;
    let added = collect_stats(repo, identity, head, Some(old_head))?;
    let removed = collect_stats(repo, identity, old_head, Some(head))?;

    let mut days = previous.days.clone();
    for (date, stats) in added {
        days.entry(date)
            .and_modify(|day| *day = day.merge(&stats))
            .or_insert(stats);
    }
    for (date, stats) in removed {
        if let Some(day) = days.get_mut(&date) {
            day.commits = day.commits.saturating_sub(stats.commits);
            day.insertions = day.insertions.saturating_sub(stats.insertions);
            day.deletions = day.deletions.saturating_sub(stats.deletions);
        }
    }
    days.retain(|_, day| day.commits > 0);
    Ok(days)
}

/// Scan a git repository's full history and return daily commit stats.
///
/// Commits are filtered to only those matching the given identity (by name or email).
pub fn scan_repo(
    repo_path: &Path,
    identity: &GitIdentity,
) -> Result<HashMap<NaiveDate, DayStats>, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let head = repo.head()?.peel_to_commit()?.id();
    collect_stats(&repo, identity, head, None)
}

/// Collect stats for commits reachable from `from` but not from `hide`.
fn collect_stats(
    repo: &Repository,
    identity: &GitIdentity,
    from: Oid,
    hide: Option<Oid>,
) -> Result<HashMap<NaiveDate, DayStats>, git2::Error> {
    let mut revwalk = repo.revwalk()?;
    revwalk.push(from)?;
    if let Some(hide) = hide {
        revwalk.hide(hide)?;
    }

    let mut stats: HashMap<NaiveDate, DayStats> = HashMap::new();

    for oid_result in revwalk {
        let oid = oid_result?;
        let commit = repo.find_commit(oid)?;

        // Author date, like GitHub: the commit date moves on rebase or amend.
        let author = commit.author();
        let git_time = author.when();
        let timestamp = git_time.seconds();
        let offset_minutes = git_time.offset_minutes();
        let offset = chrono::FixedOffset::east_opt(offset_minutes * 60)
            .unwrap_or_else(|| chrono::FixedOffset::east_opt(0).unwrap());
        let date = chrono::DateTime::from_timestamp(timestamp, 0)
            .map(|dt| dt.with_timezone(&offset).date_naive())
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());

        let author_name = author.name().unwrap_or("");
        let author_email = author.email().unwrap_or("");

        if !identity.matches(author_name, author_email) {
            continue;
        }

        // Skip line stats for merge commits (parent_count > 1) to avoid
        // double-counting: the constituent commits already account for the
        // same line changes. Merge commits still count toward commit totals.
        let (insertions, deletions) = if commit.parent_count() > 1 {
            (0, 0)
        } else if commit.parent_count() == 1 {
            let parent = commit.parent(0)?;
            let parent_tree = parent.tree()?;
            let commit_tree = commit.tree()?;
            let mut diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&commit_tree), None)?;
            let mut find_opts = git2::DiffFindOptions::new();
            find_opts.renames(true);
            diff.find_similar(Some(&mut find_opts))?;
            let diff_stats = diff.stats()?;
            (diff_stats.insertions() as u32, diff_stats.deletions() as u32)
        } else {
            // Initial commit (no parents) — skip line stats.
            // These are almost always project scaffolding / generated files
            // (e.g. Unity boilerplate) that inflate stats meaninglessly.
            (0, 0)
        };

        let entry = stats.entry(date).or_insert(DayStats {
            commits: 0,
            insertions: 0,
            deletions: 0,
        });
        entry.commits += 1;
        entry.insertions += insertions;
        entry.deletions += deletions;
    }

    Ok(stats)
}
