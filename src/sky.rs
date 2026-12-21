//! Offline lunar phase and solar events shared by the clock and calendar.
mod sun;

use chrono::{DateTime, FixedOffset, Local, NaiveDate, TimeZone, Utc};
use iced::widget::svg;

use crate::config::Location;

pub use sun::Events;

const LUNATION_DAYS: f64 = 29.53059;
const PHASES: [(&str, &[u8]); 8] = [
    ("Neumond", include_bytes!("sky/new.svg")),
    (
        "Zunehmende Sichel",
        include_bytes!("sky/waxing-crescent.svg"),
    ),
    ("Erstes Viertel", include_bytes!("sky/first-quarter.svg")),
    ("Zunehmender Mond", include_bytes!("sky/waxing-gibbous.svg")),
    ("Vollmond", include_bytes!("sky/full.svg")),
    ("Abnehmender Mond", include_bytes!("sky/waning-gibbous.svg")),
    ("Letztes Viertel", include_bytes!("sky/last-quarter.svg")),
    (
        "Abnehmende Sichel",
        include_bytes!("sky/waning-crescent.svg"),
    ),
];

#[derive(Clone, Copy)]
struct Phase(f64);

impl Phase {
    fn at(at: DateTime<Utc>) -> Self {
        // Mean synodic period from the USNO new moon of April 2024.
        let epoch = Utc
            .with_ymd_and_hms(2024, 4, 8, 18, 21, 0)
            .single()
            .expect("valid reference date");
        let days = (at - epoch).num_seconds() as f64 / 86_400.;
        Self((days / LUNATION_DAYS).rem_euclid(1.))
    }

    fn index(self) -> usize {
        (self.0 * 8.).round() as usize % 8
    }

    fn image(self) -> svg::Handle {
        svg::Handle::from_memory(PHASES[self.index()].1)
    }

    fn illustration(self) -> svg::Handle {
        // The terminator projects onto the disk as half an ellipse.
        let radius = 45. * (self.0 * std::f64::consts::TAU).cos();
        let waxing = self.0 < 0.5;
        let limb = u8::from(waxing);
        let shadow = u8::from(waxing == (radius < 0.));
        let light = format!(
            r#"<path d="M50 5A45 45 0 0 {limb} 50 95A{:.3} 45 0 0 {shadow} 50 5" fill="url(#light)"/>"#,
            radius.abs()
        );
        let svg = include_str!("sky/new.svg").replace("<!-- sunlight -->", &light);
        svg::Handle::from_memory(svg.into_bytes())
    }
}

/// Current astronomy, independent of which calendar month is being browsed.
pub struct Today {
    day: NaiveDate,
    offset: FixedOffset,
    location: Option<Location>,
    phase: Phase,
    moon: svg::Handle,
    illustration: svg::Handle,
    sun: Option<Events>,
}

impl Today {
    pub fn new(at: DateTime<Local>, location: Option<Location>) -> Self {
        let phase = Phase::at(at.to_utc());
        let day = at.date_naive();
        Self {
            day,
            offset: *at.offset(),
            location,
            phase,
            moon: phase.image(),
            illustration: phase.illustration(),
            sun: location.map(|point| sun::events(day, point)),
        }
    }

    /// Recalculate solar events only when their civil day or configuration changes.
    pub fn refresh(&mut self, at: DateTime<Local>, location: Option<Location>) {
        if self.day != at.date_naive() || self.offset != *at.offset() || self.location != location {
            self.day = at.date_naive();
            self.offset = *at.offset();
            self.location = location;
            self.sun = location.map(|point| sun::events(self.day, point));
        }
        let phase = Phase::at(at.to_utc());
        if self.phase.index() != phase.index() {
            self.moon = phase.image();
        }
        self.phase = phase;
        self.illustration = phase.illustration();
    }

    pub fn moon(&self) -> svg::Handle {
        self.moon.clone()
    }

    /// Sweep through the preceding quarter cycle and settle on the current phase.
    pub fn calendar_moon(&self, progress: f32) -> svg::Handle {
        if progress >= 1. {
            return self.illustration.clone();
        }
        let remaining = f64::from(1. - progress);
        Phase((self.phase.0 - 0.25 * remaining * remaining).rem_euclid(1.)).illustration()
    }

    pub fn name(&self) -> &'static str {
        PHASES[self.phase.index()].0
    }

    pub fn sun(&self) -> Option<Events> {
        self.sun
    }
}

#[cfg(test)]
mod tests {
    use super::{PHASES, Phase, Today};
    use chrono::{DateTime, Local, TimeDelta};

    #[test]
    fn principal_phases_match_usno_within_a_day() {
        // https://aa.usno.navy.mil/data/MoonPhases
        for (stamp, index) in [
            ("2024-04-08T18:21:00Z", 0),
            ("2024-04-15T19:13:00Z", 2),
            ("2024-04-23T23:49:00Z", 4),
            ("2024-05-01T11:27:00Z", 6),
            ("2025-03-29T10:58:00Z", 0),
            ("2025-04-05T02:15:00Z", 2),
            ("2025-04-13T00:22:00Z", 4),
            ("2025-04-21T01:35:00Z", 6),
        ] {
            let at = DateTime::parse_from_rfc3339(stamp).unwrap().to_utc();
            assert_eq!(Phase::at(at).index(), index, "{stamp}");
            // An eighth lasts about 89 hours. Both samples must be inside it.
            for hours in [-20, 20] {
                assert_eq!(
                    Phase::at(at + TimeDelta::hours(hours)).index(),
                    index,
                    "{stamp}"
                );
            }
        }
    }

    #[test]
    fn refresh_wraps_before_epoch_and_works_without_a_location() {
        let at = DateTime::parse_from_rfc3339("2024-04-08T18:21:00Z")
            .unwrap()
            .with_timezone(&Local);
        let mut sky = Today::new(at, None);
        let initial = sky.moon();
        sky.refresh(at + TimeDelta::minutes(1), None);
        assert_eq!(initial, sky.moon());
        sky.refresh(at - TimeDelta::days(4), None);
        assert_eq!(sky.name(), PHASES[7].0);
        assert_ne!(initial, sky.moon());
        assert_eq!(sky.sun(), None);
    }
}
