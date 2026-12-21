pub mod menu;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use iced::widget::{container, image, mouse_area, row, svg, text};
use iced::{Element, Task, mouse, window};
use system_tray::client::{ActivateRequest, Client, Event, UpdateEvent};
use system_tray::item::{IconPixmap, Status, StatusNotifierItem};
use system_tray::menu::TrayMenu;
use tokio::sync::broadcast::error::RecvError;

use crate::bar::{CONTENT_SIZE, ICON_SIZE};
use crate::{Menu, Message};

#[derive(Clone, Debug)]
pub struct Item {
    pub address: String,
    pub path: Option<String>,
    pub menu: Option<Arc<TrayMenu>>,
    menu_only: bool,
    icon: Icon,
}

#[derive(Clone, Debug)]
enum Icon {
    Raster(image::Handle),
    Svg(svg::Handle),
    Letter(String),
}

fn pixmap(map: &IconPixmap) -> Option<image::Handle> {
    let w = u32::try_from(map.width).ok()?;
    let h = u32::try_from(map.height).ok()?;
    if w == 0 || h == 0 || w.checked_mul(h)?.checked_mul(4)? as usize != map.pixels.len() {
        return None;
    }
    let mut rgba = map.pixels.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.rotate_left(1);
    }
    Some(image::Handle::from_rgba(w, h, rgba))
}

fn resolve(maps: Option<&[IconPixmap]>, name: Option<&str>, theme: Option<&str>) -> Option<Icon> {
    if let Some(handle) = maps
        .and_then(|m| m.iter().min_by_key(|p| p.width.abs_diff(32)))
        .and_then(pixmap)
    {
        return Some(Icon::Raster(handle));
    }
    let name = name.filter(|n| !n.is_empty())?;
    let path = Path::new(name);
    let file = if path.is_absolute() {
        path.to_owned()
    } else {
        theme
            .and_then(|dir| {
                ["png", "svg"]
                    .iter()
                    .map(|ext| Path::new(dir).join(format!("{name}.{ext}")))
                    .find(|path| path.is_file())
            })
            .or_else(|| {
                freedesktop_icons::lookup(name)
                    .with_size(32)
                    .with_cache()
                    .find()
            })?
    };
    if !file.is_file() {
        return None;
    }
    if file.extension().is_some_and(|ext| ext == "svg") {
        Some(Icon::Svg(svg::Handle::from_path(file)))
    } else {
        Some(Icon::Raster(image::Handle::from_path(file)))
    }
}

fn icon(item: &StatusNotifierItem) -> Icon {
    let theme = item.icon_theme_path.as_deref();
    if item.status == Status::NeedsAttention
        && let Some(icon) = resolve(
            item.attention_icon_pixmap.as_deref(),
            item.attention_icon_name.as_deref(),
            theme,
        )
    {
        return icon;
    }
    resolve(
        item.icon_pixmap.as_deref(),
        item.icon_name.as_deref(),
        theme,
    )
    .unwrap_or_else(|| {
        Icon::Letter(
            item.id
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .collect(),
        )
    })
}

fn menu_path(item: &StatusNotifierItem) -> Option<String> {
    item.menu
        .as_deref()
        .filter(|path| !path.is_empty() && *path != "/NO_DBUSMENU")
        .map(str::to_owned)
}

impl Item {
    fn new(address: String, item: StatusNotifierItem, menu: Option<TrayMenu>) -> Self {
        Self {
            icon: icon(&item),
            address,
            path: menu_path(&item),
            menu_only: item.item_is_menu,
            menu: menu.map(Arc::new),
        }
    }

    fn primary(&self, parent: window::Id) -> Message {
        if self.menu_only && self.path.is_some() {
            Message::OpenMenu(parent, Menu::Tray(self.address.clone()))
        } else {
            Message::Activate(ActivateRequest::Default {
                address: self.address.clone(),
                x: 0,
                y: 0,
            })
        }
    }
}

type Items = BTreeMap<String, Item>;

fn snapshot(client: &Client) -> Items {
    // Drop the lock before looking up files in the icon theme.
    let snapshot = client.items().lock().expect("tray item lock").clone();
    snapshot
        .into_iter()
        .filter(|(_, (item, _))| item.status != Status::Passive)
        .map(|(address, (item, menu))| (address.clone(), Item::new(address, item, menu)))
        .collect()
}

fn update(items: &mut Items, client: &Client, event: Event) -> bool {
    let address = match event {
        Event::Remove(address) => return items.remove(&address).is_some(),
        Event::Update(
            _,
            UpdateEvent::Title(_) | UpdateEvent::Tooltip(_) | UpdateEvent::OverlayIcon(_),
        ) => return false,
        Event::Update(
            address,
            UpdateEvent::Menu(_) | UpdateEvent::MenuDiff(_) | UpdateEvent::MenuConnect(_),
        ) => {
            let Some(item) = items.get_mut(&address) else {
                return false;
            };
            // system-tray 0.8.9 can replace the cached menu root with a subtree
            // or miss nested property changes. Revisit full layout refresh if
            // an app shows stale entries or loses sibling items while open.
            let snapshot = client.items();
            let guard = snapshot.lock().expect("tray item lock");
            let Some((source, menu)) = guard.get(&address) else {
                return false;
            };
            item.path = menu_path(source);
            item.menu = menu.clone().map(Arc::new);
            return true;
        }
        Event::Add(address, _)
        | Event::Update(
            address,
            UpdateEvent::Icon { .. } | UpdateEvent::AttentionIcon(_) | UpdateEvent::Status(_),
        ) => address,
    };
    let snapshot = client
        .items()
        .lock()
        .expect("tray item lock")
        .get(&address)
        .cloned();
    let Some((source, menu)) = snapshot.filter(|(source, _)| source.status != Status::Passive)
    else {
        return items.remove(&address).is_some();
    };
    if let Some(item) = items.get_mut(&address) {
        item.icon = icon(&source);
    } else {
        items.insert(address.clone(), Item::new(address, source, menu));
    }
    true
}

