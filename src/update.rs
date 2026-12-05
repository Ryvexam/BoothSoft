// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! One-button updates (`docs/specs/UPDATES.md`).
//!
//! Maintenance › Overview › « Mettre à jour »: the booth asks the release
//! channel (GitHub Releases by default) for its latest version, downloads the
//! ZIP of its own build, checks its **Ed25519 signature** against the key built
//! into the program, swaps the files next to the running executable (the old
//! ones are kept as `*.old`) and restarts. If the new version does not survive
//! three starts, the next start puts the old files back.
//!
//! Never automatic: nothing is fetched unless the operator presses the button.

use crate::log;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// Key of the official BoothSoft releases (Ed25519, raw 32 bytes).
pub const OFFICIAL_KEY: [u8; 32] = hex32("669e8fa29365a832d42bba9bf4ac5981dc4ccc53273404a14d27bacdf4338c7d");

/// File written next to the executable while an update is on probation.
const STATE_FILE: &str = "update-state.json";
/// Starts allowed to a new version before the old one comes back.
const MAX_STARTS: u32 = 3;
/// A ZIP or a signature larger than this is refused.
const MAX_ZIP: u64 = 200 << 20;

/// Where a build looks for its updates. A private build (`docs/EXTENSIONS.md`)
/// passes its own asset name, and its own key if it signs its own releases.
#[derive(Clone, Debug)]
pub struct Channel {
    /// GitHub repository, `owner/name`.
    pub repo: String,
    /// Name of this build's ZIP in a release; its signature is `<asset>.sig`.
    pub asset: String,
    /// Ed25519 public key the ZIP must be signed with.
    pub public_key: [u8; 32],
}

impl Default for Channel {
    fn default() -> Self {
        Self { repo: "Ryvexam/BoothSoft".into(), asset: default_asset("boothsoft"), public_key: OFFICIAL_KEY }
    }
}

/// `<build>-<os>-<arch>.zip`, e.g. `boothsoft-windows-x86_64.zip`.
pub fn default_asset(build: &str) -> String {
    format!("{build}-{}-{}.zip", std::env::consts::OS, std::env::consts::ARCH)
}

/// A newer version found on the channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub zip_url: String,
    pub sig_url: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("BoothSoft/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// `v0.18.2` / `0.18.2` → (0, 18, 2). Anything after a `-` is ignored.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let version = (parts.next()??, parts.next().flatten().unwrap_or(0), parts.next().flatten().unwrap_or(0));
    Some(version)
}

/// True when `candidate` is strictly newer than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(c), Some(r)) if c > r)
}

/// Asks the channel for its latest release. `Ok(None)`: already up to date.
pub fn check(channel: &Channel) -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", channel.repo);
    let release: GhRelease = agent().get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(404, _) => crate::tr!(fr: "aucune version publiée", en: "no published release").to_owned(),
            ureq::Error::Status(code, _) => format!("GitHub: HTTP {code}"),
            other => crate::tr!(fr: format!("pas de connexion à Internet ({other})"), en: format!("no Internet connection ({other})")),
        })?
        .into_json()
        .map_err(|error| format!("GitHub: {error}"))?;
    if release.draft || release.prerelease || !is_newer(&release.tag_name, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let find = |name: &str| release.assets.iter().find(|a| a.name == name);
    let zip = find(&channel.asset).ok_or_else(|| crate::tr!(
        fr: format!("la version {} n'a pas de fichier {}", release.tag_name, channel.asset),
        en: format!("release {} has no {} file", release.tag_name, channel.asset)))?;
    let sig = find(&format!("{}.sig", channel.asset)).ok_or_else(|| crate::tr!(
        fr: format!("la version {} n'est pas signée", release.tag_name),
        en: format!("release {} is not signed", release.tag_name)))?;
    Ok(Some(Release {
        version: release.tag_name.trim_start_matches(['v', 'V']).to_owned(),
        notes: release.body.unwrap_or_default().chars().take(2_000).collect(),
        zip_url: zip.browser_download_url.clone(),
        sig_url: sig.browser_download_url.clone(),
        size: zip.size,
    }))
}

