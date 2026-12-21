//! Generate a readable accent family from a bounded sample of wallpaper pixels.
use super::{EDGE, HOVER, ON_SAGE, PANEL, SAGE, TEXT};

type Rgb = [u8; 3];
const MAX_SPREAD: u8 = 96;

fn rgb(color: iced::Color) -> Rgb {
    let [r, g, b, _] = color.into_rgba8();
    [r, g, b]
}

fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|channel| {
        let c = f64::from(channel) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let a = luminance(a) + 0.05;
    let b = luminance(b) + 0.05;
    a.max(b) / a.min(b)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Scheme {
    primary: Rgb,
    foreground: Rgb,
    tint: Rgb,
}

impl Default for Scheme {
    fn default() -> Self {
        Self::roles(rgb(SAGE))
    }
}

impl Scheme {
    fn roles(primary: Rgb) -> Self {
        let panel = rgb(PANEL);
        let tint = std::array::from_fn(|i| {
            (0.84 * f64::from(panel[i]) + 0.16 * f64::from(primary[i])).round() as u8
        });
        Self {
            primary,
            foreground: rgb(ON_SAGE),
            tint,
        }
    }

    fn readable(self) -> bool {
        contrast(self.primary, rgb(PANEL)) >= 4.5
            && contrast(self.primary, rgb(HOVER)) >= 4.5
            && contrast(self.primary, self.foreground) >= 4.5
            && contrast(self.tint, rgb(TEXT)) >= 4.5
            && contrast(self.primary, self.tint) >= 3.
            && contrast(self.primary, rgb(EDGE)) >= 3.
    }

    pub(crate) fn from_seed(seed: Rgb) -> Self {
        let [r, g, b] = seed.map(f64::from);
        let low = r.min(g).min(b);
        let high = r.max(g).max(b);
        let midpoint = (high + low) / 2.;
        let scale = f64::from(MAX_SPREAD) / (high - low).max(f64::from(MAX_SPREAD));
        let muted = [r, g, b].map(|c| midpoint + (c - midpoint) * scale);
        // Test the actual rounded bytes that will reach the renderer and exports.
        for step in 0..=32 {
            let weight = f64::from(step) / 32.;
            let rounded = muted.map(|c| (c + (255. - c) * weight).round() as u8);
            // Half-step rounding can widen the spread by one and make a
            // published color change when the export is read back.
            let [r, g, b] = rounded;
            let cap = r.min(g).min(b).saturating_add(MAX_SPREAD);
            let primary = rounded.map(|c| c.min(cap));
            let scheme = Self::roles(primary);
            if scheme.readable() {
                return scheme;
            }
        }
        Self::default()
    }

    pub(crate) fn primary(self) -> Rgb {
        self.primary
    }
    pub(crate) fn foreground(self) -> Rgb {
        self.foreground
    }
    pub(crate) fn tint(self) -> Rgb {
        self.tint
    }
}

pub(crate) use sampling::{Summary, analyze};

mod sampling {
    use super::{MAX_SPREAD, Rgb, Scheme, luminance};

    const BINS: usize = 36;

    #[derive(Default, Clone, Copy)]
    struct Bin {
        count: u32,
        spread: u32,
        sums: [u32; 3],
    }

    impl Bin {
        fn add(&mut self, other: Self) {
            self.count += other.count;
            self.spread += other.spread;
            for (sum, value) in self.sums.iter_mut().zip(other.sums) {
                *sum += value;
            }
        }
    }

    fn hue(pixel: Rgb) -> Option<f64> {
        let [r, g, b] = pixel;
        let high = r.max(g).max(b);
        let spread = high - r.min(g).min(b);
        if spread == 0 {
            return None;
        }
        let [r, g, b] = pixel.map(f64::from);
        let delta = f64::from(spread);
        let sector = if pixel[0] == high {
            (g - b) / delta
        } else if pixel[1] == high {
            (b - r) / delta + 2.
        } else {
            (r - g) / delta + 4.
        };
        Some((sector * 60.).rem_euclid(360.))
    }

    fn record(bins: &mut [Bin; BINS], pixel: Rgb, spread: u8) {
        let Some(hue) = hue(pixel) else { return };
        let bin = (hue / 10.) as usize;
        bins[bin].add(Bin {
            count: 1,
            spread: u32::from(spread.min(MAX_SPREAD)),
            sums: pixel.map(u32::from),
        });
    }

    // Jitter one sample per cell to avoid always hitting the same stripe.
    fn coordinate(index: u32, length: u32, jitter: u32) -> u32 {
        let cells = u64::from(length.min(128));
        let boundary = |i| (u64::from(i) * u64::from(length) / cells) as u32;
        let start = boundary(index);
        start + jitter % (boundary(index + 1) - start)
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    #[non_exhaustive]
    pub(crate) struct Summary {
        pub(crate) scheme: Scheme,
        pub(crate) seed: Option<Rgb>,
        pub(crate) hue: Option<f64>,
        pub(crate) brightness: f64,
        pub(crate) saturation: f64,
    }

    pub(crate) fn analyze(pixels: &image::RgbaImage) -> Summary {
        let mut brightness = 0.;
        let mut saturation = 0.;
        let mut bins = [Bin::default(); BINS];
        let mut opaque = 0;
        for y in 0..pixels.height().min(128) {
            for x in 0..pixels.width().min(128) {
                let key = (y * 128 + x + 1).wrapping_mul(0x9e37_79b9);
                let px = coordinate(x, pixels.width(), key ^ (key >> 16));
                let py = coordinate(y, pixels.height(), key.rotate_left(13));
                let [r, g, b, a] = pixels.get_pixel(px, py).0;
                if a == 255 {
                    opaque += 1;
                    let high = r.max(g).max(b);
                    let spread = high - r.min(g).min(b);
                    brightness += luminance([r, g, b]);
                    saturation += f64::from(spread) / f64::from(high.max(1));
                    if spread >= 40 {
                        record(&mut bins, [r, g, b], spread);
                    }
                }
            }
        }

        // Combine adjacent hues across the 0° boundary. Neutral samples still
        // count toward the minimum area so a tiny logo cannot take over.
        let mut best = None;
        let mut rank = (0, 0);
        for (i, center) in bins.iter().enumerate() {
            let mut group = *center;
            group.add(bins[(i + BINS - 1) % BINS]);
            group.add(bins[(i + 1) % BINS]);
            let score = (
                group.count * u32::from(MAX_SPREAD) + group.spread,
                center.count,
            );
            if group.count * 100 > opaque && score > rank {
                best = Some(group);
                rank = score;
            }
        }
        let seed = best.map(|group| {
            group
                .sums
                .map(|sum| ((sum + group.count / 2) / group.count) as u8)
        });
        let count = f64::from(opaque.max(1));
        Summary {
            scheme: seed.map(Scheme::from_seed).unwrap_or_default(),
            seed,
            hue: seed.and_then(hue),
            brightness: brightness / count,
            saturation: saturation / count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ON_SAGE, SAGE, Scheme, TEXT, analyze, contrast, rgb};
    use image::{Rgba, RgbaImage};

    #[test]
    fn summary_includes_neutrals_but_ignores_transparent_pixels() {
        let mut pixels = RgbaImage::new(3, 1);
        pixels.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
        pixels.put_pixel(1, 0, Rgba([0, 0, 0, 255]));
        pixels.put_pixel(2, 0, Rgba([0, 255, 0, 0]));
        let gray = analyze(&pixels);
        assert_eq!(gray.hue, None);
        assert_eq!(gray.saturation, 0.);
        assert_eq!(gray.brightness, 0.5);
        pixels.put_pixel(1, 0, Rgba([90, 0, 0, 255]));
        let red = analyze(&pixels);
        assert_eq!(red.seed, Some([90, 0, 0]));
        assert_eq!(red.hue, Some(0.));
        assert_eq!(red.saturation, 0.5);
    }

    #[test]
    fn muted_slate_backdrop_leaves_room_for_the_accent() {
        let pixels = RgbaImage::from_fn(100, 1, |x, _| {
            if x < 95 {
                Rgba([48, 55, 68, 255])
            } else {
                Rgba([195, 106, 107, 255])
            }
        });
        assert_eq!(analyze(&pixels).scheme, Scheme::from_seed([195, 106, 107]));
    }

    #[test]
    fn neutral_and_insufficient_support_use_readable_sage() {
        let sage = Scheme::default();
        assert_eq!(sage.primary(), rgb(SAGE));
        assert!(sage.readable());
        assert_eq!(analyze(&RgbaImage::new(0, 0)).scheme, sage);
        let mut pixels = RgbaImage::from_pixel(10, 10, Rgba([80, 80, 80, 255]));
        assert_eq!(analyze(&pixels).scheme, sage);
        pixels.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        assert_eq!(analyze(&pixels).scheme, sage);
        pixels.put_pixel(1, 0, Rgba([255, 0, 0, 255]));
        assert_ne!(analyze(&pixels).scheme, sage);
        pixels.fill(0);
        pixels.put_pixel(0, 0, Rgba([255, 0, 0, 254]));
        assert_eq!(analyze(&pixels).scheme, sage);
    }

    #[test]
    fn neighboring_red_hues_beat_a_larger_individual_blue_bin() {
        let pixels = RgbaImage::from_fn(10, 1, |x, _| {
            Rgba(match x {
                0..3 => [255, 0, 4, 255],
                3..6 => [255, 4, 0, 255],
                _ => [0, 0, 255, 255],
            })
        });
        assert_eq!(analyze(&pixels).scheme, Scheme::from_seed([255, 2, 2]));
    }

    #[test]
    fn sampling_handles_thin_images_stripes_and_neon_details() {
        for (w, h) in [(1, 4096), (4096, 1), (512, 512)] {
            let pixels = RgbaImage::from_fn(w, h, |x, y| {
                Rgba(if x + y == 0 {
                    [255, 0, 0, 255]
                } else if (x + y).is_multiple_of(2) {
                    [20, 20, 20, 255]
                } else {
                    [4, 8, 66, 255]
                })
            });
            assert_eq!(analyze(&pixels).scheme, Scheme::from_seed([4, 8, 66]));
        }
    }

    #[test]
    fn rounded_roles_meet_contrast_and_chroma_limits() {
        assert_eq!(contrast([255; 3], [0; 3]), 21.);
        for seed in [
            [0; 3],
            [255; 3],
            [0, 0, 255],
            [252, 10, 78],
            [45, 61, 72],
            [80, 82, 84],
        ] {
            let scheme = Scheme::from_seed(seed);
            assert!(scheme.readable());
            assert_eq!(scheme.foreground(), rgb(ON_SAGE));
            assert!(contrast(scheme.tint(), rgb(TEXT)) >= 4.5);
            let [r, g, b] = scheme.primary();
            assert!(r.max(g).max(b) - r.min(g).min(b) <= 96);
        }
    }
}
