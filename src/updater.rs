use semver::Version;
use std::error::Error;
use std::path::Path;
use std::process::Command;

const INSTALLED_APP: &str = "/Applications/GitMap.app";
pub const INSTALLED_BINARY: &str = "/Applications/GitMap.app/Contents/MacOS/gitmap";
const GITHUB_REPO: &str = "dennismysh/gitmap";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
}

/// Check GitHub Releases API for a newer version.
/// Returns None if up to date or on any error.
pub fn check_for_update() -> Option<UpdateInfo> {
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        GITHUB_REPO
    );

    let response = ureq::get(&url)
        .header("User-Agent", "gitmap-updater")
        .header("Accept", "application/vnd.github.v3+json")
        .call()
        .ok()?;

    let body = response.into_body().read_to_string().ok()?;

    let json: serde_json::Value = serde_json::from_str(&body).ok()?;

    let tag = json["tag_name"].as_str()?;
    let remote_version = tag.strip_prefix('v').unwrap_or(tag);

    if !is_newer(remote_version, CURRENT_VERSION) {
        return None;
    }

    // Find the .dmg asset
    let assets = json["assets"].as_array()?;
    let asset = assets.iter().find(|a| {
        a["name"]
            .as_str()
            .map(|n| n.ends_with("-macos-universal.dmg"))
            .unwrap_or(false)
    })?;

    let download_url = asset["browser_download_url"].as_str()?;

    Some(UpdateInfo {
        version: remote_version.to_string(),
        download_url: download_url.to_string(),
    })
}

/// Whether `remote` is a later semantic version than `current`.
/// An unparseable version is never treated as newer.
fn is_newer(remote: &str, current: &str) -> bool {
    match (Version::parse(remote), Version::parse(current)) {
        (Ok(remote), Ok(current)) => remote > current,
        _ => false,
    }
}

/// Download the update DMG and replace the installed app.
/// On any error the installed app is left as it was.
pub fn download_and_install(download_url: &str) -> Result<(), Box<dyn Error>> {
    let tmp_dir = std::env::temp_dir().join("gitmap-update");
    let dmg_path = tmp_dir.join("GitMap.dmg");
    let mount_point = tmp_dir.join("mount");

    // Clean up any previous update attempt, which may still be mounted
    if tmp_dir.exists() {
        detach(&mount_point);
        std::fs::remove_dir_all(&tmp_dir)?;
    }
    std::fs::create_dir_all(&tmp_dir)?;

    let response = ureq::get(download_url)
        .header("User-Agent", "gitmap-updater")
        .call()?;
    let mut dmg = std::fs::File::create(&dmg_path)?;
    std::io::copy(&mut response.into_body().into_reader(), &mut dmg)?;
    drop(dmg);

    run(Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"])
        .arg(&mount_point)
        .arg(&dmg_path))?;

    let installed = Path::new(INSTALLED_APP);
    let requirement = signing_requirement(team_identifier(installed).as_deref());
    let result = replace_app(&mount_point.join("GitMap.app"), installed, |app| {
        verify_signature(app, &requirement)
    });

    detach(&mount_point);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Replace `installed` with a copy of `source`, once `verify` accepts the copy.
/// The copy is made alongside `installed` so the final swap is just renames.
fn replace_app(
    source: &Path,
    installed: &Path,
    verify: impl Fn(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let staged = installed.with_file_name(".GitMap-new.app");
    let backup = installed.with_file_name(".GitMap-old.app");
    remove_if_exists(&staged)?;

    let prepared = run(Command::new("cp").arg("-R").arg(source).arg(&staged))
        .and_then(|_| verify(&staged));
    if let Err(e) = prepared {
        let _ = remove_if_exists(&staged);
        return Err(e);
    }

    let had_installed = installed.exists();
    if had_installed {
        remove_if_exists(&backup)?;
        std::fs::rename(installed, &backup)?;
    }
    if let Err(e) = std::fs::rename(&staged, installed) {
        if had_installed {
            std::fs::rename(&backup, installed)?;
        }
        let _ = remove_if_exists(&staged);
        return Err(e.into());
    }
    let _ = remove_if_exists(&backup);
    Ok(())
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        std::fs::remove_dir_all(path)?;
    }
    Ok(())
}

fn detach(mount_point: &Path) {
    let _ = Command::new("hdiutil")
        .arg("detach")
        .arg(mount_point)
        .output();
}

/// Code signing requirement for an update: GitMap, signed with a Developer ID
/// Application certificate, from the given team if there is one.
fn signing_requirement(team: Option<&str>) -> String {
    let mut requirement = String::from(
        "anchor apple generic and identifier \"com.beanieandpen.gitmap\" \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists",
    );
    if let Some(team) = team {
        requirement.push_str(&format!(" and certificate leaf[subject.OU] = \"{team}\""));
    }
    requirement
}

fn verify_signature(app: &Path, requirement: &str) -> Result<(), Box<dyn Error>> {
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R={requirement}"))
        .arg(app))
}

