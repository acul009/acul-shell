//! Noninteractive Wayland backgrounds sharing one synchronized image rotation.
mod files;
mod selection;

use std::collections::{HashMap, HashSet};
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
    Warmed(u64, bool, bool),
    Planned(u64, Box<files::Plan>),
    Failed(u64),
    Decoded(Request, Option<image::Handle>),
    Allocated(Request, Result<image::Allocation, image::Error>),
    Verified(u64, bool),
}

impl State {
    pub fn owns(&self, id: window::Id) -> bool {
        self.surfaces.contains_key(&id)
    }

    pub fn opened(&mut self, id: window::Id) {
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.opened = true;
            self.refresh_outputs();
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
            self.refresh_outputs();
            return Task::none();
        }
        self.retry = Some(Instant::now() + RETRY);
        self.close(id, cancelled)
    }

    pub fn closed(&mut self, id: window::Id) {
        if self.surfaces.remove(&id).is_some() {
            self.refresh_outputs();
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
        self.refresh_outputs();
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
        self.refresh_outputs();
        tasks.push(
            self.rotation
                .poll(settings.filter(|_| !wanted.is_empty()), now)
                .map(crate::Message::Background),
        );
        Task::batch(tasks)
    }

    fn refresh_outputs(&mut self) {
        let mut ready: Vec<_> = self
            .surfaces
            .iter()
            .filter(|(_, surface)| surface.associated && surface.opened)
            .collect();
        ready.sort_unstable_by_key(|(_, surface)| &surface.output);
        self.rotation
            .set_outputs(ready.into_iter().map(|(&id, _)| id).collect());
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        self.rotation.update(message, Instant::now())
    }

    pub fn presentation(&self) -> &palette::Presentation {
        &self.rotation.presentation
    }

    pub fn animating(&self) -> impl Iterator<Item = window::Id> + '_ {
        self.rotation.fades.keys().copied()
    }

    pub fn tick(&mut self, id: window::Id, now: Instant) {
        if let Some(fade) = self.rotation.fades.get_mut(&id)
            && fade.advance(now)
        {
            self.rotation.fades.remove(&id);
            if self.rotation.fades.is_empty() {
                self.rotation.schedule(now);
            }
        }
    }

    pub fn view(&self, id: window::Id) -> Element<'_, crate::Message> {
        let cover = |allocation: &image::Allocation| {
            image(allocation.handle().clone())
                .width(Fill)
                .height(Fill)
                .content_fit(FIT)
        };
        let content: Element<'_, crate::Message> = match self.rotation.current.get(&id) {
            None => space().into(),
            Some((_, allocation)) => match self.rotation.fades.get(&id) {
                Some(fade) => {
                    iced::widget::stack![cover(&fade.old), cover(allocation).opacity(fade.opacity)]
                        .into()
                }
                None => cover(allocation).into(),
            },
        };
        container(content)
            .center(Fill)
            .clip(true)
            .style(|_| container::background(palette::PANEL))
            .into()
    }
}

struct Fade<T> {
    old: T,
    start: Instant,
    duration: Duration,
    opacity: f32,
}