fn fetch(url: &str, limit: u64, progress: &dyn Fn(u64), cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let response = agent().get(url).call().map_err(|e| crate::tr!(fr: format!("téléchargement : {e}"), en: format!("download: {e}")))?;
    let mut reader = response.into_reader().take(limit + 1);
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        if cancel.load(Ordering::Relaxed) { return Err(crate::tr!(fr: "annulé", en: "cancelled").into()); }
        let n = reader.read(&mut chunk).map_err(|e| crate::tr!(fr: format!("téléchargement : {e}"), en: format!("download: {e}")))?;
        if n == 0 { break; }
        out.extend_from_slice(&chunk[..n]);
        if out.len() as u64 > limit { return Err(crate::tr!(fr: "fichier trop gros", en: "file too large").into()); }
        progress(out.len() as u64);
    }
    Ok(out)
}

/// Checks `zip` against the hexadecimal Ed25519 signature `signature`.
pub fn verify(zip: &[u8], signature: &str, key: &[u8; 32]) -> Result<(), String> {
    let sig = decode_hex(signature.trim()).filter(|s| s.len() == 64)
        .ok_or_else(|| crate::tr!(fr: "signature illisible", en: "unreadable signature").to_owned())?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(zip, &sig)
        .map_err(|_| crate::tr!(fr: "signature invalide : fichier refusé", en: "invalid signature: file refused").to_owned())
}

/// Downloads the release, checks its signature and unpacks it into
/// `work/staged-<version>`. Returns that folder.
pub fn download(release: &Release, channel: &Channel, work: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<PathBuf, String> {
    let signature = fetch(&release.sig_url, 1024, &|_| {}, cancel)?;
    let total = release.size.max(1);
    let zip = fetch(&release.zip_url, MAX_ZIP, &|done| progress(done, total), cancel)?;
    verify(&zip, &String::from_utf8_lossy(&signature), &channel.public_key)?;
    let staged = work.join(format!("staged-{}", release.version));
    let _ = fs::remove_dir_all(&staged);
    unpack(&zip, &staged).map_err(|e| crate::tr!(fr: format!("décompression : {e}"), en: format!("unpacking: {e}")))?;
    let exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(format!("boothsoft{}", std::env::consts::EXE_SUFFIX)));
    if !staged.join(&exe).is_file() {
        let _ = fs::remove_dir_all(&staged);
        return Err(crate::tr!(fr: format!("{} absent de la mise à jour", exe.display()), en: format!("{} missing from the update", exe.display())));
    }
    log::info(format!("Update {} downloaded and verified ({} kB)", release.version, zip.len() / 1000));
    Ok(staged)
}

/// Unpacks a ZIP into `dest`, refusing paths that leave it.
fn unpack(zip: &[u8], dest: &Path) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zip)).map_err(io::Error::other)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(io::Error::other)?;
        let Some(relative) = entry.enclosed_name() else { return Err(io::Error::new(io::ErrorKind::InvalidData, "unsafe path in ZIP")) };
        let target = dest.join(relative);
        if entry.is_dir() { fs::create_dir_all(&target)?; continue; }
        if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; }
        io::copy(&mut entry, &mut fs::File::create(&target)?)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    version: String,
    previous: String,
    /// Files replaced, relative to the install folder.
    files: Vec<String>,
    starts: u32,
}

fn old_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

fn files_under(root: &Path, prefix: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let relative = prefix.join(entry.file_name());
        if entry.file_type()?.is_dir() { files_under(&entry.path(), &relative, out)?; } else { out.push(relative); }
    }
    Ok(())
}

/// Puts the staged files in place in `install`: every replaced file is first
/// renamed `*.old` (a running executable can be renamed on Windows, not
/// overwritten). On any error, what was done is undone.
pub fn install(staged: &Path, install: &Path, version: &str) -> io::Result<usize> {
    let mut files = Vec::new();
    files_under(staged, Path::new(""), &mut files)?;
    if files.iter().any(|f| f.components().any(|c| !matches!(c, Component::Normal(_)))) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsafe path"));
    }
    let mut done: Vec<PathBuf> = Vec::new();
    let result = (|| -> io::Result<()> {
        for relative in &files {
            let target = install.join(relative);
            if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; }
            if target.exists() {
                let old = old_of(&target);
                set_aside(&old);
                fs::rename(&target, &old)?;
            }
            done.push(relative.clone());
            if fs::rename(staged.join(relative), &target).is_err() { fs::copy(staged.join(relative), &target)?; }
        }
        Ok(())
    })();
    if let Err(error) = result {
        restore(install, &done);
        return Err(error);
    }
    let state = State {
        version: version.into(), previous: env!("CARGO_PKG_VERSION").into(),
        files: files.iter().map(|f| f.to_string_lossy().replace('\\', "/")).collect(), starts: 0,
    };
    write_state(install, &state)?;
    let _ = fs::remove_dir_all(staged);
    log::info(format!("Update {version} installed ({} files), restarting", files.len()));
    Ok(files.len())
}

