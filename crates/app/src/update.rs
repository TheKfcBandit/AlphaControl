//! The built-in updater.
//!
//! It asks GitHub for the project's latest release, and when that is newer
//! it can fetch and apply it. What "apply" means depends on how this copy
//! is being run:
//!
//! * **Installed** (put there by the installer): download the new installer,
//!   check it, run it quietly and quit. The installer starts the app again.
//! * **Portable** (unzipped somewhere): download the new portable zip, check
//!   it, swap the executables in place and start the new one.
//!
//! Nothing is downloaded until the user asks for the update. Downloads are
//! only accepted from this project's own releases, and every file is checked
//! against the release's SHA256SUMS.txt before it is used.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const REPOSITORY: &str = "TheKfcBandit/AlphaControl";
/// The installer leaves this file beside the executable. Without it, the
/// copy is portable.
pub const INSTALLED_MARKER: &str = "AlphaControl.installed";
pub const CHECKSUMS: &str = "SHA256SUMS.txt";

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Set by the build workflows: "release", or "nightly <commit>".
const BUILD: Option<&str> = option_env!("ALPHACONTROL_BUILD");

/// How this copy got onto the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Installed,
    Portable,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Installed => "Installed",
            Mode::Portable => "Portable",
        }
    }
}

pub fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent().map(Path::to_path_buf)
}

pub fn mode_of(dir: &Path) -> Mode {
    if dir.join(INSTALLED_MARKER).exists() {
        Mode::Installed
    } else {
        Mode::Portable
    }
}

pub fn mode() -> Mode {
    exe_dir().map(|d| mode_of(&d)).unwrap_or(Mode::Portable)
}

pub fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}

/// True for a build that is not a tagged release.
pub fn is_nightly() -> bool {
    BUILD.is_some_and(|b| b.starts_with("nightly"))
}

/// "0.1.0", or "0.1.0 (nightly 391ec31)".
pub fn version_text() -> String {
    match BUILD {
        Some(build) if build != "release" => format!("{VERSION} ({build})"),
        _ => VERSION.to_string(),
    }
}

/// Numeric parts of "v1.2.3" or "1.2.3". A pre-release suffix is ignored,
/// and such releases are never offered anyway.
pub fn parse_version(text: &str) -> Option<[u32; 3]> {
    let text = text.trim().trim_start_matches('v');
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut out = [0u32; 3];
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Whether `latest` should be offered to a copy at `current`. A nightly
/// build of 0.2.0 was made before 0.2.0 was released, so the release of the
/// same number counts as newer for it.
pub fn is_newer(latest: &str, current: &str, current_is_nightly: bool) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c || (current_is_nightly && l == c),
        _ => false,
    }
}

/// Whether this build can replace itself. Elsewhere the update banner links
/// to the release page instead.
pub const SELF_UPDATE: bool = cfg!(windows);

/// "Windows", "Linux" or "macOS".
pub fn os_label() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

/// The Windows release file this copy updates from.
pub fn asset_name(version: &str, mode: Mode, arch: &str) -> String {
    let version = version.trim_start_matches('v');
    match mode {
        Mode::Installed => format!("AlphaControl-{version}-windows-{arch}-setup.exe"),
        Mode::Portable => format!("AlphaControl-{version}-windows-{arch}-portable.zip"),
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug, Deserialize)]
struct ReleaseJson {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// A release that is newer than this copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
    pub version: String,
    pub page: String,
    /// Download address of the file for this copy, when the release has one.
    pub download: Option<String>,
    pub checksums: Option<String>,
    pub file_name: String,
}

fn trusted(url: &str) -> bool {
    url.starts_with(&format!(
        "https://github.com/{REPOSITORY}/releases/download/"
    ))
}

