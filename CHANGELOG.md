## [Unreleased]

## [0.42.0] - 2026-12-30

### Added
- **Several photos on one print** (« Montage », `docs/specs/COLLAGE.md`), off by default: Maintenance › Séance photo › « Proposer le montage ». Guests then find « Montage » next to « Une photo » and « Rafale »: one countdown, a pose every 3 seconds, and a single 10×15 to review and print, counted as one print.
- Four layouts, chosen in maintenance from a drawing of the actual print: 2 photos, 4 photos, one large photo with 3 thumbnails, or two identical 5×15 strips with the event's name, to cut in the middle. The photos go into the photo area of the event's frame, landscape or portrait (strips have no frame).
- The live view shows what each photo of the collage will keep. The separate photos and the collage are all stored with the event, so export, USB copy and online sending include them.

Exercised with a simulated camera, not yet printed on a real printer.

## [0.41.0] - 2026-12-30

### Added
- **Common photo booth printers recognised by themselves**, from the print queue or its driver: DNP QW410, DS-RX1HS and DS620, Citizen CX-02, CY-02 and CZ-01, HiTi P525L and P520L, Sinfonia CS2 and S3, Mitsubishi CP-D70DW, CP-D707DW, CP-D90DW and CP-M1 (`src/printer_models.rs`, official list in `COMPATIBILITY.md`).
- On these printers, a driver left on another paper size (9×13, 15×20, strips…) no longer spoils the prints: BoothSoft asks for the plain 10×15 with each print, without changing the computer's settings. A driver already on 10×15 is left as it is.
- The guests' printer card shows how to open and reload the actual model: from the top, a front door or a front drawer. Maintenance offers the maker's number of prints per roll in one tap.
- `boothsoft-doctor` says which model it recognises and which paper it will ask for.

### Fixed
- Alerts of the other makers are understood: scrap box, ribbon or paper of the wrong size, head cooling down (the printer goes on by itself, no alert). A wrong or badly set ribbon is no longer taken for a finished roll, which reset the paper count; « Bourrage papier » is a jam, not a lack of paper.
- Linux and macOS: prints that came out are now confirmed by themselves, as on Windows, and a printer description containing « papier » no longer reads as out of paper.

Exercised with simulated print queues, on Linux and through Windows' printing functions under Wine, not with the printers themselves (`docs/specs/PRINTER_STATUS.md`).

## [0.40.0] - 2026-12-30

### Added
- **Nikon and Sony Alpha cameras over USB** on Windows, with no maker's kit and no driver to install (`src/ptp/`, `docs/NIKON_SONY.md`): live view, real photos by the camera without a memory card, focus slider, autofocus before the photo, ISO, speed, aperture, white balance, metering, brightness and battery, on the same maintenance page as a Canon. The Nikon goes in MTP/PTP mode, the Sony in « PC Remote » mode. Exercised with simulated cameras (`BOOTHSOFT_SIMULATED_PTP`), not yet with real ones.
- `COMPATIBILITY.md`: the official list of supported cameras, linked from the README.
- `docs/CANON.md`: version of Canon's kit needed by the EOS 250D, R100, R50 and R8.

### Changed
- Choosing a camera of another make forgets the ISO, speed, aperture and colours set for the previous one: each maker has its own codes.
- « Filmer avec l'appareil photo » is only offered with a camera that can do it.

## [0.39.0] - 2026-12-30

### Changed
- Simpler maintenance: the menu has five categories that unfold one at a time (Événements, Prise de vue, Impression, Apparence, Système) under « Vue d'ensemble ». Opening one shows its first page, and long pages are split: Séance photo, Format & cadres, Site & boutique and Assistance are now pages of their own.
- Settings that are rarely touched are in folded cards with a one-line summary (website and shop links, printer state and paper, microphone and sound, USB copy, times and limits…). Cards that need attention start unfolded; the self-checks take one line when all is well.
- « Impressions à vérifier » comes first on the printer page.

### Fixed
- The touch keyboard choice no longer makes its card wider than the others.

## [0.38.0] - 2026-12-28

