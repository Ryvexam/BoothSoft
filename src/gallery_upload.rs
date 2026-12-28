// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Sends an event's photos to the operator's own website, which publishes a private
//! gallery (`docs/specs/GALLERY_UPLOAD.md`).
//!
//! With the orders of the operator's online shop (`shop_orders`) and signed updates, the only
//! network exit of BoothSoft: off until an address and a key are set, started
//! by hand in maintenance, never during an event. Everything here runs on a worker
//! thread (blocking HTTP, file reading, hashing), never on the interface thread.
//!
//! Trust: a booth key (`bsk_…`, created on the website) plus the website owner's current
//! two-factor code, typed on the booth for each sending. Each piece then carries the
//! sending's own token.

use serde::{de::DeserializeOwned, Deserialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// File of the data folder holding the booth key (never shown again once saved).
pub const KEY_FILE: &str = "upload-key";
const KEY_PREFIX: &str = "bsk_";
/// Attempts per piece before the sending stops (network cuts are common on venue Wi-Fi).
const PIECE_ATTEMPTS: u32 = 6;
/// The website publishes the gallery in the background: how long to wait for it.
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Website address and booth key, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    base: String,
    key: String,
}

impl Server {
    pub fn new(address: &str, key: &str) -> Result<Self, String> {
        Ok(Self { base: normalize_address(address)?, key: valid_key(key)?.to_string() })
    }
    fn url(&self, path: &str) -> String { format!("{}{path}", self.base) }
    fn bearer(&self) -> String { format!("Bearer {}", self.key) }
}

/// `https://site.example/` → `https://site.example`. Plain HTTP only for this computer
/// (tests against a local copy of the website).
pub fn normalize_address(raw: &str) -> Result<String, String> {
    let address = raw.trim().trim_end_matches('/').to_string();
    let local = ["http://localhost", "http://127.0.0.1"].iter().any(|p| address == *p || address.starts_with(&format!("{p}:")) || address.starts_with(&format!("{p}/")));
    let host = address.strip_prefix("https://").unwrap_or("");
    // No user part (`http://localhost:1@other.site` would send the key in clear to
    // other.site), no query, no fragment.
    if address.len() > 200 || address.chars().any(|c| c.is_whitespace() || matches!(c, '?' | '#' | '@' | '\\')) || (!local && (host.is_empty() || !host.contains('.'))) {
        return Err(crate::tr!(fr: "Adresse du site invalide : elle commence par https://", en: "Invalid website address: it starts with https://").into());
    }
    Ok(address)
}

pub fn valid_key(raw: &str) -> Result<&str, String> {
    let key = raw.trim();
    if key.starts_with(KEY_PREFIX) && (20..=200).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        Ok(key)
    } else {
        Err(crate::tr!(fr: "Clé invalide : elle commence par bsk_ (copiez-la depuis le site)", en: "Invalid key: it starts with bsk_ (copy it from the website)").into())
    }
}

/// `bsk_…a1b2`: enough to recognise the key, not to use it.
pub fn mask(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{KEY_PREFIX}…{tail}")
}

pub fn load_key(root: &Path) -> Option<String> {
    let bytes = crate::durable_file::read_limited(&root.join(KEY_FILE), 512).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    valid_key(&text).ok().map(str::to_string)
}

