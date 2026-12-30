<div align="center">

<img src="assets/icon/boothsoft.png" alt="BoothSoft icon" width="128">

# BoothSoft

### The open-source photo booth that runs itself.

Guests tap the screen, strike a pose and walk away with a 4×6 print.<br>
No cloud, no subscription, no operator — on a modest mini-PC.

<a href="https://github.com/Ryvexam/BoothSoft/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Ryvexam/BoothSoft?style=for-the-badge&color=f0477d&label=release"></a>
<a href="LICENSE"><img alt="License: CPAL-1.0" src="https://img.shields.io/badge/license-CPAL%201.0-2563eb?style=for-the-badge"></a>
<img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-b7410e?style=for-the-badge&logo=rust&logoColor=white">
<img alt="Offline first" src="https://img.shields.io/badge/works-offline-16a34a?style=for-the-badge">
<img alt="In production" src="https://img.shields.io/badge/status-in%20production-16a34a?style=for-the-badge">

<a href="https://github.com/Ryvexam/BoothSoft/actions/workflows/release.yml"><img alt="Release build" src="https://img.shields.io/github/actions/workflow/status/Ryvexam/BoothSoft/release.yml?branch=main&label=signed%20release&logo=github"></a>
<a href="https://github.com/Ryvexam/BoothSoft/actions/workflows/architecture.yml"><img alt="Architecture check" src="https://img.shields.io/github/actions/workflow/status/Ryvexam/BoothSoft/architecture.yml?branch=main&label=architecture&logo=github"></a>
<img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?logo=windows&logoColor=white">
<img alt="macOS" src="https://img.shields.io/badge/macOS-supported-111111?logo=apple&logoColor=white">
<img alt="Linux" src="https://img.shields.io/badge/Linux-X11%20%7C%20Wayland-f5b301?logo=linux&logoColor=black">
<img alt="Idle CPU" src="https://img.shields.io/badge/idle%20CPU-0%20%25-16a34a">
<img alt="Telemetry" src="https://img.shields.io/badge/telemetry-none-64748b">

**English** · [Français](README.fr.md)