### Added
- Guest book filmed by the Canon itself (Maintenance › Livre d'or › « Filmer avec l'appareil photo », off by default): each message is also recorded on the camera's memory card in the camera's own movie quality (Full HD on the EOS 2000D). The booth fetches it in the background, stores it as `message-….mov` next to the live-view copy, then erases it from the card. Without a card, or if anything fails, the live-view copy remains and maintenance says why. Exported, sent online and deleted with its message. Exercised with a stand-in for Canon's kit, not yet with a real camera (`docs/CANON.md`).

## [0.37.0] - 2026-12-28

### Added
- Maintenance › « Appareil photo », a whole page for the camera, with a live preview: focus slider (closer / farther, faster away from the centre) and fine-step buttons, sharpness gauge, magnifier, autofocus once, and a test photo to see whole or at 100 %, neither saved nor printed.
- Canon EOS: ISO, shutter speed, aperture, metering, white balance and picture style can be chosen from the booth among the values the camera accepts. They show at once in the preview, are kept with « Enregistrer », applied again at every connection, and « Par défaut » gives them back to the camera.
- `scripts/canon/fake_edsdk.c`: a stand-in for Canon's kit, to exercise the Canon code on Linux without a camera.

### Changed
- « Caméra & écran » is split: the camera has its own page, language, live view and sleep are in « Écran & veille ».
- Photo brightness now reaches the camera at once instead of when going back to the photos.
- Dragging a finger in maintenance no longer selects the texts it crosses.

## [0.36.0] - 2026-12-28

### Added
- Video guest book at up to **60 images/s**, in the recorded file, on the live view as soon as « Livre d'or » is chosen, and during playback. A webcam switches to its best MJPEG format while the guest book is chosen (50 fps or more first, then the size, up to 1080p) and goes back to its photo format afterwards. A Canon is read as fast as its live view allows: Canon gives 29.97 images/s for the EOS 2000D, so its messages stay at about 30 (`docs/CANON.md`). Not yet tried with a real 60 fps webcam nor a real Canon.

### Changed
- Guest book turned off in maintenance is now off for every event. Until now an event sold with it on the website or the shop still offered it to guests. The planning says « livre d'or vidéo vendu, mais désactivé sur la borne » for such an event.

## [0.35.0] - 2026-12-28

### Changed
- One folder per event instead of one per photo session: the original photos sit directly in the event's folder, named by date and time (`20261114-203512-01.jpg`), the framed prints under the same name in `cadre/`, and the guest book videos in `guestbook/` (was `livre-d-or/`). The exported ZIP and the USB backup have the same layout; BoothSoft's session notes are in a hidden `.boothsoft` folder, left out of both.
- Events already on the booth are rearranged at the first start, and a USB key when it is plugged in: files are only renamed, never overwritten, and an interrupted run is finished at the next start. A booth rolled back to an older version keeps every file, but its « Photos » list no longer shows the rearranged events.
- The ZIP sent to the operator's website keeps each print beside its original (`X.jpg`, `X-cadre.jpg`), so websites need no change (`docs/specs/GALLERY_UPLOAD.md`).

## [0.34.0] - 2026-12-28

### Added
- Online shop: rentals paid on a **WooCommerce, PrestaShop or Shopify** shop come into the planning (Maintenance › Données & export › « Boutique en ligne », then Événements › « Récupérer les commandes »). The booth reads the paid orders through the shop's own API, by hand and read only, with nothing to install on the shop. The event date, name, prints and video guest book come from the fields and options the customer filled in; a cancelled or refunded order leaves the planning if its event has not started. Orders with an unreadable date are listed. Setup guide for each platform: `docs/specs/SHOP_ORDERS.md`.

### Changed
- « Synchroniser avec le site » and the shop's orders each only remove their own events from the planning.

## [0.33.0] - 2026-12-28

### Added
- Live view: the shape of the event's print frame is laid over the picture as a see-through black silhouette (same darkness as the areas the print cuts), on the live view, during the countdown and between burst photos, so guests see where to stand. It follows the landscape / portrait choice, and is mirrored like the picture: it covers what the frame will really hide. Not shown in guest-book mode.

