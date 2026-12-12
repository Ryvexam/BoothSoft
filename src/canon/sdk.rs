// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Minimal binding to the Canon EOS Digital SDK (EDSDK), written from its public reference.
//!
//! The kit is loaded at run time (`EDSDK.dll` next to the executable on Windows):
//! nothing from Canon is needed to compile, and a booth without the kit simply
//! lists no reflex camera.
//!
//! Signatures follow EDSDK.h / EDSDKTypes.h of the 64-bit sizes generation
//! (EDSDK 3.x and later, required by the EOS 2000D): stream lengths and file
//! sizes are `EdsUInt64`.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::{ffi::c_void, os::raw::c_char, path::{Path, PathBuf}};

pub type Ref = *mut c_void;

pub const OK: u32 = 0x0000_0000;
pub const ERR_NOT_SUPPORTED: u32 = 0x0000_0007;
pub const ERR_INVALID_HANDLE: u32 = 0x0000_0061;
pub const ERR_DEVICE_NOT_FOUND: u32 = 0x0000_0080;
pub const ERR_DEVICE_BUSY: u32 = 0x0000_0081;
pub const ERR_DEVICE_INVALID: u32 = 0x0000_0082;
pub const ERR_COMM_DISCONNECTED: u32 = 0x0000_00C1;
pub const ERR_COMM_USB_BUS: u32 = 0x0000_00C4;
pub const ERR_SESSION_NOT_OPEN: u32 = 0x0000_2003;
pub const ERR_SESSION_ALREADY_OPEN: u32 = 0x0000_201E;
pub const ERR_OBJECT_NOTREADY: u32 = 0x0000_A102;
pub const ERR_TAKE_PICTURE_AF_NG: u32 = 0x0000_8D01;
pub const ERR_TAKE_PICTURE_NO_CARD_NG: u32 = 0x0000_8D06;
pub const ERR_TAKE_PICTURE_NO_LENS_NG: u32 = 0x0000_8D0B;

pub const PROP_PRODUCT_NAME: u32 = 0x0000_0002;
pub const PROP_BATTERY_LEVEL: u32 = 0x0000_0008;
pub const PROP_SAVE_TO: u32 = 0x0000_000B;
pub const PROP_IMAGE_QUALITY: u32 = 0x0000_0100;
pub const PROP_EVF_OUTPUT_DEVICE: u32 = 0x0000_0500;
pub const PROP_EVF_MODE: u32 = 0x0000_0501;
pub const PROP_AE_MODE: u32 = 0x0000_0400;
pub const PROP_ISO: u32 = 0x0000_0402;
pub const PROP_EXPOSURE_COMPENSATION: u32 = 0x0000_0407;
pub const PROP_AV: u32 = 0x0000_0405;
pub const PROP_TV: u32 = 0x0000_0406;
/// Shutter speed 1/60 s: sharp enough for people standing still, bright indoors.
pub const TV_BASE: u32 = 0x68;
/// Newer models only (kit guide 6.13); enabled before the session with the key below.
pub const PROP_AUTO_POWER_OFF: u32 = 0x0100_045E;
pub const PROP_ENABLE_EXTENDED: u32 = 0x0100_0000;
pub const ENABLE_EXTENDED_KEY: i32 = 0x1C31_565B;

pub const AE_PROGRAM: u32 = 0x00;
pub const AE_TV: u32 = 0x01;
pub const AE_AV: u32 = 0x02;
pub const AE_MANUAL: u32 = 0x03;
pub const ISO_AUTO: u32 = 0x00;

/// Exposure compensation code for `thirds` of a stop (kit reference 5.2.28):
/// +1/3 = 0x03, +2/3 = 0x05, +1 = 0x08 … negative values as 0x100 − code.
pub fn compensation_code(thirds: i8) -> u32 {
    let t = thirds.clamp(-9, 9);
    let magnitude = t.unsigned_abs() as u32;
    let code = (magnitude / 3) * 8 + [0, 3, 5][(magnitude % 3) as usize];
    if t < 0 { 0x100 - code } else { code }
}

pub const SAVE_TO_HOST: u32 = 2;
pub const EVF_OUTPUT_PC: u32 = 2;
pub const BATTERY_AC: u32 = 0xFFFF_FFFF;

pub const COMMAND_TAKE_PICTURE: u32 = 0x0000_0000;
pub const COMMAND_EXTEND_SHUTDOWN_TIMER: u32 = 0x0000_0001;
pub const COMMAND_PRESS_SHUTTER: u32 = 0x0000_0004;
/// Live-view autofocus (`kEdsCameraCommand_DoEvfAf`), parameter 1 = start, 0 = stop.
pub const COMMAND_DO_EVF_AF: u32 = 0x0000_0102;
/// Live-view focusing method (`kEdsPropID_Evf_AFMode`).
pub const PROP_EVF_AF_MODE: u32 = 0x0000_050E;
/// `Evf_AFMode_LiveFace`: face detection and tracking.
pub const EVF_AF_FACE: u32 = 0x02;
pub const SHUTTER_OFF: i32 = 0x0000_0000;
pub const SHUTTER_COMPLETELY: i32 = 0x0000_0003;
pub const SHUTTER_COMPLETELY_NON_AF: i32 = 0x0001_0003;

