//! Turns commits into the numbers on the stats page.

use chrono::{Datelike, Duration, NaiveDate, Timelike};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::scanner::CommitRecord;
use crate::store::CommitStore;

/// Commits closer together than this belong to one session
const SESSION_GAP_SECONDS: i64 = 2 * 60 * 60;
/// How many days apart the rhythm chart compares
pub const RHYTHM_DAYS: usize = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Days30,
    Days90,
    Year,
    All,
}

impl Period {
    /// How many days it covers, today included. None for everything.
    pub fn days(self) -> Option<i64> {
        match self {
            Period::Days30 => Some(30),
            Period::Days90 => Some(90),
            Period::Year => Some(365),
            Period::All => None,
        }
    }
}

/// A week, month or other stretch of time that gets one column.
#[derive(Debug, Clone)]
pub struct Bucket {
    pub start: NaiveDate,
    /// The last day, which can be cut short by the end of the period
    pub end: NaiveDate,
    pub alone: u32,
    pub with_ai: u32,
    pub by_ai: u32,
    pub insertions: u32,
    pub deletions: u32,
}

impl Bucket {
    /// The user's own commits
    pub fn commits(&self) -> u32 {
        self.alone + self.with_ai
    }
}

/// What one AI tool, or one of its models, worked on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiWork {
    /// Commits it is the author of
    pub made: u32,
    /// The user's commits it is named in
    pub helped: u32,
    pub insertions: u64,
    pub deletions: u64,
}

impl AiWork {
    pub fn commits(&self) -> u32 {
        self.made + self.helped
    }

    fn add(&mut self, commit: &CommitRecord) {
        match commit.by_ai {
            true => self.made += 1,
            false => self.helped += 1,
        }
        self.insertions += u64::from(commit.insertions);
        self.deletions += u64::from(commit.deletions);
    }
}

#[derive(Debug, Clone)]
pub struct AiTool {
    pub name: &'static str,
    pub total: AiWork,
    /// By model, "Unknown model" last
    pub models: Vec<(Option<String>, AiWork)>,
}

#[derive(Debug, Clone)]
pub struct RepoRow {
    pub path: PathBuf,
    pub commits: u32,
    pub insertions: u64,
    pub deletions: u64,
    pub last: NaiveDate,
    /// Commits in each of the buckets
    pub trend: Vec<u32>,
}

/// A commit worth pointing out.
#[derive(Debug, Clone)]
pub struct Notable {
    pub repo: PathBuf,
    pub commit: CommitRecord,
}

/// A run of commits without a long break.
#[derive(Debug, Clone)]
pub struct Session {
    pub date: NaiveDate,
    pub commits: u32,
    pub seconds: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Percentiles {
    pub median: u32,
    pub p90: u32,
    pub p99: u32,
}

#[derive(Debug, Clone)]
pub struct Milestone {
    pub commits: u32,
    pub date: NaiveDate,
}

/// Everything on the stats page. Unless it says otherwise, only the user's own
/// commits are counted, as in the grid.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub commits: u32,
    pub merges: u32,
    pub insertions: u64,
    pub deletions: u64,
    /// Commits in the period of the same length just before
    pub previous_commits: Option<u32>,
    pub active_days: u32,
    pub current_streak: u32,
    pub longest_streak: Option<(u32, NaiveDate, NaiveDate)>,
    /// The longest run of days without a commit between two with one
    pub longest_break: Option<(u32, NaiveDate, NaiveDate)>,
    pub buckets: Vec<Bucket>,

    /// The user's commits that name an AI
    pub with_ai: u32,
    /// Commits an AI is the author of, in repos where the user has commits too.
    /// They are not part of `commits`.
    pub by_ai: u32,
    pub ai_tools: Vec<AiTool>,

    /// Commits by weekday, from Monday, and hour
    pub punch_card: [[u32; 24]; 7],

    /// Commits by the number of lines changed: 1, 2-3, 4-7 and so on
    pub sizes: Vec<u32>,
    pub size: Percentiles,
    /// Commits by the time since the one before, as in `GAP_LABELS`
    pub gaps: [u32; GAP_LABELS.len()],
    pub median_gap: Option<i64>,
    /// From -1 for a steady beat, over 0 for random, to 1 for all in bursts
    pub burstiness: Option<f64>,
    pub sessions: u32,
    pub session_seconds: i64,
    pub longest_session: Option<Session>,

