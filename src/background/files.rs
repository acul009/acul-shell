//! Bounded wallpaper selection and decoding for the blocking worker.
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use iced::widget::image::Handle;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 16_000_000;
const ATTEMPTS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("could not scan wallpaper directory: {0}")]
    Directory(#[from] io::Error),
    #[error("no PNG or JPEG files in wallpaper directory")]
    Empty,
    #[error("no readable wallpaper in this batch")]
    Skipped(PathBuf),
}

impl Error {
    /// Continue past a batch of bad files without changing the displayed wallpaper.
    pub(super) fn resume_after(&self) -> Option<&Path> {
        match self {
            Self::Skipped(path) => Some(path),
            Self::Directory(_) | Self::Empty => None,
        }
    }
}

/// Pick the next usable file in ascending order, wrapping after the last name.
pub(super) fn next(directory: &Path, after: Option<&Path>) -> Result<(PathBuf, Handle), Error> {
    // The boolean sorts names at or before the cursor last, even if the cursor was deleted.
    let mut candidates = BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if !matches!(
            ImageFormat::from_path(&path),
            Ok(ImageFormat::Png | ImageFormat::Jpeg)
        ) || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        let wrapped = after.is_some_and(|previous| path.as_path() <= previous);
        candidates.insert((wrapped, path));
        if candidates.len() > ATTEMPTS {
            candidates.pop_last();
        }
    }

    let mut error = Error::Empty;
    for (_, path) in candidates {
        if let Some(handle) = decode(&path) {
            return Ok((path, handle));
        }
        error = Error::Skipped(path);
    }
    Err(error)
}

fn decode(path: &Path) -> Option<Handle> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    // Iced enables other image formats transitively. Restrict the decoder by content too.
    let format = image::guess_format(&bytes).ok()?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if !(1..=MAX_PIXELS).contains(&(u64::from(width) * u64::from(height))) {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let pixels = image.into_rgba8();
    Some(Handle::from_rgba(
        pixels.width(),
        pixels.height(),
        pixels.into_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use iced::widget::image::Handle;
    use image::{Rgb, RgbImage};

    use super::{ATTEMPTS, Error, MAX_BYTES, next};

    fn with_folder(test: impl FnOnce(&Path)) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "acul-background-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        test(&root);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rotation_wraps_and_reconciles_directory_changes() {
        with_folder(|dir| {
            assert!(matches!(next(dir, None), Err(Error::Empty)));
            let a = dir.join("a.png");
            let b = dir.join("b.jpeg");
            let c = dir.join("c.JPG");
            let image = RgbImage::new(2, 1);
            image.save(&c).unwrap();
            image.save(&a).unwrap();
            assert_eq!(next(dir, None).unwrap().0, a);
            image.save(&b).unwrap();
            assert_eq!(next(dir, Some(&a)).unwrap().0, b);
            fs::remove_file(&b).unwrap();
            assert_eq!(next(dir, Some(&b)).unwrap().0, c);
            assert_eq!(next(dir, Some(&c)).unwrap().0, a);
        });
    }

    #[test]
    fn replaced_file_supplies_new_pixels_and_a_fresh_handle() {
        with_folder(|dir| {
            let path = dir.join("image.png");
            RgbImage::new(1, 1).save(&path).unwrap();
            let (_, before) = next(dir, None).unwrap();
            RgbImage::from_pixel(1, 1, Rgb([42, 3, 5]))
                .save(&path)
                .unwrap();
            let (_, after) = next(dir, Some(&path)).unwrap();
            assert_ne!(before.id(), after.id());
            let Handle::Rgba { pixels, .. } = after else {
                panic!("worker must decode pixels");
            };
            assert_eq!(pixels.as_ref(), &[42, 3, 5, 255]);
        });
    }

    #[test]
    fn bounded_attempts_can_resume_past_bad_files() {
        with_folder(|dir| {
            for index in 0..ATTEMPTS {
                fs::write(dir.join(format!("{index}.png")), b"broken").unwrap();
            }
            File::create(dir.join("oversize.jpg"))
                .unwrap()
                .set_len(MAX_BYTES + 1)
                .unwrap();
            let good = dir.join("valid.png");
            RgbImage::new(1, 1).save(&good).unwrap();
            let error = next(dir, None).unwrap_err();
            assert_eq!(next(dir, error.resume_after()).unwrap().0, good);
        });
    }

    #[test]
    fn dimensions_and_format_are_checked_before_presentation() {
        with_folder(|dir| {
            let too_wide = dir.join("wide.png");
            RgbImage::new(8193, 1).save(too_wide).unwrap();
            let disguised = dir.join("fake.png");
            fs::write(disguised, b"GIF89a").unwrap();
            assert!(matches!(next(dir, None), Err(Error::Skipped(_))));
        });
    }

    #[test]
    fn ignores_directories_and_symlinks() {
        use std::os::unix::fs::symlink;

        with_folder(|dir| {
            fs::create_dir(dir.join("folder.png")).unwrap();
            symlink(dir.join("missing"), dir.join("link.png")).unwrap();
            assert!(matches!(next(dir, None), Err(Error::Empty)));
        });
    }
}
