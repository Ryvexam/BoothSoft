// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Embeds the application icon in the Windows executables (Explorer, taskbar, shortcuts).
//! The icon is part of the .exe, so a signed update brings the new one with it.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/boothsoft.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon/boothsoft.ico");
        resource.set("FileDescription", "BoothSoft");
        resource.set("ProductName", "BoothSoft");
        if let Err(error) = resource.compile() {
            // A build without the icon still works; say why instead of failing.
            println!("cargo:warning=Windows icon not embedded: {error}");
        }
    }
}
