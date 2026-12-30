// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! PTP operations through Windows' own driver for cameras (Windows Portable Devices).
//!
//! The driver keeps the USB session; an application passes a maker's operations through
//! its "MTP extension" commands: start the operation, move its data, end it and read the
//! camera's answer. An operation that was started is always ended, or the driver and the
//! camera would lose step.
use super::{Data, Found, Link, Maker};
use windows::{
    core::{Interface, GUID, HRESULT, PCWSTR, PWSTR},
    Win32::{
        Devices::PortableDevices::*,
        Foundation::PROPERTYKEY,
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, StructuredStorage::PROPVARIANT, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
    },
};

/// Block size when the driver does not suggest one.
const BLOCK: u32 = 256 << 10;
/// Announced by a camera that does not know the size yet.
const UNKNOWN_SIZE: u64 = 0xFFFF_FFFF;

fn text_of(error: windows::core::Error) -> String { format!("Windows: {} (0x{:08X})", error.message(), error.code().0) }

fn create<T: Interface>(class: &GUID) -> Result<T, String> {
    // SAFETY: in-process class of the system. An apartment already chosen on this
    // thread (webcams, Canon's kit) is kept: the call then answers an error, ignored.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).map_err(text_of)
    }
}

/// A string the system allocated for us.
fn take_text(text: PWSTR) -> String {
    if text.is_null() { return String::new(); }
    // SAFETY: NUL-terminated, allocated with CoTaskMemAlloc, freed once here.
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        copy
    }
}

/// Maker of a device from its Windows path (`\\?\usb#vid_04b0&pid_0444#…`).
fn maker_of(path: &str) -> Option<Maker> {
    let path = path.to_ascii_lowercase();
    if path.contains("vid_04b0") { Some(Maker::Nikon) } else if path.contains("vid_054c") { Some(Maker::Sony) } else { None }
}

/// Nikon and Sony devices plugged in, always in the same order.
pub(super) fn list() -> Result<Vec<Found>, String> {
    let manager: IPortableDeviceManager = create(&PortableDeviceManager)?;
    let mut found = Vec::new();
    // SAFETY: the first call asks how many; the second fills that many pointers, each
    // freed by `take_text`. Names are written into a buffer of the announced length.
    unsafe {
        manager.RefreshDeviceList().map_err(text_of)?;
        let mut count = 0u32;
        manager.GetDevices(std::ptr::null_mut(), &mut count).map_err(text_of)?;
        if count == 0 { return Ok(found); }
        let mut ids = vec![PWSTR::null(); count as usize];
        manager.GetDevices(ids.as_mut_ptr(), &mut count).map_err(text_of)?;
        for id in ids {
            let path = take_text(id);
            let Some(maker) = maker_of(&path) else { continue };
            let wide = wide(&path);
            let id = PCWSTR(wide.as_ptr());
            let mut name = [0u16; 128];
            let mut length = name.len() as u32;
            let mut read = manager.GetDeviceFriendlyName(id, PWSTR(name.as_mut_ptr()), &mut length).is_ok();
            if !read {
                length = name.len() as u32;
                read = manager.GetDeviceDescription(id, PWSTR(name.as_mut_ptr()), &mut length).is_ok();
            }
            let end = name.iter().position(|&unit| unit == 0).unwrap_or(name.len());
            found.push(Found { maker, name: if read { String::from_utf16_lossy(&name[..end]).trim().to_owned() } else { String::new() }, path });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }

pub(super) struct Wpd { device: IPortableDevice }

impl Wpd {
    pub(super) fn open(path: &str) -> Result<Self, String> {
        let client: IPortableDeviceValues = create(&PortableDeviceValues)?;
        let device: IPortableDevice = create(&PortableDeviceFTM)?;
        let (path, name) = (wide(path), wide("BoothSoft"));
        // SAFETY: strings and values outlive the calls.
        unsafe {
            client.SetStringValue(&WPD_CLIENT_NAME, PCWSTR(name.as_ptr())).map_err(text_of)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1).map_err(text_of)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0).map_err(text_of)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0).map_err(text_of)?;
            device.Open(PCWSTR(path.as_ptr()), &client).map_err(text_of)?;
        }
        Ok(Self { device })
    }

    /// Sends one of the driver's commands and checks that the driver carried it out.
    fn command(&self, key: &PROPERTYKEY, fill: impl FnOnce(&IPortableDeviceValues) -> windows::core::Result<()>) -> Result<IPortableDeviceValues, String> {
        let values: IPortableDeviceValues = create(&PortableDeviceValues)?;
        // SAFETY: values owned by this function; the driver's answer is returned.
        unsafe {
            values.SetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY, &key.fmtid).map_err(text_of)?;
            values.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, key.pid).map_err(text_of)?;
            fill(&values).map_err(text_of)?;
            let results = self.device.SendCommand(0, &values).map_err(text_of)?;
            let outcome: HRESULT = results.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT).map_err(text_of)?;
            outcome.ok().map_err(text_of)?;
            Ok(results)
        }
    }

    /// Reads `total` bytes, or until a short block when the camera did not say how many.
    fn receive(&self, context: PCWSTR, total: Option<u64>, block: u32, out: &mut Vec<u8>) -> Result<(), String> {
        out.reserve(total.map_or(0, |total| total.min(64 << 20) as usize));
        while total.is_none_or(|total| (out.len() as u64) < total) {
            let wanted = total.map_or(block, |total| (total - out.len() as u64).min(block.into()) as u32);
            let room = vec![0u8; wanted as usize];
            // SAFETY: the driver copies `room`; the bytes come back in a new allocation, freed here.
            let got = unsafe {
                let results = self.command(&WPD_COMMAND_MTP_EXT_READ_DATA, |values| {
                    values.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, context)?;
                    values.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &room)?;
                    values.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ, wanted)
                })?;
                let (mut bytes, mut length) = (std::ptr::null_mut::<u8>(), 0u32);
                results.GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut bytes, &mut length).map_err(text_of)?;
                // The buffer keeps the size asked for; only this many bytes are the camera's.
                let read = results.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ).unwrap_or(length).min(length);
                if !bytes.is_null() {
                    out.extend_from_slice(std::slice::from_raw_parts(bytes, read as usize));
                    CoTaskMemFree(Some(bytes as *const _));
                }
                read
            };
            if total.is_none() && got < wanted { break; }
            if got == 0 { return Err("transfer cut short".into()); }
        }
        Ok(())
    }

    fn send(&self, context: PCWSTR, bytes: &[u8]) -> Result<(), String> {
        // SAFETY: the driver copies the buffer during the call.
        self.command(&WPD_COMMAND_MTP_EXT_WRITE_DATA, |values| unsafe {
            values.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, context)?;
            values.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE, bytes.len() as u32)?;
            values.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, bytes)
        }).map(|_| ())
    }
}