[Why](#-why-boothsoft) · [Features](#-features) · [Screenshots](#%EF%B8%8F-screenshots) · [Install](#-install) · [Build from source](#%EF%B8%8F-build-from-source) · [Themes](#-themes) · [Architecture](#-architecture) · [Roadmap](#-roadmap) · [Contributing](#-contributing)

<br>

<img src="docs/media/demo.gif" alt="Demo: live view, 5-shot burst, picking prints" width="760">

<sub>Bundled “Party” theme, built-in simulated camera · <a href="docs/media/demo.mp4">full video (36 s)</a></sub>

</div>

---

## 💡 Why BoothSoft

Commercial photo booth suites are feature-rich, but they expect a subscription, an
account and a comfortable machine. BoothSoft starts from what a rental business
actually needs: **a booth that powers on and works alone for a whole evening**.

> [!NOTE]
> **In production.** BoothSoft runs the [Dôm'Booth](https://dombooth.com) rental booths
> at real weddings, parties and corporate events, on Windows mini-PCs.

| | | |
| :--- | :--- | :--- |
| 🔌 **Offline by design**<br>No account, no cloud, no open port, no telemetry. | 🪶 **Featherweight**<br>0 % CPU when idle, about 140 MB of RAM, one native executable. | 👆 **Built for fingers**<br>Large targets, short touch-driven animations, no keyboard anywhere. |
| 🗓️ **Runs itself**<br>Event calendar, sleep and wake on presence, start with the computer, watchdog. | 🔄 **One-button updates**<br>Signed releases (Ed25519), automatic rollback if a version fails to start. | 🦀 **100 % Rust**<br>No web engine, no scripting runtime, nothing to install besides the app. |

## ✨ Features

<table>
<tr><td width="50%" valign="top">

**For guests**

- 📷 **Live view** at 30 fps, mirrored, showing exactly what will be printed
- 🔲 **Frame outline** over the live view, so guests know where to stand before the shot
- 🎨 **6 real-time filters**, each previewed as a live thumbnail
- ⚡ **Single photo or burst** (3–10 shots, a new pose prompt each time)
- 🧩 **Several photos on one print** (optional): 2 or 4 photos, one large + 3 thumbnails, or 2 strips to cut
- 🖨️ **Pick prints** after a burst, copies per photo
- 🖼️ **Print frames** in landscape and portrait, one per event; the photo always fills the whole print
- 🎥 **Video guest book** (optional): a short message with sound for the hosts
- 🌍 **English and French**, following the computer's language

</td><td width="50%" valign="top">

**For the operator**

- 🗓️ **Month calendar** of events: each event owns its days, photo folder and print quota
- 📁 **One folder per event**: originals, framed prints in `cadre/`, videos in `guestbook/`, ready to hand over
- 🔁 **Website sync** (optional): bookings, prints sold and frames come from your own site
- 🛒 **Online shop** (optional): rentals paid on WooCommerce, PrestaShop or Shopify land in the calendar — [setup](docs/specs/SHOP_ORDERS.md)
- 🧹 **Photo review**: browse an event's photos and delete the ones that must not be kept or sent
- 🖨️ **Self-managed printer**: status read from the system queue, paper left, guided fixes
- 💾 **USB backup**: every photo mirrored to a USB key, continuously
- 📤 **Gallery upload** (opt-in): send an event's ZIP to your own website by hand
- 🔒 **PIN-protected maintenance**, fully touch-driven, wearing the theme's colours

</td></tr>
</table>

**Cameras**: USB webcams on every platform, and **Canon EOS** over USB (live view,
full-resolution photos, focus, ISO, speed, aperture and colours set from the booth) through Canon's own kit loaded at
run time — see [`docs/CANON.md`](docs/CANON.md). **Nikon** and **Sony Alpha** over USB on Windows,
nothing to install — see [`docs/NIKON_SONY.md`](docs/NIKON_SONY.md). **Printers**: DNP, Citizen,
HiTi, Sinfonia and Mitsubishi 4×6 dye-sublimation printers recognised by themselves (paper size,
alerts, reloading guide), and any other printer installed on the system.

**Models, connections and features: [`COMPATIBILITY.md`](COMPATIBILITY.md).**

### How a session goes

```mermaid
flowchart LR
    S(["Sleep screen"]) -- touch or presence --> L["Live view + filters"]
    L -- Single photo --> C1["Countdown"]
    L -- Burst --> C2["Countdown"]
    C1 --> R["Review & print"]
    C2 --> B["N shots, N poses"] --> P["Pick prints"]
    R --> T(["Thank you"])
    P --> T
    T -- 5 s --> L
    L -. idle .-> S
```

## 🖼️ Screenshots

Bundled **Party** theme, simulated camera.

| Sleep screen | Live view and real-time filters |
| :---: | :---: |
| <img src="docs/media/en/01-welcome.png" width="420"> | <img src="docs/media/en/03-filters.png" width="420"> |
| **After a burst: pick your prints** | **Print review** |
| <img src="docs/media/en/05-burst-picker.png" width="420"> | <img src="docs/media/en/06-review.png" width="420"> |
| **Maintenance overview** | **Event calendar** |
| <img src="docs/media/en/09-maintenance.png" width="420"> | <img src="docs/media/en/10-events.png" width="420"> |

<details>
<summary><b>More screenshots</b></summary>

| Countdown | Number of copies | Thank you |
| :---: | :---: | :---: |
| <img src="docs/media/en/04-countdown.png" width="280"> | <img src="docs/media/en/07-copies.png" width="280"> | <img src="docs/media/en/08-thanks.png" width="280"> |

</details>

## 📦 Install

1. Download the latest **`boothsoft-windows-x86_64.zip`** from
   [Releases](https://github.com/Ryvexam/BoothSoft/releases/latest).
2. Unzip it anywhere (for example `C:\BoothSoft`) and run **`boothsoft-guard.exe`**:
   it starts BoothSoft full screen and restarts it after a crash or a freeze.
3. Tap the **top-left corner 5 times** to open maintenance, choose a 6-digit PIN, then
   set the camera, the printer and your first event.

From then on, **Maintenance › Update** downloads the next signed version, installs it
and restarts. The icon, the bundled themes and the program come together in each update.

Setting up a dedicated, locked-down Windows kiosk: [`docs/KIOSK_WINDOWS.md`](docs/KIOSK_WINDOWS.md).

## 🛠️ Build from source

You need [Rust](https://rustup.rs) (stable).

```sh
git clone https://github.com/Ryvexam/BoothSoft.git
cd BoothSoft

# Try it right now: no camera, in a window
cargo run --release -- --demo --windowed

# With the simulated camera (two cartoon guests)
BOOTHSOFT_SYNTHETIC_CAMERA=guests cargo run --release -- --windowed

# For real: full screen, webcam, under the watchdog
cargo build --release && target/release/boothsoft-guard
```

<details>
<summary><b>Linux build dependencies</b></summary>

```sh
sudo apt install build-essential pkg-config nasm cmake libasound2-dev libudev-dev \
  libv4l-dev libclang-dev libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
```

The exact list depends on your distribution; the build error names the missing library.

</details>

| Option | Effect |
| --- | --- |
| `--demo` | No camera: a demonstration image is used as the photo |
| `--windowed` | A window instead of full screen |
| `--theme NAME` | Force an installed theme (`default`, `noel`, or yours) |

## 🎨 Themes

A theme is a plain folder: a `config.toml` (name, six colours, wording in each
language) and a few PNGs (logo, welcome artwork, landscape and portrait print frames).
Two themes ship with BoothSoft:

| **Party** (`themes/default`) | **Noël** (`themes/noel`, default on new installs) |
| :---: | :---: |
| <img src="docs/media/en/01-welcome.png" width="420"> | <img src="docs/media/themes/noel-welcome.png" width="420"> |

Make your own by copying a folder and importing it as a ZIP from maintenance, or by
dropping it in the application data folder (`BoothSoft/themes/`). Your brand never
needs to be in this repository. Format: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## 🧱 Architecture

```mermaid
flowchart LR
    CAM["Camera thread<br/>webcam · Canon · Nikon · Sony"] -->|frames| UI["UI thread<br/>egui + OpenGL shader"]
    UI -->|shot| PH["Photo thread<br/>filter · frame · JPEG"]
    PH -->|print| PR["Print thread<br/>system queue"]
    PH -->|files| DISK[("sessions/<br/>one folder per event")]
    DISK -.->|mirror| USB[("USB key")]
    DISK -.->|by hand, opt-in| WEB["Your website"]
```

- Nothing slow ever runs on the UI thread: decoding, encoding, disk and printing live on workers.
- Static screens never repaint; the camera frame goes straight to an OpenGL texture.
- Component boundaries and invariants are checked in CI with [AEL](https://ael.sh) (`.ael/`).

Details: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) ·
[`docs/GUEST_UI.md`](docs/GUEST_UI.md) (rendering rules and every measurement).

<details>
<summary><b>Performance</b> (worst case: 2-core Linux, no GPU)</summary>

| Situation | CPU (one core = 100 %) | Memory |
| --- | --- | --- |
| Idle, any screen | **0 %** | ~140 MB |
| Sleep with presence detection | ~1 % | ~140 MB |
| Live view 30 fps, still scene | ~19 % | ~140 MB |
| Live view 30 fps, moving scene | ~48 % | ~140 MB |

With a GPU, rendering leaves the CPU.

</details>

<details>
<summary><b>Where the photos go</b></summary>

```
BoothSoft/
└── sessions/
    └── 2026-11-14-mariage-lea-hugo/      one folder per event
        ├── 20261114-203512-01.jpg        the original photos (date, time, number)
        ├── cadre/
        │   └── 20261114-203512-01.jpg    the same photo as printed, with the frame
        └── guestbook/                    the guest book videos
```

</details>

## 🧭 Roadmap

- [x] Live view, filters, single photo and burst, print picker
- [x] Event calendar, per-event folders, quotas and frames, website sync
- [x] Watchdog, safe mode, signed one-button updates with rollback
- [x] Canon EOS, Nikon and Sony over USB, self-managed printer, USB backup
- [x] Video guest book, English and French
- [x] Photo review and deletion from maintenance
- [x] Frame outline on the live view, one folder per event
- [x] Paid rentals from WooCommerce, PrestaShop and Shopify in the calendar
- [x] Bundled Christmas theme, app icon carried by updates
- [ ] Built-in theme editor and frame maker
- [ ] More languages: Spanish, Chinese

The full, prioritised list: [`docs/ROADMAP.md`](docs/ROADMAP.md) ·
what changed: [`CHANGELOG.md`](CHANGELOG.md).

## 🤝 Contributing

Contributions are welcome — read [`CONTRIBUTING.md`](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md). The house rules, short version: everything in
Rust, 0 % CPU when idle, nothing slow on the UI thread, every visible text in each
language, and every visible change comes with a measurement. [`AGENTS.md`](AGENTS.md)
has the full rules, for humans and coding agents alike.

Found a security issue? Please follow [`SECURITY.md`](SECURITY.md).

## 📄 License

BoothSoft is released under the [Common Public Attribution License 1.0](LICENSE)
(CPAL-1.0, OSI-approved). You may use, modify, sell and redistribute it, on two
conditions:

- **Visible credit.** Every copy, fork or product built on BoothSoft must show
  « BoothSoft, créé par Dôm'Booth — dombooth.com » on screen at each launch
  (Exhibit B of [`LICENSE`](LICENSE)).
- **Share your changes.** Modified BoothSoft files you distribute, or run for others,
  stay under CPAL-1.0 with their source available. Your own separate code (a camera
  plug-in, a brand theme) can stay private.

Embedded fonts (Fraunces, DM Sans) are under the SIL Open Font License; see [`NOTICE`](NOTICE).

## 💚 Credits

Created by [Dôm'Booth](https://dombooth.com). Built with
[egui](https://github.com/emilk/egui), [nokhwa](https://github.com/l1npengtul/nokhwa),
[mozjpeg](https://github.com/mozilla/mozjpeg) and
[fast_image_resize](https://github.com/Cykooz/fast_image_resize).
Icon and Christmas theme artwork generated with the Codex CLI.

<div align="center"><sub>If BoothSoft powers your events, a ⭐ helps others find it.</sub></div>