/// Read GitHub's "latest release" answer. None when there is nothing newer.
pub fn read_release(
    json: &str,
    current: &str,
    nightly: bool,
    mode: Mode,
    arch: &str,
) -> Result<Option<Available>, String> {
    let release: ReleaseJson = serde_json::from_str(json)
        .map_err(|e| format!("Update check failed: invalid response ({e})"))?;
    if release.draft || release.prerelease || !is_newer(&release.tag_name, current, nightly) {
        return Ok(None);
    }
    let file_name = asset_name(&release.tag_name, mode, arch);
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name && trusted(&a.browser_download_url))
            .map(|a| a.browser_download_url.clone())
    };
    Ok(Some(Available {
        version: release.tag_name.trim_start_matches('v').to_string(),
        page: release.html_url.clone(),
        download: find(&file_name),
        checksums: find(CHECKSUMS),
        file_name,
    }))
}

/// Find `file_name` in a SHA256SUMS listing ("<hex>  <name>" per line).
pub fn expected_hash(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file_name && hash.len() == 64)
            .then(|| hash.to_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(format!("AlphaControl/{VERSION}"))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into()
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut response = agent()
        .get(url)
        .header(
            "Accept",
            "application/vnd.github+json, application/octet-stream",
        )
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => "not found".to_string(),
            other => other.to_string(),
        })?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

/// Ask GitHub whether there is a newer release.
pub fn check() -> Result<Option<Available>, String> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let json = match get(&url, 2 << 20) {
        Ok(json) => json,
        // No release has been published yet.
        Err(e) if e == "not found" => return Ok(None),
        Err(e) => return Err(format!("Update check failed: {e}")),
    };
    read_release(
        &String::from_utf8_lossy(&json),
        VERSION,
        is_nightly(),
        mode(),
        arch(),
    )
}

/// Download the release file and check it against the published checksum.
fn download(update: &Available) -> Result<Vec<u8>, String> {
    let (Some(url), Some(sums_url)) = (&update.download, &update.checksums) else {
        return Err(format!(
            "Release {} does not include {}. Download it from the release page.",
            update.version, update.file_name
        ));
    };
    let sums = get(sums_url, 1 << 20).map_err(|e| format!("Download failed: {e}"))?;
    let expected = expected_hash(&String::from_utf8_lossy(&sums), &update.file_name)
        .ok_or("The release checksum list does not include the download.")?;
    let data = get(url, 200 << 20).map_err(|e| format!("Download failed: {e}"))?;
    if sha256_hex(&data) != expected {
        return Err("Checksum mismatch. The download was discarded.".into());
    }
    Ok(data)
}

/// Leftovers of an earlier portable update.
pub fn clean_up(dir: &Path) {
    for name in PORTABLE_FILES {
        let _ = fs::remove_file(dir.join(format!("{name}.old")));
        let _ = fs::remove_file(dir.join(format!("{name}.new")));
    }
}

const PORTABLE_FILES: [&str; 2] = ["AlphaControl.exe", "alphactl.exe"];

/// Swap the executables in `dir` for the ones in the portable zip. A running
/// executable cannot be overwritten on Windows but it can be renamed, so the
/// old ones are moved aside and removed on the next start.
pub fn apply_portable(zip_bytes: &[u8], dir: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("The update could not be unpacked: {e}"))?;
    let mut fresh = Vec::new();
    for name in PORTABLE_FILES {
        let mut data = Vec::new();
        match archive.by_name(name) {
            Ok(mut file) => {
                file.read_to_end(&mut data)
                    .map_err(|e| format!("The update could not be unpacked: {e}"))?;
            }
            Err(_) if name != PORTABLE_FILES[0] => continue,
            Err(e) => return Err(format!("The update has no {name}: {e}")),
        }
        let staged = dir.join(format!("{name}.new"));
        fs::write(&staged, data).map_err(|e| format!("Cannot write to {}: {e}", dir.display()))?;
        fresh.push(name);
    }
    for name in fresh {
        let live = dir.join(name);
        let old = dir.join(format!("{name}.old"));
        let _ = fs::remove_file(&old);
        if live.exists() {
            fs::rename(&live, &old).map_err(|e| format!("Cannot replace {name}: {e}"))?;
        }
        if let Err(e) = fs::rename(dir.join(format!("{name}.new")), &live) {
            // Put the old one back so the folder still works.
            let _ = fs::rename(&old, &live);
            return Err(format!("Cannot replace {name}: {e}"));
        }
    }
    Ok(())
}