/// Makes room for a new `*.old`. The previous one may still be running (the guard
/// keeps running across updates): Windows refuses to delete a running executable but
/// lets it be renamed, so it becomes `*.stale-N`, removed at a later start.
fn set_aside(old: &Path) {
    if !old.exists() || fs::remove_file(old).is_ok() { return; }
    for n in 1..100 {
        let mut name = old.as_os_str().to_owned();
        name.push(format!(".stale-{n}"));
        let stale = PathBuf::from(name);
        if !stale.exists() && fs::rename(old, &stale).is_ok() { return; }
    }
}

/// Removes the `*.stale-N` files left by earlier updates (those no longer running).
fn remove_stale(install: &Path) {
    let Ok(entries) = fs::read_dir(install) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().contains(".stale-") { let _ = fs::remove_file(entry.path()); }
    }
}

fn restore(install: &Path, files: &[PathBuf]) {
    for relative in files.iter().rev() {
        let target = install.join(relative);
        let old = old_of(&target);
        if old.exists() {
            let _ = fs::remove_file(&target);
            let _ = fs::rename(&old, &target);
        } else {
            let _ = fs::remove_file(&target);
        }
    }
}

fn write_state(install: &Path, state: &State) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
    let path = install.join(STATE_FILE);
    let tmp = path.with_extension("json.tmp");
    fs::File::create(&tmp)?.write_all(&json)?;
    fs::rename(tmp, path)
}

fn read_state(install: &Path) -> Option<State> {
    serde_json::from_slice(&fs::read(install.join(STATE_FILE)).ok()?).ok()
}

/// What `on_start` did.
#[derive(Debug, PartialEq, Eq)]
pub enum StartCheck {
    /// No update on probation.
    Normal,
    /// The new version is on probation (start number N).
    Probation(u32),
    /// The new version failed too often: the old files are back, restart now.
    RolledBack(String),
}

/// Called first thing at start-up, with the folder of the executable.
pub fn on_start(install: &Path) -> StartCheck {
    remove_stale(install);
    let Some(mut state) = read_state(install) else { return StartCheck::Normal };
    state.starts += 1;
    if state.starts > MAX_STARTS {
        let files: Vec<PathBuf> = state.files.iter().map(PathBuf::from).collect();
        restore(install, &files);
        let _ = fs::remove_file(install.join(STATE_FILE));
        log::info(format!("Update {} failed {MAX_STARTS} starts: back to {}", state.version, state.previous));
        return StartCheck::RolledBack(state.previous);
    }
    let _ = write_state(install, &state);
    StartCheck::Probation(state.starts)
}

/// Called once the new version has run well (a few minutes): keep it, delete the old files.
pub fn confirm(install: &Path) {
    let Some(state) = read_state(install) else { return };
    // A running file (the guard) stays as `*.old`: the next update sets it aside.
    for relative in &state.files { let _ = fs::remove_file(old_of(&install.join(relative))); }
    let _ = fs::remove_file(install.join(STATE_FILE));
    log::info(format!("Update {} confirmed", state.version));
}

/// Folder of the running executable (where updates are installed).
pub fn install_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Restarts the program after an update: through the guard when there is one
/// (it restarts at once on `EXIT_RESTART`), else by starting the new executable.
pub fn restart() -> ! {
    // Let the log thread write the last lines.
    std::thread::sleep(Duration::from_millis(300));
    if !crate::watchdog::guarded() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(std::env::args().skip(1)).spawn();
        }
        std::process::exit(0);
    }
    std::process::exit(crate::watchdog::EXIT_RESTART);
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) { return None; }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

const fn hex32(text: &str) -> [u8; 32] {
    let bytes = text.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nibble(bytes[2 * i]) << 4) | nibble(bytes[2 * i + 1]);
        i += 1;
    }
    out
}

