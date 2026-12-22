use notify::{Event, RecursiveMode, Result as NotifyResult, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

struct WatchedRepo {
    repo: PathBuf,
    git_dir: PathBuf,
    /// FSEvents reports resolved paths, which differ from `git_dir` when the
    /// repo was added through a symlink.
    canonical_git_dir: PathBuf,
}

pub struct RepoWatcher {
    watcher: notify::RecommendedWatcher,
    watched: Vec<WatchedRepo>,
    pub rx: mpsc::Receiver<NotifyResult<Event>>,
}

impl RepoWatcher {
    pub fn new() -> NotifyResult<Self> {
        let (tx, rx) = mpsc::channel();
        let watcher = notify::recommended_watcher(tx)?;
        Ok(Self {
            watcher,
            watched: Vec::new(),
            rx,
        })
    }

    /// Start watching a repo's .git directory for changes.
    pub fn watch_repo(&mut self, repo_path: &Path) -> NotifyResult<()> {
        let git_dir = repo_path.join(".git");
        if git_dir.is_dir() && !self.watched.iter().any(|w| w.repo == repo_path) {
            self.watcher.watch(&git_dir, RecursiveMode::Recursive)?;
            self.watched.push(WatchedRepo {
                repo: repo_path.to_path_buf(),
                canonical_git_dir: git_dir.canonicalize().unwrap_or_else(|_| git_dir.clone()),
                git_dir,
            });
        }
        Ok(())
    }

    /// Watch exactly the given repos, dropping any others.
    pub fn sync(&mut self, repos: &[PathBuf]) {
        let watcher = &mut self.watcher;
        self.watched.retain(|w| {
            let keep = repos.contains(&w.repo);
            if !keep {
                // Fails if the repo was deleted, in which case there is nothing to stop.
                let _ = watcher.unwatch(&w.git_dir);
            }
            keep
        });
        for repo in repos {
            let _ = self.watch_repo(repo);
        }
    }

    /// Drain all pending events, returning paths of watched repos that changed.
    pub fn poll_changed_repos(&self) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        while let Ok(Ok(event)) = self.rx.try_recv() {
            for path in &event.paths {
                for w in &self.watched {
                    if (path.starts_with(&w.git_dir) || path.starts_with(&w.canonical_git_dir))
                        && !changed.contains(&w.repo)
                    {
                        changed.push(w.repo.clone());
                    }
                }
            }
        }
        changed
    }
}
