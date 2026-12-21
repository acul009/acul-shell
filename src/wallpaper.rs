//! Per-output accent tracking for wpaperd. Only changed revisions need pixels.
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use iced::Subscription;
use iced::futures::{SinkExt, Stream};

use crate::{palette, picture};

const POLL: Duration = Duration::from_secs(2);
type Output = (u32, String);

fn directory() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .map(|dir| dir.join("wpaperd/wallpapers"))
}

#[derive(Default)]
pub struct State {
    generation: u64,
    outputs: Vec<Output>,
    colors: HashMap<String, palette::Presentation>,
}

#[derive(Debug, Clone)]
pub struct Sample {
    generation: u64,
    colors: HashMap<String, palette::Scheme>,
}

impl State {
    pub fn track(&mut self, mut outputs: Vec<Output>) {
        outputs.sort_unstable();
        outputs.dedup();
        if outputs != self.outputs {
            self.generation += 1;
            self.colors.retain(|name, _| {
                outputs
                    .iter()
                    .any(|pair| &pair.1 == name && self.outputs.contains(pair))
            });
            self.outputs = outputs;
        }
    }

    pub fn subscription(&self) -> Subscription<Sample> {
        if self.outputs.is_empty() {
            return Subscription::none();
        }
        Subscription::run_with((self.generation, self.outputs.clone()), listen)
    }

    pub fn update(&mut self, sample: Sample) {
        if sample.generation != self.generation {
            return;
        }
        // Missing or unreadable links leave the last accepted presentation alone.
        for (name, scheme) in sample.colors {
            if self.get(&name).scheme() != scheme {
                self.colors.insert(name, palette::Presentation::new(scheme));
            }
        }
    }