### Changed
- When the camera's picture would overflow the screen and hide an edge of the print (3:2 reflex on a 16:9 screen), the live view shrinks until the whole print shows, with thin dark bands around it. A 16:9 webcam still fills the screen.

## [0.32.0] - 2026-12-20

### Added
- Application icon (a golden shutter around a print, on plum), generated with the Codex CLI (`assets/icon/`, `scripts/icon/make_icon.py`). It is compiled into the Windows executables (Explorer, taskbar, shortcuts, through `build.rs`), used as the window icon, and packaged in the macOS app: every update brings it along.

### Changed
- README (English and French) rewritten: icon, install from the signed releases, features for guests and operators, both bundled themes, architecture diagram, up-to-date screenshots (calendar planning). `scripts/media/capture.py` shoots the Party theme and a few sample events.

## [0.31.0] - 2026-12-20

### Added
- Maintenance › Données & export › « Photos » on each stored event: browse its photos (12 per page, newest first), enlarge one, and delete it. The original, the print and its line in the session are erased, the USB backup copy too, so the photo is neither kept on the booth nor in the event's ZIP or online gallery later.

## [0.30.0] - 2026-12-20

### Added
- Christmas theme « Noël » (`themes/noel`), shipped with BoothSoft and used by new installations: night-blue welcome screen with a lit, snowy Christmas tree, gold « NOËL » logo, and landscape and portrait print frames with a fir garland, baubles and lights. Artwork generated with the Codex CLI on flat green, keyed out by `scripts/theme-art/key_green.py` (`themes-src/noel/README.md`). Existing booths keep their theme: pick « Noël » in Maintenance › Thème. Safe mode and the fallback theme stay « Party ».

## [0.29.0] - 2026-12-20

### Changed
- Events no longer have hours: an event is used for its whole days, from midnight until 06:00 the morning after its last day. A booth switched on during an event's day uses that event and prints for it. The « Horaires » setting is gone from the planning; the hours sent by the website are still stored but decide nothing.

### Fixed
- Maintenance showed empty boxes instead of check marks after « paysage » and « portrait » (frames of a website event, and the message after « Mettre à jour »): the font has no ✓. They now read « oui » / « non ».
## [0.28.1] - 2026-12-20

### Fixed
- Website frames: a frame the website has redone (same frame, new `version` in `GET /api/booth/frames`) is downloaded again at the next sync, instead of keeping the old file because its id did not change. The website now makes the plain white paper left around the photo transparent, which removes the white strip between the photo and the bottom of some frames; this brings the corrected file to booths that already had it. `ids.txt` keeps `<orientation>.version` beside each id.

## [0.28.0] - 2026-12-20

### Changed
- Prints: the photo always covers the whole sheet (centred crop) and stays put whatever the frame; the frame is laid over it and shows it through its transparent area. Until now the photo was cropped into the frame's window, so it moved and changed size from one frame to another, and the website's preview did the same. The live-view guide shows the whole print and the photo is decoded at print size. Guest book videos keep their own rule (video in the window, so a 16:9 video loses no guest). Back to the original rule (AGENTS.md § 11, `docs/specs/EVENT_FRAMES.md` P4); the window is still measured and shown in Maintenance › Format d'impression.

### Fixed
- A big camera file under a large portrait frame no longer fails the capture for exceeding the pixel budget: the decoder takes the largest reduction within the budget and the cover resize enlarges it slightly (`image_io::reduction_for`).

## [0.27.0] - 2026-12-20

### Changed
- Maintenance › Événements: the planning is a month calendar instead of a long list. Each day shows its events by name, coloured by state; tap a day to edit its events below the grid, and « Ajouter un événement ce jour-là » adds one on that day. An event over several days shows on each day, a party past midnight only on its evening (`EventSlot::on_day`).