/// The team that signed `app`, or None if it is unsigned (e.g. built locally).
fn team_identifier(app: &Path) -> Option<String> {
    let output = Command::new("codesign").arg("-dvv").arg(app).output().ok()?;
    parse_team_identifier(&String::from_utf8_lossy(&output.stderr))
}

fn parse_team_identifier(codesign_output: &str) -> Option<String> {
    codesign_output
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .filter(|team| !team.is_empty() && team.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_string)
}

fn run(command: &mut Command) -> Result<(), Box<dyn Error>> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{} failed: {}",
        command.get_program().to_string_lossy(),
        String::from_utf8_lossy(&output.stderr).trim()
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.10.0", "0.5.4"));
        assert!(is_newer("0.5.10", "0.5.9"));
        assert!(!is_newer("0.5.4", "0.5.4"));
        assert!(!is_newer("0.5.4", "0.10.0"));
        assert!(!is_newer("nightly", "0.5.4"));
    }

    fn make_app(path: &Path, contents: &str) {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("binary"), contents).unwrap();
    }

    fn assert_only_app(dir: &Path, contents: &str) {
        let app = dir.join("GitMap.app");
        assert_eq!(std::fs::read_to_string(app.join("binary")).unwrap(), contents);
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1, "leftover files");
    }

    #[test]
    fn replace_app_swaps_in_verified_copy() {
        let (src, dest) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        make_app(&src.path().join("GitMap.app"), "new");
        make_app(&dest.path().join("GitMap.app"), "old");
        replace_app(
            &src.path().join("GitMap.app"),
            &dest.path().join("GitMap.app"),
            |_| Ok(()),
        )
        .unwrap();
        assert_only_app(dest.path(), "new");
    }

    #[test]
    fn replace_app_keeps_installed_app_on_failure() {
        let (src, dest) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let installed = dest.path().join("GitMap.app");
        make_app(&installed, "old");

        // Copy fails: no source app
        let source = src.path().join("GitMap.app");
        assert!(replace_app(&source, &installed, |_| Ok(())).is_err());
        assert_only_app(dest.path(), "old");

        // Signature rejected
        make_app(&source, "tampered");
        assert!(replace_app(&source, &installed, |_| Err("bad signature".into())).is_err());
        assert_only_app(dest.path(), "old");
    }

    #[test]
    fn team_identifier_ignores_unsigned_apps() {
        assert_eq!(
            parse_team_identifier("Format=app bundle\nTeamIdentifier=ABCDE12345\n").as_deref(),
            Some("ABCDE12345")
        );
        assert_eq!(parse_team_identifier("TeamIdentifier=not set\n"), None);
    }

    /// A malformed requirement would reject every update, so check it compiles.
    #[cfg(target_os = "macos")]
    #[test]
    fn signing_requirement_is_valid_syntax() {
        for team in [None, Some("ABCDE12345")] {
            run(Command::new("csreq")
                .arg(format!("-r={}", signing_requirement(team)))
                .arg("-t"))
            .unwrap();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn verify_signature_rejects_unsigned_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("GitMap.app");
        make_app(&app, "unsigned");
        assert!(verify_signature(&app, &signing_requirement(None)).is_err());
    }
}
