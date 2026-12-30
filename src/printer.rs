// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Native printer submission on a dedicated thread.
//!
//! A successful OS spool call is only an *acceptance*, not proof that paper was
//! printed. The durable print ledger remains pending until human verification
//! or a future driver-specific completion signal.
use crate::printer_models::{self, PaperSize, PrinterModel};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc::{self, Receiver, SyncSender, TrySendError}, Arc},
    thread,
};

pub struct PrintRequest {
    pub job_id: String,
    pub printer: String,
    pub jpeg: PathBuf,
}

pub enum PrintEvent {
    Submitted { job_id: String, spooler_id: String },
    Failed { job_id: String, reason: String },
}

pub struct PrinterWorker {
    tx: SyncSender<PrintRequest>,
    pub events: Receiver<PrintEvent>,
}

impl PrinterWorker {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, requests) = mpsc::sync_channel::<PrintRequest>(2);
        let (reply, events) = mpsc::channel();
        thread::Builder::new().name("bs-printer".into()).spawn(move || {
            while let Ok(request) = requests.recv() {
                let job_id = request.job_id.clone();
                let result = submit(&request.printer, &request.jpeg).map(|spooler_id| {
                    PrintEvent::Submitted { job_id: job_id.clone(), spooler_id }
                }).unwrap_or_else(|error| PrintEvent::Failed {
                    job_id, reason: error.to_string(),
                });
                if reply.send(result).is_err() { break; }
                wake();
            }
        }).expect("spawn worker thread");
        Self { tx, events }
    }

    pub fn queue(&self, request: PrintRequest) -> Result<(), &'static str> {
        self.tx.try_send(request).map_err(|error| match error {
            TrySendError::Full(_) => "Printer queue is full",
            TrySendError::Disconnected(_) => "Printer worker is unavailable",
        })
    }
}

/// Discover installed OS print queues, not physical USB connections.
/// Calling this on demand avoids background polling of drivers/spoolers.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn list_printers() -> std::io::Result<Vec<String>> {
    use std::io;
    let output = Command::new("lpstat").arg("-p").env("LC_ALL", "C").output()?;
    if !output.status.success() {
        return Err(io::Error::other("CUPS printer enumeration failed"));
    }
    let mut printers: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("printer "))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| valid_printer_name(name))
        .take(128)
        .map(ToOwned::to_owned)
        .collect();
    printers.sort_unstable();
    printers.dedup();
    Ok(printers)
}

#[cfg(target_os = "windows")]
pub fn list_printers() -> std::io::Result<Vec<String>> {
    use std::{io, mem, ptr, slice};
    use windows_sys::Win32::Graphics::Printing::{
        EnumPrintersW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_4W,
    };
    const LEVEL: u32 = 4;
    const MAX_BUFFER: usize = 8 * 1024 * 1024;
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut needed = 0;
    let mut count = 0;
    // SAFETY: Windows writes required size and count to valid stack pointers.
    unsafe { EnumPrintersW(flags, ptr::null(), LEVEL, ptr::null_mut(), 0, &mut needed, &mut count); }
    if needed == 0 { return Ok(Vec::new()); }
    if needed as usize > MAX_BUFFER {
        return Err(io::Error::other("Printer enumeration buffer exceeds limit"));
    }
    // Use usize storage to guarantee alignment for PRINTER_INFO_4W.
    let word_size = mem::size_of::<usize>();
    let mut words = vec![0usize; (needed as usize).div_ceil(word_size)];
    let capacity = (words.len() * word_size) as u32;
    let data = words.as_mut_ptr().cast::<u8>();
    // SAFETY: `words` remains alive and aligned until all names are copied.
    // EnumPrintersW writes at most `capacity` bytes into this owned allocation.
    let success = unsafe {
        EnumPrintersW(flags, ptr::null(), LEVEL, data, capacity, &mut needed, &mut count)
    };
    if success == 0 { return Err(io::Error::last_os_error()); }
    if count as usize > capacity as usize / mem::size_of::<PRINTER_INFO_4W>() {
        return Err(io::Error::other("Invalid printer count"));
    }
    // SAFETY: The buffer is aligned and each item is filled by the Windows API.
    let records = unsafe { slice::from_raw_parts(data.cast::<PRINTER_INFO_4W>(), count as usize) };
    let mut printers = Vec::new();
    for record in records.iter().take(128) {
        let ptr = record.pPrinterName;
        if ptr.is_null() { continue; }
        // SAFETY: Windows returns a null-terminated name. Bound scanning to
        // 512 UTF-16 units to avoid unbounded allocations from corrupt data.
        let mut len = 0usize;
        unsafe { while len < 512 && *ptr.add(len) != 0 { len += 1; } }
        if len == 512 { continue; }
        // SAFETY: Units [0,len) were accessed during the bounded scan above.
        let name = String::from_utf16_lossy(unsafe { slice::from_raw_parts(ptr, len) });
        if valid_printer_name(&name) { printers.push(name); }
    }
    printers.sort_unstable();
    printers.dedup();
    Ok(printers)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn list_printers() -> std::io::Result<Vec<String>> { Ok(Vec::new()) }

/// The operating system's default print queue, used when no printer was chosen
/// in maintenance: printing works out of the box on a configured machine.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn default_printer() -> Option<String> {
    let output = Command::new("lpstat").arg("-d").env("LC_ALL", "C").output().ok()?;
    if !output.status.success() { return None; }
    String::from_utf8_lossy(&output.stdout).lines()
        .find_map(|line| line.strip_prefix("system default destination:"))
        .map(|name| name.trim().to_owned())
        .filter(|name| valid_printer_name(name))
}