    /// Changed lines, most first
    pub languages: Vec<(&'static str, u64)>,
    pub repos: Vec<RepoRow>,
    /// How many equally busy repos would be as spread out as these
    pub effective_repos: f64,
    pub most_repos_in_a_day: Option<(u32, NaiveDate)>,

    /// Conventional commit types, such as feat and fix
    pub kinds: Vec<(&'static str, u32)>,
    pub opening_words: Vec<(String, u32)>,
    /// Commits whose words are counted, which leaves out merges
    pub messages: u32,
    pub median_subject: u32,
    pub long_subjects: u32,

    /// How alike days are that lie 1, 2, ... days apart, from -1 to 1
    pub rhythm: Option<Vec<f64>>,
    /// Commits by the first digit of their changed lines, 1 to 9
    pub first_digits: [u32; 9],
    /// The chance of a commit on a day after one with and one without commits
    pub after_active: Option<f64>,
    pub after_idle: Option<f64>,
    /// The most days, E, that each have at least E commits
    pub eddington: u32,
    /// How many more days with E+1 commits it takes to reach E+1
    pub eddington_needs: u32,
    pub milestone: Option<Milestone>,

    pub busiest_day: Option<(NaiveDate, u32)>,
    pub biggest: Option<Notable>,
    pub latest_at_night: Option<Notable>,
    pub luckiest_hash: Option<(Notable, u32)>,
    pub hash_word: Option<(Notable, &'static str)>,
}

pub const GAP_LABELS: [&str; 9] = [
    "Under a minute",
    "1\u{2013}5 minutes",
    "5\u{2013}15 minutes",
    "15\u{2013}60 minutes",
    "1\u{2013}4 hours",
    "4\u{2013}24 hours",
    "1\u{2013}3 days",
    "3\u{2013}7 days",
    "Over 7 days",
];
const GAP_LIMITS: [i64; 8] = [60, 300, 900, 3_600, 14_400, 86_400, 259_200, 604_800];

/// Analyze the commits up to `today`, of one repo if `only` is set.
/// Returns None if there are none in the period.
pub fn analyze(
    store: &CommitStore,
    only: Option<&Path>,
    period: Period,
    today: NaiveDate,
) -> Option<Analysis> {
    let mut own: Vec<(&Path, &CommitRecord)> = Vec::new();
    let mut by_ai: Vec<(&Path, &CommitRecord)> = Vec::new();
    for (path, stats) in store.repos().filter(|(path, _)| only.is_none_or(|only| only == *path)) {
        // Without any of the user's commits it is likely someone else's project
        if !stats.commits.iter().any(|commit| !commit.by_ai) {
            continue;
        }
        let counted = |c: &&CommitRecord| !c.for_others && c.local_time.date() <= today;
        for commit in stats.commits.iter().filter(counted) {
            let list = if commit.by_ai { &mut by_ai } else { &mut own };
            list.push((path, commit));
        }
    }
    // Sorted fully, so equal times don't change order between runs
    own.sort_by_key(|(path, commit)| (commit.timestamp, commit.id, *path));

    let first = own.iter().chain(&by_ai).map(|(_, commit)| commit.local_time.date()).min()?;
    let start = match period.days() {
        Some(days) => today - Duration::days(days - 1),
        None => first,
    };
    let previous_commits = period.days().map(|days| {
        let before = start - Duration::days(days);
        let in_it = |date: NaiveDate| before <= date && date < start;
        own.iter().filter(|(_, commit)| in_it(commit.local_time.date())).count() as u32
    });

    let mut all_days: BTreeMap<NaiveDate, u32> = BTreeMap::new();
    for (_, commit) in &own {
        *all_days.entry(commit.local_time.date()).or_default() += 1;
    }
    let current_streak = current_streak(&all_days, today);
    let all_commits = own.len() as u32;

    let in_period = |commit: &CommitRecord| commit.local_time.date() >= start;
    own.retain(|(_, commit)| in_period(commit));
    by_ai.retain(|(_, commit)| in_period(commit));
    if own.is_empty() && by_ai.is_empty() {
        return None;
    }
    let days: BTreeMap<NaiveDate, u32> = all_days.range(start..).map(|(d, n)| (*d, *n)).collect();
    let length = (today - start).num_days() + 1;

    let commits = own.len() as u32;
    let buckets = buckets(start, today, &own, &by_ai);
    let mut lines: Vec<u32> =
        own.iter().map(|(_, commit)| commit.lines()).filter(|lines| *lines > 0).collect();
    lines.sort_unstable();
    let gaps = gaps(&own);
    let (sessions, session_seconds, longest_session) = sessions(&own);
    let repos = repo_rows(&own, &buckets);
    let words = Words::count(&own);
    let (after_active, after_idle) = after_active_and_idle(&days, start, today);
    let (eddington, eddington_needs) = eddington(days.values().copied());
    let notable = |(path, commit): &(&Path, &CommitRecord)| Notable {
        repo: path.to_path_buf(),
        commit: (*commit).clone(),
    };

    let mut punch_card = [[0; 24]; 7];
    for (_, commit) in &own {
        let weekday = commit.local_time.weekday().num_days_from_monday() as usize;
        punch_card[weekday][commit.local_time.hour() as usize] += 1;
    }

    Some(Analysis {
        start,
        end: today,
        commits,
        merges: own.iter().filter(|(_, commit)| commit.is_merge).count() as u32,
        insertions: own.iter().map(|(_, commit)| u64::from(commit.insertions)).sum(),
        deletions: own.iter().map(|(_, commit)| u64::from(commit.deletions)).sum(),
        previous_commits,
        active_days: days.len() as u32,
        current_streak,
        longest_streak: longest_streak(&days),
        longest_break: longest_break(&days),
        buckets,
        with_ai: own.iter().filter(|(_, commit)| !commit.ai.is_empty()).count() as u32,
        by_ai: by_ai.len() as u32,
        ai_tools: ai_tools(own.iter().chain(&by_ai).map(|(_, commit)| *commit)),
        punch_card,
        sizes: size_histogram(&lines),
        size: Percentiles {
            median: percentile(&lines, 50),
            p90: percentile(&lines, 90),
            p99: percentile(&lines, 99),
        },
        gaps: gap_histogram(&gaps),
        median_gap: median(&gaps),
        burstiness: burstiness(&gaps),
        sessions,
        session_seconds,
        longest_session,
        languages: languages(&own),
        effective_repos: effective_number(repos.iter().map(|repo| repo.commits)),
        repos,
        most_repos_in_a_day: most_repos_in_a_day(&own),
        kinds: words.kinds,
        opening_words: words.opening,
        messages: words.messages,
        median_subject: words.median_length,
        long_subjects: words.long,
        rhythm: rhythm(&days, start, today),
        first_digits: first_digits(&lines),
        after_active,
        after_idle,
        eddington,
        eddington_needs,
        milestone: milestone(all_commits, commits, length, today),
        busiest_day: days.iter().rev().max_by_key(|(_, count)| **count).map(|(d, n)| (*d, *n)),
        biggest: own.iter().filter(|(_, c)| c.lines() > 0).max_by_key(|(_, c)| c.lines()).map(notable),
        latest_at_night: own
            .iter()
            .filter(|(_, commit)| commit.local_time.hour() < 5)
            .max_by_key(|(_, commit)| commit.local_time.time())
            .map(notable),
        luckiest_hash: own
            .iter()
            .map(|entry| (entry, leading_zeros(&entry.1.id.to_string())))
            .filter(|(_, zeros)| *zeros > 0)
            .max_by_key(|(_, zeros)| *zeros)
            .map(|(entry, zeros)| (notable(entry), zeros)),
        hash_word: own
            .iter()
            .filter_map(|entry| Some((entry, hash_word(&entry.1.id.to_string())?)))
            .max_by_key(|(_, word)| word.len())
            .map(|(entry, word)| (notable(entry), word)),
    })
}

/// The first days of the columns for a period: single days, weeks from Monday,
/// months, quarters or years, so that there are never too many to draw.
fn bucket_starts(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    let length = (end - start).num_days() + 1;
    let begins_bucket = |date: NaiveDate| match length {
        ..=45 => true,
        46..=400 => date.weekday() == chrono::Weekday::Mon,
        401..=1_900 => date.day() == 1,
        1_901..=6_000 => date.day() == 1 && date.month0() % 3 == 0,
        _ => date.ordinal() == 1,
    };
    start.iter_days().take_while(|d| *d <= end).filter(|d| *d == start || begins_bucket(*d)).collect()
}

fn buckets(
    start: NaiveDate,
    end: NaiveDate,
    own: &[(&Path, &CommitRecord)],
    by_ai: &[(&Path, &CommitRecord)],
) -> Vec<Bucket> {
    let starts = bucket_starts(start, end);
    let mut buckets: Vec<Bucket> = starts
        .iter()
        .enumerate()
        .map(|(i, &first)| Bucket {
            start: first,
            end: starts.get(i + 1).map_or(end, |next| *next - Duration::days(1)),
            alone: 0,
            with_ai: 0,
            by_ai: 0,
            insertions: 0,
            deletions: 0,
        })
        .collect();
    for (_, commit) in own {
        let bucket = &mut buckets[bucket_of(&starts, commit)];
        match commit.ai.is_empty() {
            true => bucket.alone += 1,
            false => bucket.with_ai += 1,
        }
        bucket.insertions += commit.insertions;
        bucket.deletions += commit.deletions;
    }
    for (_, commit) in by_ai {
        buckets[bucket_of(&starts, commit)].by_ai += 1;
    }
    buckets
}

fn bucket_of(starts: &[NaiveDate], commit: &CommitRecord) -> usize {
    starts.partition_point(|start| *start <= commit.local_time.date()) - 1
}

/// Days in a row with commits up to today, or yesterday if today has none yet.
fn current_streak(days: &BTreeMap<NaiveDate, u32>, today: NaiveDate) -> u32 {
    let yesterday = today - Duration::days(1);
    let last = if days.contains_key(&today) { today } else { yesterday };
    // Not `iter_days().rev()`, which counts back from the end of time in chrono 0.4.46
    std::iter::successors(Some(last), NaiveDate::pred_opt)
        .take_while(|date| days.contains_key(date))
        .count() as u32
}

fn longest_streak(days: &BTreeMap<NaiveDate, u32>) -> Option<(u32, NaiveDate, NaiveDate)> {
    let mut longest: Option<(u32, NaiveDate, NaiveDate)> = None;
    let mut current: Option<(u32, NaiveDate, NaiveDate)> = None;
    for &date in days.keys() {
        current = match current {
            Some((length, first, last)) if last + Duration::days(1) == date => {
                Some((length + 1, first, date))
            }
            _ => Some((1, date, date)),
        };
        if current.map(|c| c.0) > longest.map(|l| l.0) {
            longest = current;
        }
    }
    longest
}

fn longest_break(days: &BTreeMap<NaiveDate, u32>) -> Option<(u32, NaiveDate, NaiveDate)> {
    let dates: Vec<NaiveDate> = days.keys().copied().collect();
    dates
        .windows(2)
        .map(|pair| ((pair[1] - pair[0]).num_days() as u32 - 1, pair[0], pair[1]))
        .filter(|(length, _, _)| *length > 0)
        .max_by_key(|(length, _, _)| *length)
}

fn ai_tools<'a>(commits: impl Iterator<Item = &'a CommitRecord>) -> Vec<AiTool> {
    let mut tools: HashMap<&'static str, (AiWork, HashMap<Option<String>, AiWork>)> = HashMap::new();
    for commit in commits {
        // A tool can be in one commit with several models
        let mut counted = HashSet::new();
        for mark in &commit.ai {
            let (total, models) = tools.entry(mark.tool).or_default();
            if counted.insert(mark.tool) {
                total.add(commit);
            }
            models.entry(mark.model.clone()).or_default().add(commit);
        }
    }
    let mut tools: Vec<AiTool> = tools
        .into_iter()
        .map(|(name, (total, models))| {
            let mut models: Vec<_> = models.into_iter().collect();
            models.sort_by(|(a, a_work), (b, b_work)| {
                (a.is_none(), b_work.commits(), a).cmp(&(b.is_none(), a_work.commits(), b))
            });
            AiTool { name, total, models }
        })
        .collect();
    tools.sort_by_key(|tool| (std::cmp::Reverse(tool.total.commits()), tool.name));
    tools
}

/// Seconds between each commit and the next.
fn gaps(own: &[(&Path, &CommitRecord)]) -> Vec<i64> {
    let mut commits: Vec<(i64, git2::Oid)> =
        own.iter().map(|(_, commit)| (commit.timestamp, commit.id)).collect();
    // The same commit can be in two copies of a repo
    commits.dedup();
    commits.windows(2).map(|pair| pair[1].0 - pair[0].0).collect()
}

fn gap_histogram(gaps: &[i64]) -> [u32; GAP_LABELS.len()] {
    let mut histogram = [0; GAP_LABELS.len()];
    for gap in gaps {
        histogram[GAP_LIMITS.partition_point(|limit| limit <= gap)] += 1;
    }
    histogram
}

fn median(values: &[i64]) -> Option<i64> {
    let mut values = values.to_vec();
    values.sort_unstable();
    values.get(values.len().checked_sub(1)? / 2).copied()
}

/// Goh and Barabási's burstiness: (σ - μ) / (σ + μ) of the times between events.
fn burstiness(gaps: &[i64]) -> Option<f64> {
    if gaps.len() < 10 {
        return None;
    }
    let (mean, variance) = mean_and_variance(gaps.iter().map(|gap| *gap as f64));
    let deviation = variance.sqrt();
    (mean > 0.0).then(|| (deviation - mean) / (deviation + mean))
}

fn mean_and_variance(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let count = values.clone().count() as f64;
    let mean = values.clone().sum::<f64>() / count;
    (mean, values.map(|value| (value - mean).powi(2)).sum::<f64>() / count)
}

/// How many sessions there were, the time in them and the longest.
/// The time before a session's first commit is unknown, so it isn't counted.
fn sessions(own: &[(&Path, &CommitRecord)]) -> (u32, i64, Option<Session>) {
    let runs = own.chunk_by(|(_, a), (_, b)| b.timestamp - a.timestamp <= SESSION_GAP_SECONDS);
    let sessions: Vec<Session> = runs
        .map(|run| Session {
            date: run[0].1.local_time.date(),
            commits: run.len() as u32,
            seconds: run[run.len() - 1].1.timestamp - run[0].1.timestamp,
        })
        .collect();
    (
        sessions.len() as u32,
        sessions.iter().map(|session| session.seconds).sum(),
        sessions.into_iter().filter(|s| s.seconds > 0).max_by_key(|session| session.seconds),
    )
}

fn percentile(sorted: &[u32], percent: usize) -> u32 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted.get(rank - 1).copied().unwrap_or(0)
}

fn size_histogram(lines: &[u32]) -> Vec<u32> {
    let mut histogram = Vec::new();
    for lines in lines {
        let power = lines.ilog2() as usize;
        if histogram.len() <= power {
            histogram.resize(power + 1, 0);
        }
        histogram[power] += 1;
    }
    histogram
}

fn languages(own: &[(&Path, &CommitRecord)]) -> Vec<(&'static str, u64)> {
    let mut totals: HashMap<&'static str, u64> = HashMap::new();
    for (language, lines) in own.iter().flat_map(|(_, commit)| &commit.languages) {
        *totals.entry(language).or_default() += u64::from(*lines);
    }
    ranked(totals)
}

/// Highest count first, equal ones by name.
fn ranked<K: Ord + Copy, N: Ord + Copy>(counts: HashMap<K, N>) -> Vec<(K, N)> {
    let mut counts: Vec<(K, N)> = counts.into_iter().collect();
    counts.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
    counts
}

fn repo_rows(own: &[(&Path, &CommitRecord)], buckets: &[Bucket]) -> Vec<RepoRow> {
    let starts: Vec<NaiveDate> = buckets.iter().map(|bucket| bucket.start).collect();
    let mut rows: HashMap<&Path, RepoRow> = HashMap::new();
    for (path, commit) in own {
        let date = commit.local_time.date();
        let row = rows.entry(path).or_insert_with(|| RepoRow {
            path: path.to_path_buf(),
            commits: 0,
            insertions: 0,
            deletions: 0,
            last: date,
            trend: vec![0; buckets.len()],
        });
        row.commits += 1;
        row.insertions += u64::from(commit.insertions);
        row.deletions += u64::from(commit.deletions);
        row.last = row.last.max(date);
        row.trend[bucket_of(&starts, commit)] += 1;
    }
    let mut rows: Vec<RepoRow> = rows.into_values().collect();
    rows.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.path.cmp(&b.path)));
    rows
}

