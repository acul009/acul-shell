//! Passive cards share one bounded layer and never take keyboard focus.
use super::{Client, Command, Event, Item, Key, PRESENTATION_TIMEOUT};
use crate::{Message, bar, palette};
use iced::widget::{button, column, container, image, keyed_column, mouse_area, row, space, text};
use iced::{Center, Element, Fill, Task, border, window};
use iced_exwlshell::actions::RegionActionCB;
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, Margin, NewLayerShellSettings, OutputOption,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: usize = 3;
const WIDTH: u32 = 328;
const HEIGHT: u32 = 146;
const GAP: u32 = 8;
const MOTION: Duration = Duration::from_millis(160);

struct Card {
    item: Arc<Item>,
    start: Instant,
    opacity: f32,
    leaving: bool,
    presented: bool,
}

impl Card {
    fn moving(&self) -> bool {
        self.leaving || self.opacity < 1.
    }

    fn advance(&mut self, now: Instant) {
        if self.moving() {
            let t = (now.saturating_duration_since(self.start).as_secs_f32()
                / MOTION.as_secs_f32())
            .min(1.);
            let eased = t * t * (3. - 2. * t);
            self.opacity = if self.leaving { 1. - eased } else { eased };
        }
    }

    fn view(&self) -> Element<'_, Command> {
        let item = &self.item;
        let key = item.key;
        let opacity = self.opacity;
        let fg = palette::TEXT.scale_alpha(opacity);
        let dim = palette::MUTED.scale_alpha(opacity);
        let icon: Element<'_, Command> = if let Some(handle) = &item.icon {
            image(handle.clone())
                .width(26)
                .height(26)
                .opacity(opacity)
                .into()
        } else {
            container(text("✦").size(21).color(dim)).center(26).into()
        };
        let close = button(text("×").size(20).color(fg))
            .padding([0, 5])
            .style(button::text)
            .on_press(Command::Dismiss(key));
        let header = row![
            icon,
            container(
                text(&item.app)
                    .size(14)
                    .color(dim)
                    .wrapping(text::Wrapping::None)
            )
            .width(Fill)
            .height(21)
            .clip(true),
            close
        ]
        .spacing(8)
        .align_y(Center);
        let mut actions = row![].spacing(6).width(Fill);
        let mut default = None;
        let mut count = 0;
        for (name, label) in &item.actions {
            let action = Command::Invoke(key, name.clone());
            if name == "default" {
                default = Some(action);
            } else if count < 2 {
                count += 1;
                actions = actions.push(
                    button(
                        text(label)
                            .size(13)
                            .color(fg)
                            .wrapping(text::Wrapping::None),
                    )
                    .clip(true)
                    .width(Fill)
                    .height(26)
                    .padding(4)
                    .style(move |_, _| button::Style {
                        background: Some(palette::HOVER.scale_alpha(opacity).into()),
                        border: border::rounded(6),
                        ..Default::default()
                    })
                    .on_press(action),
                );
            }
        }
        let mut content = column![
            header,
            container(
                text(&item.title)
                    .size(16)
                    .color(fg)
                    .wrapping(text::Wrapping::None)
            )
            .width(Fill)
            .height(21)
            .clip(true),
            container(
                text(&item.body)
                    .size(14)
                    .color(fg)
                    .wrapping(text::Wrapping::WordOrGlyph)
            )
            .width(Fill)
            .height(Fill)
            .clip(true)
        ]
        .spacing(4);
        if count > 0 {
            content = content.push(actions);
        }
        let panel = container(content)
            .padding(12)
            .width(Fill)
            .height(HEIGHT as f32)
            .clip(true)
            .style(move |theme: &iced::Theme| {
                container::background(palette::PANEL.scale_alpha(0.92 * opacity)).border(
                    border::rounded(14).width(1).color(
                        if item.critical {
                            palette::ERROR
                        } else {
                            theme.palette().primary.scale_alpha(0.28)
                        }
                        .scale_alpha(opacity),
                    ),
                )
            });
        let mut card = mouse_area(panel)
            .on_enter(Command::Hover(key, true))
            .on_exit(Command::Hover(key, false));
        if let Some(action) = default {
            card = card.on_release(action);
        }
        let shift = ((1. - opacity) * 16.).round();
        container(card)
            .padding(iced::Padding::ZERO.left(shift))
            .height(HEIGHT as f32)
            .width(Fill)
            .clip(true)
            .into()
    }
}

