//! One notification owner per session, shared by every bar and popup.
mod bus;
pub mod center;
pub mod toasts;

use chrono::{DateTime, Local};
use iced::futures::{SinkExt, Stream};
use iced::widget::image::Handle;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};
use zbus::fdo;

const ACTIVE: usize = 64;
const HISTORY: usize = 100;
const ICON_BYTES: usize = 8 * 1024 * 1024;
const PRESENTATION_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    generation: u64,
    id: u32,
    revision: u64,
}

#[derive(Clone)]
pub struct Item {
    pub key: Key,
    pub app: String,
    pub title: String,
    pub body: String,
    pub icon: Option<Handle>,
    pub actions: Vec<(String, String)>,
    pub timestamp: DateTime<Local>,
    pub unread: bool,
    pub active: bool,
    pub popup: bool,
    pub critical: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub items: Vec<Arc<Item>>,
    pub dnd: bool,
    pub available: bool,
}

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot")
            .field("count", &self.items.len())
            .field("dnd", &self.dnd)
            .field("available", &self.available)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    Dismiss(Key),
    Clear(Vec<Key>),
    Read(Vec<Key>),
    Invoke(Key, String),
    Dnd(bool),
    Hover(Key, bool),
    Presented(Key),
    Hide(Key),
}

#[derive(Clone, Debug)]
pub struct Client(mpsc::Sender<Command>);

impl Client {
    pub fn send(&self, command: Command) {
        if self.0.try_send(command).is_err() {
            eprintln!("Notification service unavailable or busy");
        }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub snapshot: Arc<Snapshot>,
    pub client: Client,
}

pub fn listen() -> impl Stream<Item = Event> {
    iced::stream::channel(1, async |mut output| {
        let (updates, mut snapshots) = watch::channel(Arc::new(Snapshot::default()));
        let (tx, mut commands) = mpsc::channel(ACTIVE);
        let client = Client(tx);
        let service = async {
            let mut state = State::default();
            let mut wait = 1;
            loop {
                if let Ok(connection) = zbus::Connection::session().await {
                    let generation = state.generation;
                    let _ = bus::serve(connection, &mut state, &updates, &mut commands).await;
                    if state.generation != generation {
                        state.disconnect();
                        updates.send_replace(state.snapshot(false));
                        wait = 1;
                    }
                }
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait = (wait * 2).min(30);
            }
        };
        let forward = async {
            while snapshots.changed().await.is_ok() {
                let snapshot = snapshots.borrow_and_update().clone();
                if output
                    .send(Event {
                        snapshot,
                        client: client.clone(),
                    })
                    .await
                    .is_err()
                {
                    break;
                }
            }
        };
        tokio::select! { _ = service => (), _ = forward => () }
    })
}

struct Notice {
    sender: String,
    replaces: u32,
    app: String,
    title: String,
    body: String,
    actions: Vec<(String, String)>,
    icon: Option<Handle>,
    critical: bool,
    resident: bool,
    transient: bool,
    timeout: Option<Duration>,
}

enum Request {
    Notify(Notice, oneshot::Sender<fdo::Result<u32>>),
    Close(String, u32, oneshot::Sender<fdo::Result<()>>),
}

#[derive(Debug, PartialEq)]
enum Signal {
    Action(u32, String),
    Closed(u32, u32),
}

enum Timer {
    Pending(Instant, Option<Duration>),
    Running(Instant),
    Paused(Duration),
    Off,
}

impl Timer {
    fn start(now: Instant, timeout: Option<Duration>) -> Self {
        timeout.map_or(Self::Off, |duration| Self::Running(now + duration))
    }
}

struct Row {
    item: Arc<Item>,
    sender: String,
    resident: bool,
    transient: bool,
    timer: Timer,
}

impl Row {
    fn hide(&mut self, now: Instant) {
        if self.item.popup {
            Arc::make_mut(&mut self.item).popup = false;
        }
        match self.timer {
            Timer::Paused(left) => self.timer = Timer::Running(now + left),
            Timer::Pending(start, timeout) => self.timer = Timer::start(start, timeout),
            _ => {}
        }
    }

