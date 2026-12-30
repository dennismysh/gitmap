use chrono::{NaiveDate, NaiveDateTime};
use git2::{BranchType, Commit, Oid, Patch, Repository, Sort};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ai::{self, AiMark};
use crate::languages::language_of;
use crate::library_files::{attributes_id, LibraryFiles};

/// libgit2 only looks for renames among this many files, 1000 by default. Past
/// that, moving a big folder counts as deleting and adding everything in it.
const RENAME_LIMIT: usize = 100_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DayStats {
    pub commits: u32,
    pub insertions: u32,
    pub deletions: u32,
    /// Lines of libraries, lockfiles and generated files, not included above
    #[serde(default)]
    pub library_insertions: u32,
    #[serde(default)]
    pub library_deletions: u32,
}

impl DayStats {
    pub fn merge(&self, other: &DayStats) -> DayStats {
        DayStats {
            commits: self.commits + other.commits,
            insertions: self.insertions + other.insertions,
            deletions: self.deletions + other.deletions,
            library_insertions: self.library_insertions + other.library_insertions,
            library_deletions: self.library_deletions + other.library_deletions,
        }
    }

    fn subtract(&mut self, other: &DayStats) {
        self.commits = self.commits.saturating_sub(other.commits);
        self.insertions = self.insertions.saturating_sub(other.insertions);
        self.deletions = self.deletions.saturating_sub(other.deletions);
        self.library_insertions =
            self.library_insertions.saturating_sub(other.library_insertions);
        self.library_deletions = self.library_deletions.saturating_sub(other.library_deletions);
    }
}

/// Daily stats for one repo, plus what they were computed from, so a later
/// scan can apply only the difference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoStats {
    /// The commits history was counted from (empty in files from before 0.5.7)
    #[serde(default)]
    tips: Vec<String>,
    /// The .gitattributes files that lines were split by
    #[serde(default)]
    attributes: String,
    pub identity: GitIdentity,
    pub days: HashMap<NaiveDate, DayStats>,
    /// Each commit behind `days`, and those an AI made. Not saved, because
    /// every launch scans all repos again.
    #[serde(skip)]
    pub commits: Vec<CommitRecord>,
}

/// One commit, for the stats page.
#[derive(Debug, Clone)]
pub struct CommitRecord {
    pub id: Oid,
    /// Seconds since 1970
    pub timestamp: i64,
    /// The author's date and time where they were
    pub local_time: NaiveDateTime,
    pub is_merge: bool,
    /// Lines, not counting libraries and generated files. Like in the grid,
    /// merges and initial commits have none.
    pub insertions: u32,
    pub deletions: u32,
    /// Changed lines per language, adding up to the lines above
    pub languages: Vec<(&'static str, u32)>,
    /// The first line of the message
    pub subject: String,
    /// The author is an AI, so this is not one of the user's own commits
    pub by_ai: bool,
    /// An AI made this for someone else, see `mark_others_ai_commits`
    pub for_others: bool,
    /// AI tools that made the commit or helped
    pub ai: Vec<AiMark>,
}

impl CommitRecord {
    pub fn lines(&self) -> u32 {
        self.insertions + self.deletions
    }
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