struct Surface {
    id: window::Id,
    output: Option<bar::Output>,
    opened: bool,
    associated: bool,
}

#[derive(Default)]
pub struct State {
    surface: Option<Surface>,
    cards: Vec<Card>,
    client: Option<Client>,
    // Hide is asynchronous. Suppressed revisions cannot be replayed by old snapshots.
    hidden: HashSet<Key>,
}

impl State {
    pub fn owns(&self, id: window::Id) -> bool {
        self.surface.as_ref().is_some_and(|s| s.id == id)
    }

    fn ready(&self) -> Option<window::Id> {
        self.surface
            .as_ref()
            .filter(|s| s.opened && s.associated)
            .map(|s| s.id)
    }

    pub fn animating(&self) -> Option<window::Id> {
        self.ready().filter(|_| self.cards.iter().any(Card::moving))
    }

    pub fn view(&self) -> Element<'_, Command> {
        if self.ready().is_none() {
            return space().into();
        }
        keyed_column(self.cards.iter().map(|card| (card.item.key, card.view())))
            .spacing(GAP)
            .width(Fill)
            .into()
    }

    pub fn action(&self, id: window::Id, command: Command) {
        let key = match &command {
            Command::Hover(key, _) | Command::Invoke(key, _) | Command::Dismiss(key) => *key,
            _ => return,
        };
        if self.ready() == Some(id)
            && self
                .cards
                .iter()
                .any(|card| card.item.key == key && !card.leaving)
            && let Some(client) = &self.client
        {
            client.send(command);
        }
    }

    fn hide(&mut self, key: Key) {
        if self.hidden.insert(key)
            && let Some(client) = &self.client
        {
            client.send(Command::Hide(key));
        }
    }

    pub fn sync(
        &mut self,
        event: &Event,
        blocked: bool,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<Message> {
        self.client = Some(event.client.clone());
        let snapshot = &event.snapshot;
        self.hidden.retain(|key| {
            snapshot
                .items
                .iter()
                .any(|item| item.popup && item.key == *key)
        });
        let now = Instant::now();
        let mut old = std::mem::take(&mut self.cards);
        for item in snapshot
            .items
            .iter()
            .filter(|item| item.active && item.popup)
        {
            if blocked
                || !snapshot.available
                || (snapshot.dnd && !item.critical)
                || self.cards.len() == LIMIT
                || self.hidden.contains(&item.key)
            {
                self.hide(item.key);
                continue;
            }
            let card = if let Some(index) = old.iter().position(|c| c.item.key == item.key) {
                old.remove(index)
            } else {
                // A replacement swaps content in place without replaying the entrance.
                let replacement = old.iter().any(|c| c.item.key.id == item.key.id);
                Card {
                    item: item.clone(),
                    start: now,
                    opacity: if replacement { 1. } else { 0. },
                    leaving: false,
                    presented: false,
                }
            };
            self.cards.push(card);
        }
        if blocked || !snapshot.available {
            return self.suppress(cancelled);
        }
        if self.ready().is_some() {
            for mut card in old {
                if self.cards.len() == LIMIT {
                    break;
                }
                if self.hidden.contains(&card.item.key)
                    || snapshot
                        .items
                        .iter()
                        .any(|item| item.key.id == card.item.key.id && item.active)
                {
                    continue;
                }
                if !card.leaving {
                    if card.moving() {
                        continue;
                    }
                    card.leaving = true;
                    card.start = now;
                }
                self.cards.push(card);
            }
        }
        if self.cards.is_empty() {
            return self.suppress(cancelled);
        }
        if self.surface.is_some() {
            return self.present();
        }
        let id = window::Id::unique();
        self.surface = Some(Surface {
            id,
            output: None,
            opened: false,
            associated: false,
        });
        Task::batch([
            Task::perform(crate::focused_output(), move |name| {
                Message::ToastTarget(id, name)
            }),
            Task::perform(
                async { tokio::time::sleep(PRESENTATION_TIMEOUT).await },
                move |_| Message::OverlayTimeout(id),
            ),
        ])
    }

    pub fn target(
        &mut self,
        id: window::Id,
        output: Option<&bar::Output>,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<Message> {
        let Some(surface) = self
            .surface
            .as_mut()
            .filter(|s| s.id == id && s.output.is_none())
        else {
            return Task::none();
        };
        let Some((output, name)) = output.and_then(|o| Some((o, o.name.clone()?))) else {
            return self.suppress(cancelled);
        };
        surface.output = Some(output.clone());
        let settings = NewLayerShellSettings {
            layer: Layer::Overlay,
            anchor: Anchor::Top | Anchor::Right,
            size: LayerSize::px(WIDTH, (HEIGHT + GAP) * LIMIT as u32 - GAP),
            exclusive_zone: Some(-1),
            margin: Some(Margin {
                top: bar::HEIGHT as i32 + 6,
                right: 4,
                ..Default::default()
            }),
            output_option: OutputOption::OutputName(name),
            keyboard_interactivity: KeyboardInteractivity::None,
            namespace: Some("acul-shell-notifications".into()),
            ..Default::default()
        };
        Task::done(Message::NewLayerShell { settings, id })
    }

    pub fn opened(&mut self, id: window::Id) -> Task<Message> {
        if let Some(surface) = self.surface.as_mut().filter(|s| s.id == id) {
            surface.opened = true;
            return self.present();
        }
        Task::none()
    }

    pub fn associated(
        &mut self,
        id: window::Id,
        output: Option<&bar::Output>,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<Message> {
        let Some(surface) = self.surface.as_mut().filter(|s| s.id == id) else {
            return Task::none();
        };
        if !surface
            .output
            .as_ref()
            .zip(output)
            .is_some_and(|(a, b)| a.id == b.id && a.name == b.name)
        {
            return self.suppress(cancelled);
        }
        surface.associated = true;
        self.present()
    }

    fn present(&mut self) -> Task<Message> {
        if self.ready().is_some()
            && let Some(client) = &self.client
        {
            for card in &mut self.cards {
                if !card.presented {
                    card.presented = true;
                    card.start = Instant::now();
                    client.send(Command::Presented(card.item.key));
                }
            }
        }
        self.region()
    }

    fn region(&self) -> Task<Message> {
        let Some(surface) = self.surface.as_ref().filter(|s| s.opened) else {
            return Task::none();
        };
        let rows: Vec<_> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, card)| card.presented && !card.moving())
            .map(|(index, _)| index as u32 * (HEIGHT + GAP))
            .collect();
        Task::done(Message::SetInputRegion {
            id: surface.id,
            callback: RegionActionCB::new(move |region| {
                for &y in &rows {
                    if let Err(error) = region.add(0, y as i32, WIDTH as i32, HEIGHT as i32) {
                        eprintln!("Notification input region: {error}");
                    }
                }
            }),
        })
    }

    pub fn tick(&mut self, id: window::Id, now: Instant) -> Task<Message> {
        if self.ready() != Some(id) {
            return Task::none();
        }
        let mut changed = false;
        for card in &mut self.cards {
            let moving = card.moving();
            card.advance(now);
            changed |= moving && !card.moving() || card.leaving && card.opacity == 0.;
        }
        self.cards.retain(|card| !card.leaving || card.opacity > 0.);
        if self.cards.is_empty() {
            self.surface = None;
            return window::close(id);
        }
        if changed { self.region() } else { Task::none() }
    }

    pub fn timeout(
        &mut self,
        id: window::Id,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<Message> {
        if self.owns(id) && self.ready().is_none() {
            self.suppress(cancelled)
        } else {
            Task::none()
        }
    }

    pub fn removed(
        &mut self,
        output_id: u32,
        cancelled: &mut HashSet<window::Id>,
    ) -> Task<Message> {
        if self
            .surface
            .as_ref()
            .and_then(|s| s.output.as_ref())
            .is_some_and(|o| o.id == output_id)
        {
            self.suppress(cancelled)
        } else {
            Task::none()
        }
    }

    pub fn closed(&mut self, id: window::Id) -> Task<Message> {
        if self.owns(id) {
            self.surface = None;
            self.retire();
        }
        Task::none()
    }

    fn retire(&mut self) {
        for card in std::mem::take(&mut self.cards) {
            self.hide(card.item.key);
        }
    }

    pub fn suppress(&mut self, cancelled: &mut HashSet<window::Id>) -> Task<Message> {
        self.retire();
        if let Some(surface) = self.surface.take()
            && surface.output.is_some()
        {
            if !surface.opened {
                cancelled.insert(surface.id);
            }
            return window::close(surface.id);
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Snapshot;
    use super::*;
    use tokio::sync::mpsc;

    fn event(count: u32) -> (Event, mpsc::Receiver<Command>) {
        let (tx, rx) = mpsc::channel(20);
        let items = (1..=count)
            .map(|id| {
                Arc::new(Item {
                    key: Key {
                        generation: 1,
                        id,
                        revision: 1,
                    },
                    app: "player".into(),
                    title: "test".into(),
                    body: "hello".into(),
                    icon: None,
                    actions: vec![],
                    timestamp: chrono::Local::now(),
                    unread: true,
                    active: true,
                    popup: true,
                    critical: false,
                })
            })
            .collect();
        (
            Event {
                client: Client(tx),
                snapshot: Arc::new(Snapshot {
                    items,
                    dnd: false,
                    available: true,
                }),
            },
            rx,
        )
    }

    #[test]
    fn visibility_requires_both_events_and_no_replay_after_suppression() {
        let (event, mut rx) = event(4);
        let mut state = State::default();
        let mut cancelled = HashSet::new();
        let _ = state.sync(&event, false, &mut cancelled);
        let id = state.surface.as_ref().unwrap().id;
        let output = bar::Output {
            id: 1,
            name: Some("one".into()),
        };
        assert!(matches!(rx.try_recv(),Ok(Command::Hide(k)) if k.id==4));
        let _ = state.target(id, Some(&output), &mut cancelled);
        let _ = state.opened(id);
        assert!(rx.try_recv().is_err());
        let _ = state.associated(id, Some(&output), &mut cancelled);
        assert_eq!(state.animating(), Some(id));
        for _ in 0..3 {
            assert!(matches!(rx.try_recv(), Ok(Command::Presented(_))));
        }
        let _ = state.tick(id, Instant::now() + MOTION);
        assert_eq!(state.animating(), None);
        let _ = state.view();
        let key = event.snapshot.items[0].key;
        state.action(id, Command::Hover(key, true));
        assert!(matches!(rx.try_recv(), Ok(Command::Hover(_, true))));
        let _ = state.removed(1, &mut cancelled);
        assert!(!state.owns(id));
        let _ = state.sync(&event, false, &mut cancelled);
        assert!(state.surface.is_none());
    }

    #[test]
    fn timeout_rejects_late_creation() {
        let (event, _rx) = event(1);
        let mut state = State::default();
        let mut cancelled = HashSet::new();
        let _ = state.sync(&event, false, &mut cancelled);
        let id = state.surface.as_ref().unwrap().id;
        let output = bar::Output {
            id: 1,
            name: Some("one".into()),
        };
        let _ = state.target(id, Some(&output), &mut cancelled);
        let _ = state.timeout(id, &mut cancelled);
        assert!(cancelled.contains(&id));
        let _ = state.closed(id);
        assert!(!state.owns(id));
    }
}