impl Link for Wpd {
    fn run(&mut self, operation: u16, params: &[u32], data: Data<'_>) -> Result<u16, String> {
        let list: IPortableDevicePropVariantCollection = create(&PortableDevicePropVariantCollection)?;
        // SAFETY: the collection copies each value.
        for &param in params { unsafe { list.Add(&PROPVARIANT::from(param)) }.map_err(text_of)?; }
        let key = match &data {
            Data::None => &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE,
            Data::Send(_) => &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE,
            Data::Receive(_) => &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ,
        };
        // SAFETY: plain values, copied by the driver.
        let started = self.command(key, |values| unsafe {
            values.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, operation.into())?;
            values.SetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS, &list)?;
            if let Data::Send(bytes) = &data { values.SetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE, bytes.len() as u64)?; }
            Ok(())
        })?;
        // SAFETY: reads of the driver's answer.
        let number = |results: &IPortableDeviceValues, key: &PROPERTYKEY| unsafe { results.GetUnsignedIntegerValue(key) };
        if matches!(data, Data::None) {
            return number(&started, &WPD_PROPERTY_MTP_EXT_RESPONSE_CODE).map(|code| code as u16).map_err(text_of);
        }
        // SAFETY: as above.
        let context = wide(&take_text(unsafe { started.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT) }.map_err(text_of)?));
        let context = PCWSTR(context.as_ptr());
        let moved = match data {
            Data::Receive(out) => {
                let block = number(&started, &WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE).ok().filter(|&size| size > 0).unwrap_or(BLOCK);
                // Documented as 64 bits, 32 in Microsoft's own sample: both are read.
                let size = &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE;
                // SAFETY: read of the driver's answer.
                match unsafe { started.GetUnsignedLargeIntegerValue(size) }.or_else(|_| number(&started, size).map(u64::from)) {
                    // No data: the camera refused, its answer says why.
                    Ok(0) => Ok(()),
                    Ok(UNKNOWN_SIZE) => self.receive(context, None, block, out),
                    Ok(total) => self.receive(context, Some(total), block, out),
                    Err(error) => Err(text_of(error)),
                }
            }
            Data::Send(bytes) => self.send(context, bytes),
            Data::None => Ok(()),
        };
        // SAFETY: the string outlives the call.
        let ended = self.command(&WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, |values| unsafe { values.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, context) });
        moved?;
        number(&ended?, &WPD_PROPERTY_MTP_EXT_RESPONSE_CODE).map(|code| code as u16).map_err(text_of)
    }
}

impl Drop for Wpd {
    // SAFETY: last call on the device.
    fn drop(&mut self) { unsafe { let _ = self.device.Close(); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makers_are_told_by_their_usb_number() {
        assert_eq!(maker_of(r"\\?\usb#vid_04b0&pid_0444#6001234#{6ac27878-a6fa-4155-ba85-f98f491d4f33}"), Some(Maker::Nikon));
        assert_eq!(maker_of(r"\\?\USB#VID_054C&PID_0E78#D0#{6ac27878-a6fa-4155-ba85-f98f491d4f33}"), Some(Maker::Sony));
        assert_eq!(maker_of(r"\\?\usb#vid_04a9&pid_32e1#6&1"), None, "Canon has its own kit");
    }

    /// The system's own containers, where they exist (not on every server edition).
    #[test]
    fn values_and_the_device_list_work_on_this_windows() {
        let Ok(values) = create::<IPortableDeviceValues>(&PortableDeviceValues) else { return };
        // SAFETY: values owned here.
        unsafe {
            let key = &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE;
            values.SetUnsignedLargeIntegerValue(key, 12).unwrap();
            assert_eq!(values.GetUnsignedLargeIntegerValue(key), Ok(12));
            assert!(values.GetUnsignedIntegerValue(key).is_err(), "a size in 64 bits is not read as 32");
        }
        let list: IPortableDevicePropVariantCollection = create(&PortableDevicePropVariantCollection).unwrap();
        // SAFETY: the collection copies the value.
        unsafe { list.Add(&PROPVARIANT::from(300u32)) }.unwrap();
        list_twice();
    }

    fn list_twice() {
        if let Ok(first) = list() { assert_eq!(list().map(|again| again.len()), Ok(first.len())); }
    }
}
