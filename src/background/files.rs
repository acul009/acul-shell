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
pub struct Plan {
    pub choices: Vec<Wallpaper>,
    pub anchor: Wallpaper,
    pub scheme: palette::Scheme,
    pub handle: Option<Handle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wallpaper {
    pub path: PathBuf,
    revision: Revision,
}

impl Wallpaper {
    #[cfg(test)]
    pub(super) fn fixture(path: &str) -> Self {
        Self {
            path: path.into(),
            revision: Revision::read(Path::new(path)).unwrap(),
        }
    }
    pub(super) fn unchanged(&self) -> bool {
        Revision::read(&self.path) == Some(self.revision)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
        let Some(mut pixels) = pixels else {
            self.status = Status::Failed(Instant::now() + super::RETRY);
            return None;
        };
        let summary = match self.status {
            Status::Ready(summary) => summary,
            Status::New | Status::Failed(_) => palette::extract::analyze(&pixels),
        };
        self.status = Status::Ready(summary);
        flatten(&mut pixels);
        Some((
            Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw()),
            summary,
        ))
    }
}

// Sample the original colors first. Both transition layers must then be opaque.
fn flatten(pixels: &mut [u8]) {
    let matte = palette::PANEL.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha != 255 {
            for (byte, base) in pixel[..3].iter_mut().zip(matte) {
                *byte = ((u16::from(*byte) * alpha + u16::from(base) * (255 - alpha) + 127) / 255)
                    as u8;
            }
            pixel[3] = 255;
        }
    }
}

