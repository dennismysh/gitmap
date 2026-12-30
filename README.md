<p align="center">
  <img src="assets/gitmap-green.png" width="160" alt="GitMap logo">
</p>

# GitMap

A macOS menu bar app that displays a GitHub-style commit heatmap for your local git repositories.

It counts your own commits across all your repos, whether or not you've pushed them. Everything is read from the repos on your Mac, with no account to connect.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/heatmap-dark.png">
    <img src="assets/screenshots/heatmap-light.png" width="420" alt="GitMap showing six months of commits as a grid, with totals and streaks below">
  </picture>
</p>

## Features

### The grid

- **Any timeframe:** a full calendar year, or the last 1 week to 12 months. Shorter timeframes use the extra room to show dates and counts.
- **Commits or lines:** color the days by commits, or by lines added and deleted.
- **Your own lines:** libraries, lockfiles, build output and large data files are counted separately.
- **All local branches:** unmerged work counts too, or only the checked-out branch if you prefer.
- **Always current:** new commits show up by themselves.

### The stats page

Click **Stats** for the last 30 days, 90 days, 12 months or all time.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/stats-dark.png">
    <img src="assets/screenshots/stats-light.png" width="780" alt="The stats page, with commits per week and a breakdown of commits made with AI">
  </picture>
</p>

- **Made with AI:** how many commits an AI made or helped with, by tool and model
- **When:** a punch card, the time between commits, and sessions
- **What:** commit sizes, languages, commit types and the words your messages open with
- **Where:** your repos compared. Click one to see only that repo
- **Deep nerdery:** autocorrelation, Benford's law, your Eddington number and records such as your luckiest hash

### The rest

- **Finds your repos:** add them one by one, or watch a folder and new repos in it are tracked automatically
- **Looks at home on macOS:** follows light and dark mode, with 5 accent colors, any custom hex color, and 7 logo colors
- **Opens at login:** comes back by itself after a restart, unless you turn it off
- **Updates itself:** tells you about new versions, or installs them automatically if you turn that on

## Installation

Requires macOS 12 or later, on Apple Silicon or Intel.

Download the latest `GitMap-vX.X.X-macos-universal.dmg` from [Releases](https://github.com/dennismysh/gitmap/releases), open it, and drag `GitMap.app` to the Applications folder.

Open GitMap and click its icon in the menu bar. Then go to **Settings** and add a repository or a folder to watch.

## What Gets Counted

- **Your commits:** those whose author matches the `user.name` or `user.email` git uses in that repo. Settings shows which identities it found.
- **The day:** the author date, as on GitHub, so a rebase doesn't move your commits.
- **Lines:** merges and a repo's first commit count as commits, but their lines don't count.
- **Libraries and generated files:** left out of your line totals and shown beside them. If GitMap guesses wrong, correct it in `.gitattributes`:

  ```gitattributes
  src/schema.ts linguist-generated
  vendor/my-own-code/** -linguist-generated
  ```

- **AI:** recognized by the authors, co-authors and footers that tools leave in commits. Commits an AI authored are shown on the stats page but aren't in your totals or the grid. Those made for someone else, such as the original project's in a fork, are left out: ones that name another person as co-author, or that someone else committed on top of and that don't build on a commit of yours. AI help that left no mark in git can't be seen.

## Building from Source

Requires the [Rust](https://rustup.rs/) toolchain. This builds GitMap, replaces the copy in `/Applications` and opens it:

```bash
./scripts/bundle.sh
```

To run the tests:

```bash
cargo test
```

## How It Works

### Architecture

```
Menu Bar (tray-icon)
  └─ Popover Window (eframe/egui)
       ├─ Heatmap View — grid of colored cells, one per day
       ├─ Totals — commits, active days, streaks
       ├─ Stats — a bigger page with charts
       └─ Settings — repos, colors, startup, updates

Background:
  ├─ Git Scanner (git2) — reads commit history, filters by user identity
  ├─ Repo Watcher (notify) — FSEvents on .git dirs for real-time updates
  ├─ Discovery Watcher (notify) — detects new repos in watched directories
  ├─ Updater (ureq) — checks GitHub Releases API for new versions
  └─ Binary Watcher (notify) — detects binary updates for auto-relaunch
```

### Modules

| Module | Purpose |
|--------|---------|
| `scanner` | Scans git repos using libgit2, filters commits by user identity, collects diff stats |
| `library_files` | Tells libraries, lockfiles and generated files from the ones you wrote |
| `scan_worker` | Runs scans and watch-directory searches on a background thread so the UI stays responsive |
| `store` | In-memory `HashMap<NaiveDate, DayStats>` with JSON persistence |
| `analysis` | Computes everything on the stats page from the scanned commits |
| `ai` | Recognizes AI tools and models by the marks they leave in commits |
| `languages` | Names the language of a file by its path |
| `heatmap` | Generates the date grid and maps values to color intensity levels |
| `watcher` | Watches `.git` directories via FSEvents for real-time commit detection |
| `discovery` | Recursively finds git repos under a given directory |
| `discovery_watcher` | Watches parent directories via FSEvents to auto-discover new repos |
| `icons` | Embeds icon PNGs, handles decode/resize for tray and Finder icons |
| `login_item` | Registers the app as a macOS login item (a LaunchAgent on macOS 12) |
| `updater` | Checks GitHub Releases API for updates, downloads and replaces the .app bundle |
| `config` | Persists settings (tracked repos, colors, view mode, auto-update) as JSON |
| `window` | Gives the popover its rounded corners and blurred background |
| `ui` | The heatmap, stats and settings pages, their charts, and the macOS-style theme |

### Data Flow

1. On launch, loads cached history from `~/Library/Application Support/gitmap/history.json`
2. Scans all tracked repos in the background for commits matching your git identity
3. Renders a heatmap grid — rows are days of the week, columns are weeks
4. FSEvents watcher detects new commits and triggers incremental rescans. Commit messages stay in memory and are never saved
5. Background thread checks GitHub for updates on launch and every 6 hours

## Tech Stack

- **Language:** Rust
- **UI:** [egui](https://github.com/emilk/egui) 0.32 + [eframe](https://github.com/emilk/egui/tree/master/crates/eframe) 0.32
- **Menu bar:** [tray-icon](https://github.com/tauri-apps/tray-icon) 0.25
- **Git:** [git2](https://github.com/rust-lang/git2-rs) 0.20 (libgit2 bindings)
- **File watching:** [notify](https://github.com/notify-rs/notify) 8.2
- **HTTP:** [ureq](https://github.com/algesten/ureq) 3 (for update checks)
- **Serialization:** serde + serde_json
- **Date handling:** chrono

## Release Workflow

Pushing a version tag triggers a GitHub Actions workflow that:

1. Cross-compiles for `aarch64-apple-darwin` and `x86_64-apple-darwin`
2. Creates a universal binary with `lipo`
3. Packages as `GitMap.app` bundle
4. Signs with Developer ID certificate and notarizes with Apple
5. Creates a branded DMG installer, with an animated background drawn by `scripts/dmg-background.py`
6. Publishes a GitHub Release with the signed `.dmg`, plus a `.zip` for the updater in old versions

To release a new version:

1. Bump the version in `Cargo.toml`, `Cargo.lock` and `resources/Info.plist`, and merge that to `main`
2. Tag it and push the tag:

   ```bash
   git switch main && git pull
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

Don't create the release on GitHub by hand. Published releases can't be changed, so the workflow couldn't attach the app to it.

## License

This project is licensed under the [MIT License](LICENSE).
