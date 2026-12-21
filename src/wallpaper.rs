//! Per-output accent tracking for wpaperd.
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use iced::Subscription;
use iced::futures::{SinkExt, Stream};

use crate::palette::{Presentation, Scheme};

pub fn accent(path: &Path) -> Scheme {
    match path.file_stem().and_then(|stem| stem.to_str()) {
        Some("nord_buildings") => Scheme::from_seed([127, 180, 202]),
        Some("cpu_city") => Scheme::from_seed([196, 164, 116]),
        Some("ign_yourName") => Scheme::from_seed([162, 146, 179]),
        _ => Scheme::default(),
    }
}

fn directory() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .map(|dir| dir.join("wpaperd/wallpapers"))
}

fn sample(dir: &Path, names: &[String]) -> HashMap<String, Scheme> {
    names.iter().filter_map(|name| {
        let path = Path::new(name);
        if !matches!(path.components().next(), Some(Component::Normal(part)) if part == path.as_os_str()) {
            return None;
        }
        let target = std::fs::read_link(dir.join(path)).ok()?;
        Some((name.clone(), accent(&target)))
    }).collect()
}

#[derive(Default)]
pub struct State {
    generation: u64,
    outputs: Vec<(u32, String)>,
    colors: HashMap<String, Presentation>,
}

#[derive(Debug, Clone)]
pub struct Sample {
    generation: u64,
    colors: HashMap<String, Scheme>,
}

impl State {
    pub fn track(&mut self, mut outputs: Vec<(u32, String)>) {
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
        let names = self
            .outputs
            .iter()
            .map(|(_, name)| name.clone())
            .collect::<Vec<_>>();
        Subscription::run_with((self.generation, names), listen)
    }

    pub fn update(&mut self, sample: Sample) {
        if sample.generation == self.generation {
            self.colors = sample
                .colors
                .into_iter()
                .map(|(name, scheme)| (name, Presentation::new(scheme)))
                .collect();
        }
    }

    pub fn get(&self, name: &str) -> &Presentation {
        self.colors
            .get(name)
            .unwrap_or_else(|| crate::palette::fallback())
    }
}

fn listen(input: &(u64, Vec<String>)) -> impl Stream<Item = Sample> + use<> {
    let (generation, names) = input.clone();
    iced::stream::channel(1, async move |mut sender| {
        let Some(dir) = directory() else { return };
        let mut last = None;
        loop {
            let path = dir.clone();
            let names = names.clone();
            if let Ok(colors) = tokio::task::spawn_blocking(move || sample(&path, &names)).await
                && last.as_ref() != Some(&colors)
            {
                last = Some(colors.clone());
                if sender.send(Sample { generation, colors }).await.is_err() {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Sample, Scheme, State, accent};
    use std::path::Path;

    #[test]
    fn exact_stems_select_accents() {
        for (file, expected) in [
            ("a/nord_buildings.png", Scheme::from_seed([127, 180, 202])),
            ("cpu_city.jpeg", Scheme::from_seed([196, 164, 116])),
            ("ign_yourName.jpg", Scheme::from_seed([162, 146, 179])),
            ("nord_alone_tree.png", Scheme::default()),
            ("cpu_city_old.png", Scheme::default()),
        ] {
            assert_eq!(accent(Path::new(file)), expected);
        }
    }

    #[test]
    fn reused_output_names_reject_stale_colors() {
        let mut state = State::default();
        state.track(vec![(1, "DP-1".into())]);
        let old = Sample {
            generation: state.generation,
            colors: [("DP-1".into(), Scheme::from_seed([196, 164, 116]))].into(),
        };
        state.update(old.clone());
        assert_eq!(
            state.get("DP-1").scheme(),
            Scheme::from_seed([196, 164, 116])
        );
        state.track(vec![(2, "DP-1".into())]);
        state.update(old);
        assert_eq!(state.get("DP-1").scheme(), Scheme::default());
    }
}
