//! Select compatible companions in stable output order. Each file contributes
//! only once to the accent, even when several displays share it.
use std::path::Path;

use crate::palette::{Scheme, extract::Summary};

const CUTOFF: f64 = 0.25;

fn distance(a: Summary, b: Summary) -> f64 {
    let hue = match (a.hue, b.hue) {
        (Some(a), Some(b)) => {
            let delta = (a - b).abs();
            delta.min(360. - delta) / 180.
        }
        (None, None) => 0.,
        _ => 1.,
    };
    0.50 * hue
        + 0.30 * (a.brightness - b.brightness).abs()
        + 0.20 * (a.saturation - b.saturation).abs()
}

pub(super) fn compatible(a: Summary, b: Summary) -> bool {
    distance(a, b) <= CUTOFF
}

fn shared_scheme(group: &[(&Path, Summary)]) -> Scheme {
    let anchor = group[0].1.scheme;
    if group.len() == 1 {
        return anchor;
    }
    let mut count = 0.;
    let mut vector = (0., 0.);
    let mut rgb = [0.; 3];
    for (_, summary) in group {
        if let (Some(seed), Some(hue)) = (summary.seed, summary.hue) {
            count += 1.;
            let (sin, cos) = hue.to_radians().sin_cos();
            vector.0 += sin;
            vector.1 += cos;
            for (sum, byte) in rgb.iter_mut().zip(seed) {
                *sum += f64::from(byte);
            }
        }
    }
    if count == 0. {
        return Scheme::default();
    }
    let [r, g, b] = rgb.map(|sum| sum / count);
    if vector.0.hypot(vector.1) / count < 0.2 || r.max(g).max(b) - r.min(g).min(b) < 40. {
        return anchor;
    }
    Scheme::from_seed([r, g, b].map(|c| c.round() as u8))
}

/// One history slot per ready output, including None for new displays.
pub(super) fn assign<'a>(
    anchor: (&'a Path, Summary),
    candidates: impl Iterator<Item = (&'a Path, Summary)>,
    previous: &[Option<&Path>],
    keep: bool,
    rank: impl Fn(&Path) -> u64,
) -> (Vec<&'a Path>, Scheme) {
    if previous.len() <= 1 {
        return (vec![anchor.0], anchor.1.scheme);
    }
    let mut pool: Vec<_> = candidates
        .filter(|(path, _)| *path != anchor.0)
        .filter_map(|(path, summary)| {
            let delta = distance(anchor.1, summary);
            (delta <= CUTOFF)
                .then(|| (previous.contains(&Some(path)) != keep, delta, path, summary))
        })
        .collect();
    pool.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(b.2)));
    let mut group = vec![anchor];
    while group.len() < previous.len() && !pool.is_empty() {
        let index = pool
            .iter()
            .take(3)
            .enumerate()
            .min_by_key(|(_, (recent, _, path, _))| (*recent, rank(path)))
            .unwrap()
            .0;
        let (_, _, path, summary) = pool.remove(index);
        group.push((path, summary));
    }
    let mut paths: Vec<_> = group
        .iter()
        .map(|(path, _)| *path)
        .cycle()
        .take(previous.len())
        .collect();
    for i in 0..paths.len() {
        if keep {
            if let Some(old) = previous[i]
                && paths[i] != old
                && let Some(j) = (0..paths.len())
                    .find(|&j| paths[j] == old && (j > i || previous[j] != Some(old)))
            {
                paths.swap(i, j);
            }
            continue;
        }
        if previous[i] == Some(paths[i])
            && let Some(j) =
                (0..paths.len()).find(|&j| paths[i] != paths[j] && previous[j] != Some(paths[i]))
        {
            paths.swap(i, j);
        }
    }
    (paths, shared_scheme(&group))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::extract::analyze;
    use image::{Rgba, RgbaImage};

    fn sample(name: &str, [r, g, b]: [u8; 3]) -> (&Path, Summary) {
        (
            Path::new(name),
            analyze(&RgbaImage::from_pixel(1, 1, Rgba([r, g, b, 255]))),
        )
    }

    #[test]
    fn hue_wraps_and_neutrals_match_only_similar_neutrals() {
        let red = sample("a", [180, 0, 5]).1;
        let orange = sample("b", [180, 5, 0]).1;
        let black = sample("c", [0; 3]).1;
        let gray = sample("d", [120; 3]).1;
        let white = sample("e", [255; 3]).1;
        assert!(distance(red, orange) < 0.02);
        assert!(distance(black, gray) <= CUTOFF);
        assert!(distance(black, white) > CUTOFF);
        assert!(distance(red, black) > CUTOFF);
    }

    #[test]
    fn repeats_compatible_files_even_when_other_images_exist() {
        let a = sample("a", [190, 100, 100]);
        let b = sample("b", [170, 120, 100]);
        let c = sample("c", [20, 100, 190]);
        let (paths, scheme) = assign(a, [c, b].into_iter(), &[None; 3], false, |_| 0);
        assert_eq!(paths, [a.0, b.0, a.0]);
        assert_eq!(scheme, Scheme::from_seed([180, 110, 100]));
        let (paths, scheme) = assign(c, [a, b].into_iter(), &[None; 6], false, |_| 0);
        assert_eq!(paths, [c.0; 6]);
        assert_eq!(scheme, c.1.scheme);
        assert_eq!(
            assign(c, std::iter::empty(), &[None; 2], false, |_| 0).0,
            [c.0; 2]
        );
    }

    #[test]
    fn ranks_break_ties_within_the_closest_three_and_avoid_recent_images() {
        let [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(|name| sample(name, [90; 3]));
        let rank = |path: &Path| if path == c.0 || path == e.0 { 0 } else { 1 };
        let (paths, scheme) = assign(a, [e, d, c, b].into_iter(), &[None; 2], false, rank);
        assert_eq!(paths, [a.0, c.0]);
        assert_eq!(scheme, Scheme::default());
        assert_eq!(
            assign(a, [b, d, e, c].into_iter(), &[None; 2], false, rank).0,
            paths
        );
        assert_eq!(
            assign(a, [b, d, e, c].into_iter(), &[None; 2], false, |_| 0).0,
            [a.0, b.0]
        );
        let recent = [Some(c.0), Some(e.0)];
        assert_eq!(
            assign(a, [b, d, e, c].into_iter(), &recent, false, rank).0,
            [a.0, b.0]
        );
    }

    #[test]
    fn swaps_repair_same_display_repeats() {
        let [a, b, c] = ["a", "b", "c"].map(|name| sample(name, [90; 3]));
        let previous = [Some(a.0), Some(b.0), Some(c.0)];
        let (paths, _) = assign(a, [b, c].into_iter(), &previous, false, |_| 0);
        for (path, old) in paths.into_iter().zip(previous) {
            assert_ne!(Some(path), old);
        }
    }

    #[test]
    fn cancelling_hues_or_insufficient_spread_use_the_anchor() {
        let anchor = sample("red", [120, 60, 60]);
        let opposite = sample("cyan", [60, 120, 120]);
        let near = sample("rose", [70, 30, 50]);
        let other = sample("gold", [70, 50, 30]);
        assert_eq!(shared_scheme(&[anchor, opposite]), anchor.1.scheme);
        assert_eq!(shared_scheme(&[near, other]), near.1.scheme);
    }
}
