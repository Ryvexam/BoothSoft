// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Single-flight image encoding worker.
//!
//! Full-resolution JPEG encoding and frame compositing never run on egui's UI
//! thread. The bounded queue prevents a burst of captures from exhausting RAM.
use crate::{camera::Captured, collage::Collage, compositor, effects::{self, PhotoFilter}, image_io};
use image::RgbImage;
use std::{
    fs,
    io,
    path::{Path, PathBuf},
    sync::{mpsc::{self, Receiver, SyncSender, TrySendError}, Arc},
    thread,
};

/// Longest edge of the review preview: the review screen shows the print at
/// ~80 % of the screen height, sharp up to 1080p.
pub const PREVIEW_EDGE: u32 = 1600;

pub struct PhotoCommand {
    pub session_id: String,
    /// The capture: decoded pixels, or the camera's own JPEG file.
    pub image: Captured,
    pub filter: PhotoFilter,
    pub frame: Option<compositor::FrameRef>,
    pub original: PathBuf,
    pub framed: PathBuf,
}

/// Several saved photos on one print.
pub struct CollageCommand {
    pub session_id: String,
    pub collage: Collage,
    pub original: PathBuf,
    pub framed: PathBuf,
}

enum Job { Photo(PhotoCommand), Collage(CollageCommand) }

pub struct PhotoResult {
    pub session_id: String,
    pub original: PathBuf,
    pub framed: PathBuf,
    pub preview: RgbImage,
    /// Tiny, smoothly upscaled copy used as the review screen's blurred backdrop.
    pub backdrop: RgbImage,
}

pub enum PhotoEvent {
    Saved(PhotoResult),
    Failed(String),
    Collage(Result<PhotoResult, String>),
}

pub struct PhotoWorker {
    jobs: SyncSender<Job>,
    pub results: Receiver<PhotoEvent>,
}

impl PhotoWorker {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        // At most one full-resolution capture can await processing.
        let (jobs, rx) = mpsc::sync_channel::<Job>(1);
        let (tx, results) = mpsc::channel::<PhotoEvent>();
        thread::Builder::new().name("bs-photo".into()).spawn(move || {
            while let Ok(job) = rx.recv() {
                let result = match job {
                    Job::Photo(job) => process(job).map_or_else(|error| PhotoEvent::Failed(error.to_string()), PhotoEvent::Saved),
                    Job::Collage(job) => PhotoEvent::Collage(process_collage(job).map_err(|error| error.to_string())),
                };
                if tx.send(result).is_err() { break; }
                wake();
            }
        }).expect("spawn worker thread");
        Self { jobs, results }
    }

    pub fn submit(&self, job: PhotoCommand) -> Result<(), &'static str> { self.send(Job::Photo(job)) }

    pub fn submit_collage(&self, job: CollageCommand) -> Result<(), &'static str> { self.send(Job::Collage(job)) }

    fn send(&self, job: Job) -> Result<(), &'static str> {
        self.jobs.try_send(job).map_err(|error| match error {
            TrySendError::Full(_) => "Photo processor is busy",
            TrySendError::Disconnected(_) => "Photo processor is unavailable",
        })
    }
}

fn process(job: PhotoCommand) -> io::Result<PhotoResult> {
    let (mut image, camera_file) = match job.image {
        Captured::Rgb(image) => (image, None),
        Captured::Jpeg(file) => {
            // Decode only what the print needs: the whole print (the photo covers it under
            // the frame), or the review preview when there is no frame.
            let need = job.frame.as_ref().map_or(image_io::MinSize::LongEdge(PREVIEW_EDGE),
                |frame| image_io::MinSize::Cover(frame.width, frame.height));
            (image_io::decode_jpeg_at_least(&file, need)?, Some(file))
        }
    };
    match camera_file {
        // The camera's file is the original, byte for byte: no second compression.
        Some(file) if job.filter == PhotoFilter::Original => write_file(&job.original, &file)?,
        _ => {
            effects::apply_in_place(&mut image, job.filter);
            save_jpeg(&job.original, &image, 92)?;
        }
    }
    // No frame: reuse the original encoded JPEG, saving a second expensive
    // JPEG pass and its temporary RGB allocation. Real camera frames move into
    // the compositor, which only reallocates when dimensions must change.
    let has_frame = job.frame.is_some();
    let composed = match job.frame.as_ref() {
        Some(frame) => frame.compose(image).inspect_err(|_| { let _ = fs::remove_file(&job.original); })?,
        None => image,
    };
    let framed_write = if has_frame {
        save_jpeg(&job.framed, &composed, 94)
    } else {
        if let Some(parent) = job.framed.parent() { fs::create_dir_all(parent)?; }
        fs::copy(&job.original, &job.framed).map(|_| ())
    };
    if let Err(error) = framed_write {
        let _ = fs::remove_file(&job.original);
        return Err(error);
    }
    Ok(finished(job.session_id, job.original, job.framed, composed))
}

