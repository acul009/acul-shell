//! Noninteractive Wayland backgrounds sharing one synchronized image rotation.
mod files;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::widget::{container, image, space};
use iced::{ContentFit, Element, Fill, Task, window};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};

use crate::{bar, config, palette, picture};

const RETRY: Duration = Duration::from_secs(5);
const FIT: ContentFit = ContentFit::Cover;

struct Surface {
    output: (u32, String),
    opened: bool,
    associated: bool,
    requested: Instant,
}

#[derive(Default)]
pub struct State {
    surfaces: HashMap<window::Id, Surface>,
    retry: Option<Instant>,
    rotation: Rotation,
}

#[derive(Debug, Clone)]
pub enum Message {
    Poll,
    Warmed(u64, bool),
    Decoded(u64, files::Decoded),
    Failed(u64, Option<PathBuf>),
    Allocated(
        u64,
        palette::Scheme,
        Result<image::Allocation, image::Error>,
    ),
}

impl State {
    pub fn owns(&self, id: window::Id) -> bool {
        self.surfaces.contains_key(&id)
    }

    pub fn opened(&mut self, id: window::Id) {
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.opened = true;
        }
    }

    pub fn associated(
        &mut self,
        id: window::Id,
        output: Option<&bar::Output>,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<crate::Message> {
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return Task::none();
        };
        if output
            .is_some_and(|o| o.id == surface.output.0 && o.name.as_ref() == Some(&surface.output.1))
        {
            surface.associated = true;
            return Task::none();
        }
        self.retry = Some(Instant::now() + RETRY);
        self.close(id, cancelled)
    }

    pub fn closed(&mut self, id: window::Id) {
        if self.surfaces.remove(&id).is_some() {
            self.retry = Some(Instant::now() + RETRY);
        }
    }

    fn close(
        &mut self,
        id: window::Id,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<crate::Message> {
        if self
            .surfaces
            .remove(&id)
            .is_some_and(|surface| !surface.opened)
        {
            cancelled.insert(id);
        }
        window::close(id)
    }

    /// Register IDs before the compositor can report the new layer as a bar.
    pub fn sync(
        &mut self,
        settings: Option<&config::Background>,
        outputs: &[(u32, String)],
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<crate::Message> {
        let now = Instant::now();
        let wanted = if settings.is_some() { outputs } else { &[] };
        let mut tasks = Vec::new();
        let mut expired = Vec::new();
        for (&id, surface) in &self.surfaces {
            if !wanted.contains(&surface.output) {
                expired.push(id);
            } else if !(surface.opened && surface.associated)
                && now.duration_since(surface.requested) >= RETRY
            {
                self.retry = Some(now + RETRY);
                expired.push(id);
            }
        }
        for id in expired {
            tasks.push(self.close(id, cancelled));
        }
        if self.retry.is_none_or(|retry| now >= retry) {
            self.retry = None;
            for output in wanted {
                if self
                    .surfaces
                    .values()
                    .any(|surface| &surface.output == output)
                {
                    continue;
                }
                let id = window::Id::unique();
                self.surfaces.insert(
                    id,
                    Surface {
                        output: output.clone(),
                        opened: false,
                        associated: false,
                        requested: now,
                    },
                );
                let settings = NewLayerShellSettings {
                    layer: Layer::Background,
                    anchor: Anchor::all(),
                    size: LayerSize::FILL,
                    exclusive_zone: Some(-1),
                    output_option: OutputOption::OutputName(output.1.clone()),
                    events_transparent: true,
                    keyboard_interactivity: KeyboardInteractivity::None,
                    namespace: Some("acul-shell-background".into()),
                    ..Default::default()
                };
                tasks.push(Task::done(crate::Message::NewLayerShell { settings, id }));
            }
        }
        let ready = self.ready();
        tasks.push(
            self.rotation
                .poll(settings.filter(|_| !wanted.is_empty()), ready, now)
                .map(crate::Message::Background),
        );
        Task::batch(tasks)
    }

    fn ready(&self) -> bool {
        self.surfaces
            .values()
            .any(|surface| surface.opened && surface.associated)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // The last output may have disappeared while the decoder was running.
        if let Message::Decoded(generation, ..) = &message
            && !self.ready()
        {
            if *generation == self.rotation.generation {
                self.rotation.pending = None;
            }
            return Task::none();
        }
        self.rotation.update(message, Instant::now())
    }

    pub fn presentation(&self) -> &palette::Presentation {
        self.rotation
            .current
            .as_ref()
            .map(|(_, presentation)| presentation)
            .unwrap_or_else(|| palette::fallback())
    }

    pub fn view(&self) -> Element<'_, crate::Message> {
        let content: Element<'_, crate::Message> = match &self.rotation.current {
            None => space().into(),
            Some((allocation, _)) => image(allocation.handle().clone())
                .width(Fill)
                .height(Fill)
                .content_fit(FIT)
                .into(),
        };
        container(content)
            .center(Fill)
            .clip(true)
            .style(|_| container::background(palette::PANEL))
            .into()
    }
}