### Tests
- The rule that places the photo in a frame (window measured on the frame, full page for a frame see-through to the edges, centred crop) is now pinned by shared vectors, `docs/specs/frame-window-vectors.json`: an operator's website that shows a preview of the print can run the same file and stay identical to the booth (`docs/specs/EVENT_FRAMES.md` § 13.7). `compositor::cover_crop` exposes the crop on its own; the ignored test `booth_print_for_comparison` writes the booth's print for a given frame and photo.

## [0.26.0] - 2026-12-18

### Added
- Full sync of a website booking: besides name, dates and frames, the prints sold become the event's print quota (a digital package prints nothing during its event) and the video guest book option decides whether the guest book is offered. The planning is saved at once, the last sync is shown, a cancelled booking's frames are removed, and an event with its own landscape frame never prints another event's portrait frame. End-to-end test against a copy of the website (`docs/specs/EVENT_FRAMES.md` § 13.6).

## [0.25.2] - 2026-12-18

### Fixed
- Renaming or moving an event in the planning left its photos in the old folder and lost its print quota (printing became unlimited): the folder and the quota now follow (`docs/specs/EVENT_FRAMES.md` § 13.5).

### Changed
- Faster: the current event is worked out at most twice a second and the frame files looked up once a second instead of at every image; guest book messages are framed several at a time at export.

## [0.25.1] - 2026-12-18

### Fixed
- The event chosen by hand (« Utiliser maintenant ») was silently dropped when its name or date changed, on the booth or through a sync.
- Print format › « Cadre de l'événement (site) » downloaded frames that were never used when the booking was not in the planning: removed, the planning does it.
- Canon: the camera's live-view focusing method is no longer switched to face detection at every connection, only when the autofocus option is used.

## [0.25.0] - 2026-12-12

### Added
- Each website event keeps its own frames on the booth (`frames/events/<reference>/`): « Synchroniser » also downloads the frames chosen on the site (only what changed), and they are used during that event, before the imported or theme frame. « Aperçu » shows the event's frames over the last photo taken. A name changed on the booth is kept until it changes on the site (`docs/specs/EVENT_FRAMES.md` § 13.3).

### Added
- Architecture described and checked with AEL (`.ael/`): 12 components with their allowed dependencies, no network outside `network`, engine modules never import the screens, 8 invariants and one requirement bound to 25 tests, two decisions with rejected alternatives. Checked before each commit (git hook), while an AI agent edits (Claude Code hooks) and in CI (`architecture.yml`).

## [0.24.1] - 2026-12-12

### Fixed
- Blurred photos in a dim room: the countdown autofocus (0.21.0) hunted in the dark and could leave the lens out of focus. It is now an option, off by default (Maintenance › Camera › « Mise au point automatique »); by default the focus set once on the camera is kept (`docs/CANON.md`).

## [0.24.0] - 2026-12-12

### Added
- Planning: current and upcoming events by default (« Tous » shows past ones), and « Utiliser maintenant » on each event to run it right away, outside its hours (to test), until « Revenir au planning automatique » (`docs/specs/EVENT_FRAMES.md` § 13.2).

## [0.23.0] - 2026-12-12

### Added
- Planning synced with the operator's website: « Synchroniser avec le site » brings the booth's current and coming bookings into the schedule (several days allowed, `end_date`), updates them, removes cancelled ones that have not started; events made on the booth are never touched. Each website event has « Télécharger les cadres » (landscape and portrait of that booking) (`docs/specs/EVENT_FRAMES.md` § 13.1).

## [0.22.0] - 2026-12-12

### Added
- Event frame from the operator's website: Maintenance › Print format › « Télécharger le cadre » fetches the landscape and portrait frames chosen for the booth's current or next booking (`GET /api/booth/frames`, booth key) and installs them like an imported PNG (`docs/specs/EVENT_FRAMES.md` § 13).
- Guest book messages inside the event frame: at export and online sending, each message also gets `message-…-cadre.avi` (landscape frame, same sound), the original is kept (`docs/specs/GUEST_BOOK.md` § 16).

## [0.21.0] - 2026-12-12

### Fixed
- Soft photos: the camera now focuses on the guests during the countdown (2 s before the shot) instead of keeping the focus it had at start-up, which was often on the wall behind. Generic hook `FrameSource::focus` (`CameraCommand::Focus`); Canon EOS: live-view autofocus in face mode, the shot itself does not refocus so it stays immediate (`docs/CANON.md`).

