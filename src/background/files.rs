//! Bounded wallpaper selection and decoding for the blocking worker.
use super::selection;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::palette::extract::Summary;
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
    Skipped,
}

#[derive(Debug, Clone)]
pub struct Decoded {
    pub path: PathBuf,
    pub handle: Handle,
    pub scheme: palette::Scheme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Revision {
    id: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Revision {
    fn read(path: &Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        meta.is_file().then(|| Self {
            id: (meta.dev(), meta.ino()),
            size: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

#[derive(Clone, Copy)]
enum Status {
    New,
    Ready(Summary),
    Failed(Instant),
}

struct Entry {
    revision: Revision,
    status: Status,
}

impl Entry {
    fn available(&self) -> bool {
        !matches!(self.status, Status::Failed(retry) if Instant::now() < retry)
    }

    fn decode(&mut self, path: &Path) -> Option<(Handle, Summary)> {
        let matches = || Revision::read(path) == Some(self.revision);
        let pixels = matches()
            .then(|| picture::decode(path))
            .flatten()
            .filter(|_| matches());
        let Some(pixels) = pixels else {
            self.status = Status::Failed(Instant::now() + super::RETRY);
            return None;
        };
        let summary = match self.status {
            Status::Ready(summary) => summary,
            Status::New | Status::Failed(_) => palette::extract::analyze(&pixels),
        };
        self.status = Status::Ready(summary);
        Some((
            Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw()),
            summary,
        ))
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    entries: BTreeMap<PathBuf, Entry>,
}

impl Catalog {
    fn scan(&mut self, directory: &Path) -> Result<(), Error> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if matches!(
                ImageFormat::from_path(&path),
                Ok(ImageFormat::Png | ImageFormat::Jpeg)
            ) && let Some(revision) = Revision::read(&path)
            {
                files.insert(path, revision);
            }
        }
        let mut seen = HashSet::new();
        self.entries = files
            .into_iter()
            .filter(|(_, revision)| seen.insert(revision.id))
            .map(|(path, revision)| {
                let status = self
                    .entries
                    .get(&path)
                    .filter(|entry| entry.revision == revision)
                    .map_or(Status::New, |entry| entry.status);
                (path, Entry { revision, status })
            })
            .collect();
        if self.entries.is_empty() {
            return Err(Error::Empty);
        }
        Ok(())
    }

    /// Yield the decoder after one file so rotation takes priority.
    pub(super) fn warm_one(&mut self) -> bool {
        if let Some((path, entry)) = self
            .entries
            .iter_mut()
            .find(|(_, entry)| matches!(entry.status, Status::New))
        {
            entry.decode(path);
            true
        } else {
            false
        }
    }

    pub(super) fn next(
        &mut self,
        directory: &Path,
        after: Option<&Path>,
    ) -> Result<Decoded, Error> {
        self.scan(directory)?;
        let random = RandomState::new();
        self.choose(after, |path| random.hash_one(path))
    }

    fn choose(
        &mut self,
        previous: Option<&Path>,
        rank: impl Fn(&Path) -> u64,
    ) -> Result<Decoded, Error> {
        let mut order: Vec<_> = self
            .entries
            .iter_mut()
            .filter(|(_, entry)| entry.available())
            .collect();
        order.sort_by_cached_key(|(path, entry)| {
            (
                matches!(entry.status, Status::Failed(_)),
                previous == Some(path.as_path()),
                rank(path),
            )
        });
        for (path, entry) in order.into_iter().take(ATTEMPTS) {
            if let Some((handle, summary)) = entry.decode(path) {
                let (paths, scheme) =
                    selection::assign((path, summary), std::iter::empty(), &[previous], rank);
                return Ok(Decoded {
                    path: paths[0].to_owned(),
                    handle,
                    scheme,
                });
            }
        }
        Err(Error::Skipped)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use iced::widget::image::Handle;
    use image::{Rgb, RgbImage};

    use super::{ATTEMPTS, Catalog, Error};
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
    fn warms_each_revision_once_and_drops_deleted_files() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            let first = dir.join("a.png");
            let second = dir.join("b.png");
            let image = RgbImage::new(1, 1);
            image.save(&first).unwrap();
            image.save(&second).unwrap();
            fs::hard_link(&first, dir.join("link.png")).unwrap();
            catalog.next(dir, None).unwrap();
            assert_eq!(catalog.entries.len(), 2);
            assert!(catalog.warm_one());
            assert!(!catalog.warm_one());
            catalog.scan(dir).unwrap();
            assert!(!catalog.warm_one());

            let replacement = dir.join("new.png");
            image.save(&replacement).unwrap();
            fs::rename(replacement, &second).unwrap();
            catalog.scan(dir).unwrap();
            assert!(catalog.warm_one());
            assert!(!catalog.warm_one());
            fs::remove_file(second).unwrap();
            catalog.scan(dir).unwrap();
            assert_eq!(catalog.entries.len(), 1);
            assert!(!catalog.warm_one());
        });
    }

    #[test]
    fn random_choice_respects_recent_history_and_directory_changes() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            assert!(matches!(catalog.next(dir, None), Err(Error::Empty)));
            let a = dir.join("a.png");
            let b = dir.join("b.jpeg");
            let c = dir.join("c.JPG");
            let image = RgbImage::new(2, 1);
            image.save(&c).unwrap();
            image.save(&a).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(None, |_| 0))
                    .unwrap()
                    .path,
                a
            );
            image.save(&b).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(Some(&a), |_| 0))
                    .unwrap()
                    .path,
                b
            );
            fs::remove_file(&b).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(Some(&b), |path| if path == c { 0 } else { 1 }))
                    .unwrap()
                    .path,
                c
            );
            assert_eq!(catalog.next(dir, Some(&c)).unwrap().path, a);
        });
    }

    #[test]
    fn renaming_identical_pixels_cannot_change_the_palette() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            let file = dir.join("cpu_city.png");
            RgbImage::from_pixel(10, 10, Rgb([195, 106, 107]))
                .save(&file)
                .unwrap();
            let first = catalog.next(dir, None).unwrap();
            fs::rename(file, dir.join("nord_buildings.png")).unwrap();
            let second = catalog.next(dir, None).unwrap();
            assert_ne!(first.path, second.path);
            assert_eq!(first.scheme, second.scheme);
            assert_ne!(first.scheme, crate::palette::Scheme::default());
        });
    }

    #[test]
    fn replaced_file_supplies_new_pixels_and_a_fresh_handle() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            let path = dir.join("image.png");
            RgbImage::new(1, 1).save(&path).unwrap();
            let before = catalog.next(dir, None).unwrap();
            RgbImage::from_pixel(1, 1, Rgb([192, 3, 5]))
                .save(&path)
                .unwrap();
            let after = catalog.next(dir, Some(&path)).unwrap();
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
            let mut catalog = Catalog::default();
            for index in 0..ATTEMPTS {
                fs::write(dir.join(format!("{index}.png")), b"broken").unwrap();
            }
            File::create(dir.join("oversize.jpg"))
                .unwrap()
                .set_len(MAX_BYTES + 1)
                .unwrap();
            let good = dir.join("valid.png");
            RgbImage::new(1, 1).save(&good).unwrap();
            catalog.scan(dir).unwrap();
            catalog.choose(None, |_| 0).unwrap_err();
            assert_eq!(catalog.next(dir, None).unwrap().path, good);
        });
    }

    #[test]
    fn dimensions_and_format_are_checked_before_presentation() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            let too_wide = dir.join("wide.png");
            RgbImage::new(8193, 1).save(too_wide).unwrap();
            let disguised = dir.join("fake.png");
            fs::write(disguised, b"GIF89a").unwrap();
            assert!(matches!(catalog.next(dir, None), Err(Error::Skipped)));
        });
    }

    #[test]
    fn ignores_directories_and_symlinks() {
        use std::os::unix::fs::symlink;

        with_folder(|dir| {
            let mut catalog = Catalog::default();
            fs::create_dir(dir.join("folder.png")).unwrap();
            symlink(dir.join("missing"), dir.join("link.png")).unwrap();
            assert!(matches!(catalog.next(dir, None), Err(Error::Empty)));
        });
    }
}