    fn archive(&mut self) {
        let item = Arc::make_mut(&mut self.item);
        item.active = false;
        item.popup = false;
        item.actions.clear();
        self.timer = Timer::Off;
    }
}

#[derive(Default)]
struct State {
    rows: Vec<Row>,
    generation: u64,
    revision: u64,
    last_id: u32,
    dnd: bool,
}

impl State {
    fn snapshot(&self, available: bool) -> Arc<Snapshot> {
        Arc::new(Snapshot {
            available,
            dnd: self.dnd,
            items: self.rows.iter().map(|row| row.item.clone()).collect(),
        })
    }

    fn disconnect(&mut self) {
        self.rows.retain(|row| !row.transient);
        for row in &mut self.rows {
            row.archive();
        }
        self.rows.truncate(HISTORY);
    }

    fn active(&self, id: u32, sender: &str) -> fdo::Result<Option<usize>> {
        let found = self
            .rows
            .iter()
            .position(|row| row.item.active && row.item.key.id == id);
        if found.is_some_and(|i| self.rows[i].sender != sender) {
            return Err(fdo::Error::AccessDenied(
                "Different notification owner".into(),
            ));
        }
        Ok(found)
    }

    fn notify(&mut self, mut notice: Notice, now: Instant) -> fdo::Result<u32> {
        let mut id = notice.replaces;
        if let Some(i) = self.active(id, &notice.sender)? {
            self.rows.remove(i);
        } else if self.rows.iter().filter(|row| row.item.active).count() >= ACTIVE {
            return Err(fdo::Error::LimitsExceeded(
                "Too many active notifications".into(),
            ));
        }
        if id == 0 {
            loop {
                self.last_id = self.last_id.wrapping_add(1).max(1);
                if self.rows.iter().all(|row| row.item.key.id != self.last_id) {
                    id = self.last_id;
                    break;
                }
            }
        }
        if let Some(icon) = &notice.icon {
            let used: usize = self
                .rows
                .iter()
                .filter_map(|row| row.item.icon.as_ref())
                .map(icon_size)
                .sum();
            if used + icon_size(icon) > ICON_BYTES {
                notice.icon = None;
            }
        }
        self.revision += 1;
        let popup = notice.critical || !self.dnd;
        let item = Item {
            key: Key {
                generation: self.generation,
                id,
                revision: self.revision,
            },
            app: notice.app,
            title: notice.title,
            body: notice.body,
            actions: notice.actions,
            icon: notice.icon,
            timestamp: Local::now(),
            unread: true,
            active: true,
            popup,
            critical: notice.critical,
        };
        self.rows.insert(
            0,
            Row {
                item: Arc::new(item),
                sender: notice.sender,
                resident: notice.resident,
                transient: notice.transient,
                timer: if popup {
                    Timer::Pending(now, notice.timeout)
                } else {
                    Timer::start(now, notice.timeout)
                },
            },
        );
        Ok(id)
    }

    fn close(&mut self, i: usize, reason: u32, signals: &mut Vec<Signal>) {
        let row = &self.rows[i];
        if row.item.active {
            signals.push(Signal::Closed(row.item.key.id, reason));
        }
        if reason == 1 && !row.transient {
            self.rows[i].archive();
            let mut count = 0;
            self.rows.retain(|row| {
                row.item.active || {
                    count += 1;
                    count <= HISTORY
                }
            });
        } else {
            self.rows.remove(i);
        }
    }

