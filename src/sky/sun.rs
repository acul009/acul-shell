//! Civil sunrise and sunset from NOAA's approximate solar coordinates.
use std::f64::consts::TAU;

use chrono::{
    DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike, Utc,
};

use crate::config::Location;

/// A civil day can contain just one crossing near the polar circles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Events {
    Times {
        rise: Option<NaiveTime>,
        set: Option<NaiveTime>,
    },
    PolarDay,
    PolarNight,
}

pub(super) fn events(day: NaiveDate, location: Location) -> Events {
    calculate(day, location.latitude(), location.longitude(), |instant| {
        instant.with_timezone(&Local).naive_local()
    })
}

// https://gml.noaa.gov/grad/solcalc/solareqns.PDF
// Compare cosines directly to avoid dividing by cos(latitude) at the poles.
fn above_horizon(at: DateTime<Utc>, latitude: f64, longitude: f64) -> bool {
    let minutes = at.time().num_seconds_from_midnight() as f64 / 60.;
    let year_days = if at.date_naive().leap_year() {
        366.
    } else {
        365.
    };
    let angle = TAU / year_days * (at.ordinal0() as f64 + (minutes - 720.) / 1440.);
    let (s, c) = angle.sin_cos();
    let (s2, c2) = (angle * 2.).sin_cos();
    let (s3, c3) = (angle * 3.).sin_cos();
    let equation =
        229.18 * (0.000075 + 0.001868 * c - 0.032077 * s - 0.014615 * c2 - 0.040849 * s2);
    let declination = 0.006918 - 0.399912 * c + 0.070257 * s - 0.006758 * c2 + 0.000907 * s2
        - 0.002697 * c3
        + 0.00148 * s3;
    let hour = ((minutes + equation) / 4. + longitude - 180.).to_radians();
    let cosine =
        latitude.sin() * declination.sin() + latitude.cos() * declination.cos() * hour.cos();
    cosine > 90.833_f64.to_radians().cos()
}

fn calculate(
    day: NaiveDate,
    latitude: f64,
    longitude: f64,
    local: impl Fn(DateTime<Utc>) -> NaiveDateTime,
) -> Events {
    // Scan the adjacent UTC dates as well. Half-minute samples round each
    // crossing to its nearest minute without assuming a 24-hour local day.
    let start = day.and_hms_opt(0, 0, 30).expect("valid time").and_utc() - TimeDelta::days(1);
    let mut rise = None;
    let mut set = None;
    let mut daylight = false;
    let latitude = latitude.to_radians();
    let mut previous = above_horizon(start - TimeDelta::minutes(1), latitude, longitude);
    for minute in 0..3 * 1440 {
        let at = start + TimeDelta::minutes(minute);
        let above = above_horizon(at, latitude, longitude);
        // An hourly sample on the requested local date distinguishes
        // polar day from polar night when there are no crossings.
        if above != previous || minute % 60 == 0 {
            let time = local(at - TimeDelta::seconds(30));
            if time.date() == day {
                daylight = above;
                if above && !previous {
                    rise = Some(time.time());
                } else if previous && !above {
                    set = Some(time.time());
                }
            }
        }
        previous = above;
    }
    if rise.is_some() || set.is_some() {
        Events::Times { rise, set }
    } else if daylight {
        Events::PolarDay
    } else {
        Events::PolarNight
    }
}

#[cfg(test)]
mod tests {
    use super::{Events, calculate};
    use chrono::{NaiveDate, NaiveTime, TimeDelta};

    #[test]
    fn a_single_crossing_is_not_a_polar_day() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
        // A simulated offset change moves the evening event into tomorrow.
        let transition = day.and_hms_opt(12, 0, 0).unwrap().and_utc();
        let events = calculate(day, 0., 0., |at| {
            let hours = if at < transition { 5 } else { 6 };
            at.naive_utc() + TimeDelta::hours(hours)
        });
        assert!(matches!(
            events,
            Events::Times {
                rise: Some(_),
                set: None
            }
        ));
    }

    #[test]
    fn berlin_solstice_matches_the_local_almanac() {
        // https://www.timeanddate.de/sonne/deutschland/berlin?month=6&year=2026
        let date = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        let Events::Times {
            rise: Some(rise),
            set: Some(set),
        } = calculate(date, 52.52, 13.405, |at| {
            at.naive_utc() + TimeDelta::hours(2)
        })
        else {
            panic!("expected both crossings")
        };
        for (time, h, m) in [(rise, 4, 43), (set, 21, 33)] {
            let expected = NaiveTime::from_hms_opt(h, m, 0).unwrap();
            assert!((time - expected).abs() <= TimeDelta::minutes(5));
        }
    }

    #[test]
    fn each_event_uses_the_offset_at_its_own_instant() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
        let transition = day.and_hms_opt(1, 0, 0).unwrap().and_utc();
        let Events::Times {
            rise: Some(rise),
            set: Some(set),
        } = calculate(day, 0., 120., |at| {
            let hours = if at < transition { 8 } else { 9 };
            at.naive_utc() + TimeDelta::hours(hours)
        })
        else {
            panic!("expected both crossings")
        };
        assert_eq!(rise.format("%H").to_string(), "06");
        assert_eq!(set.format("%H").to_string(), "19");
    }

    #[test]
    fn midnight_sun_and_polar_night_are_distinct() {
        for (month, expected) in [(6, Events::PolarDay), (12, Events::PolarNight)] {
            let day = NaiveDate::from_ymd_opt(2026, month, 21).unwrap();
            for latitude in [69.65, 90.] {
                assert_eq!(
                    calculate(day, latitude, 18.96, |at| at.naive_utc()
                        + TimeDelta::hours(1)),
                    expected
                );
            }
        }
    }
}
