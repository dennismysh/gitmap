//! Tells files someone wrote from libraries, lockfiles and build output, so
//! their lines can be counted separately.

use git2::{AttrCheckFlags, AttrValue, ObjectType, Oid, Repository};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A data file with more changed lines than this in one commit was not typed in
const LARGE_DATA_LINES: usize = 5_000;

/// Folders that hold libraries or build output wherever they are
const FOLDERS: &[&str] = &[
    // Libraries
    "node_modules",
    "bower_components",
    "vendor",
    "vendors",
    "third_party",
    "third-party",
    "thirdparty",
    "3rdparty",
    "Pods",
    "Carthage",
    "Godeps",
    "site-packages",
    ".venv",
    "venv",
    ".yarn",
    // Build output
    "dist",
    "dist-newstyle",
    ".stack-work",
    ".cxx",
    ".gradle",
    ".next",
    ".nuxt",
    ".dart_tool",
    "__pycache__",
    "DerivedData",
];

/// Folder names that are only build output with one of these directly inside.
/// On their own they are also common names for source folders.
const FOLDER_PAIRS: &[(&str, &[&str])] = &[
    ("target", &["debug", "release", "classes", "generated-sources"]),
    ("build", &["intermediates", "outputs", "generated", "tmp"]),
    ("gradle", &["wrapper"]),
];

const FILES: &[&str] = &[
    // Lockfiles
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "deno.lock",
    "Cargo.lock",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "Pipfile.lock",
    "composer.lock",
    "Gemfile.lock",
    "go.sum",
    "flake.lock",
    "pubspec.lock",
    "Podfile.lock",
    "Package.resolved",
    "gradle.lockfile",
    // Written by tools
    "gradlew",
    "gradlew.bat",
    "mvnw",
    "mvnw.cmd",
    "project.pbxproj",
];

const FILE_ENDINGS: &[&str] = &[
    ".min.js",
    ".min.css",
    ".bundle.js",
    ".bundle.css",
    ".js.map",
    ".css.map",
    ".g.dart",
    ".freezed.dart",
    ".pb.go",
    ".pb.cc",
    ".pb.h",
    ".pb.swift",
    "_pb2.py",
];

const DATA_EXTENSIONS: &[&str] = &[
    "json", "jsonl", "ndjson", "geojson", "csv", "tsv", "xml", "yaml", "yml", "plist", "svg",
    "txt", "cube",
];

/// Whether a file is a library, a lockfile or build output, going by its path.
pub fn is_library_path(path: &Path) -> bool {
    let parts: Vec<&str> = path.iter().filter_map(|part| part.to_str()).collect();
    let Some((name, folders)) = parts.split_last() else {
        return false;
    };
    FILES.contains(name)
        || FILE_ENDINGS.iter().any(|ending| name.ends_with(ending))
        || folders.iter().any(|folder| FOLDERS.contains(folder))
        || folders.windows(2).any(|pair| {
            FOLDER_PAIRS
                .iter()
                .any(|(outer, inner)| pair[0] == *outer && inner.contains(&pair[1]))
        })
}

/// Whether so many changed lines in one commit mean a data file was generated.
pub fn is_large_data(path: &Path, changed_lines: usize) -> bool {
    changed_lines > LARGE_DATA_LINES
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|e| DATA_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Decides for the files of one repo. Its .gitattributes files come first, with
/// the same attributes GitHub uses: `linguist-vendored` and `linguist-generated`.
pub struct LibraryFiles<'repo> {
    repo: &'repo Repository,
    marked: HashMap<PathBuf, Option<bool>>,
}

impl<'repo> LibraryFiles<'repo> {
    pub fn new(repo: &'repo Repository) -> Self {
        Self {
            repo,
            marked: HashMap::new(),
        }
    }

    pub fn contains(&mut self, path: &Path, changed_lines: usize) -> bool {
        let repo = self.repo;
        let marked = *self
            .marked
            .entry(path.to_path_buf())
            .or_insert_with(|| marked_as_library(repo, path));
        marked.unwrap_or_else(|| is_library_path(path) || is_large_data(path, changed_lines))
    }
}

/// What the repo's .gitattributes files say about a file, if anything.
fn marked_as_library(repo: &Repository, path: &Path) -> Option<bool> {
    let values = ["linguist-vendored", "linguist-generated"].map(|name| {
        let value = repo.get_attr(path, name, AttrCheckFlags::default()).ok()?;
        match AttrValue::from_string(value) {
            AttrValue::True => Some(true),
            AttrValue::False => Some(false),
            AttrValue::String(text) => Some(text != "false"),
            AttrValue::Bytes(_) | AttrValue::Unspecified => None,
        }
    });
    match values {
        [None, None] => None,
        _ => Some(values.contains(&Some(true))),
    }
}

/// Identifies the contents of a repo's .gitattributes files. Lines counted under
/// other contents may be split differently, so they have to be counted again.
pub fn attributes_id(repo: &Repository) -> Result<String, git2::Error> {
    let mut contents = Vec::new();
    for entry in repo.index()?.iter() {
        if entry.path != b".gitattributes" && !entry.path.ends_with(b"/.gitattributes") {
            continue;
        }
        contents.extend_from_slice(&entry.path);
        contents.push(0);
        // The file on disk is what git reads. It can differ from the index.
        let on_disk = std::str::from_utf8(&entry.path)
            .ok()
            .zip(repo.workdir())
            .and_then(|(path, workdir)| std::fs::read(workdir.join(path)).ok());
        match on_disk {
            Some(bytes) => contents.extend_from_slice(&bytes),
            None => contents.extend_from_slice(entry.id.as_bytes()),
        }
        contents.push(0);
    }
    Ok(Oid::hash_object(ObjectType::Blob, &contents)?.to_string())
}
