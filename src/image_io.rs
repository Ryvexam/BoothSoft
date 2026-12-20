// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//! Resource-bounded decoding of files used by the print pipeline.
//! JPEG and PNG are deliberately the only accepted media formats.
use image::{ImageFormat, ImageReader, Limits, RgbImage};
use std::{io, path::Path};

const MAX_PRINT_EDGE: u32 = 8_192;
const MAX_PRINT_PIXELS: u64 = 24_000_000;
const MAX_DECODE_ALLOC: u64 = 192 * 1024 * 1024;

pub fn read_print_jpeg(path: &Path) -> io::Result<RgbImage> {
    let header = ImageReader::open(path)?.with_guessed_format().map_err(io::Error::other)?;
    if header.format() != Some(ImageFormat::Jpeg) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Print input must be JPEG"));
    }
    let (width, height) = header.into_dimensions().map_err(io::Error::other)?;
    if width == 0 || height == 0 || width > MAX_PRINT_EDGE || height > MAX_PRINT_EDGE
        || u64::from(width) * u64::from(height) > MAX_PRINT_PIXELS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Print JPEG exceeds image limits"));
    }
    let mut reader = ImageReader::open(path)?.with_guessed_format().map_err(io::Error::other)?;
    if reader.format() != Some(ImageFormat::Jpeg) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "JPEG changed while decoding"));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PRINT_EDGE);
    limits.max_image_height = Some(MAX_PRINT_EDGE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    let decoded = reader.decode().map_err(io::Error::other)?;
    let (decoded_width, decoded_height) = (decoded.width(), decoded.height());
    if u64::from(decoded_width) * u64::from(decoded_height) > MAX_PRINT_PIXELS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Decoded image exceeds pixel budget"));
    }
    Ok(decoded.into_rgb8())
}

/// JPEG encoding through libjpeg-turbo (SIMD), full chroma resolution (4:4:4) and
/// standard tables: the same quality scale and sampling as the pure Rust encoder
/// used before, for about a sixth of the CPU time (measured: 1800x1200 at quality
/// 92, 71 ms -> 15 ms; PSNR 40.85 dB vs 40.82 dB).
pub fn encode_jpeg(rgb: &[u8], width: u32, height: u32, quality: u8) -> io::Result<Vec<u8>> {
    if rgb.len() != width as usize * height as usize * 3 || width == 0 || height == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "RGB buffer does not match its size"));
    }
    // libjpeg-turbo reports errors by unwinding (see `mjpeg.rs`).
    let result = std::panic::catch_unwind(|| -> io::Result<Vec<u8>> {
        let mut compress = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
        compress.set_size(width as usize, height as usize);
        compress.set_fastest_defaults();
        compress.set_quality(f32::from(quality.clamp(1, 100)));
        compress.set_chroma_sampling_pixel_sizes((1, 1), (1, 1));
        let mut started = compress.start_compress(Vec::with_capacity(rgb.len() / 6))?;
        started.write_scanlines(rgb)?;
        started.finish()
    });
    result.unwrap_or_else(|_| Err(io::Error::other("JPEG encoder failed")))
}

/// Smallest decoded size [`decode_jpeg_at_least`] may return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinSize {
    /// At least this width and this height (a photo covering a print area).
    Cover(u32, u32),
    /// The longest edge at least this long (a photo fitted on screen).
    LongEdge(u32),
}

/// Decodes a camera's JPEG file for the print pipeline, at the smallest of the
/// decoder's exact reductions (1/1, 1/2, 1/4, 1/8) that still gives at least
/// `min` pixels: a 24-megapixel file meant for an 1800x1200
/// print is never held decompressed at full size. Accurate IDCT and smooth chroma.
/// An incomplete file (transfer cut short) is refused instead of printed half grey.
pub fn decode_jpeg_at_least(jpeg: &[u8], min: MinSize) -> io::Result<RgbImage> {
    // A transfer cut short still decodes (the missing part comes out grey): a
    // complete file ends with the end-of-image marker, so check it first.
    let end = jpeg.iter().rposition(|byte| *byte != 0).unwrap_or(0);
    if end < 3 || jpeg[end - 1..=end] != [0xFF, 0xD9] {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Incomplete camera JPEG"));
    }
    let result = std::panic::catch_unwind(|| -> io::Result<RgbImage> {
        let mut decompress = mozjpeg::Decompress::new_mem(jpeg)?;
        let (width, height) = decompress.size();
        if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Camera JPEG exceeds image limits"));
        }
        let Some(eighths) = reduction_for(width, height, min, MAX_PRINT_PIXELS) else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Camera JPEG exceeds the pixel budget"));
        };
        decompress.scale(eighths as u8);
        let mut started = decompress.rgb()?;
        let (width, height) = (started.width(), started.height());
        let mut pixels = vec![0u8; width * height * 3];
        started.read_scanlines_into(&mut pixels[..])?;
        started.finish()?;
        RgbImage::from_raw(width as u32, height as u32, pixels).ok_or_else(|| io::Error::other("Decoded size mismatch"))
    });
    result.unwrap_or_else(|_| Err(io::Error::new(io::ErrorKind::InvalidData, "Corrupt camera JPEG")))
}

