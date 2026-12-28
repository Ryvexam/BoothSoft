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

/// `kEdsSaveTo_Camera`: the only place movies can go.
pub const SAVE_TO_CAMERA: u32 = 1;
/// `kEdsPropID_Record`: movie recording, started and stopped by its value.
pub const PROP_RECORD: u32 = 0x0000_0510;
pub const RECORD_START: u32 = 4;
pub const RECORD_STOP: u32 = 0;
pub const PROP_WHITE_BALANCE: u32 = 0x0000_0106;
pub const PROP_PICTURE_STYLE: u32 = 0x0000_0114;
pub const PROP_METERING_MODE: u32 = 0x0000_0403;
/// Live-view magnification: 1 = whole picture, 5 = x5 (x10 is not honoured by every model).
pub const PROP_EVF_ZOOM: u32 = 0x0000_0507;
/// `Evf_AFMode_Live`: one focus point. Face detection forbids the magnified live view.
pub const EVF_AF_LIVE: u32 = 0x01;
/// Focus motor (`kEdsCameraCommand_DriveLensEvf`), live view on and lens switch on AF.
/// Parameter: 1..3 closer (small to large step), 0x8001..0x8003 farther.
pub const COMMAND_DRIVE_LENS: u32 = 0x0000_0103;

fn lookup(code: u32, table: &[(u32, &'static str)]) -> Option<&'static str> {
    table.iter().find(|(c, _)| *c == code).map(|(_, label)| *label)
}

/// « 100 », « 1250 »… `None` for a code without an ISO number (automatic is 0).
pub fn iso_label(code: u32) -> Option<String> {
    let offset = code.checked_sub(0x48)?;
    let stop = offset / 8;
    if stop > 10 { return None; }
    let value = match offset % 8 {
        0 => 100u32 << stop,
        3 => 125 << stop,
        5 if stop < 3 => 160 << stop,
        5 => 1250 << (stop - 3),
        _ => return None,
    };
    Some(value.to_string())
}

/// « 1/60 s », « 2 s »… (kit reference, Tv table). Bulb has no label: a booth cannot use it.
pub fn tv_label(code: u32) -> Option<String> {
    let text = lookup(code, &[
        (0x10, "30"), (0x13, "25"), (0x14, "20"), (0x15, "20"), (0x18, "15"), (0x1B, "13"), (0x1C, "10"), (0x1D, "10"),
        (0x20, "8"), (0x23, "6"), (0x24, "6"), (0x25, "5"), (0x28, "4"), (0x2B, "3.2"), (0x2C, "3"), (0x2D, "2.5"),
        (0x30, "2"), (0x33, "1.6"), (0x34, "1.5"), (0x35, "1.3"), (0x38, "1"), (0x3B, "0.8"), (0x3C, "0.7"), (0x3D, "0.6"),
        (0x40, "0.5"), (0x43, "0.4"), (0x44, "0.3"), (0x45, "0.3"), (0x48, "1/4"), (0x4B, "1/5"), (0x4C, "1/6"), (0x4D, "1/6"),
        (0x50, "1/8"), (0x53, "1/10"), (0x54, "1/10"), (0x55, "1/13"), (0x58, "1/15"), (0x5B, "1/20"), (0x5C, "1/20"), (0x5D, "1/25"),
        (0x60, "1/30"), (0x63, "1/40"), (0x64, "1/45"), (0x65, "1/50"), (0x68, "1/60"), (0x6B, "1/80"), (0x6C, "1/90"), (0x6D, "1/100"),
        (0x70, "1/125"), (0x73, "1/160"), (0x74, "1/180"), (0x75, "1/200"), (0x78, "1/250"), (0x7B, "1/320"), (0x7C, "1/350"), (0x7D, "1/400"),
        (0x80, "1/500"), (0x83, "1/640"), (0x84, "1/750"), (0x85, "1/800"), (0x88, "1/1000"), (0x8B, "1/1250"), (0x8C, "1/1500"), (0x8D, "1/1600"),
        (0x90, "1/2000"), (0x93, "1/2500"), (0x94, "1/3000"), (0x95, "1/3200"), (0x98, "1/4000"), (0x9B, "1/5000"), (0x9C, "1/6000"), (0x9D, "1/6400"), (0xA0, "1/8000"),
    ])?;
    Some(format!("{text} s"))
}

/// « f/5.6 »… (kit reference, Av table).
pub fn av_label(code: u32) -> Option<String> {
    let text = lookup(code, &[
        (0x08, "1"), (0x0B, "1.1"), (0x0C, "1.2"), (0x0D, "1.2"), (0x10, "1.4"), (0x13, "1.6"), (0x14, "1.8"), (0x15, "1.8"),
        (0x18, "2"), (0x1B, "2.2"), (0x1C, "2.5"), (0x1D, "2.5"), (0x20, "2.8"), (0x23, "3.2"), (0x24, "3.5"), (0x25, "3.5"),
        (0x28, "4"), (0x2B, "4.5"), (0x2C, "4.5"), (0x2D, "5"), (0x30, "5.6"), (0x33, "6.3"), (0x34, "6.7"), (0x35, "7.1"),
        (0x38, "8"), (0x3B, "9"), (0x3C, "9.5"), (0x3D, "10"), (0x40, "11"), (0x43, "13"), (0x44, "13"), (0x45, "14"),
        (0x48, "16"), (0x4B, "18"), (0x4C, "19"), (0x4D, "20"), (0x50, "22"), (0x53, "25"), (0x54, "27"), (0x55, "29"), (0x58, "32"),
        (0x5B, "36"), (0x5C, "38"), (0x5D, "40"), (0x60, "45"),
    ])?;
    Some(format!("f/{text}"))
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
/// A file appeared on the camera's card (a movie, once stopped).
pub const OBJECT_EVENT_DIR_ITEM_CREATED: u32 = 0x0000_0204;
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
            pub(super) movies: Option<super::movie::MovieApi>,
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
                    let movies = super::movie::MovieApi::load(&library);
                    Ok(Self { _library: library, $( $name, )* EdsGetEvent, movies })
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
    fn labels_follow_the_kit_tables() {
        assert_eq!([0x48, 0x4B, 0x4D, 0x50, 0x60, 0x65, 0x68, 0x78].map(|c| super::iso_label(c).unwrap_or_default()),
            ["100", "125", "160", "200", "800", "1250", "1600", "6400"]);
        assert_eq!([0x00, 0x49, 0x28].map(super::iso_label), [None, None, None]);
        assert_eq!(super::tv_label(super::TV_BASE).as_deref(), Some("1/60 s"));
        assert_eq!(super::tv_label(0x0C), None, "bulb");
        assert_eq!(super::av_label(0x30).as_deref(), Some("f/5.6"));
    }
    #[test]
    fn compensation_codes_match_the_kit_reference() {
        for (thirds, code) in [(0, 0x00), (1, 0x03), (2, 0x05), (3, 0x08), (4, 0x0B), (5, 0x0D), (6, 0x10), (9, 0x18),
                               (-1, 0xFD), (-2, 0xFB), (-3, 0xF8), (-4, 0xF5), (-6, 0xF0), (-9, 0xE8)] {
            assert_eq!(super::compensation_code(thirds), code, "{thirds}");
        }
    }
}
