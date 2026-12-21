//! Bounded wallpaper selection and decoding for the blocking worker.
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{palette, picture};
use iced::widget::image::Handle;
use image::ImageFormat;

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

#[derive(Debug, Clone)]
pub struct Decoded {
    pub path: PathBuf,
    pub handle: Handle,
    pub scheme: palette::Scheme,
}

/// Pick the next usable file in ascending order, wrapping after the last name.
pub(super) fn next(directory: &Path, after: Option<&Path>) -> Result<Decoded, Error> {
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
        if let Some(pixels) = picture::decode(&path) {
            let scheme = palette::extract::analyze(&pixels);
            let handle = Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw());
            return Ok(Decoded {
                path,
                handle,
                scheme,
            });
        }
        error = Error::Skipped(path);
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use iced::widget::image::Handle;
    use image::{Rgb, RgbImage};

    use super::{ATTEMPTS, Error, next};
    use crate::picture::MAX_BYTES;
    use std::fs::File;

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
            assert_eq!(next(dir, None).unwrap().path, a);
            image.save(&b).unwrap();
            assert_eq!(next(dir, Some(&a)).unwrap().path, b);
            fs::remove_file(&b).unwrap();
            assert_eq!(next(dir, Some(&b)).unwrap().path, c);
            assert_eq!(next(dir, Some(&c)).unwrap().path, a);
        });
    }

    #[test]
    fn renaming_identical_pixels_cannot_change_the_palette() {
        with_folder(|dir| {
            let file = dir.join("cpu_city.png");
            RgbImage::from_pixel(10, 10, Rgb([195, 106, 107]))
                .save(&file)
                .unwrap();
            let first = next(dir, None).unwrap();
            fs::rename(file, dir.join("nord_buildings.png")).unwrap();
            let second = next(dir, None).unwrap();
            assert_ne!(first.path, second.path);
            assert_eq!(first.scheme, second.scheme);
            assert_ne!(first.scheme, crate::palette::Scheme::default());
        });
    }

    #[test]
    fn replaced_file_supplies_new_pixels_and_a_fresh_handle() {
        with_folder(|dir| {
            let path = dir.join("image.png");
            RgbImage::new(1, 1).save(&path).unwrap();
            let before = next(dir, None).unwrap();
            RgbImage::from_pixel(1, 1, Rgb([192, 3, 5]))
                .save(&path)
                .unwrap();
            let after = next(dir, Some(&path)).unwrap();
            assert_ne!(before.handle.id(), after.handle.id());
            assert_ne!(before.scheme, after.scheme);
            let Handle::Rgba { pixels, .. } = after.handle else {
                panic!("worker must decode pixels");
            };
            assert_eq!(pixels.as_ref(), &[192, 3, 5, 255]);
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
            assert_eq!(next(dir, error.resume_after()).unwrap().path, good);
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
