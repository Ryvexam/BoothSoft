# What a plausible change must not break, bound to the tests that guard it (AGENTS.md § 3).
import ael
import ael.impl
import ael.ref

ael.Invariant("atomic_settings_writes") {
    category = "safety"
    title = "Settings are written atomically"
    statement = "Settings, themes and frames are replaced through a temporary file: a failed write never overwrites the original and leaves no stale temp file."
    scope = [ref.component("storage")]
}
impl.Bind(ref.invariant("atomic_settings_writes")) {
    verified_by = [
        impl.symbol("failed_replacement_never_overwrites_original", file = "src/durable_file.rs"),
        impl.symbol("replacement_is_complete_and_has_no_stale_temp_file", file = "src/durable_file.rs"),
    ]
}

ael.Invariant("themes_are_validated_folders") {
    category = "security"
    title = "A theme is a validated folder, never a free path"
    statement = "Theme identifiers and asset paths reject traversal, URLs, confusables and symlinks; an imported ZIP is checked before extraction and cannot shadow another theme."
    scope = [ref.component("themes")]
}
impl.Bind(ref.invariant("themes_are_validated_folders")) {
    verified_by = [
        impl.symbol("paths_reject_traversal_and_remote_references", file = "src/theme_config.rs"),
        impl.symbol("symlinked_theme_directory_is_not_loaded", file = "src/theme_config.rs"),
        impl.symbol("rejects_traversal_and_unexpected_files", file = "src/theme_import.rs"),
        impl.symbol("blocks_theme_shadowing", file = "src/theme_import.rs"),
    ]
}

ael.Invariant("photo_in_the_frame_window") {
    category = "consistency"
    title = "The photo covers the whole print, the frame is laid over it"
    statement = "The photo always covers the whole sheet (centred cover crop) and never moves whatever the frame; the frame is drawn over it and shows the photo through its transparent area. The window (transparent area around the centre, portrait or landscape, even with decoration over its centre) is still detected, to tell the operator where the photo shows."
    scope = [ref.component("imaging")]
}
impl.Bind(ref.invariant("photo_in_the_frame_window")) {
    verified_by = [
        impl.symbol("photo_covers_the_whole_print_under_the_frame", file = "src/compositor.rs"),
        impl.symbol("portrait_window_is_detected", file = "src/compositor.rs"),
        impl.symbol("opaque_centre_still_finds_the_window", file = "src/compositor.rs"),
        impl.symbol("full_bleed_frame_covers_the_print", file = "src/compositor.rs"),
    ]
}

ael.Invariant("print_quota_fails_closed") {
    category = "safety"
    title = "The print quota fails closed"
    statement = "Printing stops at the event's contracted prints (bonus only after unlock); with no reservation or a failed ledger write, nothing more is printed."
    scope = [ref.component("printing")]
}
impl.Bind(ref.invariant("print_quota_fails_closed")) {
    verified_by = [
        impl.symbol("quota_stops_at_contract_and_bonus_requires_unlock", file = "src/print_quota.rs"),
        impl.symbol("no_reservation_fails_closed", file = "src/print_quota.rs"),
        impl.symbol("failed_storage_write_leaves_ledger_unchanged", file = "src/print_quota.rs"),
    ]
}

ael.Invariant("signed_updates_with_rollback") {
    category = "security"
    title = "Updates are signed and roll back"
    statement = "Only a release signed with the project's Ed25519 key is installed; the old files are kept and restored after three failed starts."
    scope = [ref.component("network")]
}
impl.Bind(ref.invariant("signed_updates_with_rollback")) {
    verified_by = [
        impl.symbol("only_a_signature_from_the_key_is_accepted", file = "src/update.rs"),
        impl.symbol("install_keeps_the_old_files_and_rolls_back_after_three_failed_starts", file = "src/update.rs"),
    ]
}

ael.Invariant("operator_site_only") {
    category = "security"
    title = "Photos only go to the operator's own site, over HTTPS"
    statement = "Online sending needs an HTTPS address (HTTP only to this computer) and an operator key; redirects are refused, never followed; QR pairing never shows a page on another site."
    scope = [ref.component("network")]
}
impl.Bind(ref.invariant("operator_site_only")) {
    verified_by = [
        impl.symbol("addresses_are_https_except_this_computer", file = "src/gallery_upload.rs"),
        impl.symbol("redirects_are_refused_not_followed", file = "src/gallery_upload.rs"),
        impl.symbol("qr_pairing_never_shows_a_page_on_another_site", file = "src/gallery_upload.rs"),
    ]
}