impl<T> Fade<T> {
    fn advance(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration {
            self.opacity = 1.;
            return true;
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        self.opacity = self.opacity.max(t * t * (3. - 2. * t));
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    generation: u64,
    output: window::Id,
    file: files::Wallpaper,
}

struct Stage {
    plan: files::Plan,
    allocations: HashMap<files::Wallpaper, image::Allocation>,
    request: Option<Request>,
}

#[derive(Default)]
struct Rotation {
    catalog: Arc<Mutex<files::Catalog>>,
    warming: bool,
    source: Option<config::Background>,
    outputs: Vec<window::Id>,
    current: HashMap<window::Id, (files::Wallpaper, image::Allocation)>,
    fades: HashMap<window::Id, Fade<image::Allocation>>,
    presentation: palette::Presentation,
    anchor: Option<files::Wallpaper>,
    failed: Option<files::Wallpaper>,
    repair: bool,
    generation: u64,
    stage: Option<Stage>,
    pending: Option<Instant>,
    next: Option<Instant>,
}

impl Rotation {
    fn invalidate(&mut self) {
        self.generation += 1;
        self.pending = None;
        self.stage = None;
        self.next = None;
    }

    fn set_outputs(&mut self, outputs: Vec<window::Id>) {
        if self.outputs == outputs {
            return;
        }
        self.invalidate();
        self.outputs = outputs;
        self.current.retain(|id, _| self.outputs.contains(id));
        self.fades.retain(|id, _| self.outputs.contains(id));
        if !self
            .current
            .values()
            .any(|(file, _)| Some(file) == self.anchor.as_ref())
        {
            self.anchor = self
                .outputs
                .iter()
                .find_map(|id| self.current.get(id).map(|(file, _)| file.clone()));
        }
        self.repair = self.anchor.is_some();
    }

    fn poll(&mut self, source: Option<&config::Background>, now: Instant) -> Task<Message> {
        let directory_changed = self.source.as_ref().map(config::Background::directory)
            != source.map(config::Background::directory);
        if directory_changed
            || self.source.as_ref().map(config::Background::interval)
                != source.map(config::Background::interval)
        {
            self.fades.clear();
            if directory_changed {
                self.catalog = Arc::default();
                self.failed = None;
                self.anchor = None;
            }
            self.invalidate();
            self.repair = false;
            self.source = source.cloned();
            if source.is_none() {
                self.current.clear();
                self.presentation = palette::Presentation::default();
            }
        } else if self.source.as_ref() != source {
            self.source = source.cloned();
        }
        let Some(source) = source else {
            return Task::none();
        };
        if !self.fades.is_empty() {
            return Task::none();
        }
        if let Some(started) = self.pending {
            // A renderer can disappear before answering the allocation request.
            if now.duration_since(started) >= Duration::from_secs(30) {
                self.retry(now);
                eprintln!("Wallpaper request timed out");
            }
            return Task::none();
        }
        let waiting = self.next.is_some_and(|next| now < next);
        if self.outputs.is_empty() || (waiting && !self.warming) {
            return Task::none();
        }
        let Ok(permit) = picture::DECODER.try_acquire() else {
            return Task::none();
        };
        let catalog = self.catalog.clone();
        if waiting {
            self.warming = false;
            let generation = self.generation;
            let anchor = self.anchor.clone();
            return Task::future(async move {
                let (more, compatible) = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    catalog.lock().unwrap().warm_one(anchor.as_ref())
                })
                .await
                .unwrap_or_default();
                Message::Warmed(generation, more, compatible)
            });
        }
        self.warming = true;
        self.pending = Some(now);
        self.generation += 1;
        let generation = self.generation;
        let directory = source.directory().to_owned();
        let current: Vec<_> = self
            .outputs
            .iter()
            .map(|id| self.current.get(id).map(|(file, _)| file.clone()))
            .collect();
        let preserve = self.anchor.clone().filter(|_| self.repair);
        let failed = self.failed.take();
        Task::future(async move {
            match tokio::task::spawn_blocking(move || {
                let _permit = permit;
                catalog.lock().unwrap().plan(
                    &directory,
                    &current,
                    preserve.as_ref(),
                    failed.as_ref(),
                )
            })
            .await
            {
                Ok(Ok(plan)) => Message::Planned(generation, Box::new(plan)),
                Ok(Err(error)) => {
                    eprintln!("Wallpaper: {error}");
                    Message::Failed(generation)
                }
                Err(error) => {
                    eprintln!("Wallpaper worker: {error}");
                    Message::Failed(generation)
                }
            }
        })
    }

    fn retry(&mut self, now: Instant) {
        self.failed = self
            .stage
            .as_mut()
            .and_then(|stage| stage.request.take())
            .map(|request| request.file);
        self.invalidate();
        self.next = Some(now + RETRY);
    }