/// e to the power of the Shannon entropy: 1 if all is in one place, or n if it
/// is spread evenly over n.
fn effective_number(counts: impl Iterator<Item = u32> + Clone) -> f64 {
    let total = f64::from(counts.clone().sum::<u32>());
    let entropy: f64 = counts
        .filter(|count| *count > 0)
        .map(|count| f64::from(count) / total)
        .map(|share| -share * share.ln())
        .sum();
    entropy.exp()
}

fn most_repos_in_a_day(own: &[(&Path, &CommitRecord)]) -> Option<(u32, NaiveDate)> {
    let mut repos: BTreeMap<NaiveDate, HashSet<&Path>> = BTreeMap::new();
    for (path, commit) in own {
        repos.entry(commit.local_time.date()).or_default().insert(path);
    }
    repos.iter().map(|(date, repos)| (repos.len() as u32, *date)).max()
}

const KINDS: [(&str, &[&str]); 11] = [
    ("feat", &["feat", "feature"]),
    ("fix", &["fix", "bugfix", "hotfix"]),
    ("docs", &["docs", "doc"]),
    ("chore", &["chore"]),
    ("refactor", &["refactor"]),
    ("test", &["test", "tests"]),
    ("style", &["style"]),
    ("perf", &["perf"]),
    ("build", &["build"]),
    ("ci", &["ci"]),
    ("revert", &["revert"]),
];