    /// Like `matches`, for the co-authors GitHub adds: it can name the account
    /// where the author has a full name.
    fn matches_co_author(&self, name: &str, email: &str) -> bool {
        let account = |email: &str| -> Option<String> {
            let local = email.strip_suffix("@users.noreply.github.com")?;
            let account = local.split_once('+').map_or(local, |(_, account)| account);
            Some(account.to_ascii_lowercase())
        };
        self.matches(name, email)
            || account(email).is_some_and(|theirs| {
                theirs == self.name.to_ascii_lowercase() || account(&self.email) == Some(theirs)
            })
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

/// The commits to count history from: HEAD, and if `all_branches` is set every
/// local branch too. Sorted, without duplicates.
fn find_tips(repo: &Repository, all_branches: bool) -> Result<Vec<Oid>, git2::Error> {
    let head = repo.head().and_then(|head| head.peel_to_commit());
    let mut tips = Vec::new();
    if all_branches {
        for branch in repo.branches(Some(BranchType::Local))? {
            // Skip a broken branch rather than losing the whole repo
            if let Ok(commit) = branch.and_then(|(b, _)| b.get().peel_to_commit()) {
                tips.push(commit.id());
            }
        }
    }
    match head {
        Ok(commit) => tips.push(commit.id()),
        // HEAD can be a branch with no commits yet while others have some
        Err(e) if tips.is_empty() => return Err(e),
        Err(_) => {}
    }
    tips.sort();
    tips.dedup();
    Ok(tips)
}

/// Bring a repo's stats up to date with its current branches.
///
/// Returns `None` if nothing changed since `previous`. Otherwise only commits
/// that became reachable or unreachable since then are visited, so the result
/// always equals a full scan, including after a rebase or branch switch.
pub fn update_repo(
    repo_path: &Path,
    identity: &GitIdentity,
    all_branches: bool,
    previous: Option<&RepoStats>,
) -> Result<Option<RepoStats>, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let tips = find_tips(&repo, all_branches)?;
    let tip_ids: Vec<String> = tips.iter().map(Oid::to_string).collect();

    // Stats loaded from disk lack the commits, so they can't be built on
    let previous = previous
        .filter(|p| p.identity == *identity && (p.days.is_empty() || !p.commits.is_empty()));
    if previous.is_some_and(|p| p.tips == tip_ids) {
        return Ok(None);
    }

    // Editing .gitattributes can change how lines in every older commit are split
    let attributes = attributes_id(&repo)?;
    let previous = previous.filter(|p| p.attributes == attributes);

    // An old tip may have been garbage collected; fall back to a full scan.
    let Scan { days, mut commits } = match previous
        .and_then(|p| apply_tip_changes(&repo, identity, p, &tips).ok())
    {
        Some(scan) => scan,
        None => collect_stats(&repo, identity, &tips, &[])?,
    };
    mark_others_ai_commits(&repo, identity, &tips, &mut commits)?;

    Ok(Some(RepoStats {
        tips: tip_ids,
        attributes,
        identity: identity.clone(),
        days,
        commits,
    }))
}

fn apply_tip_changes(
    repo: &Repository,
    identity: &GitIdentity,
    previous: &RepoStats,
    tips: &[Oid],
) -> Result<Scan, git2::Error> {
    let old_tips = previous
        .tips
        .iter()
        .map(|id| Oid::from_str(id))
        .collect::<Result<Vec<_>, _>>()?;
    let added = collect_stats(repo, identity, tips, &old_tips)?;
    let removed = collect_stats(repo, identity, &old_tips, tips)?;

    let mut days = previous.days.clone();
    for (date, stats) in added.days {
        days.entry(date)
            .and_modify(|day| *day = day.merge(&stats))
            .or_insert(stats);
    }
    for (date, stats) in removed.days {
        if let Some(day) = days.get_mut(&date) {
            day.subtract(&stats);
        }
    }
    days.retain(|_, day| day.commits > 0);

    let removed: HashSet<Oid> = removed.commits.iter().map(|commit| commit.id).collect();
    let mut commits = previous.commits.clone();
    commits.retain(|commit| !removed.contains(&commit.id));
    commits.extend(added.commits);
    Ok(Scan { days, commits })
}

/// Tell the AI commits made for the user from those made for other people, such
/// as the ones a fork brings along from the original project.
///
/// If a commit names people as co-authors, they decide. Otherwise it is the
/// user's if it builds on a commit of theirs, or if nobody else was the next to
/// commit on top of it.
fn mark_others_ai_commits(
    repo: &Repository,
    identity: &GitIdentity,
    tips: &[Oid],
    commits: &mut [CommitRecord],
) -> Result<(), git2::Error> {
    if !commits.iter().any(|commit| commit.by_ai) {
        return Ok(());
    }
    let mut unseen: HashMap<Oid, &mut CommitRecord> =
        commits.iter_mut().map(|commit| (commit.id, commit)).collect();

    let mut revwalk = repo.revwalk()?;
    // Every commit comes after all those on top of it
    revwalk.set_sorting(Sort::TOPOLOGICAL)?;
    for tip in tips {
        revwalk.push(*tip)?;
    }

    // Whether the user was next, for commits the walk has yet to reach
    let mut user_was_next: HashMap<Oid, bool> = HashMap::new();
    let mut walked: Vec<(Oid, Vec<Oid>)> = Vec::new();
    let mut users: HashSet<Oid> = HashSet::new();
    let mut undecided: Vec<&mut CommitRecord> = Vec::new();
    for oid in revwalk {
        // Commits below the last of these can't build on the user's work
        if unseen.is_empty() {
            break;
        }
        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        let mut is_users = user_was_next.remove(&oid);
        match unseen.remove(&oid) {
            Some(record) if record.by_ai => {
                let message = String::from_utf8_lossy(commit.message_bytes());
                let mut people = ai::human_co_authors(&message).peekable();
                if people.peek().is_some() {
                    record.for_others =
                        !people.any(|(name, email)| identity.matches_co_author(name, email));
                } else {
                    record.for_others = is_users == Some(false);
                    if record.for_others {
                        undecided.push(record);
                    }
                }
            }
            Some(_) => {
                users.insert(oid);
                is_users = Some(true);
            }
            // Someone else's merge doesn't count: it can be the user's own, made
            // on GitHub under another name
            None if commit.parent_count() < 2
                && !commit.author().name().unwrap_or("").ends_with("[bot]") =>
            {
                is_users = Some(false);
            }
            None => {}
        }
        let parents: Vec<Oid> = commit.parent_ids().collect();
        if let Some(is_users) = is_users {
            for parent in &parents {
                // With several commits on top, one by the user is enough
                *user_was_next.entry(*parent).or_default() |= is_users;
            }
        }
        walked.push((oid, parents));
    }

    if !undecided.is_empty() {
        let mut builds_on_users = users;
        for (oid, parents) in walked.iter().rev() {
            if parents.iter().any(|parent| builds_on_users.contains(parent)) {
                builds_on_users.insert(*oid);
            }
        }
        for commit in undecided {
            commit.for_others = !builds_on_users.contains(&commit.id);
        }
    }
    Ok(())
}

/// Scan a git repository's full history and return daily commit stats.
///
/// Commits are filtered to only those matching the given identity (by name or email).
/// A commit on several branches counts once.
pub fn scan_repo(
    repo_path: &Path,
    identity: &GitIdentity,
    all_branches: bool,
) -> Result<HashMap<NaiveDate, DayStats>, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let tips = find_tips(&repo, all_branches)?;
    Ok(collect_stats(&repo, identity, &tips, &[])?.days)
}

/// The user's daily stats, and the commits behind them plus any an AI made.
struct Scan {
    days: HashMap<NaiveDate, DayStats>,
    commits: Vec<CommitRecord>,
}

/// Collect stats for commits reachable from any of `from` but none of `hide`.
fn collect_stats(
    repo: &Repository,
    identity: &GitIdentity,
    from: &[Oid],
    hide: &[Oid],
) -> Result<Scan, git2::Error> {
    let mut revwalk = repo.revwalk()?;
    for tip in from {
        revwalk.push(*tip)?;
    }
    for tip in hide {
        revwalk.hide(*tip)?;
    }

    let mut stats: HashMap<NaiveDate, DayStats> = HashMap::new();
    let mut commits = Vec::new();
    let mut library_files = LibraryFiles::new(repo);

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
        let local_time = chrono::DateTime::from_timestamp(timestamp, 0)
            .unwrap_or_default()
            .with_timezone(&offset)
            .naive_local();

        let author_name = author.name().unwrap_or("");
        let author_email = author.email().unwrap_or("");

        let is_own = identity.matches(author_name, author_email);
        let by_ai = !is_own && ai::identify(author_name, author_email).is_some();
        if !is_own && !by_ai {
            continue;
        }

        // Only commits with exactly one parent have their lines counted.
        // Merges would count the merged commits' lines a second time. Initial
        // commits are almost always project scaffolding, generated files or data
        // (e.g. Unity boilerplate) that inflate stats meaninglessly.
        let mut lines = DayStats { commits: 1, ..DayStats::default() };
        let mut languages = Vec::new();
        if commit.parent_count() == 1 {
            add_lines(repo, &commit, &mut library_files, &mut lines, &mut languages)?;
        }

        let message = String::from_utf8_lossy(commit.message_bytes());
        commits.push(CommitRecord {
            id: oid,
            timestamp,
            local_time,
            is_merge: commit.parent_count() > 1,
            insertions: lines.insertions,
            deletions: lines.deletions,
            languages,
            subject: message.trim_start().lines().next().unwrap_or("").trim_end().to_string(),
            by_ai,
            for_others: false,
            ai: ai::marks(author_name, author_email, &message),
        });
        if is_own {
            stats
                .entry(local_time.date())
                .and_modify(|day| *day = day.merge(&lines))
                .or_insert(lines);
        }
    }