    // One missing revision at a time bounds peak pixel memory. Repeated
    // assignments only clone the allocation's reference-counted handle.
    fn advance(&mut self, now: Instant) -> Task<Message> {
        self.pending = Some(now);
        let stage = self.stage.as_mut().unwrap();
        let generation = self.generation;
        // Consume any pixels decoded during the scan before decoding a companion.
        let assignments = self.outputs.iter().zip(&stage.plan.choices);
        let anchor = assignments
            .clone()
            .find(|(_, file)| **file == stage.plan.anchor);
        for (&output, file) in anchor.into_iter().chain(assignments) {
            if stage.allocations.contains_key(file) {
                continue;
            }
            if let Some((_, allocation)) = self.current.values().find(|(old, _)| old == file) {
                stage.allocations.insert(file.clone(), allocation.clone());
                continue;
            }
            let request = Request {
                generation,
                output,
                file: file.clone(),
            };
            stage.request = Some(request.clone());
            if file == &stage.plan.anchor
                && let Some(handle) = stage.plan.handle.take()
            {
                return allocate(request, handle);
            }
            let catalog = self.catalog.clone();
            let file = file.clone();
            return Task::future(async move {
                let permit = picture::DECODER.acquire().await.unwrap();
                let handle = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    catalog.lock().unwrap().decode(&file)
                })
                .await
                .unwrap_or_default();
                Message::Decoded(request, handle)
            });
        }
        let files: Vec<_> = stage.allocations.keys().cloned().collect();
        Task::future(async move {
            let valid =
                tokio::task::spawn_blocking(move || files.iter().all(files::Wallpaper::unchanged))
                    .await
                    .unwrap_or(false);
            Message::Verified(generation, valid)
        })
    }

    fn publish(&mut self, now: Instant) {
        let stage = self.stage.take().unwrap();
        let duration = self
            .source
            .as_ref()
            .map_or(Duration::ZERO, config::Background::crossfade);
        let mut previous = std::mem::take(&mut self.current);
        self.current = self
            .outputs
            .iter()
            .copied()
            .zip(stage.plan.choices)
            .map(|(id, file)| {
                let allocation = stage.allocations[&file].clone();
                if !duration.is_zero()
                    && let Some((old_file, old)) = previous.remove(&id)
                    && old_file != file
                {
                    self.fades.insert(
                        id,
                        Fade {
                            old,
                            start: now,
                            duration,
                            opacity: 0.,
                        },
                    );
                }
                (id, (file, allocation))
            })
            .collect();
        self.anchor = Some(stage.plan.anchor);
        if self.presentation.scheme() != stage.plan.scheme {
            self.presentation = palette::Presentation::new(stage.plan.scheme);
        }
        self.repair = false;
        self.pending = None;
        self.next = None;
        if self.fades.is_empty() {
            self.schedule(now);
        }
    }

    fn schedule(&mut self, now: Instant) {
        if self.repair {
            return;
        }
        self.next = self.source.as_ref().map(|source| now + source.interval());
    }

    fn update(&mut self, message: Message, now: Instant) -> Task<Message> {
        if let Message::Warmed(generation, more, compatible) = message
            && generation == self.generation
        {
            self.warming = more;
            let mut seen = HashSet::new();
            if compatible && self.current.values().any(|(file, _)| !seen.insert(file)) {
                self.repair = true;
                self.next = None;
            }
            if more {
                return Task::done(Message::Poll);
            }
            return Task::none();
        }
        if self.pending.is_none() {
            return Task::none();
        }
        let expected = self.stage.as_ref().and_then(|stage| stage.request.as_ref());
        match message {
            Message::Planned(generation, plan)
                if generation == self.generation && self.stage.is_none() =>
            {
                self.stage = Some(Stage {
                    plan: *plan,
                    allocations: HashMap::new(),
                    request: None,
                });
                return self.advance(now);
            }
            Message::Decoded(request, handle) if Some(&request) == expected => {
                if let Some(handle) = handle {
                    self.pending = Some(now);
                    return allocate(request, handle);
                }
            }
            Message::Allocated(request, result) if Some(&request) == expected => match result {
                Ok(allocation) => {
                    let stage = self.stage.as_mut().unwrap();
                    stage.allocations.insert(request.file, allocation);
                    stage.request = None;
                    return self.advance(now);
                }
                Err(error) => eprintln!("Wallpaper allocation: {error}"),
            },
            Message::Verified(generation, valid)
                if generation == self.generation && self.stage.is_some() && expected.is_none() =>
            {
                if valid {
                    self.publish(now);
                    return Task::none();
                }
            }
            Message::Failed(generation) if generation == self.generation => {}
            _ => return Task::none(),
        }
        self.retry(now);
        Task::none()
    }
}

fn allocate(request: Request, handle: image::Handle) -> Task<Message> {
    image::allocate(handle).map(move |result| Message::Allocated(request.clone(), result))
}