pub const OBJECT_EVENT_ALL: u32 = 0x0000_0200;
pub const OBJECT_EVENT_DIR_ITEM_REQUEST_TRANSFER: u32 = 0x0000_0208;
pub const STATE_EVENT_ALL: u32 = 0x0000_0300;
pub const STATE_EVENT_SHUTDOWN: u32 = 0x0000_0301;
pub const STATE_EVENT_WILL_SOON_SHUTDOWN: u32 = 0x0000_0303;
pub const STATE_EVENT_CAPTURE_ERROR: u32 = 0x0000_0305;
pub const STATE_EVENT_INTERNAL_ERROR: u32 = 0x0000_0306;

/// JPEG sizes (EdsImageQuality): size code, JPEG, fine compression, no second image.
pub const QUALITY_LARGE_FINE: u32 = 0x0013_FF0F;
pub const QUALITY_MIDDLE_FINE: u32 = 0x0113_FF0F;
pub const QUALITY_SMALL1_FINE: u32 = 0x0E13_FF0F;

#[repr(C)]
pub struct DeviceInfo {
    pub port_name: [c_char; 256],
    pub description: [c_char; 256],
    pub sub_type: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Capacity {
    pub free_clusters: i32,
    pub bytes_per_sector: i32,
    pub reset: i32,
}

/// `EdsDirectoryItemInfo`. Later kits appended fields: the tail is oversized on
/// purpose, only `size` is read.
#[repr(C)]
pub struct DirectoryItemInfo {
    pub size: u64,
    pub is_folder: i32,
    pub group_id: u32,
    pub option: u32,
    pub file_name: [c_char; 256],
    pub format: u32,
    pub date_time: u32,
    pub reserve: [u8; 256],
}

/// `EdsPropertyDesc`: the values a property accepts right now.
#[repr(C)]
pub struct PropertyDesc {
    pub form: i32,
    pub access: i32,
    pub num_elements: i32,
    pub prop_desc: [i32; 128],
}

/// Shutter code `thirds` of a stop brighter (slower) than 1/60 s. Canon codes step
/// by 8 per stop, with thirds at +3 and +5.
pub fn tv_code(thirds: i8) -> u32 {
    let n = u32::from(thirds.unsigned_abs());
    let offset = 8 * (n / 3) + [0, 3, 5][(n % 3) as usize];
    if thirds >= 0 { TV_BASE - offset } else { TV_BASE + offset }
}

pub type ObjectHandler = unsafe extern "system" fn(event: u32, object: Ref, context: *mut c_void) -> u32;
pub type StateHandler = unsafe extern "system" fn(event: u32, data: u32, context: *mut c_void) -> u32;

macro_rules! api {
    ($( $name:ident ( $($arg:ty),* ); )*) => {
        /// The kit's functions, resolved once. Call them only from the kit's thread.
        pub struct Api {
            _library: libloading::Library,
            $( pub $name: unsafe extern "system" fn($($arg),*) -> u32, )*
            /// Console applications fetch camera events with this (absent from old kits).
            pub EdsGetEvent: Option<unsafe extern "system" fn() -> u32>,
        }

        impl Api {
            pub fn load(path: &Path) -> Result<Self, String> {
                // SAFETY: loading the vendor library runs its initialisers; the symbols
                // are declared with the signatures of the kit's own header.
                unsafe {
                    let library = open_library(path).map_err(|e| format!("{}: {e}", path.display()))?;
                    $( let $name = *library.get::<unsafe extern "system" fn($($arg),*) -> u32>(concat!(stringify!($name), "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", stringify!($name)))?; )*
                    let EdsGetEvent = library.get::<unsafe extern "system" fn() -> u32>(b"EdsGetEvent\0").ok().map(|symbol| *symbol);
                    Ok(Self { _library: library, $( $name, )* EdsGetEvent })
                }
            }
        }
    };
}

api! {
    EdsInitializeSDK();
    EdsTerminateSDK();
    EdsRelease(Ref);
    EdsGetCameraList(*mut Ref);
    EdsGetChildCount(Ref, *mut u32);
    EdsGetChildAtIndex(Ref, i32, *mut Ref);
    EdsGetDeviceInfo(Ref, *mut DeviceInfo);
    EdsOpenSession(Ref);
    EdsCloseSession(Ref);
    EdsSendCommand(Ref, u32, i32);
    EdsGetPropertySize(Ref, u32, i32, *mut u32, *mut u32);
    EdsGetPropertyData(Ref, u32, i32, u32, *mut c_void);
    EdsGetPropertyDesc(Ref, u32, *mut PropertyDesc);
    EdsSetPropertyData(Ref, u32, i32, u32, *const c_void);
    EdsSetCapacity(Ref, Capacity);
    EdsSetObjectEventHandler(Ref, u32, Option<ObjectHandler>, *mut c_void);
    EdsSetCameraStateEventHandler(Ref, u32, Option<StateHandler>, *mut c_void);
    EdsCreateMemoryStream(u64, *mut Ref);
    EdsCreateEvfImageRef(Ref, *mut Ref);
    EdsDownloadEvfImage(Ref, Ref);
    EdsGetPointer(Ref, *mut *mut c_void);
    EdsGetLength(Ref, *mut u64);
    EdsGetDirectoryItemInfo(Ref, *mut DirectoryItemInfo);
    EdsDownload(Ref, u64, Ref);
    EdsDownloadComplete(Ref);
    EdsDownloadCancel(Ref);
}

/// Opens the kit's library. On Windows its companion (`EdsImage.dll`) is looked
/// for in the library's own folder, wherever the executable is.
unsafe fn open_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    #[cfg(windows)]
    {
        use libloading::os::windows::{Library, LOAD_WITH_ALTERED_SEARCH_PATH};
        let flags = if path.is_absolute() { LOAD_WITH_ALTERED_SEARCH_PATH } else { 0 };
        // SAFETY: see `Api::load`.
        unsafe { Library::load_with_flags(path, flags) }.map(Into::into)
    }
    #[cfg(not(windows))]
    // SAFETY: see `Api::load`.
    unsafe { libloading::Library::new(path) }
}

