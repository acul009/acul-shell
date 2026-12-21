//! One fixed hit target per workspace, independent of the star's visual size.
use std::time::{Duration, Instant};

use iced::widget::{button, container, pin, row, space, stack, svg, text, tooltip};
use iced::{Element, Fill, border};
use niri_ipc::Workspace;

use super::CONTENT_SIZE;
use crate::{Message, palette};

const STEP: f32 = 30.;
const MID: f32 = CONTENT_SIZE as f32 / 2.;
const TRAVEL: Duration = Duration::from_millis(250);

pub(super) struct Motion {
    from: (f32, f32),
    to: (f32, f32),
    started: Instant,
    sample: Instant,
}

impl Motion {
    pub(super) fn start(
        previous: Option<Self>,
        from: usize,
        to: usize,
        now: Instant,
    ) -> Option<Self> {
        let from = match previous {
            Some(mut motion) => {
                motion.sample = motion.sample.max(now);
                motion.position()
            }
            None => center(from),
        };
        let to = center(to);
        (from != to).then_some(Self {
            from,
            to,
            started: now,
            sample: now,
        })
    }

    pub(super) fn finished(&mut self, now: Instant) -> bool {
        self.sample = self.sample.max(now);
        self.sample.duration_since(self.started) >= TRAVEL
    }

    pub(super) fn position(&self) -> (f32, f32) {
        let t =
            (self.sample.duration_since(self.started).as_secs_f32() / TRAVEL.as_secs_f32()).min(1.);
        let progress = t * t * (3. - 2. * t);
        let mix = |a: f32, b: f32| a + (b - a) * progress;
        (mix(self.from.0, self.to.0), mix(self.from.1, self.to.1))
    }
}

fn center(index: usize) -> (f32, f32) {
    let y = if index.is_multiple_of(2) {
        MID - 2.
    } else {
        MID + 2.
    };
    (STEP * (index as f32 + 0.5), y)
}

fn star_size(workspace: &Workspace) -> f32 {
    if workspace.active_window_id.is_some() {
        15.
    } else {
        9.
    }
}

pub(super) fn view(workspaces: &[Workspace], halo: Option<(f32, f32)>) -> Element<'_, Message> {
    let star = svg::Handle::from_memory(include_bytes!("star.svg").as_slice());
    let mut scene = stack![
        space()
            .width(STEP * workspaces.len() as f32)
            .height(CONTENT_SIZE as f32)
    ];
    if workspaces.len() > 1 {
        let links = row((0..workspaces.len() - 1).map(|index| {
            let path = if index.is_multiple_of(2) {
                include_bytes!("link.svg").as_slice()
            } else {
                include_bytes!("rise.svg").as_slice()
            };
            svg(svg::Handle::from_memory(path))
                .width(STEP)
                .height(4)
                .into()
        }));
        scene = scene.push(pin(links).x(STEP / 2.).y(MID - 2.));
    }
    if let Some(active) = workspaces.iter().position(|workspace| workspace.is_active) {
        let (x, y) = halo.unwrap_or_else(|| center(active));
        let halo = svg(svg::Handle::from_memory(
            include_bytes!("halo.svg").as_slice(),
        ))
        .width(20)
        .height(20)
        .style(|theme: &iced::Theme, _| svg::Style {
            color: Some(theme.palette().primary),
        });
        scene = scene.push(pin(halo).x(x - 10.).y(y - 10.));
    }
    let buttons = row(workspaces.iter().enumerate().map(|(index, workspace)| {
        let size = star_size(workspace);
        let active = workspace.is_active;
        let glyph =
            svg(star.clone())
                .width(size)
                .height(size)
                .style(move |theme: &iced::Theme, _| svg::Style {
                    color: Some(if active {
                        theme.palette().primary
                    } else {
                        palette::TEXT
                    }),
                });
        let mut target = stack![
            space().width(STEP).height(CONTENT_SIZE as f32),
            pin(glyph)
                .x((STEP - size) / 2.)
                .y(center(index).1 - size / 2.)
        ];
        if workspace.is_urgent {
            target = target.push(pin(text("!").size(12).color(palette::ERROR)).x(24.));
        }
        let button = button(target)
            .padding(0)
            .style(|_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then_some(palette::TEXT.scale_alpha(0.13).into()),
                border: border::rounded(7),
                ..Default::default()
            })
            .on_press(Message::Focus(workspace.id));
        tooltip(
            button,
            container(text(workspace.idx.to_string()).size(12))
                .padding([1, 4])
                .style(|_| {
                    container::background(palette::HOVER)
                        .color(palette::TEXT)
                        .border(border::rounded(4))
                }),
            tooltip::Position::Right,
        )
        .padding(0)
        .snap_within_viewport(true)
        .into()
    }))
    .height(Fill);
    scene.push(buttons).into()
}

#[cfg(test)]
mod tests {
    use super::{center, star_size, view};
    use crate::bar::State;
    use niri_ipc::Workspace;
    use std::time::{Duration, Instant};

    fn strip(active: u8) -> [Workspace; 2] {
        [1u8, 2].map(|idx| Workspace {
            id: u64::from(idx) + 10,
            idx,
            name: None,
            output: Some("DP-1".into()),
            is_active: idx == active,
            is_focused: false,
            is_urgent: false,
            active_window_id: None,
        })
    }

    #[test]
    fn travel_retargets_continuously_and_ignores_stale_ticks() {
        let mut bar = State::default();
        let start = Instant::now();
        let half = start + Duration::from_millis(125);
        bar.transition(&strip(1), &strip(2), start);
        bar.tick(half);
        bar.tick(start);
        assert_eq!(bar.motion.as_ref().unwrap().position(), (30., 12.));
        bar.transition(&strip(2), &strip(1), half);
        assert_eq!(bar.motion.as_ref().unwrap().position(), (30., 12.));
        bar.tick(half + Duration::from_millis(125));
        assert_eq!(bar.motion.as_ref().unwrap().position(), (22.5, 11.));
        bar.tick(half + Duration::from_secs(30));
        assert!(!bar.animating());
    }

    #[test]
    fn status_changes_are_local_and_topology_changes_cancel_motion() {
        let mut bar = State::default();
        let mut other = State::default();
        let start = Instant::now();
        let mut status = strip(2);
        status[1].is_focused = true;
        status[1].active_window_id = Some(42);
        status[0].is_urgent = true;
        bar.transition(&[], &strip(1), start);
        assert!(!bar.animating());
        bar.transition(&strip(1), &strip(2), start);
        bar.transition(&strip(2), &status, start);
        other.transition(&strip(2), &status, start);
        assert!(bar.animating() && !other.animating());
        status.reverse();
        bar.transition(&strip(2), &status, start);
        assert!(!bar.animating());
        bar.transition(&strip(1), &strip(2), start);
        bar.transition(&strip(2), &[], start);
        assert!(!bar.animating());
    }

    #[test]
    fn empty_active_and_urgent_workspaces_keep_the_same_target() {
        let mut ws = Workspace {
            id: 45,
            idx: 3,
            name: None,
            output: Some("DP-1".into()),
            is_active: true,
            is_focused: false,
            is_urgent: true,
            active_window_id: Some(12),
        };
        let occupied = star_size(&ws);
        let _ = view(std::slice::from_ref(&ws), None);
        ws.active_window_id = None;
        assert!(star_size(&ws) < occupied);
        let _ = view(std::slice::from_ref(&ws), None);
        assert_eq!(center(0), (15., 10.));
        assert_eq!(center(1), (45., 14.));
    }
}