    Ok(Scan { days: stats, commits })
}

/// Add the lines a commit changed compared to its first parent.
fn add_lines(
    repo: &Repository,
    commit: &Commit,
    library_files: &mut LibraryFiles,
    day: &mut DayStats,
    languages: &mut Vec<(&'static str, u32)>,
) -> Result<(), git2::Error> {
    let parent_tree = commit.parent(0)?.tree()?;
    let mut diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&commit.tree()?), None)?;
    let mut find_opts = git2::DiffFindOptions::new();
    find_opts.renames(true).rename_limit(RENAME_LIMIT);
    diff.find_similar(Some(&mut find_opts))?;

    for (i, delta) in diff.deltas().enumerate() {
        // None for binary files
        let Some(patch) = Patch::from_diff(&diff, i)? else {
            continue;
        };
        let (_, insertions, deletions) = patch.line_stats()?;
        // A deleted file has its old path here too
        let path = delta.new_file().path();
        let is_library =
            path.is_some_and(|path| library_files.contains(path, insertions + deletions));
        if is_library {
            day.library_insertions += insertions as u32;
            day.library_deletions += deletions as u32;
        } else {
            day.insertions += insertions as u32;
            day.deletions += deletions as u32;
            let language = path.map_or("Other", language_of);
            let lines = (insertions + deletions) as u32;
            match languages.iter_mut().find(|(name, _)| *name == language) {
                Some((_, total)) => *total += lines,
                None if lines > 0 => languages.push((language, lines)),
                None => {}
            }
        }
    }
    Ok(())
}