#[cfg(target_os = "windows")]
pub fn default_printer() -> Option<String> {
    use windows_sys::Win32::Graphics::Printing::GetDefaultPrinterW;
    let mut buffer = [0u16; 512];
    let mut len = buffer.len() as u32;
    // SAFETY: `buffer` holds `len` UTF-16 units; Windows writes a NUL-terminated
    // name and updates `len` (including the terminator) on success.
    let ok = unsafe { GetDefaultPrinterW(buffer.as_mut_ptr(), &mut len) };
    if ok == 0 || len == 0 || len as usize > buffer.len() { return None; }
    let name = String::from_utf16_lossy(&buffer[..len as usize - 1]);
    valid_printer_name(&name).then_some(name)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn default_printer() -> Option<String> { None }

/// Name of the driver behind a print queue: tells the model of a renamed queue.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn driver_name(printer: &str) -> Option<String> {
    cups_attribute(printer, "printer-make-and-model")
}

/// One attribute of a CUPS queue, from `lpoptions -p NAME`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn cups_attribute(printer: &str, key: &str) -> Option<String> {
    if !valid_printer_name(printer) { return None; }
    let output = Command::new("lpoptions").args(["-p", printer]).env("LC_ALL", "C").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    attribute_value(&text, key)
}

/// `key=value` or `key='several words'` in the answer of `lpoptions`.
#[cfg_attr(windows, allow(dead_code))]
fn attribute_value(text: &str, key: &str) -> Option<String> {
    let value = text.split_once(&format!("{key}="))?.1;
    let value = match value.strip_prefix('\'') {
        Some(quoted) => quoted.split('\'').next()?,
        None => value.split_whitespace().next()?,
    };
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(target_os = "windows")]
pub fn driver_name(printer: &str) -> Option<String> { windows_gdi::queue_info(printer).map(|info| info.0) }

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn driver_name(_printer: &str) -> Option<String> { None }

/// The photo printer model behind a queue, when the booth knows it.
pub fn model_of(printer: &str) -> Option<&'static PrinterModel> {
    printer_models::recognise(&[printer]).or_else(|| printer_models::recognise(&[&driver_name(printer)?]))
}