## [0.20.0] - 2026-12-08

### Added
- Backup copy on a USB key (`docs/specs/USB_BACKUP.md`): with the new setting on (Data & export, off by default) and a key plugged in, every photo is mirrored to `BoothSoft-backup` on the key every 10 s; new or changed files only, nothing deleted, a key plugged in later catches up. Shown in Data & export and in the self-checks.

## [0.19.1] - 2026-12-05

### Added
- Maintenance overview › Self-checks: what the booth watches and repairs by itself (guard, camera, printer, storage, operator's website, updates, screen), each green or orange with the reason.

## [0.19.0] - 2026-12-05

### Added
- Printer looks after itself (`docs/specs/PRINTER_STATUS.md`, roadmap Z3/Z4): its state is read from the system print queue every 4 s (paper or ribbon out, jam, door or trash box open, offline, paused, driver's own words); printed jobs are confirmed by themselves; while it is blocked, photos go on and prints wait in the queue. A card on the guest screens says what to do, with an animated 3D printer showing the gesture (top door, ribbon, trash box, roll) for the chosen model (generic or DNP QW410). Paper left is counted from the roll capacity (orange card at 10 prints), reset by itself after a paper-out. `boothsoft-doctor` shows each printer's state. `BOOTHSOFT_PRINTER_STATE` forces the card for demonstrations.
- Camera self-repair (roadmap Z2): a missed photo is taken again once, then the live image becomes the photo instead of an error screen; a live view frozen on the very same detailed picture for 10 s is reconnected (uniform black frames, such as a lens cap, are not counted).

## [0.18.4] - 2026-12-05

### Fixed
- A reflex left alone during a long maintenance fell into its own power-off (BoothSoft closed the camera in maintenance, so nothing kept it awake) and could not be woken over USB afterwards. The camera now stays connected in maintenance: its live view rests after a minute and it is kept awake; back to the photos it simply wakes up, without reconnecting.

## [0.18.3] - 2026-12-05

### Fixed
- Windows: the second update failed with "Access is denied" because the guard of the first one was still running from `boothsoft-guard.exe.old`, which Windows will not delete. Such a file is now renamed `*.stale-N` (allowed while running) and removed at a later start.

## [0.18.2] - 2026-12-05

### Fixed
- Online photo sending stopped at the first piece with "403" when a firewall in front of the website refuses `PUT` (Cloudflare by default rules): pieces are now sent with `POST`, and `PUT` is used only if the website answers 404/405. A 403 that does not come from the website now says it is its firewall.

## [0.18.1] - 2026-12-05

### Added
- Canon EOS cameras in the official build (`src/canon/`, `docs/CANON.md`): Canon's kit is loaded at run time when its two libraries sit next to the executable (they are never shipped); live view, full-resolution photos, brightness (exposure compensation in P/Tv/Av, shutter speed in M), kept awake, reconnection. Without the kit nothing changes.

### Changed
- Releases are built, signed and published by GitHub Actions (`.github/workflows/release.yml`, `docs/specs/UPDATES.md`): the first version installed with the « Mettre à jour » button. The ZIP is also published under the name older Canon booths look for.

## [0.18.0] - 2026-12-05

### Added
- One-button updates (`docs/specs/UPDATES.md`): Maintenance › Overview › "Update" looks for the latest GitHub release, downloads this build's ZIP, checks its Ed25519 signature against the key built into the program, replaces the program files (old ones kept as `*.old`) and restarts. A new version that does not survive three starts is rolled back by itself; after 3 healthy minutes it is kept. Never automatic. Private builds choose their own ZIP through `Extensions::update`. New dependency: `ring` (already used for TLS).
- Photo brightness (Maintenance › Camera), in thirds of a stop, for cameras that meter by themselves (`FrameSource::set_brightness`); the reason is shown when it cannot apply.
- `boothsoft-guard --on-close PROGRAM`: after a wanted close ("Close BoothSoft" in maintenance) the guard starts that program (e.g. `explorer.exe` on a kiosk account) instead of leaving a black screen, and does not restart BoothSoft.
- Connect a booth to the operator's website by QR code (`docs/specs/GALLERY_UPLOAD.md`): Data & export › "Connect with a QR code" shows a QR code and a short code; the owner scans it with a phone signed in to the website, confirms, and the booth receives its key by itself (device flow, `POST /api/booth/pair` and `/pair/poll`). Typing the key stays possible.
- Touch keyboard in maintenance (roadmap K1, `docs/specs/TOUCH_KEYBOARD.md`): touching a text field raises an AZERTY keyboard drawn by BoothSoft (accents, numbers and signs, caps lock, cursor arrows, held backspace); the page scrolls to keep the field visible. Camera & screen › Touch keyboard: Auto (hidden once a physical keyboard types) / On / Off.
- Countdown before each photo set in Events › Photo session, 3 to 10 s (7 s by default, as before).
- `docs/KIOSK_WINDOWS.md`: installing a Windows booth as a kiosk (dedicated account, guard as shell, recommended policies).
- Camera extension point (`docs/EXTENSIONS.md`, roadmap A1.0): the application lives in the library (`boothsoft::app::run(Extensions)`), and an operator's own build can add camera providers (`camera::CameraProvider`). A source can now take the photo itself and return the device's own JPEG file, rest while the booth sleeps, be kept awake, and report model, power and photo size (shown in Maintenance › Camera). The public executable is unchanged (webcams).
- A camera's own JPEG file is kept byte for byte as the original (no second compression) and decoded only at the size the print needs (1/2, 1/4 or 1/8 for large files); a file cut short is refused instead of printed half grey.
- Online photo sending (optional, off by default; `docs/specs/GALLERY_UPLOAD.md`): Data & export › "Send online" sends an event's ZIP to the operator's own website, which publishes a private gallery. Website address and booth key in maintenance (key kept in its own file, never shown again), connection test, owner's 6-digit two-factor code on a touch keypad, booking check before sending, pieces retried after network cuts, gallery link and QR code at the end. Only network exit of BoothSoft, always started by hand. New dependencies: `ureq` (rustls), `sha2`, `qrcode`.
- Camera self-repair: a camera that stops answering (cable, battery, power) is reconnected in the background (every 2 s, then 5 s); the pause screen has no button any more and goes back to the live view by itself.
- Disk guard: warning under 5 GB free, no new session under 500 MB (calm message for guests); stored events listed with their size in Data & export, deletable with confirmation.
- Event export as one ZIP (Data & export › Stored events): photos, prints, guest book videos and manifests, written in the background with a progress bar; photos and videos stored without recompression, the ZIP only appears once complete.
- Guest book switch on its own maintenance page; version shown next to "Maintenance".

### Fixed
- Windows: a booth started in the background (session start, guard, scheduled task) stayed at its default window size with the taskbar visible, because Windows ignores a full-screen request made before the window has the focus. BoothSoft now checks after start-up that its window covers the monitor, and otherwise places its (borderless from creation) window over the whole monitor itself; on Windows it goes straight to that, a second full-screen request leaving the drawing area offset.

### Changed
- Photos are encoded by libjpeg-turbo instead of the pure Rust encoder, same quality factor and full chroma (4:4:4): encoding is about 5 times faster, and a photo with its frame takes 68 ms of processing instead of 248 ms (720p capture; PSNR 40.85 dB vs 40.82 dB before).
- Asleep with automatic wake-up, the camera is looked at as a tiny grey image (1/8 scale, luma only): 3 times less CPU while the booth sleeps (1.2 % → 0.4 % of one core).

## [0.17.0] - 2026-11-15

### Added
- Interface in English and French, following the computer's language (English otherwise); can be fixed in maintenance. Themes can give their texts per language (`[ui.en]`, `[ui.fr]`). Party frames now say "PARTY TIME!".
- Video guest book (unlocked in maintenance): microphone test with a live level meter, 3 s countdown, 2–30 s video message with sound, playback, keep or record again, thank-you screen. AVI (MJPEG + PCM 48 kHz) written without re-encoding (`src/avi.rs`), crash repair of `.part` files, `cpal` audio (`src/audio.rs`), maintenance page to play, delete and export messages.
- Portrait 10×15 prints: orientation Landscape / Portrait / guests' choice, Party portrait frame, frame PNG import with 3 previous frames kept, photo placed in the frame's transparent window (detected automatically), live crop guide on that window.
- Clear return to the live view after a photo: visible countdown on the review and thank-you screens (review auto-return 30 s by default, migrated from 90 s).
- Day log, crash guard (`boothsoft-guard`) with safe mode, nightly restart, unsaved-changes dialog in maintenance.

### Changed
- License: Apache-2.0 → **CPAL-1.0** (OSI-approved). Visible credit « BoothSoft, créé par Dôm'Booth — dombooth.com » required in every copy and derived work (shown at launch, on the sleep screen and in maintenance). SPDX headers in every source file.
- Release profile: `opt-level = 3`, fat LTO (−4 % executable, same CPU; ADR-0003).
- Print frames are kept as file + photo window instead of an 8.6 MB bitmap per orientation (−8.6 to −17 MB RSS).
- Prints keep their proportions: portrait prints are turned a quarter turn on landscape paper (Windows GDI), `lp -o fit-to-page` elsewhere.

### Fixed
- Windows build: print job functions moved to `windows_sys::Win32::Storage::Xps` in windows-sys 0.61 (the Windows target did not compile).

## [0.16.0] - 2026-11-09

## Documentation refresh (0.16.0 source unchanged)

- Redesigned the GitHub README with a feature matrix, guest flow, quick start, hardware status, theme configuration, architecture and honest release caveats.
- Added a first-run guide, documentation index, community standards, and GitHub bug/feature/hardware report and PR templates.
- Improved security disclosure guidance and separated private-fork provisioning from open-source release gates.
- Kept the Apache-2.0 license, Rust source and Cargo package version unchanged.


### Changed
- Centralized persistent JSON writes with unique, exclusive-create temporary files and file `sync_all` before atomic replacement.
- Bounded disk reads for settings, print ledger and job history before allocating or deserializing.
- Enforced image decoder limits on theme frames and shared pixel/format budgets for printing and contact sheets.
- Removed a redundant full-frame RGB-to-BGR allocation on Windows GDI by converting the owned buffer in place with safe row padding.
- Updated MSI/macOS version identifiers and added MSI major-upgrade handling.
- Extended regression tests, architecture, agent instructions, performance guide and ADR-0016.

### Validation
- Source-level checks only; native Cargo/Clippy, Windows MSI and hardware workflows remain unverified in this environment.

## [0.15.0] - 2026-11-09

### Correctness and resource efficiency
- Source-crop photos before resizing into a frame: avoid giant intermediate allocations when portrait and landscape aspect ratios differ sharply.
- Release the live camera texture when showing the composed still or opening maintenance.
- Close the JPEG encoder/file before replacing an encoded output; clean temporary files on failure (important for Windows).
- Persist session retakes before removing JPEGs, rolling back in-memory changes when the manifest save fails.
- Use monotonic per-process session IDs and exclusive directory creation to avoid overwriting an existing session.
- Extend deterministic image benchmarks and regression tests for extreme crops, failed JPEG replacement, failed retakes and rapid session creation.

### Validation
- Structural, TOML, asset and archive checks are local. Rust compilation, tests, Clippy and hardware measurements remain unverified without a Rust toolchain and native devices.

## [0.14.0] - 2026-11-09

### Refactoring
- Split the executable into CLI bootstrap, guest kiosk logic, and a dedicated administration module. Introduced `src/lib.rs` shared by the main application and the three developer binaries.
- Removed all `#[allow(dead_code)]` and duplicated `#[path]` source imports, plus unused session-image and quota helper functions. Strengthened CI with `cargo check --all-targets` and dead-code denial.

### Correctness and resource usage
- Roll back in-memory print job transitions if writing to disk fails; preserve Submitted when cancellation cannot be committed.
- Bound the admin contact-sheet export to one full-resolution photo at a time and eliminate an unnecessary copy for small review textures.
- Skip an immediate second camera decode after a captured still; await camera events or timeout instead of polling every 200 ms during capture.
- Enforce an exact upper bound of 5% extra paper copies by rounding DOWN (floor), superseding ADR-0007's ceiling rule; updated regression tests.

### Verification limits
- Runtime and performance tests were not executed in this sandbox because Rust/Cargo and network access were unavailable. This remains a developer preview, not a validated production release.

## [0.13.0] - 2026-11-09

### Correctness and performance
- Fixed a compile-blocking full-bleed image crop (undefined UV variables); centralized the UV calculations with unit tests for both image orientations and equal ratios.
- Reduced temporary image memory: full-resolution JPEG composition can consume the captured RGB buffer instead of unconditionally cloning it. When no frame is configured, a second JPEG encode is skipped and the original encoded JPEG is copied to the framed path.
- Print quota edits are now staged in the admin interface and persisted only on Save. Disallow lowering an event quota below completed and pending prints. Administrator bonus unlock is persisted immediately; failed writes roll back in-memory state.
- If persisting a new or changed admin PIN fails, the in-memory credential is restored rather than diverging from disk.
- Added tests for UV crops, ownership-preserving image composition, zero-frame print JPEG equality, quota changes, and bonus persistence.

- Added `boothsoft-doctor`, a separate console-only binary for local JSON/text camera and printer enumeration; does not initialize a graphical window.

### Limitations
- Source changes were statically inspected, but cannot be compiled/tested in this environment (no Cargo/toolchain and no network access).
- Windows MSI is still produced by CI, not included here. Printer drivers, tethered DSLRs, device behavior and resource use require actual cross-platform hardware validation.

## 0.11.0 — Native device selection and installer authoring

- Enumerate native webcams and installed printer queues on demand from administration, without periodic UI polling.
- Replace manual camera index and printer name entry with device lists and a refresh control.
- Add WiX v5 MSI authoring and Windows CI packaging for the executable and all installed themes.
- Remove the unreleased back-office sync contract from the public OSS core; that functionality belongs in a private fork.
- Document the OS-specific driver requirements, installer workflow, and outstanding hardware validation.

# Changelog

## 0.10.0 — 2026-11-09 (developer preview)

### Added
- Single-flight, bounded Rust photo processor for off-thread JPEG encoding and frame composition.
- A platform-specific spooler worker: Windows GDI / macOS and Linux CUPS `lp`; printing disabled by default.
- Durable `Submitted` job state and administrator reconciliation controls; spooler acceptance never counts as paper output.
- Real printing and chosen printer name in admin settings, subject to a preconfigured event quota.
- `--demo`, `--windowed`, `--help` CLI flags for accessible, camera-free UI testing.
- New ADRs for background photo processing, spooler semantics and fail-closed settings.

### Changed
- Corrected Nokhwa native backend features and selected a conservative 720p/15 FPS stream when available.
- Capture and frame composition run outside the UI thread; review uses an already-rendered, reduced-size preview.
- Supported multi-photo capture flow advances until the configured number of shots is reached.
- Print jobs remain quota-reserved until verified, even after OS spooler acceptance.

### Security
- Corrupted settings no longer silently reset administrator credentials.
- Existing local session manifests are size-bounded and checked for unsafe IDs, filenames and symlinked directories.

### Known limitations
- No local Rust toolchain was available to compile this iteration. Windows/macOS/Linux hardware testing required.
- Canon-specific DSLR tethering, DNP job-complete telemetry and authenticated single-event network sync are pending.


## [0.12.0] - 2026-11-09

### Added
- Administrator-only native ZIP file picker and in-app installation of user themes.
- ZIP safety restrictions: path sanitization, symlink and special-file rejection, extraction budgets, duplicate detection, validated staging and no overwrite.
- User-local themes discovered alongside bundled system themes without requiring permission to modify the app installation.
- Documentation, ADR and Rust importer tests.