#[derive(Default)]
struct Rotation {
    catalog: Arc<Mutex<files::Catalog>>,
    warming: bool,
    source: Option<config::Background>,
    current: Option<(image::Allocation, palette::Presentation)>,
    cursor: Option<PathBuf>,
    generation: u64,
    pending: Option<Instant>,
    next: Option<Instant>,
}

impl Rotation {
    fn poll(
        &mut self,
        source: Option<&config::Background>,
        ready: bool,
        now: Instant,
    ) -> Task<Message> {
        if self.source.as_ref() != source {
            if self.source.as_ref().map(config::Background::directory)
                != source.map(config::Background::directory)
            {
                self.catalog = Arc::default();
            }
            self.warming = false;
            self.generation += 1;
            self.pending = None;
            self.next = None;
            self.cursor = None;
            self.source = source.cloned();
            if source.is_none() {
                self.current = None;
            }
        }
        let Some(source) = source else {
            return Task::none();
        };
        if let Some(started) = self.pending {
            // A renderer can disappear before answering the allocation request.
            if now.duration_since(started) >= Duration::from_secs(30) {
                self.generation += 1;
                self.pending = None;
                self.next = Some(now + RETRY);
                eprintln!("Wallpaper request timed out");
            }
            return Task::none();
        }
        let waiting = self.next.is_some_and(|next| now < next);
        if !ready || (waiting && !self.warming) {
            return Task::none();
        }
        // A directory change invalidates the reply but cannot stop a blocking decode.
        let Ok(permit) = picture::DECODER.try_acquire() else {
            return Task::none();
        };
        let catalog = self.catalog.clone();
        if waiting {
            self.warming = false;
            let generation = self.generation;
            return Task::future(async move {
                let more = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    catalog.lock().is_ok_and(|mut cache| cache.warm_one())
                })
                .await
                .unwrap_or(false);
                Message::Warmed(generation, more)
            });
        }
        self.warming = true;
        self.pending = Some(now);
        self.generation += 1;
        let generation = self.generation;
        let directory = source.directory().to_owned();
        let after = self.cursor.clone();
        Task::future(async move {
            match tokio::task::spawn_blocking(move || {
                let _permit = permit;
                catalog
                    .lock()
                    .expect("decoder owns the catalog")
                    .next(&directory, after.as_deref())
            })
            .await
            {
                Ok(Ok(decoded)) => Message::Decoded(generation, decoded),
                Ok(Err(error)) => {
                    eprintln!("Wallpaper: {error}");
                    Message::Failed(generation, error.resume_after().map(PathBuf::from))
                }
                Err(error) => {
                    eprintln!("Wallpaper worker: {error}");
                    Message::Failed(generation, None)
                }
            }
        })
    }

    fn update(&mut self, message: Message, now: Instant) -> Task<Message> {
        if let Message::Warmed(generation, more) = message
            && generation == self.generation
        {
            self.warming = more;
            return Task::none();
        }
        if self.pending.is_none() {
            return Task::none();
        }
        match message {
            Message::Decoded(
                generation,
                files::Decoded {
                    path,
                    handle,
                    scheme,
                },
            ) if generation == self.generation => {
                self.cursor = Some(path);
                return image::allocate(handle)
                    .map(move |result| Message::Allocated(generation, scheme, result));
            }
            Message::Failed(generation, resume) if generation == self.generation => {
                if resume.is_some() {
                    self.cursor = resume;
                }
            }
            Message::Allocated(generation, scheme, result) if generation == self.generation => {
                match result {
                    Ok(allocation) => {
                        self.current = Some((allocation, palette::Presentation::new(scheme)));
                        self.pending = None;
                        self.next = self.source.as_ref().map(|source| now + source.interval());
                        return Task::none();
                    }
                    Err(error) => eprintln!("Wallpaper allocation: {error}"),
                }
            }
            _ => return Task::none(),
        }
        self.pending = None;
        self.next = Some(now + RETRY);
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn wallpaper_scales_to_cover_each_output_without_distortion() {
        use iced::Size;

        let source = Size::new(1920., 1080.);
        for (output, expected) in [
            (Size::new(3840., 2160.), Size::new(3840., 2160.)),
            (Size::new(720., 900.), Size::new(1600., 900.)),
            (Size::new(1600., 600.), Size::new(1600., 900.)),
        ] {
            assert_eq!(super::FIT.fit(source, output), expected);
        }
    }

    static WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    use super::{Message, RETRY, Rotation, State};
    use crate::{bar, config};
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    #[test]
    fn hotplug_and_disable_remove_only_owned_surfaces() {
        let _worker = WORKER.lock().unwrap();
        let settings = config::Background::fixture();
        let outputs = [(1, "DP-1".to_owned()), (2, "DP-2".to_owned())];
        let mut state = State::default();
        let mut cancelled = HashSet::new();
        for _ in 0..2 {
            let _ = state.sync(Some(&settings), &outputs, &mut cancelled);
        }
        assert_eq!(state.surfaces.len(), 2);
        let first = *state
            .surfaces
            .iter()
            .find(|(_, surface)| surface.output == outputs[0])
            .unwrap()
            .0;
        state.opened(first);
        let output = bar::Output {
            id: 1,
            name: Some("DP-1".into()),
        };
        let _ = state.associated(first, Some(&output), &mut cancelled);
        let _ = state.sync(Some(&settings), &outputs[..1], &mut cancelled);
        assert!(state.owns(first));
        assert_eq!(cancelled.len(), 1);
        assert!(state.rotation.pending.is_some());
        let _ = state.sync(None, &outputs, &mut cancelled);
        assert!(state.surfaces.is_empty());
        assert!(state.rotation.pending.is_none());
        assert!(!cancelled.contains(&first));
    }

    #[test]
    fn mismatched_output_cancels_late_open() {
        let mut state = State::default();
        let mut cancelled = HashSet::new();
        let _ = state.sync(
            Some(&config::Background::fixture()),
            &[(1, "DP-1".into())],
            &mut cancelled,
        );
        let id = *state.surfaces.keys().next().unwrap();
        let other = bar::Output {
            id: 2,
            name: Some("DP-1".into()),
        };
        let _ = state.associated(id, Some(&other), &mut cancelled);
        assert!(cancelled.contains(&id));
        assert!(!state.owns(id));
    }

    #[test]
    fn failed_and_stale_allocations_never_publish_the_candidate() {
        let now = Instant::now();
        let mut rotation = Rotation {
            pending: Some(now),
            generation: 2,
            ..Rotation::default()
        };
        let scheme = crate::palette::Scheme::from_seed([72, 179, 218]);
        let failed =
            |id| Message::Allocated(id, scheme, Err(iced::widget::image::Error::OutOfMemory));
        let _ = rotation.update(failed(1), now);
        assert_eq!(rotation.pending, Some(now));
        let _ = rotation.update(failed(2), now);
        assert!(rotation.current.is_none());
        assert_eq!(rotation.next, Some(now + RETRY));
    }

    #[test]
    fn stale_workers_and_timeouts_cannot_advance_rotation() {
        let _worker = WORKER.lock().unwrap();
        let settings = config::Background::fixture();
        let mut rotation = Rotation::default();
        let start = Instant::now();
        let worker = rotation.poll(Some(&settings), true, start);
        let stale = rotation.generation;
        let _ = rotation.poll(None, false, start);
        let _ = rotation.poll(Some(&settings), true, start);
        assert!(rotation.pending.is_none());
        drop(worker);
        let _ = rotation.poll(Some(&settings), true, start);
        let _ = rotation.update(Message::Failed(stale, Some("bad.png".into())), start);
        assert_eq!(rotation.pending, Some(start));
        assert!(rotation.cursor.is_none());
        let timeout = start + Duration::from_secs(30);
        let _ = rotation.poll(Some(&settings), true, timeout);
        assert!(rotation.pending.is_none());
        assert_eq!(rotation.next, Some(timeout + RETRY));
        let _ = rotation.poll(Some(&settings), true, timeout + RETRY);
        assert!(rotation.pending.is_some());
    }
}