/// Where the kit is looked for, in order. `BOOTHSOFT_EDSDK` (a file) wins.
pub fn library_candidates() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(path) = std::env::var_os("BOOTHSOFT_EDSDK") { found.push(PathBuf::from(path)); }
    let names: &[&str] = if cfg!(windows) { &["EDSDK.dll"] }
        else if cfg!(target_os = "macos") { &["EDSDK.framework/EDSDK", "libEDSDK.dylib"] }
        else { &["libEDSDK.so"] };
    if let Some(folder) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
        for name in names {
            found.push(folder.join(name));
            found.push(folder.join("edsdk").join(name));
            if cfg!(target_os = "macos") { found.push(folder.join("../Frameworks").join(name)); }
        }
    }
    found
}

/// Short English name of the errors a booth meets (for the log and the status line).
pub fn error_text(code: u32) -> String {
    let name = match code {
        ERR_NOT_SUPPORTED => "not supported",
        ERR_INVALID_HANDLE => "invalid handle",
        ERR_DEVICE_NOT_FOUND => "camera not found",
        ERR_DEVICE_BUSY => "camera busy",
        ERR_DEVICE_INVALID => "camera error",
        ERR_COMM_DISCONNECTED => "camera disconnected",
        ERR_COMM_USB_BUS => "USB error",
        ERR_SESSION_NOT_OPEN => "session not open",
        ERR_OBJECT_NOTREADY => "not ready",
        ERR_TAKE_PICTURE_AF_NG => "focus failed",
        ERR_TAKE_PICTURE_NO_CARD_NG => "no card (enable \"release shutter without card\")",
        ERR_TAKE_PICTURE_NO_LENS_NG => "no lens",
        _ => "error",
    };
    format!("{name} (0x{code:08X})")
}

/// The camera is gone: the session must be dropped and opened again.
pub fn is_disconnection(code: u32) -> bool {
    matches!(code, ERR_COMM_DISCONNECTED | ERR_COMM_USB_BUS | ERR_DEVICE_NOT_FOUND | ERR_DEVICE_INVALID | ERR_INVALID_HANDLE | ERR_SESSION_NOT_OPEN)
}

#[cfg(test)]
mod tests {
    #[test]
    fn shutter_codes_follow_the_kit_table() {
        // 1/60, 1/50, 1/40, 1/30, 1/80, 1/100, 1/15, 1/250
        assert_eq!([0, 1, 2, 3, -1, -2, 6, -6].map(super::tv_code), [0x68, 0x65, 0x63, 0x60, 0x6B, 0x6D, 0x58, 0x78]);
    }
    #[test]
    fn compensation_codes_match_the_kit_reference() {
        for (thirds, code) in [(0, 0x00), (1, 0x03), (2, 0x05), (3, 0x08), (4, 0x0B), (5, 0x0D), (6, 0x10), (9, 0x18),
                               (-1, 0xFD), (-2, 0xFB), (-3, 0xF8), (-4, 0xF5), (-6, 0xF0), (-9, 0xE8)] {
            assert_eq!(super::compensation_code(thirds), code, "{thirds}");
        }
    }
}