    fn request(&mut self, request: Request, now: Instant, signals: &mut Vec<Signal>) {
        match request {
            Request::Notify(notice, reply) => {
                let _ = reply.send(self.notify(notice, now));
            }
            Request::Close(sender, id, reply) => {
                let result = self.active(id, &sender).and_then(|i| {
                    let i =
                        i.ok_or_else(|| fdo::Error::InvalidArgs("Unknown notification".into()))?;
                    self.close(i, 3, signals);
                    Ok(())
                });
                let _ = reply.send(result);
            }
        }
    }

    fn command(&mut self, command: Command, now: Instant, signals: &mut Vec<Signal>) {
        match command {
            Command::Dnd(enabled) => {
                self.dnd = enabled;
                if enabled {
                    for row in &mut self.rows {
                        if !row.item.critical {
                            row.hide(now);
                        }
                    }
                }
            }
            Command::Clear(keys) => {
                for key in keys {
                    self.command(Command::Dismiss(key), now, signals);
                }
            }
            Command::Read(keys) => {
                for row in &mut self.rows {
                    if row.item.unread && keys.contains(&row.item.key) {
                        Arc::make_mut(&mut row.item).unread = false;
                    }
                }
            }
            command => {
                for i in 0..self.rows.len() {
                    let row = &mut self.rows[i];
                    let key = row.item.key;
                    match &command {
                        Command::Dismiss(k) if *k == key => self.close(i, 2, signals),
                        Command::Invoke(k, action)
                            if *k == key
                                && row.item.actions.iter().any(|(name, _)| name == action) =>
                        {
                            signals.push(Signal::Action(key.id, action.clone()));
                            if !row.resident {
                                self.close(i, 2, signals);
                            }
                        }
                        Command::Presented(k) if *k == key => {
                            if let Timer::Pending(_, timeout) = row.timer {
                                row.timer = Timer::start(now, timeout);
                            }
                        }
                        Command::Hide(k) if *k == key => row.hide(now),
                        Command::Hover(k, hovered) if *k == key && row.item.popup => {
                            match (&row.timer, hovered) {
                                (Timer::Running(end), true) => {
                                    row.timer = Timer::Paused(end.saturating_duration_since(now))
                                }
                                (Timer::Paused(left), false) => {
                                    row.timer = Timer::Running(now + *left)
                                }
                                _ => {}
                            }
                        }
                        _ => continue,
                    }
                    break;
                }
            }
        }
    }

    fn deadline(&self) -> Option<Instant> {
        self.rows
            .iter()
            .filter_map(|row| match row.timer {
                Timer::Pending(start, _) => Some(start + PRESENTATION_TIMEOUT),
                Timer::Running(end) => Some(end),
                _ => None,
            })
            .min()
    }