/// The paper size asked for with each print on a known photo printer: its plain 10×15
/// when the driver was left on another size. `None`: the driver's own setting is used.
pub fn paper_for(printer: &str) -> Option<PaperSize> {
    model_of(printer)?;
    #[cfg(target_os = "windows")]
    let (papers, current) = windows_gdi::papers(printer)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let (papers, current) = {
        let output = Command::new("lpoptions").args(["-p", printer, "-l"]).env("LC_ALL", "C").output().ok()?;
        cups_papers(&String::from_utf8_lossy(&output.stdout))
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let (papers, current): (Vec<PaperSize>, Option<String>) = (Vec::new(), None);
    printer_models::choose_paper(&papers, current.as_deref()).cloned()
}

/// Paper sizes in `lpoptions -l` (`PageSize/Media Size: B7 *w288h432 4x6 …`), and the
/// current one. Sizes are written in points (`w288h432`) or inches (`4x6`).
#[cfg_attr(windows, allow(dead_code))]
fn cups_papers(options: &str) -> (Vec<PaperSize>, Option<String>) {
    let Some(line) = options.lines().find(|line| line.starts_with("PageSize")) else { return (Vec::new(), None) };
    let mut current = None;
    let papers = line.split_once(':').map_or("", |(_, sizes)| sizes).split_whitespace().map(|word| {
        let id = word.trim_start_matches('*');
        if word.starts_with('*') { current = Some(id.to_owned()); }
        let (points, body, mark) = match id.strip_prefix('w') { Some(rest) => (true, rest, 'h'), None => (false, id, 'x') };
        let number = |text: &str| -> f32 { text.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().trim_end_matches('.').parse().unwrap_or(0.0) };
        let (width, height) = body.split_once(mark).map_or((0.0, 0.0), |(w, h)| (number(w), number(h)));
        let tenths = |v: f32| (v * if points { 254.0 / 72.0 } else { 254.0 }).round() as i32;
        PaperSize { id: id.to_owned(), name: id.to_owned(), width: tenths(width), height: tenths(height) }
    }).collect();
    (papers, current)
}

/// The job number in the answer of `lp` (`request id is DNP-QW410-42 (1 file(s))`).
#[cfg_attr(windows, allow(dead_code))]
fn cups_job_id(answer: &str) -> Option<u32> {
    answer.split("request id is ").nth(1)?.split_whitespace().next()?.rsplit('-').next()?.parse().ok()
}

/// Where the print goes on the page (x, y, width, height in device pixels):
/// the whole page when the proportions match within 2 % (borderless prints),
/// otherwise as large as possible, centred, never distorted.
#[cfg_attr(not(windows), allow(dead_code))]
fn fit_on_page(width: u32, height: u32, page_width: i32, page_height: i32) -> (i32, i32, i32, i32) {
    if width == 0 || height == 0 || page_width <= 0 || page_height <= 0 { return (0, 0, page_width, page_height); }
    let image = f64::from(width) / f64::from(height);
    let page = f64::from(page_width) / f64::from(page_height);
    if (image / page - 1.0).abs() <= 0.02 { return (0, 0, page_width, page_height); }
    let scale = (f64::from(page_width) / f64::from(width)).min(f64::from(page_height) / f64::from(height));
    let (w, h) = ((f64::from(width) * scale).round() as i32, (f64::from(height) * scale).round() as i32);
    ((page_width - w) / 2, (page_height - h) / 2, w, h)
}

/// Printer names are always passed as one argument, never through a shell.
/// The configured printer is an administrator-controlled setting.
pub fn valid_printer_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && !value.starts_with('-')
        && !value.chars().any(char::is_control)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn submit(printer: &str, jpeg: &Path) -> std::io::Result<String> {
    use std::io;
    if !valid_printer_name(printer) || jpeg.extension().is_none_or(|ext| ext != "jpg") || !jpeg.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid printer or JPEG"));
    }
    // CUPS: one immutable JPEG, one copy, a chosen administrator-controlled queue.
    // fit-to-page keeps the proportions; CUPS turns a portrait print onto
    // landscape paper by itself (orientation left to auto).
    let mut command = Command::new("lp");
    command.args(["-d", printer, "-n", "1", "-o", "fit-to-page"]);
    // Photo printers: no white line at the edges when the page is 1 % longer than the print.
    if model_of(printer).is_some() { command.args(["-o", "print-scaling=fill"]); }
    if let Some(paper) = paper_for(printer) {
        crate::log::info(format!("Printer {printer}: 4x6 paper chosen for this print ({})", paper.name));
        command.arg("-o").arg(format!("PageSize={}", paper.id));
    }
    let result = command.arg("--").arg(jpeg).env("LC_ALL", "C").output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!("CUPS rejected job: {}",
            String::from_utf8_lossy(&result.stderr).chars().take(240).collect::<String>())));
    }
    // The bare number lets the booth follow the job in the queue, as on Windows.
    let message = String::from_utf8_lossy(&result.stdout);
    Ok(cups_job_id(&message).map_or_else(|| message.chars().take(120).collect(), |id| id.to_string()))
}

