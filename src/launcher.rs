//! Application launcher adapted from Baka Launcher (see launcher/LICENSE).
mod calculator;
mod carousel;
mod catalog;
mod entry;
mod launch;
mod search;
mod stars;

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{
    button, column, container, image, operation, scrollable, stack, svg, text, text_input,
};
use iced::{Element, Fill, Task, border, mouse};

use crate::palette;

const SEARCH: &str = "launcher-search";

const RELOAD_AFTER: Duration = Duration::from_secs(60);
/// Scans can complete after the launcher window has been replaced.
pub type Scan = Result<Arc<Vec<catalog::App>>, String>;

/// Cached application tiles and the current search session.
#[derive(Default)]
pub struct State {
    last_reloaded: Option<Instant>,
    query: String,
    calculation: Option<String>,
    tiles: Vec<Tile>,
    visible: Vec<usize>,
    selected: Option<usize>,
    motion: Option<carousel::Motion>,
    wheel: f32,
    loading: bool,
    launching: bool,
    error: Option<String>,
}

struct Tile {
    entry: entry::Entry,
    icon: Icon,
}

enum Icon {
    Svg(svg::Handle),
    Raster(image::Handle),
}

/// Launcher interactions and asynchronous launch results.
#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    Submit,
    Previous,
    Next,
    Wheel(mouse::ScrollDelta),
    Close,
    Copy(String),
    Launch(usize),
    Launched(Result<(), String>),
}

/// Focus the search field once Wayland has opened the surface.
pub fn focus<M>() -> Task<M> {
    operation::focus(SEARCH)
}

impl State {
    /// Reset the query and start a scan only when the cache is stale.
    pub fn open(&mut self) -> Task<Scan> {
        self.query.clear();
        self.selected = None;
        self.reset_motion();
        self.wheel = 0.;
        self.calculation = None;
        self.launching = false;
        self.error = None;
        if self.loading {
            return Task::none();
        }
        if self
            .last_reloaded
            .is_some_and(|last| last.elapsed() < RELOAD_AFTER)
        {
            self.filter();
            return Task::none();
        }
        self.visible.clear();
        self.loading = true;
        Task::future(async {
            tokio::task::spawn_blocking(catalog::scan)
                .await
                .map_err(|error| error.to_string())?
                .map(Arc::new)
                .map_err(|error| error.to_string())
        })
    }