#[test]
fn transparent_pixels_use_the_panel_as_a_matte() {
    let mut bytes = [0, 255, 0, 0, 0, 1, 2, 255, 255, 255, 255, 128];
    flatten(&mut bytes);
    assert_eq!(&bytes[..4], &palette::PANEL.into_rgba8());
    assert_eq!(&bytes[4..], &[0, 1, 2, 255, 142, 142, 140, 255]);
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
    pub(super) fn warm_one(&mut self, anchor: Option<&Wallpaper>) -> (bool, bool) {
        if let Some((path, entry)) = self
            .entries
            .iter_mut()
            .find(|(_, entry)| matches!(entry.status, Status::New))
        {
            let compatible = entry.decode(path).is_some_and(|(_, new)| {
                let Some(entry) = anchor.and_then(|file| self.entries.get(&file.path)) else {
                    return false;
                };
                matches!(entry.status, Status::Ready(old) if selection::compatible(old, new))
            });
            (true, compatible)
        } else {
            (false, false)
        }
    }

    pub(super) fn decode(&mut self, file: &Wallpaper) -> Option<Handle> {
        let entry = self.entries.get_mut(&file.path)?;
        if entry.revision != file.revision {
            return None;
        }
        entry.decode(&file.path).map(|(handle, _)| handle)
    }

    pub(super) fn plan(
        &mut self,
        directory: &Path,
        current: &[Option<Wallpaper>],
        preserve: Option<&Wallpaper>,
        failed: Option<&Wallpaper>,
    ) -> Result<Plan, Error> {
        self.scan(directory)?;
        if let Some(file) = failed
            && let Some(entry) = self.entries.get_mut(&file.path)
            && entry.revision == file.revision
        {
            entry.status = Status::Failed(Instant::now() + super::RETRY);
        }
        let valid = |file: &&Wallpaper| {
            self.entries
                .get(&file.path)
                .is_some_and(|entry| entry.revision == file.revision)
        };
        let previous: Vec<_> = current
            .iter()
            .map(|old| old.as_ref().filter(valid).map(|file| file.path.as_path()))
            .collect();
        let anchor = preserve.filter(valid).map(|file| file.path.as_path());
        let random = RandomState::new();
        self.choose(&previous, anchor, |path| random.hash_one(path))
    }

    fn choose(
        &mut self,
        previous: &[Option<&Path>],
        preserve: Option<&Path>,
        rank: impl Fn(&Path) -> u64,
    ) -> Result<Plan, Error> {
        let mut order: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.available())
            .map(|(path, entry)| (path.clone(), matches!(entry.status, Status::Failed(_))))
            .collect();
        order.sort_by_cached_key(|(path, failed)| {
            (
                preserve != Some(path.as_path()),
                *failed,
                previous.contains(&Some(path.as_path())),
                rank(path),
            )
        });
        for (path, _) in order.into_iter().take(ATTEMPTS) {
            let entry = self.entries.get_mut(&path).unwrap();
            let (handle, summary) = match entry.status {
                Status::Ready(summary) => (None, summary),
                _ => match entry.decode(&path) {
                    Some((handle, summary)) => (Some(handle), summary),
                    None => continue,
                },
            };
            let candidates = self
                .entries
                .iter()
                .filter_map(|(path, entry)| match entry.status {
                    Status::Ready(summary) => Some((path.as_path(), summary)),
                    _ => None,
                });
            let (paths, scheme) = selection::assign(
                (&path, summary),
                candidates,
                previous,
                preserve == Some(&path),
                rank,
            );
            let wallpaper = |path: &Path| Wallpaper {
                path: path.to_owned(),
                revision: self.entries[path].revision,
            };
            return Ok(Plan {
                choices: paths.into_iter().map(wallpaper).collect(),
                anchor: wallpaper(&path),
                scheme,
                handle,
            });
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
    fn new_companions_fill_duplicates_without_replacing_the_anchor() {
        with_folder(|dir| {
            let image = RgbImage::from_pixel(1, 1, Rgb([100, 160, 100]));
            for name in ["a.png", "b.png", "c.png"] {
                image.save(dir.join(name)).unwrap();
            }
            let mut catalog = Catalog::default();
            let first = catalog.plan(dir, &[None, None], None, None).unwrap();
            let a = first.anchor;
            assert_eq!(first.choices, [a.clone(), a.clone()]);
            assert!(first.handle.is_some());
            assert_eq!(catalog.warm_one(Some(&a)), (true, true));
            let current = [Some(a.clone()), Some(a.clone())];
            let two = catalog.plan(dir, &current, Some(&a), None).unwrap();
            assert!(two.handle.is_none());
            assert_eq!(two.choices[0], a);
            let b = &two.choices[1];
            assert_ne!(b, &a);
            assert_eq!(catalog.warm_one(Some(&a)), (true, true));
            let current = [None, Some(b.clone()), Some(a.clone())];
            let three = catalog.plan(dir, &current, Some(&a), None).unwrap();
            assert_eq!(&three.choices[1], b);
            assert_eq!(three.choices[2], a);
            assert_ne!(&three.choices[0], b);
            assert_ne!(three.choices[0], a);
            let retry = catalog.plan(dir, &current, Some(&a), Some(b)).unwrap();
            assert!(!retry.choices.contains(b));
            fs::remove_file(&b.path).unwrap();
            assert!(!b.unchanged());
            assert!(catalog.decode(b).is_none());
        });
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
            catalog.plan(dir, &[None], None, None).unwrap();
            assert_eq!(catalog.entries.len(), 2);
            assert!(catalog.warm_one(None).0);
            assert!(!catalog.warm_one(None).0);
            catalog.scan(dir).unwrap();
            assert!(!catalog.warm_one(None).0);

            let replacement = dir.join("new.png");
            image.save(&replacement).unwrap();
            fs::rename(replacement, &second).unwrap();
            catalog.scan(dir).unwrap();
            assert!(catalog.warm_one(None).0);
            assert!(!catalog.warm_one(None).0);
            fs::remove_file(second).unwrap();
            catalog.scan(dir).unwrap();
            assert_eq!(catalog.entries.len(), 1);
            assert!(!catalog.warm_one(None).0);
        });
    }

    #[test]
    fn random_choice_respects_recent_history_and_directory_changes() {
        with_folder(|dir| {
            let mut catalog = Catalog::default();
            assert!(matches!(
                catalog.plan(dir, &[None], None, None),
                Err(Error::Empty)
            ));
            let a = dir.join("a.png");
            let b = dir.join("b.jpeg");
            let c = dir.join("c.JPG");
            let image = RgbImage::new(2, 1);
            image.save(&c).unwrap();
            image.save(&a).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(&[None], None, |_| 0))
                    .unwrap()
                    .anchor
                    .path,
                a
            );
            image.save(&b).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(&[Some(&a)], None, |_| 0))
                    .unwrap()
                    .anchor
                    .path,
                b
            );
            fs::remove_file(&b).unwrap();
            assert_eq!(
                catalog
                    .scan(dir)
                    .and_then(|_| catalog.choose(&[Some(&b)], None, |path| if path == c {
                        0
                    } else {
                        1
                    }))
                    .unwrap()
                    .anchor
                    .path,
                c
            );
            assert_eq!(
                catalog
                    .choose(&[Some(&c)], None, |_| 1)
                    .unwrap()
                    .anchor
                    .path,
                a
            );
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
            let first = catalog.plan(dir, &[None], None, None).unwrap();
            fs::rename(file, dir.join("nord_buildings.png")).unwrap();
            let second = catalog.plan(dir, &[None], None, None).unwrap();
            assert_ne!(first.anchor.path, second.anchor.path);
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
            let before = catalog.plan(dir, &[None], None, None).unwrap();
            RgbImage::from_pixel(1, 1, Rgb([192, 3, 5]))
                .save(&path)
                .unwrap();
            let after = catalog
                .plan(dir, &[Some(before.anchor.clone())], None, None)
                .unwrap();
            assert_ne!(
                before.handle.unwrap().id(),
                after.handle.as_ref().unwrap().id()
            );
            assert_ne!(before.scheme, after.scheme);
            let Handle::Rgba { pixels, .. } = after.handle.unwrap() else {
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
            catalog.choose(&[None], None, |_| 0).unwrap_err();
            assert_eq!(
                catalog.plan(dir, &[None], None, None).unwrap().anchor.path,
                good
            );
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
            assert!(matches!(
                catalog.plan(dir, &[None], None, None),
                Err(Error::Skipped)
            ));
        });
    }

    #[test]
    fn ignores_directories_and_symlinks() {
        use std::os::unix::fs::symlink;

        with_folder(|dir| {
            let mut catalog = Catalog::default();
            fs::create_dir(dir.join("folder.png")).unwrap();
            symlink(dir.join("missing"), dir.join("link.png")).unwrap();
            assert!(matches!(
                catalog.plan(dir, &[None], None, None),
                Err(Error::Empty)
            ));
        });
    }
}