ael.Invariant("shop_read_only") {
    category = "security"
    title = "The shop's orders are read whole or not at all, and its key only goes to it"
    statement = "Reading the online shop's orders never writes to the shop; the key is bound to one platform and address and travels in headers; a failed page or hidden older orders stop the reading, so no event is removed on a partial list; the shop and the website never remove each other's events."
    scope = [ref.component("network")]
}
impl.Bind(ref.invariant("shop_read_only")) {
    verified_by = [
        impl.symbol("the_shop_key_only_goes_to_its_own_shop", file = "src/shop_orders.rs"),
        impl.symbol("a_failed_page_gives_no_partial_list", file = "src/shop_orders.rs"),
        impl.symbol("shopify_without_the_right_to_older_orders_changes_nothing", file = "src/shop_orders.rs"),
        impl.symbol("the_shop_and_the_website_never_remove_each_other_s_events", file = "src/model.rs"),
    ]
}

ael.Invariant("guard_safe_mode") {
    category = "liveness"
    title = "Crashes lead to safe mode, not a dead screen"
    statement = "The guard restarts the app after a crash or a freeze; three crashes in five minutes start safe mode, and old crashes are forgotten."
    scope = [ref.component("app")]
}
impl.Bind(ref.invariant("guard_safe_mode")) {
    verified_by = [
        impl.symbol("three_crashes_in_five_minutes_mean_safe_mode", file = "src/watchdog.rs"),
        impl.symbol("old_crashes_are_forgotten", file = "src/watchdog.rs"),
    ]
}

ael.Invariant("sessions_never_lost") {
    category = "safety"
    title = "No photo is lost or overwritten"
    statement = "New sessions never overwrite existing manifests, a failed retake keeps the original shot, and session manifests reject path traversal."
    scope = [ref.component("storage")]
}
impl.Bind(ref.invariant("sessions_never_lost")) {
    verified_by = [
        impl.symbol("new_sessions_do_not_overwrite_existing_manifests", file = "src/storage.rs"),
        impl.symbol("failed_retake_persistence_keeps_original_shot", file = "src/storage.rs"),
        impl.symbol("session_manifest_rejects_path_traversal", file = "src/storage.rs"),
    ]
}

ael.Requirement("every_text_translated") {
    title = "Every visible text goes through tr!"
    statement = "No interface text is hard-coded in one language: `tr!(fr: …, en: …)` follows the current language, explicit settings win over the system language. Log lines stay in English."
}
impl.Bind(ref.requirement("every_text_translated")) {
    verified_by = [
        impl.symbol("tr_follows_the_current_language", file = "src/i18n.rs"),
        impl.symbol("explicit_settings_win", file = "src/i18n.rs"),
    ]
}

ael.Assumption("idle_screens_never_repaint") {
    title = "Zero CPU at rest"
    statement = "A static screen never asks for a repaint; animations are short (≤ 250 ms), triggered by a touch or a screen change, and stop on their own; worker threads wake the UI with `request_repaint_after(1 ms)`."
    if_broken = "The booth PC heats and drains the CPU budget all evening; the live view drops frames on software rendering."
    description = "Measured with scripts/perf/monitor.py (docs/GUEST_UI.md), not by a unit test."
}

ael.Decision("offline_no_cloud") {
    title = "Offline, no cloud, three manual exits"
    statement = "The booth runs with no network; the only exits are sending an event to the operator's own site, by hand and off by default, reading the orders of the operator's own online shop, by hand and off by default, and signed updates."
    rationale = "Rented booths run in venues without reliable internet and with no one on site; guests' photos must not leave for third parties."
    rejected_alternatives = {
        guest_sharing_by_qr_or_email = "Sharing to guests by QR code, e-mail or SMS needs the network at the event and sends photos to third parties (AGENTS.md rule 11).",
        cloud_storage = "Cloud storage depends on the venue's network and on an outside provider (AGENTS.md rule 11).",
    }
    governs = [ref.invariant("operator_site_only"), ref.component("network")]
}

ael.Decision("theme_event_frame_apart") {
    title = "Theme, event and frame are three things"
    statement = "The theme is the operator's branding, the event is a booking, the frame belongs to the event; the photo covers the whole print and the frame is laid over it."
    rationale = "Mixing them led to « wedding themes » and frames lost between events (AGENTS.md § 1)."
    rejected_alternatives = {
        frames_in_the_theme = "Keeping the frame in the theme forced a new theme for every event."
    }
    governs = [ref.invariant("photo_in_the_frame_window"), ref.component("themes")]
}