pub fn activate(client: Arc<Client>, req: ActivateRequest) -> Task<Message> {
    Task::perform(
        async move {
            if let Err(e) = client.activate(req).await {
                eprintln!("Tray activation: {e}");
            }
        },
        |_| Message::Done,
    )
}

const ICON_PADDING: i32 = (CONTENT_SIZE - ICON_SIZE) / 2;
const ICON_GAP: i32 = 6;

/// Left edge of the icon inside the scrollable tray row.
pub fn icon_offset(index: usize) -> f32 {
    ICON_PADDING as f32 + (CONTENT_SIZE + ICON_GAP) as f32 * index as f32
}

pub fn view(id: window::Id, items: &[Item]) -> Element<'_, Message> {
    row(items.iter().map(|item| {
        let icon: Element<'_, Message> = match &item.icon {
            Icon::Raster(h) => image(h.clone())
                .width(ICON_SIZE as f32)
                .height(ICON_SIZE as f32)
                .into(),
            Icon::Svg(h) => svg(h.clone())
                .width(ICON_SIZE as f32)
                .height(ICON_SIZE as f32)
                .into(),
            Icon::Letter(s) => text(s)
                .size(14)
                .width(ICON_SIZE as f32)
                .height(ICON_SIZE as f32)
                .center()
                .into(),
        };
        let target = mouse_area(container(icon).padding(ICON_PADDING as u16))
            .interaction(mouse::Interaction::Pointer)
            .on_press(item.primary(id))
            .on_middle_press(Message::Activate(ActivateRequest::Secondary {
                address: item.address.clone(),
                x: 0,
                y: 0,
            }));
        if item.path.is_some() {
            target
                .on_right_press(Message::OpenMenu(id, Menu::Tray(item.address.clone())))
                .into()
        } else {
            target.into()
        }
    }))
    .spacing(ICON_GAP as f32)
    .into()
}

async fn watch(client: Arc<Client>, output: &mut iced::futures::channel::mpsc::Sender<Message>) {
    let mut events = client.subscribe();
    let mut items = snapshot(&client);
    let mut changed = true;
    loop {
        if changed {
            let visible = items.values().cloned().collect();
            if output
                .send(Message::Tray(Some(client.clone()), visible))
                .await
                .is_err()
            {
                return;
            }
        }
        changed = match events.recv().await {
            Ok(event) => update(&mut items, &client, event),
            Err(RecvError::Lagged(_)) => {
                items = snapshot(&client);
                true
            }
            Err(RecvError::Closed) => return,
        };
    }
}

pub fn listen() -> impl Stream<Item = Message> {
    iced::stream::channel(8, async move |mut output| {
        loop {
            match Client::new().await {
                Ok(client) => watch(Arc::new(client), &mut output).await,
                Err(e) => eprintln!("Tray connection: {e}"),
            }
            if output.send(Message::Tray(None, Vec::new())).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_dimensions_and_lengths() {
        for (width, height) in [(0, 1), (-1, 1), (1, -1), (i32::MAX, 2), (1, 2)] {
            assert!(
                pixmap(&IconPixmap {
                    width,
                    height,
                    pixels: vec![0; 4]
                })
                .is_none()
            );
        }
    }

    #[test]
    fn argb_pixels_become_rgba() {
        let map = IconPixmap {
            width: 2,
            height: 1,
            pixels: vec![40, 10, 20, 30, 80, 50, 60, 70],
        };
        let Some(image::Handle::Rgba { pixels, .. }) = pixmap(&map) else {
            panic!("expected RGBA image")
        };
        assert_eq!(pixels.as_ref(), &[10, 20, 30, 40, 50, 60, 70, 80]);
    }

    fn source() -> StatusNotifierItem {
        StatusNotifierItem {
            id: "chat".into(),
            category: Default::default(),
            title: None,
            status: Status::Active,
            window_id: 0,
            icon_theme_path: None,
            icon_name: Some("/nonexistent/acul-shell-test.png".into()),
            icon_pixmap: None,
            overlay_icon_name: None,
            overlay_icon_pixmap: None,
            attention_icon_name: None,
            attention_icon_pixmap: None,
            attention_movie_name: None,
            tool_tip: None,
            item_is_menu: true,
            menu: Some("/menu".into()),
        }
    }

    #[test]
    fn missing_icon_falls_back_to_initial() {
        assert!(matches!(icon(&source()), Icon::Letter(initial) if initial == "C"));
    }

    #[test]
    fn menu_only_press_targets_originating_bar() {
        let id = window::Id::unique();
        let mut item = Item::new("chat".into(), source(), None);
        assert!(
            matches!(item.primary(id), Message::OpenMenu(parent, Menu::Tray(address)) if parent == id && address == "chat")
        );
        item.menu_only = false;
        assert!(matches!(
            item.primary(id),
            Message::Activate(ActivateRequest::Default { .. })
        ));
    }
}
