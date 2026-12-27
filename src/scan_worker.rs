use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};

use crate::discovery::discover_repos;
use crate::scanner::{self, RepoStats};

enum Request {
    RescanAll {
        repos: Vec<PathBuf>,
        discover_roots: Vec<PathBuf>,
        all_branches: bool,
    },
    Scan(PathBuf),
    Rescan(PathBuf),
    Discover(PathBuf),
}

#[derive(PartialEq)]
enum Job {
    Discover(PathBuf),
    Scan(PathBuf),
}

pub enum ScanMessage {
    /// Repos found under a watch directory, whether or not they are new.
    Discovered { root: PathBuf, repos: Vec<PathBuf> },
    /// A repo's new stats, or None if it could not be read at all.
    Scanned {
        repo: PathBuf,
        stats: Option<RepoStats>,
    },
    /// All requested work is done.
    Idle,
}

/// Scans repos on a background thread so the UI never waits for git.
pub struct ScanWorker {
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<ScanMessage>,
}

impl Default for ScanWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanWorker {
    pub fn new() -> Self {
        let (tx, request_rx) = mpsc::channel();
        let (message_tx, rx) = mpsc::channel();
        std::thread::spawn(move || run(request_rx, message_tx));
        Self { tx, rx }
    }

    /// Search the watch directories and scan every repo from scratch,
    /// replacing any work still queued. `all_branches` also applies to later scans.
    pub fn rescan_all(
        &self,
        repos: Vec<PathBuf>,
        discover_roots: Vec<PathBuf>,
        all_branches: bool,
    ) {
        let _ = self.tx.send(Request::RescanAll {
            repos,
            discover_roots,
            all_branches,
        });
    }

    /// Bring one repo up to date. Sends nothing back if it is unchanged.
    pub fn scan(&self, repo: &Path) {
        let _ = self.tx.send(Request::Scan(repo.to_path_buf()));
    }

    /// Scan one repo from scratch, so its stats are always sent back.
    pub fn rescan(&self, repo: &Path) {
        let _ = self.tx.send(Request::Rescan(repo.to_path_buf()));
    }

    /// Search one watch directory for repos.
    pub fn discover(&self, root: &Path) {
        let _ = self.tx.send(Request::Discover(root.to_path_buf()));
    }

    /// Take the next finished result, without waiting.
    pub fn try_recv(&self) -> Option<ScanMessage> {
        self.rx.try_recv().ok()
    }
}

/// Runs until the `ScanWorker` is dropped.
fn run(requests: mpsc::Receiver<Request>, messages: mpsc::Sender<ScanMessage>) {
    // The stats last sent for each repo, which later scans build on
    let mut known: HashMap<PathBuf, RepoStats> = HashMap::new();
    let mut queue: VecDeque<Job> = VecDeque::new();
    let mut all_branches = true;

    loop {
        // Wait for work, then take in everything requested so far before each
        // job, so a full rescan can replace jobs that are now redundant.
        if queue.is_empty() {
            match requests.recv() {
                Ok(request) => enqueue(request, &mut queue, &mut known, &mut all_branches),
                Err(_) => return,
            }
        }
        loop {
            match requests.try_recv() {
                Ok(request) => enqueue(request, &mut queue, &mut known, &mut all_branches),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        let message = match queue.pop_front() {
            Some(Job::Discover(root)) => Some(ScanMessage::Discovered {
                repos: discover_repos(&root),
                root,
            }),
            Some(Job::Scan(repo)) => scan(repo, all_branches, &mut known),
            None => None,
        };
        if message.is_some_and(|m| messages.send(m).is_err()) {
            return;
        }
        if queue.is_empty() && messages.send(ScanMessage::Idle).is_err() {
            return;
        }
    }
}

fn enqueue(
    request: Request,
    queue: &mut VecDeque<Job>,
    known: &mut HashMap<PathBuf, RepoStats>,
    all_branches: &mut bool,
) {
    match request {
        Request::RescanAll {
            repos,
            discover_roots,
            all_branches: requested,
        } => {
            *all_branches = requested;
            known.clear();
            queue.clear();
            queue.extend(discover_roots.into_iter().map(Job::Discover));
            queue.extend(repos.into_iter().map(Job::Scan));
        }
        Request::Scan(repo) => add_job(queue, Job::Scan(repo)),
        Request::Rescan(repo) => {
            known.remove(&repo);
            add_job(queue, Job::Scan(repo));
        }
        Request::Discover(root) => add_job(queue, Job::Discover(root)),
    }
}

fn add_job(queue: &mut VecDeque<Job>, job: Job) {
    if !queue.contains(&job) {
        queue.push_back(job);
    }
}

fn scan(
    repo: PathBuf,
    all_branches: bool,
    known: &mut HashMap<PathBuf, RepoStats>,
) -> Option<ScanMessage> {
    // Detect identity per-repo to handle different user configs
    let result = scanner::detect_identity(&repo)
        .and_then(|id| scanner::update_repo(&repo, &id, all_branches, known.get(&repo)));
    let stats = match result {
        Ok(Some(stats)) => {
            known.insert(repo.clone(), stats.clone());
            Some(stats)
        }
        Ok(None) => return None,
        // Keep earlier stats if a repo is briefly unreadable
        Err(_) if known.contains_key(&repo) => return None,
        Err(_) => None,
    };
    Some(ScanMessage::Scanned { repo, stats })
}
