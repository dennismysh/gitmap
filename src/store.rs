use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::scanner::{DayStats, RepoStats};

/// Commit stats per repo, with a combined view across all of them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommitStore {
    repos: HashMap<PathBuf, RepoStats>,
    /// Sum of all `repos`, rebuilt whenever they change.
    #[serde(skip)]
    totals: HashMap<NaiveDate, DayStats>,
    /// Goes up whenever `repos` changes
    #[serde(skip)]
    revision: u64,
}

impl CommitStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stats(&self) -> &HashMap<NaiveDate, DayStats> {
        &self.totals
    }

    pub fn get(&self, date: NaiveDate) -> Option<&DayStats> {
        self.totals.get(&date)
    }

    pub fn repos(&self) -> impl Iterator<Item = (&Path, &RepoStats)> {
        self.repos.iter().map(|(path, stats)| (path.as_path(), stats))
    }

    /// A number that changes whenever the stats do.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn repo(&self, path: &Path) -> Option<&RepoStats> {
        self.repos.get(path)
    }

    /// Repos whose commits can't be found because git has no name or email set.
    pub fn repos_without_identity(&self) -> Vec<PathBuf> {
        self.repos
            .iter()
            .filter(|(_, stats)| stats.identity.is_empty())
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// Set a repo's stats, replacing whatever was stored for it before.
    pub fn set_repo(&mut self, path: &Path, stats: RepoStats) {
        self.repos.insert(path.to_path_buf(), stats);
        self.rebuild_totals();
    }

    pub fn remove_repo(&mut self, path: &Path) {
        self.repos.remove(path);
        self.rebuild_totals();
    }

    /// Drop stats for repos that are not in `tracked`.
    /// Returns whether there were any.
    pub fn retain_repos(&mut self, tracked: &[PathBuf]) -> bool {
        let before = self.repos.len();
        self.repos.retain(|path, _| tracked.contains(path));
        self.rebuild_totals();
        self.repos.len() != before
    }

    fn rebuild_totals(&mut self) {
        self.revision += 1;
        self.totals.clear();
        for (date, stats) in self.repos.values().flat_map(|repo| &repo.days) {
            self.totals
                .entry(*date)
                .and_modify(|day| *day = day.merge(stats))
                .or_insert_with(|| stats.clone());
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let contents = std::fs::read_to_string(path)?;
        let mut store: Self = serde_json::from_str(&contents)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        store.rebuild_totals();
        Ok(store)
    }
}
