//! A single popup navigates the levels of one live DBusMenu.
use crate::{config, palette, stars};
use std::sync::Arc;
use std::time::Duration;

use iced::keyboard::key::Named;
use iced::widget::{button, column, container, operation, row, rule, scrollable, stack, text};
use iced::{Center, Element, Fill, Task, border};
use system_tray::client::{ActivateRequest, Client};
use system_tray::menu::{MenuItem, MenuType, ToggleState, ToggleType, TrayMenu};

const LIST: &str = "tray-menu";
const ROW: f32 = 34.0;
const SEPARATOR: f32 = 9.0;
const PADDING: f32 = 8.0;
const TIMEOUT: Duration = Duration::from_secs(2);

/// Navigation and activation state for one popup and its live menu tree.
pub struct State {
    pub address: String,
    pub path: String,
    menu: Option<Arc<TrayMenu>>,
    branch: Vec<i32>,
    selected: Option<i32>,
    generation: u64,
    busy: bool,
    status: Option<&'static str>,
}

/// Popup input and replies from the tray application.
#[derive(Debug, Clone)]
pub enum Message {
    Key(Named),
    Choose(u64, i32),
    Shown(u64, bool),
    Activated(bool),
    Close,
}

fn enabled(item: &MenuItem) -> bool {
    item.visible && item.enabled && matches!(item.menu_type, MenuType::Standard)
}

fn row_style(theme: &iced::Theme, selected: bool, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Disabled => (None, palette::MUTED),
        _ if selected => (
            Some(theme.palette().primary.into()),
            theme.extended_palette().primary.base.text,
        ),
        button::Status::Hovered | button::Status::Pressed => {
            (Some(palette::HOVER.into()), palette::TEXT)
        }
        button::Status::Active => (None, palette::TEXT),
    };
    button::Style {
        background,
        text_color,
        border: border::rounded(7),
        ..Default::default()
    }
}

fn item_height(item: &MenuItem) -> f32 {
    if matches!(item.menu_type, MenuType::Separator) {
        SEPARATOR
    } else {
        ROW
    }
}

fn branch(item: &MenuItem) -> bool {
    item.children_display.as_deref() == Some("submenu") || !item.submenu.is_empty()
}

fn find(items: &[MenuItem], id: i32) -> Option<&MenuItem> {
    items.iter().find(|item| item.id == id && enabled(item))
}

fn level<'a>(menu: Option<&'a TrayMenu>, path: &[i32]) -> (&'a [MenuItem], usize) {
    let mut items = menu.map_or(&[][..], |tree| tree.submenus.as_slice());
    for (depth, &id) in path.iter().enumerate() {
        let Some(parent) = find(items, id).filter(|item| branch(item)) else {
            return (items, depth);
        };
        items = &parent.submenu;
    }
    (items, path.len())
}

impl State {
    /// Start at the root of the latest available menu.
    pub fn new(address: String, path: String, menu: Option<Arc<TrayMenu>>) -> Self {
        let mut state = Self {
            address,
            path,
            menu: None,
            branch: Vec::new(),
            selected: None,
            generation: 0,
            busy: false,
            status: None,
        };
        state.refresh(menu);
        state
    }