/// Split "feat(ui)!: add a page" into the type and what follows the colon.
fn split_kind(subject: &str) -> (Option<&'static str>, &str) {
    let Some((prefix, rest)) = subject.split_once(':') else {
        return (None, subject);
    };
    let prefix = prefix.trim_end_matches('!');
    let name = match prefix.split_once('(') {
        Some((name, scope)) if scope.ends_with(')') => name,
        Some(_) => return (None, subject),
        None => prefix,
    };
    let name = name.trim().to_lowercase();
    match KINDS.iter().find(|(_, names)| names.contains(&name.as_str())) {
        Some((kind, _)) => (Some(kind), rest),
        None => (None, subject),
    }
}

struct Words {
    kinds: Vec<(&'static str, u32)>,
    opening: Vec<(String, u32)>,
    messages: u32,
    median_length: u32,
    long: u32,
}

impl Words {
    fn count(own: &[(&Path, &CommitRecord)]) -> Self {
        let subjects: Vec<&str> = own
            .iter()
            .filter(|(_, commit)| !commit.is_merge)
            .map(|(_, commit)| commit.subject.as_str())
            .collect();
        let mut kinds: HashMap<&'static str, u32> = HashMap::new();
        let mut opening: HashMap<String, u32> = HashMap::new();
        let mut lengths: Vec<u32> = Vec::new();
        for subject in &subjects {
            let (kind, rest) = split_kind(subject);
            if let Some(kind) = kind {
                *kinds.entry(kind).or_default() += 1;
            }
            let word = rest.split_whitespace().next().unwrap_or("");
            let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            if !word.is_empty() {
                *opening.entry(word).or_default() += 1;
            }
            lengths.push(subject.chars().count() as u32);
        }
        lengths.sort_unstable();
        let mut opening: Vec<(String, u32)> = opening.into_iter().collect();
        opening.sort_by(|(a, a_count), (b, b_count)| b_count.cmp(a_count).then_with(|| a.cmp(b)));
        Self {
            kinds: ranked(kinds),
            opening,
            messages: subjects.len() as u32,
            median_length: percentile(&lengths, 50),
            long: lengths.iter().filter(|length| **length > 72).count() as u32,
        }
    }
}

/// The autocorrelation of commits per day, for days 1 to `RHYTHM_DAYS` apart.
/// None if there are too few days for it to mean anything.
fn rhythm(days: &BTreeMap<NaiveDate, u32>, start: NaiveDate, end: NaiveDate) -> Option<Vec<f64>> {
    let counts: Vec<f64> = start
        .iter_days()
        .take_while(|date| *date <= end)
        .map(|date| f64::from(days.get(&date).copied().unwrap_or(0)))
        .collect();
    if counts.len() < 3 * RHYTHM_DAYS || days.len() < 10 {
        return None;
    }
    let (mean, variance) = mean_and_variance(counts.iter().copied());
    if variance == 0.0 {
        return None;
    }
    let total = variance * counts.len() as f64;
    let similarity = |lag: usize| {
        counts.iter().zip(&counts[lag..]).map(|(a, b)| (a - mean) * (b - mean)).sum::<f64>() / total
    };
    Some((1..=RHYTHM_DAYS).map(similarity).collect())
}

fn first_digits(lines: &[u32]) -> [u32; 9] {
    let mut digits = [0; 9];
    for lines in lines {
        let digit = lines / 10u32.pow(lines.ilog10());
        digits[digit as usize - 1] += 1;
    }
    digits
}

/// The share of numbers that start with `digit` according to Benford's law.
pub fn benford(digit: usize) -> f64 {
    (1.0 + 1.0 / digit as f64).log10()
}

/// Pearson's χ² of first digits against Benford's law. With 8 degrees of
/// freedom, 95% of samples that follow the law stay below `BENFORD_LIMIT`.
pub fn benford_chi_squared(digits: &[u32; 9]) -> f64 {
    let total = f64::from(digits.iter().sum::<u32>());
    digits
        .iter()
        .enumerate()
        .map(|(i, count)| {
            let expected = benford(i + 1) * total;
            (f64::from(*count) - expected).powi(2) / expected
        })
        .sum()
}

pub const BENFORD_LIMIT: f64 = 15.51;

fn after_active_and_idle(
    days: &BTreeMap<NaiveDate, u32>,
    start: NaiveDate,
    end: NaiveDate,
) -> (Option<f64>, Option<f64>) {
    // [days, of which followed by an active one], after idle and active days
    let mut counts = [[0u32; 2]; 2];
    // Today isn't over, so nothing follows from it being idle
    for date in start.iter_days().take_while(|date| *date + Duration::days(1) < end) {
        let after = &mut counts[usize::from(days.contains_key(&date))];
        after[0] += 1;
        after[1] += u32::from(days.contains_key(&(date + Duration::days(1))));
    }
    let [idle, active] =
        counts.map(|[total, followed]| (total > 0).then(|| f64::from(followed) / f64::from(total)));
    (active, idle)
}

fn eddington(counts: impl Iterator<Item = u32> + Clone) -> (u32, u32) {
    let days_with = |least: u32| counts.clone().filter(|count| *count >= least).count() as u32;
    let mut number = 0;
    while days_with(number + 1) > number {
        number += 1;
    }
    (number, number + 1 - days_with(number + 1))
}

/// When the next round number of commits comes at the pace of the period.
fn milestone(all: u32, commits: u32, days: i64, today: NaiveDate) -> Option<Milestone> {
    if commits == 0 {
        return None;
    }
    let target = (2..9)
        .flat_map(|power| [100, 250, 500].map(|step: u32| step * 10u32.pow(power - 2)))
        .find(|target| *target > all)?;
    let days_left = f64::from(target - all) * days as f64 / f64::from(commits);
    // Further ahead it is no more than a joke
    (days_left < 3_650.0).then(|| Milestone {
        commits: target,
        date: today + Duration::days(days_left.ceil() as i64),
    })
}

fn leading_zeros(hash: &str) -> u32 {
    hash.bytes().take_while(|byte| *byte == b'0').count() as u32
}

/// Longest first
const HASH_WORDS: [&str; 16] = [
    "deadbeef", "defaced", "acceded", "effaced", "facade", "decade", "accede", "c0ffee", "decaf",
    "faded", "added", "cafe", "beef", "babe", "f00d", "dead",
];

fn hash_word(hash: &str) -> Option<&'static str> {
    HASH_WORDS.into_iter().find(|word| hash.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn eddington_number_and_what_the_next_takes() {
        assert_eq!(eddington([].into_iter()), (0, 1));
        assert_eq!(eddington([5].into_iter()), (1, 1));
        // Three days with at least 3, and two with at least 4
        assert_eq!(eddington([9, 4, 3, 1, 1].into_iter()), (3, 2));
    }

    #[test]
    fn effective_number_of_repos() {
        assert!((effective_number([7, 7, 7].into_iter()) - 3.0).abs() < 1e-9);
        assert!((effective_number([7].into_iter()) - 1.0).abs() < 1e-9);
        let uneven = effective_number([90, 10].into_iter());
        assert!(1.0 < uneven && uneven < 2.0);
    }

    #[test]
    fn steady_beat_and_bursts() {
        assert_eq!(burstiness(&[60; 20]), Some(-1.0));
        let mut bursts = vec![1; 99];
        bursts.push(1_000_000);
        assert!(burstiness(&bursts).unwrap() > 0.7);
        assert_eq!(burstiness(&[60; 3]), None);
    }

    #[test]
    fn weekly_rhythm_peaks_at_seven_days() {
        let start = day("2026-01-05");
        let days = (0..20).map(|week| (start + Duration::weeks(week), 5)).collect();
        let rhythm = rhythm(&days, start, start + Duration::weeks(20)).unwrap();
        let best = (0..RHYTHM_DAYS).max_by(|a, b| rhythm[*a].total_cmp(&rhythm[*b])).unwrap();
        assert_eq!(best + 1, 7);
        assert!(rhythm[6] > 0.8 && rhythm[0] < 0.0);
    }

    #[test]
    fn benfords_law() {
        let total: f64 = (1..=9).map(benford).sum();
        assert!((total - 1.0).abs() < 1e-9);
        let powers_of_two: Vec<u32> = (0..32).map(|power| 1 << power).collect();
        assert!(benford_chi_squared(&first_digits(&powers_of_two)) < BENFORD_LIMIT);
        assert!(benford_chi_squared(&[0, 0, 0, 0, 0, 0, 0, 0, 100]) > BENFORD_LIMIT);
        assert_eq!(first_digits(&[1, 19, 200, 9_999]), [2, 1, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn chance_of_a_commit_the_next_day() {
        let start = day("2026-01-01");
        // On, on, off, on, off, and today, which doesn't count yet
        let days = [0, 1, 3].map(|n| (start + Duration::days(n), 1)).into_iter().collect();
        let (active, idle) = after_active_and_idle(&days, start, start + Duration::days(5));
        assert_eq!(active, Some(1.0 / 3.0));
        assert_eq!(idle, Some(1.0));
    }

    #[test]
    fn message_types() {
        assert_eq!(split_kind("feat(ui)!: add a page"), (Some("feat"), " add a page"));
        assert_eq!(split_kind("Fix: typo"), (Some("fix"), " typo"));
        assert_eq!(split_kind("Note: typo"), (None, "Note: typo"));
        assert_eq!(split_kind("fix typo"), (None, "fix typo"));
    }

    #[test]
    fn sizes_and_gaps_go_in_the_right_column() {
        assert_eq!(size_histogram(&[1, 2, 3, 4, 8]), [1, 2, 1, 1]);
        assert_eq!(gap_histogram(&[0, 59, 60, 604_800]), [2, 1, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(percentile(&[1, 2, 3, 4], 50), 2);
        assert_eq!(percentile(&[], 50), 0);
    }

    #[test]
    fn next_milestone_at_the_current_pace() {
        let next = milestone(240, 10, 10, day("2026-01-01")).unwrap();
        assert_eq!((next.commits, next.date), (250, day("2026-01-11")));
        assert!(milestone(240, 0, 10, day("2026-01-01")).is_none());
    }

    #[test]
    fn there_are_never_too_many_columns() {
        let end = day("2026-12-28");
        for days in [0, 1, 29, 44, 45, 364, 399, 400, 1_899, 1_900, 5_999, 6_000, 20_000] {
            let start = end - Duration::days(days);
            let starts = bucket_starts(start, end);
            assert_eq!(starts[0], start);
            assert!(starts.len() <= 68, "{} columns for {days} days", starts.len());
        }
    }
}