pub fn save_key(root: &Path, key: &str) -> io::Result<()> {
    let key = valid_key(key).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let path = root.join(KEY_FILE);
    crate::durable_file::replace(&path, key.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn forget_key(root: &Path) -> io::Result<()> {
    match fs::remove_file(root.join(KEY_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[derive(Debug, Deserialize)]
pub struct Ping {
    pub booth: String,
    #[serde(rename = "twoFactor")]
    pub two_factor: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Booking {
    pub reference: String,
    pub client: String,
    #[serde(rename = "startDate")]
    pub start_date: String,
    #[serde(rename = "endDate")]
    pub end_date: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Started {
    #[serde(rename = "uploadId")]
    pub upload_id: u64,
    #[serde(rename = "uploadToken")]
    pub upload_token: String,
    #[serde(rename = "chunkSize")]
    pub chunk_size: u64,
    pub chunks: u64,
    pub reservation: Booking,
}

#[derive(Debug, Deserialize)]
struct Status {
    status: String,
    url: Option<String>,
    photos: Option<u64>,
    videos: Option<u64>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: Option<String>,
}

/// The ZIP ready to send.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub zip: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// The gallery the website published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub url: String,
    pub photos: u64,
    pub videos: u64,
}

/// Why a request failed: `code` is the HTTP status (0 when the site was not reached).
#[derive(Debug, Clone)]
pub struct Failure {
    pub code: u16,
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.message) }
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        // A 32 MB piece on slow venue Wi-Fi.
        .timeout(Duration::from_secs(600))
        .user_agent(concat!("BoothSoft/", env!("CARGO_PKG_VERSION")))
        // Never follow a redirect: the upload token must only reach the address set
        // in maintenance (see `answer` for the message shown instead).
        .redirects(0)
        .build()
}

fn answer<T: DeserializeOwned>(result: Result<ureq::Response, ureq::Error>) -> Result<T, Failure> {
    match result {
        Ok(response) if (300..400).contains(&response.status()) => {
            let target = response.header("Location").unwrap_or("?").chars().take(120).collect::<String>();
            Err(Failure { code: response.status(), message: crate::tr!(
                fr: format!("Le site redirige vers {target} : réglez directement cette adresse."),
                en: format!("The website redirects to {target}: set that address instead.")) })
        }
        Ok(response) => response.into_json::<T>().map_err(|error| Failure {
            code: 200,
            message: crate::tr!(fr: format!("Réponse du site illisible : {error}"), en: format!("Unreadable answer from the website: {error}")),
        }),
        Err(ureq::Error::Status(code, response)) => {
            let message = response.into_json::<ErrorBody>().ok().and_then(|body| body.error).unwrap_or_else(|| match code {
                // Not the website's own answer (it always explains in JSON): a firewall in front of it.
                403 => crate::tr!(fr: "Refusé par le pare-feu devant le site (403) : autorisez /api/booth/ dans ses règles.", en: "Refused by the firewall in front of the website (403): allow /api/booth/ in its rules.").into(),
                _ => crate::tr!(fr: format!("Le site a répondu {code}."), en: format!("The website answered {code}.")),
            });
            Err(Failure { code, message })
        }
        Err(ureq::Error::Transport(error)) => Err(Failure {
            code: 0,
            message: crate::tr!(fr: format!("Site injoignable : {error}"), en: format!("Website unreachable: {error}")),
        }),
    }
}

/// Checks the address and the key.
pub fn ping(server: &Server) -> Result<Ping, Failure> {
    answer(agent().get(&server.url("/api/booth/ping")).set("Authorization", &server.bearer()).call())
}

/// A frame chosen on the website for the event.
#[derive(Debug, Clone, Deserialize)]
pub struct FrameLink {
    pub id: u64,
    /// Version of the website's frame files: a new one means the same frame was redone
    /// (for example its paper around the photo made transparent) and is downloaded again.
    #[serde(default)]
    pub version: u64,
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FrameLinks {
    pub landscape: Option<FrameLink>,
    pub portrait: Option<FrameLink>,
}

/// `GET /api/booth/frames`: the booth's current or next booking and its chosen frames.
#[derive(Debug, Clone, Deserialize)]
pub struct EventFrames {
    pub reservation: Booking,
    pub frames: FrameLinks,
}

/// Frames chosen on the website for one booking (`reference`), or for this booth's current
/// or next one (`docs/specs/EVENT_FRAMES.md` § 13).
pub fn event_frames(server: &Server, reference: Option<&str>) -> Result<EventFrames, Failure> {
    let mut request = agent().get(&server.url("/api/booth/frames")).set("Authorization", &server.bearer());
    if let Some(reference) = reference { request = request.query("reference", reference); }
    answer(request.call())
}

#[derive(Debug, Clone, Deserialize)]
struct SiteEventBody {
    reference: String,
    name: String,
    #[serde(rename = "startDate")]
    start_date: String,
    #[serde(rename = "endDate")]
    end_date: String,
    #[serde(default)]
    frames: FrameLinks,
    #[serde(default)]
    prints: Option<u32>,
    #[serde(default, rename = "videoGuestbook")]
    video_guestbook: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SiteEventsBody { events: Vec<SiteEventBody> }

/// « Synchroniser » : this booth's current and coming bookings on the website, with the
/// frames chosen for each.
pub fn site_events(server: &Server) -> Result<Vec<(crate::model::SiteEvent, FrameLinks)>, Failure> {
    let body: SiteEventsBody = answer(agent().get(&server.url("/api/booth/events")).set("Authorization", &server.bearer()).call())?;
    Ok(body.events.into_iter().map(|e| (crate::model::SiteEvent { reference: e.reference, name: e.name, start_date: e.start_date, end_date: e.end_date, prints: e.prints, guestbook: e.video_guestbook }, e.frames)).collect())
}

/// Largest frame PNG accepted (a 1800×1200 RGBA PNG is a few MB).
const FRAME_MAX_BYTES: u64 = 40 * 1024 * 1024;

/// Downloads one frame PNG. Only the website's own frame paths are followed: the key never
/// goes to another address than the one set in maintenance.
pub fn download_frame(server: &Server, link: &FrameLink) -> Result<Vec<u8>, Failure> {
    if !link.url.starts_with("/api/booth/frames/") || link.url.contains("..") || link.url.contains("//") {
        return Err(Failure { code: 0, message: crate::tr!(fr: "Lien de cadre refusé.", en: "Frame link refused.").into() });
    }
    match agent().get(&server.url(&link.url)).set("Authorization", &server.bearer()).call() {
        Ok(response) if response.status() == 200 => {
            let mut bytes = Vec::new();
            response.into_reader().take(FRAME_MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| Failure {
                code: 0, message: crate::tr!(fr: format!("Téléchargement coupé : {error}"), en: format!("Download cut: {error}")) })?;
            if bytes.len() as u64 > FRAME_MAX_BYTES || !bytes.starts_with(b"\x89PNG") {
                return Err(Failure { code: 200, message: crate::tr!(fr: "Le site n'a pas envoyé un PNG.", en: "The website did not send a PNG.").into() });
            }
            Ok(bytes)
        }
        other => answer::<serde_json::Value>(other).and_then(|_| Err(Failure { code: 0, message: crate::tr!(fr: "Réponse inattendue du site.", en: "Unexpected answer from the website.").into() })),
    }
}

/// Zips the event (`storage::export_event_zip`) into `work_dir`, then hashes it.
/// `progress(done, total)` counts files, then megabytes.
pub fn prepare(sessions: &Path, folder: &str, work_dir: &Path, progress: &dyn Fn(Phase, u64, u64)) -> io::Result<Prepared> {
    fs::create_dir_all(work_dir)?;
    // The ZIP is a full copy of the event: check there is room for it and the
    // booth's own safety margin, rather than filling the disk halfway through.
    let need = crate::disk::dir_size(&sessions.join(folder));
    if let Some(free) = crate::disk::free_bytes(work_dir) {
        if free < need.saturating_add(crate::disk::FULL) {
            return Err(io::Error::new(io::ErrorKind::StorageFull, crate::tr!(
                fr: format!("Pas assez de place sur le disque : il faut {} libres, il reste {}.", crate::disk::human(need + crate::disk::FULL), crate::disk::human(free)),
                en: format!("Not enough disk space: {} needed, {} free.", crate::disk::human(need + crate::disk::FULL), crate::disk::human(free)))));
        }
    }
    let zip = work_dir.join(format!("{folder}.zip"));
    crate::storage::export_event_zip(sessions, folder, &zip, crate::storage::ZipLayout::SideBySide, &|done, total| progress(Phase::Zip, done as u64, total as u64))?;
    let size = fs::metadata(&zip)?.len();
    // Read straight into one 1 MB buffer (a BufReader would copy twice).
    let mut file = fs::File::open(&zip)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 { break; }
        hasher.update(&buffer[..n]);
        read += n as u64;
        if read % (64 << 20) < n as u64 { progress(Phase::Hash, read >> 20, size >> 20); }
    }
    let sha256 = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(Prepared { zip, size, sha256 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase { Zip, Hash, Send, Publish }

/// Opens the sending with the owner's two-factor code; tells which booking it goes to.
pub fn start(server: &Server, prepared: &Prepared, code: &str) -> Result<Started, Failure> {
    let file_name = prepared.zip.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    answer(agent().post(&server.url("/api/booth/uploads")).set("Authorization", &server.bearer())
        .send_json(serde_json::json!({ "totp": code, "fileName": file_name, "size": prepared.size, "sha256": prepared.sha256 })))
}

/// Byte range of piece `index`.
pub fn piece_range(index: u64, chunk_size: u64, size: u64) -> (u64, u64) {
    let start = index * chunk_size;
    (start, (start + chunk_size).min(size))
}

/// Sends every piece (each retried after a network cut), asks the website to publish,
/// then waits for the gallery link. `cancel` stops between pieces.
pub fn send(server: &Server, prepared: &Prepared, started: &Started, progress: &dyn Fn(Phase, u64, u64), cancel: &AtomicBool) -> Result<Published, Failure> {
    let agent = agent();
    let stopped = || Failure { code: 0, message: crate::tr!(fr: "Envoi arrêté.", en: "Sending stopped.").into() };
    let io_failure = |error: io::Error| Failure { code: 0, message: crate::tr!(fr: format!("Lecture du ZIP impossible : {error}"), en: format!("Cannot read the ZIP: {error}")) };
    if started.chunk_size == 0 || started.chunks != prepared.size.div_ceil(started.chunk_size) {
        return Err(Failure { code: 0, message: crate::tr!(fr: "Découpage annoncé par le site incohérent.", en: "Inconsistent pieces announced by the website.").into() });
    }
    let base = server.url(&format!("/api/booth/uploads/{}", started.upload_id));
    let mut file = fs::File::open(&prepared.zip).map_err(io_failure)?;
    let mut buffer = Vec::new();
    let mut put_pieces = false;
    for index in 0..started.chunks {
        progress(Phase::Send, index, started.chunks);
        let (from, to) = piece_range(index, started.chunk_size, prepared.size);
        buffer.resize((to - from) as usize, 0);
        file.seek(SeekFrom::Start(from)).map_err(io_failure)?;
        file.read_exact(&mut buffer).map_err(io_failure)?;
        let mut attempt = 0;
        loop {
            if cancel.load(Ordering::Relaxed) { return Err(stopped()); }
            // POST: firewalls in front of websites often refuse PUT. A website that only
            // knows the first version of the protocol (PUT) answers 404 or 405.
            let method = if put_pieces { "PUT" } else { "POST" };
            let result: Result<serde_json::Value, Failure> = answer(agent.request(method, &format!("{base}/chunks/{index}"))
                .set("Authorization", &server.bearer()).set("X-Upload-Token", &started.upload_token)
                .set("Content-Type", "application/octet-stream").send_bytes(&buffer));
            match result {
                Ok(_) => break,
                Err(failure) if !put_pieces && (failure.code == 404 || failure.code == 405) => {
                    crate::log::info("Upload pieces: the website wants PUT");
                    put_pieces = true;
                }
                // Network cut or busy server: try again a little later.
                Err(failure) if (failure.code == 0 || failure.code == 429 || failure.code >= 500) && attempt + 1 < PIECE_ATTEMPTS => {
                    attempt += 1;
                    crate::log::info(format!("Upload piece {index} failed ({}), retry {attempt}", failure.message));
                    wait(Duration::from_secs(2u64 << attempt.min(4)), cancel);
                }
                Err(failure) => return Err(failure),
            }
        }
    }
    progress(Phase::Send, started.chunks, started.chunks);
    drop(buffer);
    let _: serde_json::Value = answer(agent.post(&format!("{base}/complete")).set("Authorization", &server.bearer())
        .set("X-Upload-Token", &started.upload_token).call())?;
    let since = Instant::now();
    loop {
        progress(Phase::Publish, since.elapsed().as_secs(), 0);
        let status: Result<Status, Failure> = answer(agent.get(&base).set("Authorization", &server.bearer()).set("X-Upload-Token", &started.upload_token).call());
        match status {
            Ok(Status { status, url: Some(url), photos, videos, .. }) if status == "done" => {
                return Ok(Published { url, photos: photos.unwrap_or(0), videos: videos.unwrap_or(0) });
            }
            Ok(Status { status, error, .. }) if status == "failed" => {
                return Err(Failure { code: 422, message: error.unwrap_or_else(|| crate::tr!(fr: "Le site n'a pas pu publier la galerie.", en: "The website could not publish the gallery.").into()) });
            }
            Ok(_) => {}
            Err(failure) if failure.code == 0 || failure.code >= 500 => {}
            Err(failure) => return Err(failure),
        }
        if since.elapsed() > PUBLISH_TIMEOUT {
            return Err(Failure { code: 0, message: crate::tr!(fr: "Le site met trop de temps à publier : regardez la galerie sur le site.", en: "The website takes too long to publish: check the gallery on the website.").into() });
        }
        wait(Duration::from_secs(3), cancel);
        if cancel.load(Ordering::Relaxed) { return Err(stopped()); }
    }
}

fn wait(duration: Duration, cancel: &AtomicBool) {
    let until = Instant::now() + duration;
    while Instant::now() < until && !cancel.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(200)); }
}

/// Connecting by QR code (`docs/specs/GALLERY_UPLOAD.md` § Connexion par QR code): the
/// booth's secret, the short code shown on screen and the page the owner scans.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    pub device_code: String,
    pub user_code: String,
    pub url: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Deserialize)]
struct PairAnswer {
    status: String,
    key: Option<String>,
    booth: Option<String>,
}

/// Asks the website for a pairing. No key needed. The page to scan must be on the
/// address set in maintenance (a QR code never sends the owner elsewhere).
pub fn pair_start(address: &str) -> Result<Pairing, Failure> {
    let base = normalize_address(address).map_err(|message| Failure { code: 0, message })?;
    let pairing: Pairing = answer(agent().post(&format!("{base}/api/booth/pair")).send_json(serde_json::json!({})))?;
    let short = pairing.user_code.len() <= 16 && pairing.user_code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !pairing.url.starts_with(&format!("{base}/")) || pairing.url.len() > 300 || !short || pairing.device_code.len() > 200 {
        return Err(Failure { code: 200, message: crate::tr!(fr: "Réponse du site inattendue pour la connexion par QR code.", en: "Unexpected answer from the website for the QR code connection.").into() });
    }
    Ok(pairing)
}

/// Waits until the owner approves on the website: the booth's key and name. Polls every
/// `interval` seconds until the pairing expires (the website answers 410) or `cancel`.
pub fn pair_wait(address: &str, pairing: &Pairing, cancel: &AtomicBool) -> Result<(String, String), Failure> {
    let base = normalize_address(address).map_err(|message| Failure { code: 0, message })?;
    let interval = Duration::from_secs(pairing.interval.clamp(2, 30));
    let until = Instant::now() + Duration::from_secs(pairing.expires_in.clamp(30, 3600) + 30);
    let mut network_errors = 0;
    while Instant::now() < until {
        wait(interval, cancel);
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure { code: 0, message: crate::tr!(fr: "Connexion annulée.", en: "Connection cancelled.").into() });
        }
        let result: Result<PairAnswer, Failure> = answer(agent().post(&format!("{base}/api/booth/pair/poll")).send_json(serde_json::json!({ "deviceCode": pairing.device_code })));
        match result {
            Ok(PairAnswer { status, key: Some(key), booth }) if status == "approved" => {
                let key = valid_key(&key).map_err(|message| Failure { code: 200, message })?.to_string();
                return Ok((key, booth.unwrap_or_default()));
            }
            Ok(_) => network_errors = 0,
            // Venue Wi-Fi drops for a moment: keep waiting.
            Err(failure) if failure.code == 0 && network_errors < 10 => network_errors += 1,
            Err(failure) => return Err(failure),
        }
    }
    Err(Failure { code: 410, message: crate::tr!(fr: "QR code expiré : affichez-en un nouveau.", en: "QR code expired: show a new one.").into() })
}

/// QR code modules of `text` (true = dark), row by row, for drawing in maintenance.
pub fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let width = code.width();
    Some((width, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// Frame of a website booking on disk: `<data>/frames/events/<reference>/landscape.png` or
/// `portrait.png`. `None` for a reference that is not a plain `DB-…` code.
pub fn event_frame_file(data_root: &Path, reference: &str, portrait: bool) -> Option<PathBuf> {
    let valid = !reference.is_empty() && reference.len() <= 20 && reference.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    valid.then(|| data_root.join("frames").join("events").join(reference).join(if portrait { "portrait.png" } else { "landscape.png" }))
}


#[cfg(test)]
mod tests {

    #[test]
    fn event_frames_live_in_their_booking_folder() {
        let root = std::path::Path::new("/data");
        assert_eq!(event_frame_file(root, "DB-2M5ANC", true).unwrap(), root.join("frames").join("events").join("DB-2M5ANC").join("portrait.png"));
        assert!(event_frame_file(root, "../x", false).is_none());
        assert!(event_frame_file(root, "", false).is_none());
    }

    use super::*;

    #[test]
    fn addresses_are_https_except_this_computer() {
        assert_eq!(normalize_address(" https://site.example/ ").unwrap(), "https://site.example");
        assert_eq!(normalize_address("http://127.0.0.1:4399").unwrap(), "http://127.0.0.1:4399");
        assert!(normalize_address("http://site.example").is_err());
        assert!(normalize_address("https://localhost").is_err());
        assert!(normalize_address("https://site.example/?x=1").is_err());
        // A user part would hide the real host behind an accepted prefix.
        assert!(normalize_address("http://localhost:1@other.example").is_err());
        assert!(normalize_address("http://127.0.0.1@other.example").is_err());
        assert!(normalize_address("https://user@site.example").is_err());
        assert!(normalize_address("").is_err());
    }

    #[test]
    fn redirects_are_refused_not_followed() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let site = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://other.example/api\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let server = Server::new(&format!("http://127.0.0.1:{port}"), "bsk_0123456789abcdefghij").unwrap();
        let failure = ping(&server).unwrap_err();
        assert_eq!(failure.code, 302);
        assert!(failure.message.contains("https://other.example/api"), "{}", failure.message);
        site.join().unwrap();
    }

    /// A fake website answering `answers(base)` in order, one request each.
    fn fake_site(answers: impl FnOnce(&str) -> Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let replies = answers(&base);
        let site = std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let reply = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (base, site)
    }

    #[test]
    fn qr_pairing_gets_the_key_once_approved() {
        let (base, site) = fake_site(|base| vec![
            ("200 OK", format!(r#"{{"ok":true,"deviceCode":"d3v1c3c0d3d3v1c3c0d3","userCode":"ABCD-2345","url":"{base}/admin/booth-pair?code=ABCD-2345","expiresIn":600,"interval":2}}"#)),
            ("200 OK", r#"{"ok":true,"status":"pending"}"#.into()),
            ("200 OK", r#"{"ok":true,"status":"approved","key":"bsk_0123456789abcdefghij","booth":"Borne 1"}"#.into()),
        ]);
        let pairing = pair_start(&base).unwrap();
        assert_eq!(pairing.user_code, "ABCD-2345");
        let (key, booth) = pair_wait(&base, &pairing, &AtomicBool::new(false)).unwrap();
        assert_eq!((key.as_str(), booth.as_str()), ("bsk_0123456789abcdefghij", "Borne 1"));
        site.join().unwrap();
    }

    #[test]
    fn qr_pairing_never_shows_a_page_on_another_site() {
        let (base, site) = fake_site(|_| vec![
            ("200 OK", r#"{"ok":true,"deviceCode":"d3v1c3c0d3d3v1c3c0d3","userCode":"ABCD-2345","url":"https://other.example/pair","expiresIn":600,"interval":2}"#.into()),
        ]);
        assert!(pair_start(&base).is_err());
        site.join().unwrap();
    }

    #[test]
    fn qr_pairing_stops_when_the_website_says_expired() {
        let (base, site) = fake_site(|_| vec![("410 Gone", r#"{"error":"QR code expiré"}"#.into())]);
        let pairing = Pairing { device_code: "x".repeat(30), user_code: "ABCD-2345".into(), url: format!("{base}/p"), expires_in: 600, interval: 2 };
        let failure = pair_wait(&base, &pairing, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(failure.code, 410);
        site.join().unwrap();
    }

    #[test]
    fn keys_are_checked_and_masked() {
        let key = "bsk_ABCdef123456789_xyz";
        assert_eq!(valid_key(&format!(" {key}\n")).unwrap(), key);
        assert!(valid_key("sk_live_123456789012345").is_err());
        assert!(valid_key("bsk_short").is_err());
        assert!(valid_key("bsk_with space 1234567890").is_err());
        assert_eq!(mask(key), "bsk_…_xyz");
    }

    #[test]
    fn key_file_round_trip() {
        let root = std::env::temp_dir().join(format!("boothsoft-upload-key-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(load_key(&root).is_none());
        save_key(&root, "bsk_0123456789abcdefghij").unwrap();
        assert_eq!(load_key(&root).as_deref(), Some("bsk_0123456789abcdefghij"));
        assert!(save_key(&root, "nope").is_err());
        forget_key(&root).unwrap();
        forget_key(&root).unwrap();
        assert!(load_key(&root).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pieces_cover_the_file_exactly() {
        assert_eq!(piece_range(0, 10, 25), (0, 10));
        assert_eq!(piece_range(2, 10, 25), (20, 25));
        assert_eq!(25u64.div_ceil(10), 3);
    }

    #[test]
    fn qr_code_for_a_gallery_link() {
        let (width, modules) = qr_modules("https://site.example/g/TutjYwoFB0gpp9_vRvC_9i_M").unwrap();
        assert_eq!(modules.len(), width * width);
        assert!(width >= 21);
    }

    /// End to end against a running copy of the website:
    /// `BS_UPLOAD_URL=http://127.0.0.1:4399 BS_UPLOAD_KEY=bsk_… BS_UPLOAD_TOTP=123456 BS_UPLOAD_ZIP=/tmp/event.zip cargo test -- --ignored live_site`
    #[test]
    #[ignore]
    fn live_site() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} missing"));
        let server = Server::new(&var("BS_UPLOAD_URL"), &var("BS_UPLOAD_KEY")).unwrap();
        let ping = ping(&server).unwrap();
        assert!(ping.two_factor, "two-factor not enabled on the website");
        let zip = PathBuf::from(var("BS_UPLOAD_ZIP"));
        let bytes = fs::read(&zip).unwrap();
        let prepared = Prepared { zip, size: bytes.len() as u64, sha256: Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect() };
        let started = start(&server, &prepared, &var("BS_UPLOAD_TOTP")).unwrap();
        println!("booking {} ({}, {})", started.reservation.reference, started.reservation.client, started.reservation.start_date);
        let published = send(&server, &prepared, &started, &|phase, done, total| println!("{phase:?} {done}/{total}"), &AtomicBool::new(false)).unwrap();
        println!("{published:?}");
        assert!(published.url.contains("/g/"));
    }
}