    /// Handle input and emit a close request after a successful submission.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Query(query) => {
                let previous = self.selected_tile();
                let motion = self.motion.take();
                self.query = query;
                self.calculation = calculator::evaluate(&self.query);
                self.filter();
                if let Some(current) = self.selected_tile() {
                    self.motion = if previous == Some(current) {
                        motion
                    } else {
                        carousel::Motion::start(-0.65, Instant::now())
                    };
                }
                if !self.tiles.is_empty() {
                    self.error = None;
                }
                Task::none()
            }
            Message::Previous | Message::Next => {
                if self.visible.len() < 2 {
                    return Task::none();
                }
                let step = if matches!(message, Message::Previous) {
                    -1
                } else {
                    1
                };
                self.navigate(step, Instant::now());
                // iced also moves the focused input's caret on horizontal arrows.
                operation::move_cursor_to_end(SEARCH)
            }
            Message::Wheel(delta) => {
                let steps = carousel::scroll(&mut self.wheel, delta);
                self.navigate(steps, Instant::now());
                Task::none()
            }
            Message::Submit => {
                if let Some(result) = &self.calculation {
                    return iced::clipboard::write(result.clone())
                        .chain(Task::done(Message::Close));
                }
                match self.selected_tile() {
                    Some(index) => self.launch(index),
                    None => Task::none(),
                }
            }
            Message::Copy(result) => {
                if self.calculation.as_ref() == Some(&result) {
                    iced::clipboard::write(result).chain(focus())
                } else {
                    Task::none()
                }
            }
            Message::Launch(index) => self.launch(index),
            Message::Close => Task::none(),
            Message::Launched(Ok(())) => Task::done(Message::Close),
            Message::Launched(Err(error)) => {
                self.launching = false;
                self.error = Some(error);
                focus()
            }
        }
    }

    /// Prepare image handles once and apply the latest query to the new catalog.
    pub fn loaded(&mut self, result: Scan) {
        self.loading = false;
        let apps = match result {
            Ok(apps) => Arc::unwrap_or_clone(apps),
            Err(error) => {
                self.error = Some(error);
                self.filter();
                return;
            }
        };
        let fallback =
            svg::Handle::from_memory(include_bytes!("launcher/application.svg").as_slice());
        self.tiles = apps
            .into_iter()
            .map(|app| {
                let icon = match app.icon {
                    Some(catalog::Icon::Svg(bytes)) => Icon::Svg(svg::Handle::from_memory(bytes)),
                    Some(catalog::Icon::Raster(bytes)) => {
                        Icon::Raster(image::Handle::from_bytes(bytes))
                    }
                    None => Icon::Svg(fallback.clone()),
                };
                Tile {
                    entry: app.entry,
                    icon,
                }
            })
            .collect();
        self.last_reloaded = Some(Instant::now());
        self.filter();
    }

    fn filter(&mut self) {
        if self.loading || self.calculation.is_some() {
            self.visible.clear();
        } else {
            self.visible = search::order(self.tiles.iter().map(|tile| &tile.entry), &self.query);
        }
        self.selected = (!self.visible.is_empty()).then_some(0);
        self.reset_motion();
        self.wheel = 0.;
    }

    fn navigate(&mut self, step: isize, now: Instant) {
        let Some(position) = self.selected else {
            return;
        };
        let count = self.visible.len() as isize;
        let step = step % count;
        let target = (position as isize + step).rem_euclid(count) as usize;
        if target != position {
            let from = self.motion.as_ref().map_or(0., |motion| motion.center(now));
            self.selected = Some(target);
            // With two apps, both arrows lead to the same visible neighbor.
            let travel = if count == 2 {
                target as isize - position as isize
            } else {
                step
            };
            self.motion = carousel::Motion::start(from - travel as f32, now);
        }
    }

    /// Subscribe to animation frames only while the strip is moving.
    pub fn animating(&self) -> bool {
        self.motion.is_some()
    }

    /// Advance the visual position independently of the selected launch target.
    pub fn tick(&mut self, now: Instant) {
        if let Some(motion) = &mut self.motion
            && motion.advance(now)
        {
            self.reset_motion();
        }
    }

    /// A closed surface leaves the catalog cached, without pending transitions.
    pub fn reset_motion(&mut self) {
        self.motion = None;
    }

    fn selected_tile(&self) -> Option<usize> {
        self.visible.get(self.selected?).copied()
    }

    fn launch(&mut self, index: usize) -> Task<Message> {
        // Catalog reloads hide the tiles. If search results change during a click,
        // keep iced's normal release behavior without tracking the press-time app.
        if self.launching || !self.visible.contains(&index) {
            return Task::none();
        }
        let entry = self.tiles[index].entry.clone();
        self.launching = true;
        self.error = None;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || launch::spawn(&entry))
                    .await
                    .map_err(|error| error.to_string())?
                    .map_err(|error| error.to_string())
            },
            Message::Launched,
        )
    }

    /// Show the calculation or application carousel for the current query.
    pub fn view(&self, stars: crate::config::Stars) -> Element<'_, Message> {
        let search = text_input("Search applications or calculate", &self.query)
            .id(SEARCH)
            .style(|theme, status| {
                let mut style = text_input::default(theme, status);
                style.background = palette::HOVER.into();
                style.border = style.border.rounded(10);
                style
            })
            .padding(14)
            .size(17)
            .on_input(Message::Query)
            .on_submit(Message::Submit);
        let mut body = column![search].spacing(16);
        if let Some(result) = &self.calculation {
            body = body.push(scrollable(
                button(
                    column![
                        text(&self.query)
                            .size(23)
                            .color(palette::MUTED)
                            .wrapping(text::Wrapping::WordOrGlyph),
                        text(format!("= {result}"))
                            .size(52)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .style(|theme: &iced::Theme| text::Style {
                                color: Some(theme.palette().primary)
                            }),
                        text("Click to copy · Enter to copy and close")
                            .size(14)
                            .color(palette::MUTED),
                    ]
                    .spacing(8)
                    .width(Fill),
                )
                .padding(18)
                .width(Fill)
                .style(button::subtle)
                .on_press(Message::Copy(result.clone())),
            ));
        } else if let Some(error) = &self.error {
            body = body.push(text(error).size(14).color(palette::ERROR));
        } else if self.loading {
            body = body.push(text("Loading applications…"));
        } else if self.visible.is_empty() {
            body = body.push(text(if self.tiles.is_empty() {
                "No applications found"
            } else {
                "No matching applications"
            }));
        }
        if let Some(position) = self.selected {
            body = body.push(carousel::view(self, position));
        }
        container(
            stack![
                stars::view(stars),
                container(body).padding(22).width(Fill).height(Fill)
            ]
            .clip(true),
        )
        .width(Fill)
        .height(Fill)
        .max_width(850)
        .max_height(456)
        .style(|theme| {
            container::background(palette::PANEL.scale_alpha(0.70)).border(
                border::rounded(18)
                    .width(1)
                    .color(theme.palette().primary.scale_alpha(0.26)),
            )
        })
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Message, State, catalog, entry};
    use std::sync::Arc;

    fn app(name: &str) -> catalog::App {
        let entry = entry::Entry::parse(
            format!("{name}.desktop"),
            "/tmp/example.desktop".into(),
            &format!("[Desktop Entry]\nType=Application\nName={name}\nExec=example\n"),
            "C",
        )
        .expect("valid entry")
        .expect("application");
        catalog::App { entry, icon: None }
    }

    fn loaded() -> State {
        let mut state = State::default();
        let _ = state.open();
        state.loaded(Ok(Arc::new(vec![app("Zulu"), app("Alpha")])));
        state
    }

    #[test]
    fn animation_stops_on_completion_close_and_query_changes() {
        let mut state = loaded();
        let now = std::time::Instant::now();
        state.navigate(1, now);
        assert!(state.animating());
        assert_eq!(state.selected_tile(), Some(0));
        state.tick(now + std::time::Duration::from_secs(1));
        assert!(!state.animating());
        let _ = state.update(Message::Previous);
        assert!(state.animating());
        state.reset_motion();
        assert!(!state.animating());
        let _ = state.update(Message::Next);
        assert!(state.animating());
        let _ = state.update(Message::Query("2+2".into()));
        assert!(!state.animating());
        assert_eq!(state.selected_tile(), None);
    }

    #[test]
    fn selection_wraps_in_both_directions_and_submits_immediately() {
        let mut state = loaded();
        assert_eq!(state.selected_tile(), Some(1));
        let _ = state.update(Message::Previous);
        assert_eq!(state.selected_tile(), Some(0));
        let _ = state.update(Message::Next);
        assert_eq!(state.selected_tile(), Some(1));
        state.reset_motion();
        let _ = state.update(Message::Next);
        assert_eq!(state.selected_tile(), Some(0));
        assert!(state.animating());
        let _ = state.view(Default::default());
        assert_eq!(state.update(Message::Submit).units(), 1);
        assert_eq!(state.update(Message::Submit).units(), 0);
    }

    #[test]
    fn a_new_top_match_animates_even_at_the_same_position() {
        let mut state = loaded();
        let _ = state.update(Message::Query("z".into()));
        assert_eq!(state.selected_tile(), Some(0));
        assert!(state.animating());
        let _ = state.update(Message::Query("zu".into()));
        assert!(state.animating());
        state.reset_motion();
        let _ = state.update(Message::Query("zul".into()));
        assert!(!state.animating());
        assert_eq!(state.update(Message::Submit).units(), 1);
    }

    #[test]
    fn large_wheel_steps_wrap_and_empty_results_clear_motion() {
        let mut state = loaded();
        state.loaded(Ok(Arc::new(vec![app("A"), app("B"), app("C")])));
        let now = std::time::Instant::now();
        state.navigate(-7, now);
        assert_eq!(state.selected, Some(2));
        assert!(state.animating());
        state.navigate(7, now);
        assert_eq!(state.selected, Some(0));
        assert!(!state.animating());
        let _ = state.update(Message::Query("missing".into()));
        state.navigate(1, now);
        assert!(!state.animating());
    }

    #[test]
    fn filtering_reopening_and_rescanning_reset_selection() {
        let mut state = loaded();
        let _ = state.update(Message::Next);
        let _ = state.open();
        assert_eq!(state.selected_tile(), Some(1));
        let _ = state.update(Message::Next);
        state.loaded(Ok(Arc::new(vec![app("Beta")])));
        assert_eq!(state.selected_tile(), Some(0));
        let _ = state.update(Message::Next);
        assert_eq!(state.selected_tile(), Some(0));
        for query in ["missing", "2 + 3"] {
            let _ = state.update(Message::Query(query.into()));
            let _ = state.update(Message::Next);
            assert_eq!(state.selected_tile(), None);
        }
    }

    #[test]
    fn reopening_reuses_the_catalog_and_resets_search() {
        let mut state = loaded();
        let last = state.last_reloaded;
        let _ = state.update(Message::Query("42".into()));
        assert_eq!(state.open().units(), 0);
        assert_eq!(state.last_reloaded, last);
        assert!(state.query.is_empty() && state.calculation.is_none());
        assert_eq!(state.visible, [1, 0]);
        assert_eq!(state.tiles.len(), 2);
    }

    #[test]
    fn repeated_opens_share_a_scan_and_failed_refresh_can_retry() {
        let mut state = State::default();
        assert_eq!(state.open().units(), 1);
        assert_eq!(state.open().units(), 0);
        state.loaded(Ok(Arc::new(vec![app("Alpha")])));
        let expired = std::time::Instant::now() - super::RELOAD_AFTER;
        state.last_reloaded = Some(expired);
        assert_eq!(state.open().units(), 1);
        assert_eq!(state.open().units(), 0);
        state.loaded(Err("scan failed".into()));
        assert_eq!(state.last_reloaded, Some(expired));
        assert_eq!(state.visible, [0]);
        assert_eq!(state.open().units(), 1);
    }

    #[test]
    fn calculation_wins_over_matching_apps_even_when_scan_finishes_later() {
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(Message::Query("42".into()));
        state.loaded(Ok(Arc::new(vec![app("42")])));
        assert_eq!(state.calculation.as_deref(), Some("42"));
        assert!(state.visible.is_empty());
        assert_eq!(state.update(Message::Launch(0)).units(), 0);
        assert!(!state.launching);
        let _ = state.view(Default::default());
    }

    #[test]
    fn copy_click_and_enter_request_clipboard_and_follow_up_without_launching() {
        let mut state = loaded();
        let _ = state.update(Message::Query("2 + 3 * 4".into()));
        assert_eq!(state.calculation.as_deref(), Some("14"));
        assert_eq!(state.update(Message::Copy("14".into())).units(), 2);
        assert_eq!(state.update(Message::Submit).units(), 2);
        assert_eq!(state.query, "2 + 3 * 4");
        assert!(!state.launching);
    }

    #[test]
    fn invalid_expression_restores_search_and_rejects_stale_copy() {
        let mut state = loaded();
        let _ = state.update(Message::Query("1k + 25".into()));
        assert_eq!(state.calculation.as_deref(), Some("1025"));
        let _ = state.update(Message::Query("2 +".into()));
        assert!(state.calculation.is_none());
        assert_eq!(state.update(Message::Submit).units(), 0);
        let _ = state.update(Message::Query("alpha".into()));
        assert_eq!(state.visible, [1]);
        assert_eq!(state.update(Message::Copy("1025".into())).units(), 0);
    }

    #[test]
    fn search_before_scan_finishes_respects_query_and_renders_long_labels() {
        let mut state = State::default();
        let _ = state.open();
        let _ = state.update(Message::Query("alpha".into()));
        state.loaded(Ok(Arc::new(vec![app("Zulu"), app(&"Alpha".repeat(60))])));
        assert_eq!(state.visible, [1]);
        assert!(!state.loading);
        let _ = state.view(Default::default());
    }

    #[test]
    fn stale_click_and_empty_submit_do_nothing() {
        let mut state = loaded();
        let _ = state.update(Message::Query("alpha".into()));
        let _ = state.update(Message::Launch(0));
        let _ = state.update(Message::Launch(usize::MAX));
        assert!(!state.launching);
        let _ = state.update(Message::Query("missing".into()));
        let _ = state.update(Message::Submit);
        assert!(!state.launching);
        assert!(state.visible.is_empty());
    }

    #[test]
    fn submit_once_then_retry_after_failure() {
        let mut state = loaded();
        assert_eq!(state.visible, [1, 0]);
        let _ = state.update(Message::Submit);
        assert!(state.launching);
        assert_eq!(state.update(Message::Submit).units(), 0);
        assert_eq!(state.update(Message::Launch(0)).units(), 0);
        let _ = state.update(Message::Launched(Err("Application unavailable".into())));
        assert!(!state.launching);
        assert_eq!(state.error.as_deref(), Some("Application unavailable"));
        let _ = state.update(Message::Launch(0));
        assert!(state.error.is_none());
        assert!(state.launching);
    }
}