/// The collage is stored like any photo (original and print, here the same picture), so
/// maintenance, exports, the USB copy and the online gallery handle it without knowing.
fn process_collage(job: CollageCommand) -> io::Result<PhotoResult> {
    let sheet = job.collage.compose()?;
    save_jpeg(&job.framed, &sheet, 94)?;
    if let Err(error) = fs::copy(&job.framed, &job.original) {
        for file in [&job.framed, &job.original] { let _ = fs::remove_file(file); }
        return Err(error);
    }
    Ok(finished(job.session_id, job.original, job.framed, sheet))
}

fn finished(session_id: String, original: PathBuf, framed: PathBuf, composed: RgbImage) -> PhotoResult {
    // The on-screen preview never needs print resolution. Downscale here, on the
    // worker, so the UI thread uploads a small texture and holds no 6 MB bitmap.
    // A "blurred" backdrop for free: average down to 32 px, then upscale to 256 px
    // with a smooth filter; the GPU stretches it to the screen.
    let backdrop = compositor::smooth_backdrop(&composed);
    let preview = compositor::fit_within(&composed, PREVIEW_EDGE).unwrap_or(composed);
    PhotoResult { session_id, original, framed, preview, backdrop }
}

fn save_jpeg(path: &Path, image: &RgbImage, quality: u8) -> io::Result<()> {
    write_file(path, &image_io::encode_jpeg(image.as_raw(), image.width(), image.height(), quality)?)
}

/// Writes next to the destination, then renames: a photo file that exists is complete.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let tmp = path.with_extension("jpg.tmp");
    // The file must be closed before replacing the destination: Windows cannot
    // reliably rename an open file.
    if let Err(error) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_jpeg_replace_cleans_up_temporary_file() {
        let root = std::env::temp_dir().join(format!("boothsoft-jpeg-{}-{}",
            std::process::id(), std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&root).unwrap();
        let output = root.join("photo.jpg");
        fs::create_dir(&output).unwrap();
        let image = RgbImage::from_pixel(8, 8, image::Rgb([80, 90, 100]));
        assert!(save_jpeg(&output, &image, 90).is_err());
        assert!(!output.with_extension("jpg.tmp").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_camera_file_is_kept_untouched_as_the_original() {
        let root = std::env::temp_dir().join(format!("boothsoft-photo-worker-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // A "camera file" much larger than the review preview needs.
        let shot = RgbImage::from_fn(4000, 2664, |x, y| image::Rgb([(x / 16) as u8, (y / 11) as u8, 120]));
        let file = image_io::encode_jpeg(shot.as_raw(), 4000, 2664, 90).unwrap();
        let job = |filter, name: &str| PhotoCommand {
            session_id: "test".into(), image: Captured::Jpeg(file.clone()), filter, frame: None,
            original: root.join(format!("{name}-original.jpg")), framed: root.join(format!("{name}-framed.jpg")),
        };
        let result = process(job(PhotoFilter::Original, "plain")).unwrap();
        assert_eq!(fs::read(&result.original).unwrap(), file, "original = the camera's bytes");
        assert_eq!(fs::read(&result.framed).unwrap(), file);
        // Decoded at half size (2000x1332 covers the 1600 px preview), then fitted.
        assert_eq!(result.preview.dimensions(), (1600, 1066));
        // With a filter the original is the filtered photo, so it is encoded again.
        let filtered = process(job(PhotoFilter::ALL.into_iter().find(|f| *f != PhotoFilter::Original).unwrap(), "filtered")).unwrap();
        assert_ne!(fs::read(&filtered.original).unwrap(), file);
        assert_eq!(image::open(&filtered.original).unwrap().width(), 2000);
        // A file cut short is refused, nothing is left behind.
        let cut = PhotoCommand { image: Captured::Jpeg(file[..file.len() / 2].to_vec()), ..job(PhotoFilter::Original, "cut") };
        assert!(process(cut).is_err());
        assert!(!root.join("cut-original.jpg").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_capture_produces_original_framed_and_preview_files() {
        let root = std::env::temp_dir().join(format!("boothsoft-photo-worker-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let original = root.join("original.jpg");
        let framed = root.join("framed.jpg");
        let result = process(PhotoCommand {
            session_id: "test".into(),
            image: Captured::Rgb(RgbImage::from_pixel(64, 48, image::Rgb([100, 120, 130]))),
            filter: PhotoFilter::Original,
            frame: None,
            original: original.clone(),
            framed: framed.clone(),
        }).unwrap();
        assert_eq!(result.preview.dimensions(), (64, 48));
        assert!(original.is_file());
        assert!(framed.is_file());
        assert!(!original.with_extension("jpg.tmp").exists());
        assert!(!framed.with_extension("jpg.tmp").exists());
        assert_eq!(fs::read(&original).unwrap(), fs::read(&framed).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}