/// Download and apply. On success the new version has been started (or the
/// installer is running) and this process should exit.
pub fn install(update: &Available) -> Result<(), String> {
    if !SELF_UPDATE {
        return Err(format!(
            "Automatic updates are available on Windows only. Download from {}",
            update.page
        ));
    }
    let dir = exe_dir().ok_or("Cannot determine the application folder.")?;
    let data = download(update)?;
    match mode_of(&dir) {
        Mode::Portable => {
            apply_portable(&data, &dir)?;
            std::process::Command::new(dir.join(PORTABLE_FILES[0]))
                .spawn()
                .map_err(|e| format!("Updated, but the new version did not start: {e}"))?;
        }
        Mode::Installed => {
            let setup = std::env::temp_dir().join(&update.file_name);
            fs::write(&setup, data).map_err(|e| format!("Cannot save the installer: {e}"))?;
            // Quiet, but with a progress window; it restarts the app itself.
            std::process::Command::new(&setup)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"])
                .spawn()
                .map_err(|e| format!("The installer did not start: {e}"))?;
        }
    }
    Ok(())
}

/// What the window shows about updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Available),
    Installing(Available),
    /// The new version is taking over; the window should close.
    Restart,
    Failed(String),
}

/// Runs checks and installs off the UI thread.
#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Idle)),
            wake: Arc::new(wake),
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
        (self.wake)();
    }

    fn busy(&self) -> bool {
        matches!(self.state(), State::Checking | State::Installing(_))
    }

    /// `quiet` keeps a failed background check out of the user's way.
    pub fn check(&self, quiet: bool) {
        if self.busy() {
            return;
        }
        self.set(State::Checking);
        let this = self.clone();
        std::thread::spawn(move || {
            this.set(match check() {
                Ok(Some(update)) => State::Available(update),
                Ok(None) if quiet => State::Idle,
                Ok(None) => State::UpToDate,
                Err(e) if quiet => {
                    log::info!("{e}");
                    State::Idle
                }
                Err(e) => State::Failed(e),
            });
        });
    }

    pub fn install(&self, update: Available) {
        if self.busy() {
            return;
        }
        self.set(State::Installing(update.clone()));
        let this = self.clone();
        std::thread::spawn(move || {
            this.set(match install(&update) {
                Ok(()) => State::Restart,
                Err(e) => State::Failed(e),
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("alphacontrol-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(parse_version("v1.2.3"), Some([1, 2, 3]));
        assert_eq!(parse_version("0.10.0-beta.1"), Some([0, 10, 0]));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("nightly"), None);
        assert!(is_newer("v0.10.0", "0.9.9", false));
        assert!(!is_newer("v0.2.0", "0.2.0", false));
        assert!(!is_newer("v0.1.9", "0.2.0", false));
    }

    #[test]
    fn a_nightly_build_moves_to_the_release_of_the_same_number() {
        assert!(is_newer("v0.2.0", "0.2.0", true));
        assert!(!is_newer("v0.1.0", "0.2.0", true));
    }

    #[test]
    fn the_marker_file_tells_installed_from_portable() {
        let dir = temp_dir("mode");
        assert_eq!(mode_of(&dir), Mode::Portable);
        fs::write(dir.join(INSTALLED_MARKER), "installed").unwrap();
        assert_eq!(mode_of(&dir), Mode::Installed);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn each_kind_of_copy_asks_for_its_own_file() {
        assert_eq!(
            asset_name("v0.2.0", Mode::Installed, "arm64"),
            "AlphaControl-0.2.0-windows-arm64-setup.exe"
        );
        assert_eq!(
            asset_name("0.2.0", Mode::Portable, "x64"),
            "AlphaControl-0.2.0-windows-x64-portable.zip"
        );
    }

    fn release(tag: &str, extra: &str) -> String {
        let base = format!("https://github.com/{REPOSITORY}/releases/download/{tag}");
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/{REPOSITORY}/releases/tag/{tag}"{extra},
            "assets":[
              {{"name":"AlphaControl-0.2.0-windows-x64-portable.zip","browser_download_url":"{base}/AlphaControl-0.2.0-windows-x64-portable.zip"}},
              {{"name":"AlphaControl-0.2.0-windows-x64-setup.exe","browser_download_url":"https://example.com/evil.exe"}},
              {{"name":"SHA256SUMS.txt","browser_download_url":"{base}/SHA256SUMS.txt"}}
            ]}}"#
        )
    }

    #[test]
    fn a_newer_release_is_offered_with_the_right_download() {
        let found = read_release(
            &release("v0.2.0", ""),
            "0.1.0",
            false,
            Mode::Portable,
            "x64",
        )
        .unwrap()
        .unwrap();
        assert_eq!(found.version, "0.2.0");
        assert!(found.download.unwrap().ends_with("x64-portable.zip"));
        assert!(found.checksums.is_some());
    }

    #[test]
    fn downloads_from_anywhere_else_are_not_accepted() {
        let found = read_release(
            &release("v0.2.0", ""),
            "0.1.0",
            false,
            Mode::Installed,
            "x64",
        )
        .unwrap()
        .unwrap();
        assert_eq!(found.download, None, "the setup asset points off-site");
        let missing = read_release(
            &release("v0.2.0", ""),
            "0.1.0",
            false,
            Mode::Portable,
            "arm64",
        )
        .unwrap()
        .unwrap();
        assert_eq!(missing.download, None);
    }

    #[test]
    fn old_draft_and_pre_releases_are_not_offered() {
        let none = |json: &str, current: &str| {
            read_release(json, current, false, Mode::Portable, "x64").unwrap()
        };
        assert_eq!(none(&release("v0.2.0", ""), "0.2.0"), None);
        assert_eq!(none(&release("v0.2.0", r#","draft":true"#), "0.1.0"), None);
        assert_eq!(
            none(&release("v0.2.0", r#","prerelease":true"#), "0.1.0"),
            None
        );
        assert!(read_release("not json", "0.1.0", false, Mode::Portable, "x64").is_err());
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let hash = sha256_hex(b"hello");
        assert_eq!(
            hash,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        let sums = format!(
            "{}  other.zip\n{}  *wanted.zip\n",
            "0".repeat(64),
            hash.to_uppercase()
        );
        assert_eq!(expected_hash(&sums, "wanted.zip"), Some(hash));
        assert_eq!(expected_hash(&sums, "missing.zip"), None);
    }

    /// Talks to GitHub: `cargo test -p alphacontrol -- --ignored live`.
    #[test]
    #[ignore]
    fn live_check_reaches_github() {
        let found = check().unwrap();
        println!("latest release newer than {VERSION}: {found:?}");
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_portable_update_swaps_the_executables_and_keeps_the_settings() {
        let dir = temp_dir("swap");
        fs::write(dir.join("AlphaControl.exe"), b"old app").unwrap();
        fs::write(dir.join("alphactl.exe"), b"old cli").unwrap();
        fs::write(dir.join("AlphaControl.json"), b"{}").unwrap();

        let update = zip_of(&[
            ("AlphaControl.exe", b"new app"),
            ("alphactl.exe", b"new cli"),
        ]);
        apply_portable(&update, &dir).unwrap();

        assert_eq!(fs::read(dir.join("AlphaControl.exe")).unwrap(), b"new app");
        assert_eq!(fs::read(dir.join("alphactl.exe")).unwrap(), b"new cli");
        assert_eq!(
            fs::read(dir.join("AlphaControl.exe.old")).unwrap(),
            b"old app"
        );
        assert_eq!(fs::read(dir.join("AlphaControl.json")).unwrap(), b"{}");

        clean_up(&dir);
        let mut left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["AlphaControl.exe", "AlphaControl.json", "alphactl.exe"]
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_update_leaves_the_folder_alone() {
        let dir = temp_dir("broken");
        fs::write(dir.join("AlphaControl.exe"), b"old app").unwrap();
        assert!(apply_portable(b"not a zip", &dir).is_err());
        assert!(apply_portable(&zip_of(&[("readme.txt", b"hi")]), &dir).is_err());
        assert_eq!(fs::read(dir.join("AlphaControl.exe")).unwrap(), b"old app");
        let _ = fs::remove_dir_all(dir);
    }
}