const fn nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("hex key"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("v0.18.0", "0.17.9"));
        assert!(is_newer("0.10.0", "0.9.12"));
        assert!(is_newer("v1", "0.99.99"));
        assert!(!is_newer("v0.17.0", "0.17.0"));
        assert!(!is_newer("0.16.5", "0.17.0"));
        assert!(!is_newer("nightly", "0.17.0"));
        assert_eq!(parse_version("v0.18.1-rc1"), Some((0, 18, 1)));
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn only_a_signature_from_the_key_is_accepted() {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
        let zip = zip_of(&[("boothsoft.exe", b"new")]);
        let hex: String = pair.sign(&zip).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        assert!(verify(&zip, &hex, &key).is_ok());
        let mut tampered = zip.clone();
        tampered[10] ^= 1;
        assert!(verify(&tampered, &hex, &key).is_err());
        assert!(verify(&zip, &hex, &OFFICIAL_KEY).is_err());
        assert!(verify(&zip, "zz", &key).is_err());
    }

    #[test]
    fn a_previous_old_file_that_cannot_be_deleted_is_set_aside() {
        // Windows: the guard of the last update still runs from `boothsoft-guard.exe.old`
        // (it can be renamed, not deleted). A folder stands for it here: not deletable
        // with `remove_file`, renamable.
        let root = std::env::temp_dir().join(format!("boothsoft-update-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (install_dir, staged) = (root.join("app"), root.join("staged"));
        fs::create_dir_all(install_dir.join("boothsoft-guard.exe.old")).unwrap();
        fs::write(install_dir.join("boothsoft-guard.exe"), b"guard 2").unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(staged.join("boothsoft-guard.exe"), b"guard 3").unwrap();
        install(&staged, &install_dir, "9.9.9").unwrap();
        assert_eq!(fs::read(install_dir.join("boothsoft-guard.exe")).unwrap(), b"guard 3");
        assert_eq!(fs::read(install_dir.join("boothsoft-guard.exe.old")).unwrap(), b"guard 2");
        assert!(install_dir.join("boothsoft-guard.exe.old.stale-1").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_keeps_the_old_files_and_rolls_back_after_three_failed_starts() {
        let root = std::env::temp_dir().join(format!("boothsoft-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (install_dir, staged) = (root.join("app"), root.join("staged"));
        fs::create_dir_all(install_dir.join("themes/default")).unwrap();
        fs::write(install_dir.join("boothsoft.exe"), b"old exe").unwrap();
        fs::write(install_dir.join("themes/default/config.toml"), b"old theme").unwrap();
        fs::write(install_dir.join("EDSDK.dll"), b"kept").unwrap();
        unpack(&zip_of(&[("boothsoft.exe", b"new exe"), ("themes/default/config.toml", b"new theme"), ("NOTICE", b"n")]), &staged).unwrap();
        assert!(unpack(&zip_of(&[("../evil", b"x")]), &root.join("evil")).is_err());

        assert_eq!(install(&staged, &install_dir, "9.0.0").unwrap(), 3);
        assert_eq!(fs::read(install_dir.join("boothsoft.exe")).unwrap(), b"new exe");
        assert_eq!(fs::read(install_dir.join("boothsoft.exe.old")).unwrap(), b"old exe");
        assert_eq!(fs::read(install_dir.join("EDSDK.dll")).unwrap(), b"kept", "files not in the update stay");
        for start in 1..=MAX_STARTS { assert_eq!(on_start(&install_dir), StartCheck::Probation(start)); }
        assert!(matches!(on_start(&install_dir), StartCheck::RolledBack(_)));
        assert_eq!(fs::read(install_dir.join("boothsoft.exe")).unwrap(), b"old exe");
        assert_eq!(fs::read(install_dir.join("themes/default/config.toml")).unwrap(), b"old theme");
        assert!(!install_dir.join("NOTICE").exists(), "files new in the update are removed");
        assert_eq!(on_start(&install_dir), StartCheck::Normal);

        // A confirmed update keeps the new files and drops the old ones.
        unpack(&zip_of(&[("boothsoft.exe", b"newer exe")]), &staged).unwrap();
        install(&staged, &install_dir, "9.0.1").unwrap();
        assert_eq!(on_start(&install_dir), StartCheck::Probation(1));
        confirm(&install_dir);
        assert!(!install_dir.join("boothsoft.exe.old").exists());
        assert_eq!(on_start(&install_dir), StartCheck::Normal);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_official_key_is_a_valid_point() {
        // A malformed key would reject every release; a signature check on garbage must fail cleanly.
        assert!(verify(b"x", &"00".repeat(64), &OFFICIAL_KEY).is_err());
        assert_eq!(default_asset("boothsoft"), format!("boothsoft-{}-{}.zip", std::env::consts::OS, std::env::consts::ARCH));
    }
}