#[cfg(target_os = "windows")]
fn submit(printer: &str, jpeg: &Path) -> std::io::Result<String> {
    windows_gdi::submit(printer, jpeg)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn submit(_printer: &str, _jpeg: &Path) -> std::io::Result<String> {
    Err(std::io::Error::other("No printing backend for this platform"))
}

#[cfg(target_os = "windows")]
mod windows_gdi {
    use super::valid_printer_name;
    use crate::image_io;
    use std::{io, iter, mem, path::Path, ptr};
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CreateDCW, DeleteDC,
        DIB_RGB_COLORS, GetDeviceCaps, HORZRES, SRCCOPY, StretchDIBits, VERTRES,
    };
    // Print jobs (StartDoc…) live in the XPS print module of windows-sys.
    use windows_sys::Win32::Storage::Xps::{AbortDoc, DeviceCapabilitiesW, DC_PAPERNAMES, DC_PAPERS, DC_PAPERSIZE, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::{
            Gdi::{DEVMODEW, DM_FORMNAME, DM_IN_BUFFER, DM_OUT_BUFFER, DM_PAPERLENGTH, DM_PAPERSIZE, DM_PAPERWIDTH},
            Printing::{ClosePrinter, DocumentPropertiesW, GetPrinterW, OpenPrinterW, PRINTER_HANDLE, PRINTER_INFO_2W},
        },
    };
    use crate::printer_models::PaperSize;

    fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain(iter::once(0)).collect() }

    fn until_nul(units: &[u16]) -> String {
        String::from_utf16_lossy(&units[..units.iter().position(|u| *u == 0).unwrap_or(units.len())])
    }

    /// An open print queue, closed when dropped.
    struct Queue(PRINTER_HANDLE);
    impl Queue {
        fn open(printer: &str) -> Option<Self> {
            if !valid_printer_name(printer) { return None; }
            let name = wide(printer);
            // SAFETY: NUL-terminated name; the handle is written to a valid pointer.
            unsafe {
                let mut handle: PRINTER_HANDLE = mem::zeroed();
                (OpenPrinterW(name.as_ptr(), &mut handle, ptr::null()) != 0).then_some(Self(handle))
            }
        }
    }
    impl Drop for Queue {
        // SAFETY: the handle comes from OpenPrinterW and is closed once.
        fn drop(&mut self) { unsafe { ClosePrinter(self.0); } }
    }

    /// Driver name and port of a queue.
    pub fn queue_info(printer: &str) -> Option<(String, String)> {
        let queue = Queue::open(printer)?;
        // SAFETY: the word-aligned buffer has the size Windows asked for; the strings
        // point into it, are NUL-terminated and copied before it is freed.
        unsafe {
            let mut needed = 0u32;
            GetPrinterW(queue.0, 2, ptr::null_mut(), 0, &mut needed);
            if needed == 0 { return None; }
            let mut buffer = vec![0usize; (needed as usize).div_ceil(mem::size_of::<usize>())];
            let size = (buffer.len() * mem::size_of::<usize>()) as u32;
            if GetPrinterW(queue.0, 2, buffer.as_mut_ptr().cast(), size, &mut needed) == 0 { return None; }
            let info = &*buffer.as_ptr().cast::<PRINTER_INFO_2W>();
            let text = |p: *const u16| -> String {
                if p.is_null() { return String::new(); }
                let mut len = 0usize;
                while len < 256 && *p.add(len) != 0 { len += 1; }
                String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
            };
            Some((text(info.pDriverName), text(info.pPortName)))
        }
    }

    /// The driver's current settings for this user, in a word-aligned buffer (drivers
    /// store private data after the public structure).
    fn settings(queue: &Queue, name: &[u16]) -> Option<Vec<usize>> {
        // SAFETY: the first call only asks for the size; the second one fills a buffer of that size.
        unsafe {
            let size = DocumentPropertiesW(ptr::null_mut(), queue.0, name.as_ptr(), ptr::null_mut(), ptr::null(), 0);
            if size < mem::size_of::<DEVMODEW>() as i32 { return None; }
            let mut buffer = vec![0usize; (size as usize).div_ceil(mem::size_of::<usize>())];
            (DocumentPropertiesW(ptr::null_mut(), queue.0, name.as_ptr(), buffer.as_mut_ptr().cast(), ptr::null(), DM_OUT_BUFFER) >= 0).then_some(buffer)
        }
    }

    /// Paper sizes the driver offers, and the one it is set to.
    pub fn papers(printer: &str) -> Option<(Vec<PaperSize>, Option<String>)> {
        const NAME: usize = 64;
        let (_, port) = queue_info(printer)?;
        let (name, port) = (wide(printer), wide(&port));
        let queue = Queue::open(printer)?;
        let mode = settings(&queue, &name)?;
        // SAFETY: each buffer holds the number of items the driver announced for that
        // list; lists of different lengths are refused.
        unsafe {
            let ask = |what, out: *mut u16| DeviceCapabilitiesW(name.as_ptr(), port.as_ptr(), what, out, ptr::null());
            let count = ask(DC_PAPERS, ptr::null_mut());
            if !(1..=2048).contains(&count) || ask(DC_PAPERNAMES, ptr::null_mut()) != count || ask(DC_PAPERSIZE, ptr::null_mut()) != count { return None; }
            let count = count as usize;
            let mut ids = vec![0u16; count];
            let mut names = vec![0u16; count * NAME];
            let mut sizes = vec![POINT { x: 0, y: 0 }; count];
            if ask(DC_PAPERS, ids.as_mut_ptr()) < 1 || ask(DC_PAPERNAMES, names.as_mut_ptr()) < 1 || ask(DC_PAPERSIZE, sizes.as_mut_ptr().cast()) < 1 { return None; }
            let papers = (0..count).map(|i| PaperSize {
                id: ids[i].to_string(), name: until_nul(&names[i * NAME..(i + 1) * NAME]), width: sizes[i].x, height: sizes[i].y,
            }).collect();
            let mode = &*mode.as_ptr().cast::<DEVMODEW>();
            let current = (mode.dmFields & DM_PAPERSIZE != 0).then(|| (mode.Anonymous1.Anonymous1.dmPaperSize as u16).to_string());
            Some((papers, current))
        }
    }

    /// The driver's settings with another paper size, checked by the driver itself.
    /// `None` when it does not take it: the print then uses its own settings.
    fn with_paper(printer: &str, paper: &PaperSize) -> Option<Vec<usize>> {
        let id = paper.id.parse::<u16>().ok()? as i16;
        let name = wide(printer);
        let queue = Queue::open(printer)?;
        let mut buffer = settings(&queue, &name)?;
        // SAFETY: the buffer was sized and filled by the driver; it is both the input
        // and the output of the merge, as Windows allows.
        unsafe {
            let mode = buffer.as_mut_ptr().cast::<DEVMODEW>();
            (*mode).Anonymous1.Anonymous1.dmPaperSize = id;
            (*mode).dmFields = ((*mode).dmFields | DM_PAPERSIZE) & !(DM_PAPERLENGTH | DM_PAPERWIDTH | DM_FORMNAME);
            let merged = DocumentPropertiesW(ptr::null_mut(), queue.0, name.as_ptr(), mode, mode, DM_IN_BUFFER | DM_OUT_BUFFER);
            (merged >= 0 && (*mode).Anonymous1.Anonymous1.dmPaperSize == id).then_some(buffer)
        }
    }

    /// Convert the owned RGB JPEG buffer into a 24-bit DIB in place.
    /// A row may need up to three bytes of padding, but no second full-size
    /// RGB/BGR allocation is needed. Reverse row copying prevents overlap.
    fn into_padded_bgr(mut rgb: Vec<u8>, width: usize, height: usize) -> io::Result<(Vec<u8>, usize)> {
        let packed_stride = width.checked_mul(3).ok_or_else(|| io::Error::other("Invalid RGB width"))?;
        let row_stride = packed_stride.checked_add(3).ok_or_else(|| io::Error::other("Invalid RGB row"))? & !3;
        let expected = packed_stride.checked_mul(height).ok_or_else(|| io::Error::other("Invalid RGB size"))?;
        let padded = row_stride.checked_mul(height).ok_or_else(|| io::Error::other("Invalid DIB size"))?;
        if rgb.len() != expected { return Err(io::Error::other("RGB length mismatch")); }
        if row_stride != packed_stride {
            rgb.resize(padded, 0);
            for row in (0..height).rev() {
                let from = row * packed_stride;
                rgb.copy_within(from..from + packed_stride, row * row_stride);
            }
        }
        for row in rgb.chunks_exact_mut(row_stride) {
            for pixel in row[..packed_stride].chunks_exact_mut(3) {
                pixel.swap(0, 2);
            }
            row[packed_stride..].fill(0);
        }
        Ok((rgb, row_stride))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn rgb_to_bgr_handles_padded_and_unpadded_rows() {
            let (rgb, stride) = into_padded_bgr(vec![1, 2, 3, 4, 5, 6], 1, 2).unwrap();
            assert_eq!(stride, 4);
            assert_eq!(rgb, vec![3, 2, 1, 0, 6, 5, 4, 0]);
            let (rgb, stride) = into_padded_bgr(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 4, 1).unwrap();
            assert_eq!(stride, 12);
            assert_eq!(rgb, vec![3, 2, 1, 6, 5, 4, 9, 8, 7, 12, 11, 10]);
        }
    }

    /// Windows GDI prints a decoded top-down 24-bit DIB through the selected
    /// vendor driver; no ShellExecute, scripts or arbitrary commands.
    pub fn submit(printer: &str, jpeg: &Path) -> io::Result<String> {
        if !valid_printer_name(printer) || !jpeg.is_file() || jpeg.extension().is_none_or(|e| e != "jpg") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid printer or JPEG"));
        }
        // Page orientation is only known once the printer DC exists: rotated below if needed.
        let rgb = image_io::read_print_jpeg(jpeg)?;
        let driver: Vec<u16> = "WINSPOOL".encode_utf16().chain(iter::once(0)).collect();
        let name: Vec<u16> = printer.encode_utf16().chain(iter::once(0)).collect();
        // Left on another size (many drivers start on 9×13 or 15×20): 10×15 for this print only.
        let mode = super::paper_for(printer).and_then(|paper| {
            let mode = with_paper(printer, &paper);
            crate::log::info(format!("Printer {printer}: 4x6 paper {} ({})", if mode.is_some() { "chosen for this print" } else { "refused by the driver" }, paper.name));
            mode
        });
        let title: Vec<u16> = "BoothSoft Photo".encode_utf16().chain(iter::once(0)).collect();
        // SAFETY: All pointers refer to null-terminated strings or valid buffers
        // owned for the duration of the synchronous GDI submission. Only GDI
        // handles returned by CreateDCW are used, then released with DeleteDC.
        unsafe {
            let hdc = CreateDCW(driver.as_ptr(), name.as_ptr(), ptr::null(), mode.as_ref().map_or(ptr::null(), |m| m.as_ptr().cast()));
            if hdc.is_null() { return Err(io::Error::last_os_error()); }
            let doc = DOCINFOW {
                cbSize: mem::size_of::<DOCINFOW>() as i32,
                lpszDocName: title.as_ptr(),
                lpszOutput: ptr::null(),
                lpszDatatype: ptr::null(),
                fwType: 0,
            };
            let job = StartDocW(hdc, &doc);
            if job <= 0 {
                DeleteDC(hdc);
                return Err(io::Error::last_os_error());
            }
            let page_width = GetDeviceCaps(hdc, HORZRES as i32);
            let page_height = GetDeviceCaps(hdc, VERTRES as i32);
            // A portrait print on landscape paper (DNP QW410: 15×10) is turned a
            // quarter turn; never stretched out of proportion.
            let mut image = rgb;
            if (image.height() > image.width()) != (page_height > page_width) && page_width > 0 && page_height > 0 {
                image = image::imageops::rotate90(&image);
            }
            let (width, height) = image.dimensions();
            let (dest_x, dest_y, dest_w, dest_h) = super::fit_on_page(width, height, page_width, page_height);
            let (bgr, _) = match into_padded_bgr(image.into_raw(), width as usize, height as usize) {
                Ok(v) => v,
                Err(error) => { AbortDoc(hdc); DeleteDC(hdc); return Err(error); }
            };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down rows
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB,
                    biSizeImage: bgr.len() as u32,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [mem::zeroed()],
            };
            let ok = page_width > 0 && page_height > 0 && StartPage(hdc) > 0
                && StretchDIBits(hdc, dest_x, dest_y, dest_w, dest_h,
                    0, 0, width as i32, height as i32,
                    bgr.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY) > 0
                && EndPage(hdc) > 0 && EndDoc(hdc) > 0;
            if !ok { AbortDoc(hdc); }
            DeleteDC(hdc);
            if ok { Ok(job.to_string()) } else { Err(io::Error::other("GDI print submission failed")) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prints_keep_their_proportions() {
        // DNP 15×10 page, landscape print: full page.
        assert_eq!(fit_on_page(1800, 1200, 1844, 1240), (0, 0, 1844, 1240));
        // Square image on a 3:2 page: centred, not stretched.
        assert_eq!(fit_on_page(1000, 1000, 1800, 1200), (300, 0, 1200, 1200));
    }

    /// 10×15 page of each driver at 300 dpi: the print fills it, no white edge.
    #[test]
    fn prints_fill_the_page_of_every_known_printer() {
        for (page_w, page_h) in [(1844, 1240), (1864, 1228), (1852, 1232), (1852, 1226)] {
            assert_eq!(fit_on_page(1800, 1200, page_w, page_h), (0, 0, page_w, page_h));
            assert_eq!(fit_on_page(1200, 1800, page_h, page_w), (0, 0, page_h, page_w));
        }
    }

    #[test]
    fn cups_answers_are_read() {
        let (papers, current) = cups_papers("Resolution/Resolution: *300dpi\nPageSize/Media Size: *B7 w288h432-div2 w288h432 w432h576\n");
        assert_eq!(current.as_deref(), Some("B7"));
        assert_eq!(printer_models::choose_paper(&papers, current.as_deref()).map(|p| p.id.as_str()), Some("w288h432"));
        let (papers, current) = cups_papers("PageSize/Media Size: *5x7 4x6.Borderless 4x6\n");
        assert_eq!(printer_models::choose_paper(&papers, current.as_deref()).map(|p| p.id.as_str()), Some("4x6.Borderless"));
        assert_eq!(cups_job_id("request id is DNP-QW410-42 (1 file(s))\n"), Some(42));
        assert_eq!(cups_job_id("nothing"), None);
        let options = "printer-info=Borne printer-make-and-model='Citizen CX-02 - CUPS' printer-state-reasons=media-empty-error,cover-open-report";
        assert_eq!(attribute_value(options, "printer-make-and-model").as_deref(), Some("Citizen CX-02 - CUPS"));
        assert_eq!(attribute_value(options, "printer-state-reasons").as_deref(), Some("media-empty-error,cover-open-report"));
    }

    #[test]
    fn printer_names_reject_controls() {
        assert!(!valid_printer_name(""));
        assert!(!valid_printer_name("Printer\nInjected"));
        assert!(valid_printer_name("DNP DS620"));
    }
}
