# BoothSoft: offline photobooth kiosk in Rust (egui/eframe), for a touch screen, a camera
# and a dye-sublimation printer, with no one on site. Rules: AGENTS.md § 3.
import ael
import ael.impl
import ael.ref

ael.Component("app") {
    title = "Application shell"
    statement = "Entry point, arguments, window, extension point for private camera drivers, start at boot, log file, and the guard that restarts the app after a crash or a freeze."
    uses = [
        ael.Use(ref.component("camera")) { purpose = "Camera sources and private camera extensions." }
        ael.Use(ref.component("guest_ui")) { purpose = "Runs the kiosk." }
        ael.Use(ref.component("i18n")) { purpose = "Language at start-up." }
        ael.Use(ref.component("network")) { purpose = "Update rollback check at start-up." }
        ael.Use(ref.component("storage")) { purpose = "Data folder and settings." }
        ael.Use(ref.component("themes")) { purpose = "Active theme." }
    ]
    forbids = [
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    preserves = [ref.invariant("guard_safe_mode")]
}
impl.Bind(ref.component("app")) {
    owns = [impl.glob("src/main.rs"), impl.glob("src/app.rs"), impl.glob("src/lib.rs"), impl.glob("src/autostart.rs"), impl.glob("src/log.rs"), impl.glob("src/watchdog.rs"), impl.glob("src/bin/boothsoft-guard.rs"), impl.glob("build.rs")]
}

ael.Component("guest_ui") {
    title = "Guest screens"
    statement = "Kiosk state machine and every guest screen: welcome, live, countdown, review, burst, guest book, printing; drawing kit, animations and the direct OpenGL live view."
    uses = [
        ael.Use(ref.component("imaging")) { purpose = "Photo worker and composition." }
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("camera")) { purpose = "Live frames and capture." }
        ael.Use(ref.component("guestbook")) { purpose = "Guest book recording." }
        ael.Use(ref.component("printing")) { purpose = "Print jobs, quota, printer status." }
        ael.Use(ref.component("storage")) { purpose = "Sessions, settings, events." }
        ael.Use(ref.component("themes")) { purpose = "Palette, logo, frames." }
        ael.Use(ref.component("i18n")) { purpose = "Visible texts." }
        ael.Use(ref.component("maintenance")) { purpose = "Opens the maintenance screens." }
        ael.Use(ref.component("network")) { purpose = "Frames and planning downloaded from the site." }
    ]
    forbids = [
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
}
impl.Bind(ref.component("guest_ui")) {
    owns = [impl.glob("src/kiosk.rs"), impl.glob("src/kiosk/ui.rs"), impl.glob("src/kiosk/live_gl.rs"), impl.glob("src/kiosk/burst.rs"), impl.glob("src/kiosk/guestbook.rs"), impl.glob("src/kiosk/printing.rs"), impl.glob("src/kiosk/printer_3d.rs")]
}

ael.Component("maintenance") {
    title = "Maintenance screens"
    statement = "PIN-protected settings, events, themes, print quota, touch keyboard, online sending and one-button updates, all usable with a finger."
    uses = [
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("storage")) { purpose = "Settings, events, exports." }
        ael.Use(ref.component("guest_ui")) { purpose = "Drawing kit and shared screens." }
        ael.Use(ref.component("guestbook")) { purpose = "Microphone test." }
        ael.Use(ref.component("network")) { purpose = "Online sending and updates." }
        ael.Use(ref.component("camera")) { purpose = "Camera choice and test." }
        ael.Use(ref.component("i18n")) { purpose = "Visible texts." }
    ]
    forbids = [
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
}
impl.Bind(ref.component("maintenance")) {
    owns = [impl.glob("src/kiosk/admin.rs"), impl.glob("src/kiosk/admin/**")]
}

ael.Component("i18n") {
    title = "Languages"
    statement = "The `tr!` macro and the current language: every visible text goes through it."
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    satisfies = [ref.requirement("every_text_translated")]
}
impl.Bind(ref.component("i18n")) {
    owns = [impl.glob("src/i18n.rs")]
}

ael.Component("camera") {
    title = "Camera"
    statement = "Camera thread and frame sources (webcam, synthetic, Canon EDSDK on its own thread, Nikon and Sony over PTP), fast JPEG decoding, motion and presence detection, device discovery."
    uses = [
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("printing")) { purpose = "Printer discovery shares the devices thread." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
}
impl.Bind(ref.component("camera")) {
    owns = [impl.glob("src/camera.rs"), impl.glob("src/canon/**"), impl.glob("src/ptp/**"), impl.glob("src/mjpeg.rs"), impl.glob("src/devices.rs")]
}

ael.Component("imaging") {
    title = "Photo pipeline"
    statement = "Photo worker thread: filter, save, crop and place the photo in the frame's transparent window; image decoding helpers."
    uses = [
        ael.Use(ref.component("camera")) { purpose = "Captured frames." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    preserves = [ref.invariant("photo_in_the_frame_window")]
}
impl.Bind(ref.component("imaging")) {
    owns = [impl.glob("src/photo_worker.rs"), impl.glob("src/compositor.rs"), impl.glob("src/collage.rs"), impl.glob("src/effects.rs"), impl.glob("src/image_io.rs")]
}

ael.Component("printing") {
    title = "Printing"
    statement = "Print thread and system printer, print log, per-event quota, printer status read from the system queue, paper left on the roll."
    uses = [
        ael.Use(ref.component("storage")) { purpose = "Data folder for the print log and paper counter." }
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("imaging")) { purpose = "Print image preparation." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    preserves = [ref.invariant("print_quota_fails_closed")]
}
impl.Bind(ref.component("printing")) {
    owns = [impl.glob("src/printer.rs"), impl.glob("src/print_jobs.rs"), impl.glob("src/print_quota.rs"), impl.glob("src/printer_status.rs"), impl.glob("src/printer_models.rs"), impl.glob("src/paper.rs")]
}

ael.Component("storage") {
    title = "Data on disk"
    statement = "Data folder, settings and planning model, sessions and photos per event, atomic writes, disk-space guard and USB backup."
    uses = [
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("i18n")) { purpose = "Default texts in settings." }
        ael.Use(ref.component("imaging")) { purpose = "Contact sheet and export images." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    preserves = [ref.invariant("atomic_settings_writes"), ref.invariant("sessions_never_lost")]
}
impl.Bind(ref.component("storage")) {
    owns = [impl.glob("src/storage.rs"), impl.glob("src/model.rs"), impl.glob("src/durable_file.rs"), impl.glob("src/disk.rs"), impl.glob("src/usb_backup.rs")]
}

ael.Component("themes") {
    title = "Themes"
    statement = "Active theme, theme manifest format and validation (a theme is a validated folder, never a free path), ZIP import."
    uses = [
        ael.Use(ref.component("i18n")) { purpose = "Theme texts per language." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
    preserves = [ref.invariant("themes_are_validated_folders")]
}
impl.Bind(ref.component("themes")) {
    owns = [impl.glob("src/theme.rs"), impl.glob("src/theme_config.rs"), impl.glob("src/theme_import.rs")]
}

ael.Component("guestbook") {
    title = "Video guest book"
    statement = "Microphone capture and MJPEG AVI writing without encoding."
    uses = [
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("camera")) { purpose = "Video frames." }
        ael.Use(ref.component("imaging")) { purpose = "Frame scaling for the AVI." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
}
impl.Bind(ref.component("guestbook")) {
    owns = [impl.glob("src/audio.rs"), impl.glob("src/avi.rs"), impl.glob("src/guestbook.rs")]
}

ael.Component("network") {
    title = "The only network exits"
    statement = "Sending an event's ZIP to the operator's own website and downloading its frames and planning, reading the paid orders of the operator's online shop (both by hand, off by default), and signed one-button updates."
    uses = [
        ael.Use(ref.component("app")) { purpose = "Log lines." }
        ael.Use(ref.component("storage")) { purpose = "Event folders to zip." }
        ael.Use(ref.component("ureq")) { purpose = "HTTPS requests to the operator site, the operator's online shop and the update server." }
    ]
    forbids = [
        ael.Forbid(ref.component("guest_ui")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
        ael.Forbid(ref.component("maintenance")) { reason = "AGENTS.md rule 3: engine modules run on worker threads and are tested without a window; the screens call them, never the reverse." }
    ]
    preserves = [ref.invariant("signed_updates_with_rollback"), ref.invariant("operator_site_only"), ref.invariant("shop_read_only")]
}
impl.Bind(ref.component("network")) {
    owns = [impl.glob("src/gallery_upload.rs"), impl.glob("src/shop_orders.rs"), impl.glob("src/update.rs")]
}

ael.Component("dev_tools") {
    title = "Developer tools"
    statement = "Benchmark, doctor and theme-check binaries; build, packaging, release, capture and measurement scripts."
    forbids = [
        ael.Forbid(ref.component("ureq")) { reason = "AGENTS.md rules 1 and 11: the booth works offline with no cloud; the only network exits are the operator's own site and signed updates, in `network`." }
    ]
}
impl.Bind(ref.component("dev_tools")) {
    owns = [impl.glob("src/bin/boothsoft-bench.rs"), impl.glob("src/bin/boothsoft-doctor.rs"), impl.glob("src/bin/boothsoft-theme-check.rs"), impl.glob("scripts/**")]
}

ael.Component("ureq") {
    external = True
    title = "ureq HTTP client"
    statement = "Blocking HTTPS client (rustls), used only by `network`."
}
impl.Bind(ref.component("ureq")) {
    packages = ["ureq"]
}