    pub fn get(&self, name: &str) -> &palette::Presentation {
        self.colors.get(name).unwrap_or_else(|| palette::fallback())
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Revision {
    path: PathBuf,
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

fn revision(link: &Path) -> Option<Revision> {
    let target = fs::read_link(link).ok()?;
    let path = link.parent()?.join(target).canonicalize().ok()?;
    let meta = path.metadata().ok()?;
    meta.is_file().then(|| Revision {
        path,
        device: meta.dev(),
        inode: meta.ino(),
        length: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
        changed: (meta.ctime(), meta.ctime_nsec()),
    })
}

enum Entry {
    Ready(palette::Scheme),
    Failed { retry: Instant, delay: Duration },
}

#[derive(Default)]
struct Cache {
    files: HashMap<Revision, Entry>,
    published: HashMap<String, palette::Scheme>,
    #[cfg(test)]
    decodes: usize,
}

impl Cache {
    fn sample(
        &mut self,
        names: &[String],
        dir: &Path,
        decoder: &tokio::sync::Semaphore,
    ) -> HashMap<String, palette::Scheme> {
        let mut groups = HashMap::<Revision, Vec<&String>>::new();
        for name in names {
            let path = Path::new(name);
            if let Some(Component::Normal(part)) = path.components().next()
                && part == path.as_os_str()
                && let Some(file) = revision(&dir.join(path))
            {
                groups.entry(file).or_default().push(name);
            }
        }

        self.files.retain(|file, _| groups.contains_key(file));
        for file in groups.keys() {
            let delay = match self.files.get(file) {
                Some(Entry::Ready(_)) => continue,
                Some(Entry::Failed { retry, delay }) => {
                    if Instant::now() < *retry {
                        continue;
                    }
                    (*delay * 2).min(Duration::from_secs(30))
                }
                None => POLL,
            };
            let Ok(_permit) = decoder.try_acquire() else {
                break;
            };
            #[cfg(test)]
            {
                self.decodes += 1;
            }
            let entry = match picture::decode(&file.path) {
                Some(pixels) => Entry::Ready(palette::extract::analyze(&pixels)),
                None => Entry::Failed {
                    retry: Instant::now() + delay,
                    delay,
                },
            };
            self.files.insert(file.clone(), entry);
        }

        let mut changes = HashMap::new();
        for (file, outputs) in groups {
            let Some(Entry::Ready(scheme)) = self.files.get(&file) else {
                continue;
            };
            for name in outputs {
                // Both the symlink and its target can change during a blocking decode.
                if self.published.get(name) != Some(scheme)
                    && revision(&dir.join(name)).as_ref() == Some(&file)
                {
                    self.published.insert(name.clone(), *scheme);
                    changes.insert(name.clone(), *scheme);
                }
            }
        }
        changes
    }
}

fn listen(input: &(u64, Vec<Output>)) -> impl Stream<Item = Sample> + use<> {
    let generation = input.0;
    let names = input
        .1
        .iter()
        .map(|(_, name)| name.clone())
        .collect::<Vec<_>>();
    iced::stream::channel(1, async move |mut sender| {
        let Some(dir) = directory() else { return };
        let mut cache = Cache::default();
        loop {
            let path = dir.clone();
            let names = names.clone();
            let work = tokio::task::spawn_blocking(move || {
                let colors = cache.sample(&names, &path, &picture::DECODER);
                (cache, colors)
            })
            .await;
            match work {
                Ok((next, colors)) => {
                    cache = next;
                    if !colors.is_empty()
                        && sender.send(Sample { generation, colors }).await.is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("Wallpaper worker: {error}");
                    cache = Cache::default();
                }
            }
            tokio::time::sleep(POLL).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::Semaphore;

    use super::{Cache, Sample, State};
    use crate::palette;

    #[test]
    fn idle_polls_deduplicate_links_and_recover_after_replacement() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "acul-links-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let image = dir.join("scene.png");
        symlink("scene.png", dir.join("A")).unwrap();
        symlink(&image, dir.join("B")).unwrap();
        let names = ["A".to_owned(), "B".to_owned(), "../outside".to_owned()];
        let decoder = Semaphore::new(1);
        let mut cache = Cache::default();
        assert!(cache.sample(&names, &dir, &decoder).is_empty());
        fs::write(&image, b"invalid").unwrap();
        assert!(cache.sample(&names, &dir, &decoder).is_empty());
        assert!(cache.sample(&names, &dir, &decoder).is_empty());
        assert_eq!(cache.decodes, 1);

        let replace = |rgb| {
            let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba(rgb));
            let new = dir.join("new.png");
            pixels.save(&new).unwrap();
            fs::rename(new, &image).unwrap();
            palette::extract::analyze(&pixels)
        };
        let blue = replace([0, 40, 255, 255]);
        let permit = decoder.try_acquire().unwrap();
        assert!(cache.sample(&names, &dir, &decoder).is_empty());
        drop(permit);
        let changes = cache.sample(&names, &dir, &decoder);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes["A"], blue);
        assert_eq!(changes["B"], blue);
        for _ in 0..30 {
            assert!(cache.sample(&names, &dir, &decoder).is_empty());
        }
        assert_eq!(cache.decodes, 2);
        let size = image.metadata().unwrap().len();
        let red = replace([255, 40, 0, 255]);
        assert_eq!(image.metadata().unwrap().len(), size);
        assert_ne!(red, blue);
        assert_eq!(cache.sample(&names, &dir, &decoder)["A"], red);
        assert_eq!(cache.decodes, 3);
        assert_eq!(cache.files.len(), 1);

        fs::remove_file(&image).unwrap();
        assert!(cache.sample(&names, &dir, &decoder).is_empty());
        assert!(cache.files.is_empty());
        assert_eq!(cache.published["A"], red);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_surviving_outputs_retain_colors_and_mode_changes_reject_late_samples() {
        let mut state = State::default();
        state.track(vec![(1, "A".into()), (2, "B".into())]);
        let blue = palette::Scheme::from_seed([0, 40, 255]);
        let old = Sample {
            generation: state.generation,
            colors: [("A".into(), blue), ("B".into(), blue)].into(),
        };
        state.update(old.clone());
        state.track(vec![(1, "A".into()), (3, "B".into())]);
        state.update(old.clone());
        assert_eq!(state.get("A").scheme(), blue);
        assert_eq!(state.get("B").scheme(), palette::Scheme::default());
        state.track(Vec::new());
        state.track(vec![(1, "A".into())]);
        state.update(old);
        assert_eq!(state.get("A").scheme(), palette::Scheme::default());
    }
}