    fn expire(&mut self, now: Instant, signals: &mut Vec<Signal>) {
        for row in &mut self.rows {
            if let Timer::Pending(start, _) = row.timer
                && now >= start + PRESENTATION_TIMEOUT
            {
                row.hide(now);
            }
        }
        while let Some(i) = self
            .rows
            .iter()
            .position(|row| matches!(row.timer, Timer::Running(end) if now >= end))
        {
            self.close(i, 1, signals);
        }
    }
}

fn icon_size(handle: &Handle) -> usize {
    match handle {
        Handle::Rgba { pixels, .. } => pixels.len(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(replaces: u32) -> Notice {
        Notice {
            sender: ":1.2".into(),
            replaces,
            app: "Test".into(),
            title: "Title".into(),
            body: "Private text".into(),
            actions: vec![("open".into(), "Open".into())],
            icon: None,
            critical: false,
            resident: false,
            transient: false,
            timeout: Some(Duration::from_secs(5)),
        }
    }

    #[test]
    fn replacement_invalidates_hover_and_queued_actions() {
        let start = Instant::now();
        let mut state = State::default();
        let id = state.notify(notice(0), start).unwrap();
        let old = state.rows[0].item.key;
        let mut signals = vec![];
        state.command(Command::Presented(old), start, &mut signals);
        state.command(Command::Hover(old, true), start, &mut signals);
        assert!(state.deadline().is_none());
        let next = start + Duration::from_secs(8);
        let mut foreign = notice(id);
        foreign.sender = ":1.3".into();
        assert!(state.notify(foreign, next).is_err());
        assert_eq!(state.notify(notice(id), next).unwrap(), id);
        let new = state.rows[0].item.key;
        state.command(Command::Hide(new), next, &mut signals);
        state.command(Command::Invoke(old, "open".into()), next, &mut signals);
        state.command(Command::Dismiss(old), next, &mut signals);
        assert!(signals.is_empty());
        assert_eq!(state.deadline(), Some(next + Duration::from_secs(5)));
        state.expire(next + Duration::from_secs(5), &mut signals);
        assert_eq!(signals, [Signal::Closed(id, 1)]);
        assert!(!state.rows[0].item.active);
        assert!(state.rows[0].item.actions.is_empty());
    }

    #[test]
    fn replacing_a_critical_card_during_dnd_rechecks_delivery() {
        let mut state = State::default();
        let now = Instant::now();
        let mut signals = vec![];
        state.command(Command::Dnd(true), now, &mut signals);
        let mut urgent = notice(0);
        urgent.critical = true;
        urgent.timeout = None;
        let id = state.notify(urgent, now).unwrap();
        let old = state.rows[0].item.key;
        assert!(state.rows[0].item.popup);
        let mut update = notice(id);
        update.actions.clear();
        update.transient = true;
        state.notify(update, now).unwrap();
        state.command(Command::Clear(vec![old]), now, &mut signals);
        state.command(Command::Dnd(false), now, &mut signals);
        assert!(!state.rows[0].item.popup);
        assert!(state.rows[0].item.actions.is_empty());
        state.expire(now + Duration::from_secs(5), &mut signals);
        assert!(state.rows.is_empty());
        assert_eq!(signals, [Signal::Closed(id, 1)]);
    }

    #[test]
    fn history_limits_and_reconnect_preserve_only_inert_items() {
        let mut state = State::default();
        let now = Instant::now();
        let mut signals = vec![];
        state.command(Command::Dnd(true), now, &mut signals);
        for _ in 0..HISTORY + 1 {
            state.notify(notice(0), now).unwrap();
            state.expire(now + Duration::from_secs(6), &mut signals);
        }
        assert_eq!(state.rows.len(), HISTORY);
        for _ in 0..ACTIVE {
            state.notify(notice(0), now).unwrap();
        }
        assert!(state.notify(notice(0), now).is_err());
        let old = state.rows[0].item.key;
        let mut transient = notice(old.id);
        transient.transient = true;
        state.notify(transient, now).unwrap();
        state.disconnect();
        assert!(
            state
                .rows
                .iter()
                .all(|row| !row.item.active && !row.transient)
        );
        state.generation += 1;
        state.notify(notice(old.id), now).unwrap();
        state.command(Command::Clear(vec![old]), now, &mut signals);
        assert!(state.rows[0].item.active);
    }

    #[test]
    fn ordered_action_and_pause_on_hover() {
        let mut state = State::default();
        let now = Instant::now();
        let id = state.notify(notice(0), now).unwrap();
        let key = state.rows[0].item.key;
        let mut signals = vec![];
        state.command(Command::Presented(key), now, &mut signals);
        state.command(
            Command::Hover(key, true),
            now + Duration::from_secs(2),
            &mut signals,
        );
        state.command(
            Command::Hide(key),
            now + Duration::from_secs(9),
            &mut signals,
        );
        assert_eq!(state.deadline(), Some(now + Duration::from_secs(12)));
        state.command(Command::Invoke(key, "open".into()), now, &mut signals);
        assert_eq!(
            signals,
            [Signal::Action(id, "open".into()), Signal::Closed(id, 2)]
        );
        assert!(state.rows.is_empty());
    }
}