    /// Keep the valid part of the navigation path across tree revisions.
    pub fn refresh(&mut self, menu: Option<Arc<TrayMenu>>) {
        match (&self.menu, &menu) {
            (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return,
            (None, None) => return,
            (Some(old), Some(new)) if new.id.wrapping_sub(old.id) > i32::MAX as u32 => return,
            _ => {}
        }
        self.menu = menu;
        self.generation += 1;
        self.status = None;
        let (items, depth) = level(self.menu.as_deref(), &self.branch);
        self.branch.truncate(depth);
        self.selected = self
            .selected
            .and_then(|id| find(items, id))
            .or_else(|| items.iter().find(|item| enabled(item)))
            .map(|item| item.id);
    }

    fn items(&self) -> &[MenuItem] {
        level(self.menu.as_deref(), &self.branch).0
    }

    /// Notify the application before displaying the current submenu.
    pub fn start(&self, client: Arc<Client>) -> Task<Message> {
        let generation = self.generation;
        let address = self.address.clone();
        let path = self.path.clone();
        let parent = self.branch.last().copied().unwrap_or(0);
        Task::perform(
            async move {
                matches!(
                    tokio::time::timeout(
                        TIMEOUT,
                        client.about_to_show_menuitem(address, path, parent)
                    )
                    .await,
                    Ok(Ok(_))
                )
            },
            move |ok| Message::Shown(generation, ok),
        )
    }

    fn select(&mut self, down: bool) {
        let mut choices = self
            .items()
            .iter()
            .filter(|item| enabled(item))
            .map(|item| item.id);
        self.selected = if down {
            choices
                .clone()
                .skip_while(|id| Some(*id) != self.selected)
                .nth(1)
                .or_else(|| choices.next())
        } else {
            choices
                .clone()
                .rev()
                .skip_while(|id| Some(*id) != self.selected)
                .nth(1)
                .or_else(|| choices.next_back())
        };
    }

    fn reveal(&self) -> Task<Message> {
        let y: f32 = self
            .items()
            .iter()
            .filter(|item| item.visible)
            .take_while(|item| Some(item.id) != self.selected)
            .map(item_height)
            .sum();
        operation::scroll_to(
            LIST,
            scrollable::AbsoluteOffset {
                x: 0.,
                y: (y - 4. * ROW).max(0.),
            },
        )
    }

    fn choice(&self, generation: u64, id: i32) -> Option<&MenuItem> {
        if self.busy || generation != self.generation {
            return None;
        }
        let (items, depth) = level(self.menu.as_deref(), &self.branch);
        if depth != self.branch.len() {
            return None;
        }
        find(items, id)
    }

    fn shown(&mut self, generation: u64, ok: bool) {
        if generation == self.generation && (!ok || self.menu.is_none()) {
            self.status = Some("Menu unavailable");
        }
    }

    /// Resolve keyboard and pointer selections against the current revision.
    pub fn update(&mut self, message: Message, client: Arc<Client>) -> Task<Message> {
        let target = match message {
            Message::Close => return Task::none(),
            Message::Key(Named::Escape) => return Task::done(Message::Close),
            Message::Activated(ok) => {
                self.busy = false;
                if ok {
                    return Task::done(Message::Close);
                }
                self.status = Some("Action unavailable");
                return Task::none();
            }
            Message::Shown(generation, ok) => {
                self.shown(generation, ok);
                return Task::none();
            }
            _ if self.busy => return Task::none(),
            Message::Key(Named::ArrowLeft | Named::Backspace) => {
                if let Some(id) = self.branch.pop() {
                    self.generation += 1;
                    self.selected = Some(id);
                    self.status = None;
                    return self.reveal();
                }
                return Task::none();
            }
            Message::Key(key @ (Named::ArrowDown | Named::ArrowUp)) => {
                self.select(key == Named::ArrowDown);
                return self.reveal();
            }
            Message::Key(Named::Enter | Named::Space) => self.selected,
            Message::Key(Named::ArrowRight) => self
                .selected
                .filter(|&id| self.choice(self.generation, id).is_some_and(branch)),
            Message::Choose(generation, id) => self.choice(generation, id).map(|item| item.id),
            Message::Key(_) => None,
        };
        let Some(item) = target.and_then(|id| self.choice(self.generation, id)) else {
            return Task::none();
        };
        let id = item.id;
        if branch(item) {
            self.selected = item
                .submenu
                .iter()
                .find(|child| enabled(child))
                .map(|child| child.id);
            self.branch.push(id);
            self.generation += 1;
            self.status = None;
            return Task::batch([self.start(client), self.reveal()]);
        }
        self.busy = true;
        self.status = None;
        let request = ActivateRequest::MenuItem {
            address: self.address.clone(),
            menu_path: self.path.clone(),
            submenu_id: id,
        };
        Task::perform(
            async move {
                matches!(
                    tokio::time::timeout(TIMEOUT, client.activate(request)).await,
                    Ok(Ok(()))
                )
            },
            Message::Activated,
        )
    }

    /// Requested popup height including navigation and status rows.
    pub fn height(&self) -> u32 {
        let rows: f32 = self
            .items()
            .iter()
            .filter(|item| item.visible)
            .map(item_height)
            .sum();
        let mut height = rows + 2. * PADDING;
        if !self.branch.is_empty() {
            height += ROW;
        }
        if self.status.is_some() || rows == 0. {
            height += ROW;
        }
        height.min(360.) as u32
    }

    /// Render the current level with disabled actions and selection highlighting.
    pub fn view(&self, stars: config::Stars) -> Element<'_, Message> {
        let mut panel = column![];
        if !self.branch.is_empty() {
            panel = panel.push(
                button("‹  Back")
                    .width(Fill)
                    .height(ROW)
                    .style(|theme, status| row_style(theme, false, status))
                    .on_press(Message::Key(Named::ArrowLeft)),
            );
        }
        if let Some(status) = self.status {
            panel = panel.push(text(status).size(14).height(ROW).align_y(Center));
        }
        let mut rows = column![];
        let items = self.items();
        if self.status.is_none() && !items.iter().any(|item| item.visible) {
            rows = rows.push(
                text(if self.menu.is_none() {
                    "Loading…"
                } else {
                    "No actions"
                })
                .size(14)
                .height(ROW)
                .align_y(Center),
            );
        }
        for item in items.iter().filter(|item| item.visible) {
            if matches!(item.menu_type, MenuType::Separator) {
                rows = rows.push(rule::horizontal(SEPARATOR));
                continue;
            }
            let mark = match (&item.toggle_type, &item.toggle_state) {
                (ToggleType::CannotBeToggled, _) => "",
                (_, ToggleState::Indeterminate) => "−",
                (ToggleType::Checkmark, ToggleState::On) => "✓",
                (ToggleType::Checkmark, ToggleState::Off) => "□",
                (ToggleType::Radio, ToggleState::On) => "●",
                (ToggleType::Radio, ToggleState::Off) => "○",
            };
            let content = row![
                text(mark).width(20).size(14),
                text(item.label.as_deref().unwrap_or_default())
                    .size(14)
                    .width(Fill)
                    .wrapping(text::Wrapping::None),
                text(if branch(item) { "›" } else { "" }),
            ]
            .align_y(Center);
            let selected = self.selected == Some(item.id);
            let mut action = button(content)
                .style(move |theme, status| row_style(theme, selected, status))
                .width(Fill)
                .height(ROW)
                .padding([6, 8])
                .clip(true);
            if enabled(item) && !self.busy {
                action = action.on_press(Message::Choose(self.generation, item.id));
            }
            rows = rows.push(action);
        }
        // Dim the stars behind labels. Together the two layers give the panel 92% opacity.
        let actions = container(panel.push(scrollable(rows).id(LIST).height(Fill)))
            .padding(PADDING)
            .width(Fill)
            .height(Fill)
            .style(|_| {
                container::background(palette::PANEL.scale_alpha(0.6)).border(border::rounded(14))
            });
        let field = container(stars::view(stars)).padding(PADDING);
        container(stack![actions].push_under(field))
            .style(|_| {
                container::background(palette::PANEL.scale_alpha(0.8)).border(border::rounded(14))
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, MenuItem, MenuType, State, TrayMenu};

    fn item(id: i32) -> MenuItem {
        MenuItem {
            id,
            enabled: true,
            visible: true,
            ..Default::default()
        }
    }

    fn tree(id: u32, submenus: Vec<MenuItem>) -> Arc<TrayMenu> {
        Arc::new(TrayMenu { id, submenus })
    }

    fn state(menu: Arc<TrayMenu>) -> State {
        State::new("app".into(), "/menu".into(), Some(menu))
    }

    #[test]
    fn height_tracks_visible_rows_headers_and_scroll_limit() {
        let mut popup = state(tree(
            1,
            vec![MenuItem {
                submenu: vec![
                    item(2),
                    MenuItem {
                        visible: false,
                        ..item(3)
                    },
                    MenuItem {
                        menu_type: MenuType::Separator,
                        ..item(4)
                    },
                ],
                ..item(1)
            }],
        ));
        assert_eq!(popup.height(), 50);
        popup.branch.push(1);
        assert_eq!(popup.height(), 93);
        popup.status = Some("Action unavailable");
        assert_eq!(popup.height(), 127);
        popup.refresh(Some(tree(2, (1..20).map(item).collect())));
        assert_eq!(popup.height(), 360);
        popup.refresh(None);
        assert_eq!(popup.height(), 50);
    }

    #[test]
    fn navigation_wraps_and_skips_non_actions() {
        let mut popup = state(tree(
            1,
            vec![
                MenuItem {
                    visible: false,
                    ..item(1)
                },
                item(2),
                MenuItem {
                    menu_type: MenuType::Separator,
                    ..item(3)
                },
                MenuItem {
                    enabled: false,
                    ..item(4)
                },
                item(5),
            ],
        ));
        assert_eq!(popup.selected, Some(2));
        popup.select(true);
        assert_eq!(popup.selected, Some(5));
        popup.select(true);
        assert_eq!(popup.selected, Some(2));
        popup.select(false);
        assert_eq!(popup.selected, Some(5));
    }

    #[test]
    fn property_refresh_keeps_selection_but_invalidates_old_click_and_reply() {
        let menu = tree(5, vec![item(1), item(2)]);
        let mut popup = state(menu.clone());
        popup.select(true);
        let initial = popup.generation;
        popup.refresh(Some(menu));
        assert_eq!(popup.generation, initial);
        popup.refresh(Some(tree(
            5,
            vec![MenuItem {
                label: Some("Pause".into()),
                ..item(2)
            }],
        )));
        popup.shown(initial, false);
        assert_eq!(popup.status, None);
        assert_eq!(popup.selected, Some(2));
        assert!(popup.choice(initial, 2).is_none());
        assert_eq!(
            popup
                .choice(popup.generation, 2)
                .and_then(|i| i.label.as_deref()),
            Some("Pause")
        );
        popup.refresh(Some(tree(4, vec![item(9)])));
        assert_eq!(popup.selected, Some(2));
    }

    #[test]
    fn disabled_ancestor_invalidates_submenu_and_clears_path() {
        let mut popup = state(tree(
            1,
            vec![MenuItem {
                submenu: vec![item(7)],
                ..item(1)
            }],
        ));
        popup.branch.push(1);
        assert!(popup.choice(popup.generation, 7).is_some());
        popup.refresh(Some(tree(
            2,
            vec![
                MenuItem {
                    enabled: false,
                    submenu: vec![item(7)],
                    ..item(1)
                },
                item(3),
            ],
        )));
        assert!(popup.branch.is_empty());
        assert_eq!(popup.selected, Some(3));
        assert!(popup.choice(popup.generation, 7).is_none());
        popup.refresh(None);
        assert!(popup.selected.is_none());
    }
}