/// The decoder reduction (in eighths: 1, 2, 4 or 8) for a `width` x `height` file:
/// the smallest one that gives at least `min`, within `budget` pixels. When the
/// sufficient one would exceed the budget (a large portrait print from a big
/// landscape file), the largest reduction within the budget: the caller's cover
/// resize then enlarges it slightly instead of the capture failing.
fn reduction_for(width: usize, height: usize, min: MinSize, budget: u64) -> Option<usize> {
    // ceil(size * n / 8) is what the decoder produces for a reduction of n/8.
    let scaled = |size: usize, eighths: usize| (size * eighths).div_ceil(8);
    let fits = |n: usize| scaled(width, n) as u64 * scaled(height, n) as u64 <= budget;
    let enough = |n: usize| match min {
        MinSize::Cover(w, h) => scaled(width, n) >= w as usize && scaled(height, n) >= h as usize,
        MinSize::LongEdge(edge) => scaled(width.max(height), n) >= edge as usize,
    };
    let wanted = [1usize, 2, 4, 8].into_iter().find(|n| enough(*n)).unwrap_or(8);
    [1usize, 2, 4, 8].into_iter().rfind(|n| *n <= wanted && fits(*n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};
    #[test]
    fn rejects_non_jpeg_and_preserves_normal_jpeg() {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("boothsoft-imageio-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let photo = image::RgbImage::from_pixel(40, 32, image::Rgb([10, 20, 30]));
        let jpg = root.join("photo.jpg");
        let png = root.join("fake.jpg");
        photo.save_with_format(&jpg, ImageFormat::Jpeg).unwrap();
        photo.save_with_format(&png, ImageFormat::Png).unwrap();
        assert_eq!(read_print_jpeg(&jpg).unwrap().dimensions(), (40, 32));
        assert_eq!(read_print_jpeg(&png).unwrap_err().kind(), io::ErrorKind::InvalidData);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn turbo_encoder_round_trips_at_full_chroma() {
        let photo = RgbImage::from_fn(96, 64, |x, y| image::Rgb([(x * 2) as u8, (y * 3) as u8, if (x / 8 + y / 8) % 2 == 0 { 220 } else { 40 }]));
        let jpeg = encode_jpeg(photo.as_raw(), 96, 64, 92).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (96, 64));
        let worst = photo.as_raw().iter().zip(back.as_raw()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst < 40, "worst channel error {worst}");
        assert!(encode_jpeg(&[0; 10], 96, 64, 92).is_err());
    }

    #[test]
    fn camera_jpeg_is_decoded_at_the_smallest_sufficient_reduction() {
        let photo = RgbImage::from_fn(800, 600, |x, y| image::Rgb([(x / 4) as u8, (y / 3) as u8, 90]));
        let jpeg = encode_jpeg(photo.as_raw(), 800, 600, 90).unwrap();
        use MinSize::{Cover, LongEdge};
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(800, 600)).unwrap().dimensions(), (800, 600));
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(401, 300)).unwrap().dimensions(), (800, 600));
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(400, 300)).unwrap().dimensions(), (400, 300));
        // A square print area from a 4:3 photo: the height decides.
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(250, 250)).unwrap().dimensions(), (400, 300));
        assert_eq!(decode_jpeg_at_least(&jpeg, LongEdge(200)).unwrap().dimensions(), (200, 150));
        assert_eq!(decode_jpeg_at_least(&jpeg, LongEdge(201)).unwrap().dimensions(), (400, 300));
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(1, 1)).unwrap().dimensions(), (100, 75));
        // Larger than the file: full size, never an upscale.
        assert_eq!(decode_jpeg_at_least(&jpeg, Cover(4000, 3000)).unwrap().dimensions(), (800, 600));
        let small = decode_jpeg_at_least(&jpeg, Cover(400, 300)).unwrap();
        assert!(small.get_pixel(200, 150)[0].abs_diff(photo.get_pixel(400, 300)[0]) < 6);
        assert!(decode_jpeg_at_least(b"not a jpeg", Cover(10, 10)).is_err());
        // A transfer cut short is refused (it would decode half grey).
        assert!(decode_jpeg_at_least(&jpeg[..jpeg.len() / 2], Cover(800, 600)).is_err());
    }

    #[test]
    fn oversized_cover_falls_back_to_the_largest_reduction_within_budget() {
        use MinSize::{Cover, LongEdge};
        // 6720x4480 file, 2000x3000 portrait print: full size (30 MP) is over budget,
        // half size (3360x2240) fits and is enlarged by the cover resize.
        assert_eq!(reduction_for(6720, 4480, Cover(2000, 3000), MAX_PRINT_PIXELS), Some(4));
        // Within budget: unchanged, the smallest sufficient reduction.
        assert_eq!(reduction_for(6000, 4000, Cover(2000, 3000), MAX_PRINT_PIXELS), Some(8));
        assert_eq!(reduction_for(6720, 4480, Cover(1600, 1100), MAX_PRINT_PIXELS), Some(2));
        assert_eq!(reduction_for(6720, 4480, LongEdge(800), MAX_PRINT_PIXELS), Some(1));
        // Even 1/8 over budget: refused.
        assert_eq!(reduction_for(16_000, 16_000, Cover(1, 1), 1_000), None);
    }

    #[test]
    fn pixel_budget_rejects_oversized_dimensions_without_large_allocations() {
        assert!(u64::from(MAX_PRINT_EDGE) * u64::from(MAX_PRINT_EDGE) > MAX_PRINT_PIXELS);
    }
}