#[cfg(test)]
mod tests {
    #[test]
    fn fades_finish_independently_on_the_same_timeline() {
        let start = Instant::now();
        let fade = || super::Fade {
            old: (),
            start,
            duration: Duration::from_secs(2),
            opacity: 0.,
        };
        let mut fast = fade();
        let mut slow = fade();
        assert!(!fast.advance(start));
        assert_eq!(fast.opacity, 0.);
        assert!(!slow.advance(start + Duration::from_secs(1)));
        assert_eq!(slow.opacity, 0.5);
        assert!(fast.advance(start + Duration::from_secs(2)));
        assert_eq!(fast.opacity, 1.);
        assert!(!slow.advance(start));
        assert_eq!(slow.opacity, 0.5);
        assert!(slow.advance(start + Duration::from_secs(3)));
    }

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
    fn reconnect_with_reused_name_rejects_old_window_replies() {
        let settings = config::Background::fixture();
        let outputs = [(3, "DP-3".to_owned())];
        let mut state = State::default();
        let mut cancelled = HashSet::new();
        let _ = state.sync(Some(&settings), &outputs, &mut cancelled);
        let first = *state.surfaces.keys().next().unwrap();
        let output = bar::Output {
            id: 3,
            name: Some("DP-3".into()),
        };
        state.opened(first);
        let _ = state.associated(first, Some(&output), &mut cancelled);
        let now = Instant::now();
        let old = state.rotation.generation;
        state.rotation.pending = Some(now);
        state.closed(first);
        assert!(state.rotation.pending.is_none());
        state.retry = None;
        let _ = state.sync(Some(&settings), &outputs, &mut cancelled);
        let new = *state.surfaces.keys().next().unwrap();
        assert_ne!(first, new);
        let _ = state.associated(new, Some(&output), &mut cancelled);
        state.opened(new);
        assert_eq!(state.rotation.outputs, [new]);
        state.rotation.pending = Some(now);
        let _ = state.update(Message::Failed(old));
        assert_eq!(state.rotation.pending, Some(now));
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
        let a = super::files::Wallpaper::fixture("Cargo.toml");
        let b = super::files::Wallpaper::fixture("Cargo.lock");
        let request = super::Request {
            generation: 2,
            output: iced::window::Id::unique(),
            file: b.clone(),
        };
        rotation.stage = Some(super::Stage {
            plan: super::files::Plan {
                anchor: a.clone(),
                choices: vec![a, b.clone()],
                scheme,
                handle: None,
            },
            allocations: Default::default(),
            request: Some(request.clone()),
        });
        let failed =
            |request| Message::Allocated(request, Err(iced::widget::image::Error::OutOfMemory));
        let _ = rotation.update(
            failed(super::Request {
                generation: 1,
                ..request.clone()
            }),
            now,
        );
        assert_eq!(rotation.pending, Some(now));
        let _ = rotation.update(failed(request), now);
        assert!(rotation.current.is_empty());
        assert_eq!(rotation.failed, Some(b));
        assert_eq!(
            rotation.presentation.scheme(),
            crate::palette::Scheme::default()
        );
        assert_eq!(rotation.next, Some(now + RETRY));
    }

    #[test]
    fn stale_workers_and_timeouts_cannot_advance_rotation() {
        let _worker = WORKER.lock().unwrap();
        let settings = config::Background::fixture();
        let mut rotation = Rotation::default();
        rotation.set_outputs(vec![iced::window::Id::unique()]);
        let start = Instant::now();
        let worker = rotation.poll(Some(&settings), start);
        let stale = rotation.generation;
        let _ = rotation.poll(None, start);
        let _ = rotation.poll(Some(&settings), start);
        assert!(rotation.pending.is_none());
        drop(worker);
        let _ = rotation.poll(Some(&settings), start);
        let _ = rotation.update(Message::Failed(stale), start);
        assert_eq!(rotation.pending, Some(start));
        assert!(rotation.anchor.is_none());
        let timeout = start + Duration::from_secs(30);
        let _ = rotation.poll(Some(&settings), timeout);
        assert!(rotation.pending.is_none());
        assert_eq!(rotation.next, Some(timeout + RETRY));
        let _ = rotation.poll(Some(&settings), timeout + RETRY);
        assert!(rotation.pending.is_some());
    }
}
