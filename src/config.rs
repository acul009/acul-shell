//! Optional user settings. Only complete, validated revisions reach the shell.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fmt};

use iced::futures::{SinkExt, Stream};
use serde::Deserialize;

const TEMPLATE: &str = include_str!("config/default.toml");
const LIMIT: u64 = 64 * 1024;

/// An immutable snapshot of the active features.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub sync_niri: bool,
    pub sync_alacritty: bool,
    pub stars: Stars,
    location: Option<Location>,
    background: Option<Background>,
}

impl Settings {
    pub fn exports_enabled(&self) -> bool {
        self.sync_niri || self.sync_alacritty
    }

    /// Local coordinates when solar times are configured.
    pub fn location(&self) -> Option<Location> {
        self.location
    }

    /// The shell owns the background only when this is present.
    pub fn background(&self) -> Option<&Background> {
        self.background.as_ref()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Stars {
    pub enabled: bool,
    pub speed: f32,
    pub sparkle_frequency: f32,
}

impl Default for Stars {
    fn default() -> Self {
        Self {
            enabled: true,
            speed: 1.0,
            sparkle_frequency: 1.0,
        }
    }
}

/// Geographic coordinates in degrees, deliberately excluded from debug logs.
#[derive(Clone, Copy, PartialEq)]
pub struct Location {
    latitude: f64,
    longitude: f64,
}

impl fmt::Debug for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Location(<redacted>)")
    }
}

impl Location {
    /// Degrees north of the equator.
    pub fn latitude(self) -> f64 {
        self.latitude
    }

    /// Degrees east of the prime meridian.
    pub fn longitude(self) -> f64 {
        self.longitude
    }
}

/// An enabled wallpaper source that was readable at validation time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Background {
    directory: PathBuf,
    interval: Duration,
    crossfade: Duration,
}

impl Background {
    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        Self {
            directory: env::temp_dir(),
            interval: Duration::from_secs(300),
            crossfade: Duration::from_millis(650),
        }
    }

    /// Absolute directory selected by the user.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Time between wallpaper changes.
    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn crossfade(&self) -> Duration {
        self.crossfade
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    sync_niri: bool,
    #[serde(default)]
    sync_alacritty: bool,
    #[serde(default)]
    stars: Stars,
    location: Option<Coordinates>,
    #[serde(default)]
    background: Options,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Coordinates {
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    enabled: bool,
    directory: Option<PathBuf>,
    interval_seconds: u64,
    crossfade_ms: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            directory: None,
            interval_seconds: 300,
            crossfade_ms: 650,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("could not read the configuration file")]
    Read(#[from] io::Error),
    #[error("expected a regular file of at most 64 KiB")]
    Size,
    #[error("invalid TOML or unexpected configuration fields")]
    Format,
    #[error("latitude or longitude is out of range")]
    Location,
    #[error("interval_seconds must be between 1 and 86400")]
    Interval,
    #[error("star speed and sparkle_frequency must be between 0.25 and 4")]
    Stars,
    #[error("an enabled background requires a readable absolute directory")]
    Directory,
}

impl TryFrom<Document> for Settings {
    type Error = Error;

    fn try_from(doc: Document) -> Result<Self, Error> {
        if !(0.25..=4.0).contains(&doc.stars.speed)
            || !(0.25..=4.0).contains(&doc.stars.sparkle_frequency)
        {
            return Err(Error::Stars);
        }
        let location = if let Some(coords) = doc.location {
            if !(-90.0..=90.0).contains(&coords.latitude)
                || !(-180.0..=180.0).contains(&coords.longitude)
            {
                return Err(Error::Location);
            }
            Some(Location {
                latitude: coords.latitude,
                longitude: coords.longitude,
            })
        } else {
            None
        };
        let options = doc.background;
        if !(1..=86400).contains(&options.interval_seconds) {
            return Err(Error::Interval);
        }
        let background = if options.enabled {
            let directory = options
                .directory
                .filter(|path| path.is_absolute())
                .ok_or(Error::Directory)?;
            fs::read_dir(&directory).map_err(|_| Error::Directory)?;
            Some(Background {
                directory,
                interval: Duration::from_secs(options.interval_seconds),
                crossfade: Duration::from_millis(options.crossfade_ms),
            })
        } else {
            None
        };
        Ok(Self {
            sync_niri: doc.sync_niri,
            sync_alacritty: doc.sync_alacritty,
            stars: doc.stars,
            location,
            background,
        })
    }
}

fn parse(input: &str) -> Result<Settings, Error> {
    // A TOML diagnostic can quote the source, including private coordinates.
    toml::from_str::<Document>(input)
        .map_err(|_| Error::Format)?
        .try_into()
}

fn path(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = xdg.filter(|dir| dir.is_absolute()).or_else(|| {
        home.filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(".config"))
    })?;
    Some(base.join("acul-shell/config.toml"))
}

/// Directory shared by the optional settings and generated niri palette.
pub fn directory() -> Option<PathBuf> {
    let mut file = path(
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        env::var_os("HOME").map(PathBuf::from),
    )?;
    file.pop();
    Some(file)
}

fn seed(path: &Path) -> io::Result<()> {
    if path.try_exists()? {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    File::create_new(path)?.write_all(TEMPLATE.as_bytes())
}

fn read(path: &Path) -> Result<String, Error> {
    let meta = path.metadata()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(Error::Size);
    }
    let mut input = String::new();
    File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut input)?;
    if input.len() as u64 > LIMIT {
        return Err(Error::Size);
    }
    Ok(input)
}

#[derive(Default)]
struct Watch {
    current: Option<Settings>,
    sample: Option<String>,
    accepted: bool,
}

impl Watch {
    fn poll(&mut self, path: &Path) -> Result<Option<Settings>, Error> {
        let input = match read(path) {
            Ok(input) => input,
            Err(error) => {
                self.sample = None;
                return Err(error);
            }
        };
        if self.sample.as_ref() != Some(&input) {
            self.sample = Some(input);
            self.accepted = false;
            return Ok(None);
        }
        if self.accepted {
            return Ok(None);
        }
        // Retry rejected samples even without another edit (e.g. a mount returning).
        let next = parse(&input)?;
        self.accepted = true;
        if self.current.as_ref() == Some(&next) {
            return Ok(None);
        }
        self.current = Some(next.clone());
        Ok(Some(next))
    }
}

/// Poll sequentially off the UI thread, with no detached polling task.
pub fn listen() -> impl Stream<Item = Settings> {
    iced::stream::channel(1, async move |mut output| {
        let Some(mut path) = directory().map(|dir| dir.join("config.toml")) else {
            return;
        };
        let mut watch = Watch::default();
        let mut startup = true;
        let mut warned = false;
        loop {
            let Ok((next, file, result)) = tokio::task::spawn_blocking(move || {
                if startup {
                    // Failure to create the template must not prevent reading an existing file.
                    let _ = seed(&path);
                }
                let result = watch.poll(&path);
                (watch, path, result)
            })
            .await
            else {
                return;
            };
            watch = next;
            path = file;
            match result {
                Ok(Some(value)) => {
                    if output.send(value).await.is_err() {
                        return;
                    }
                }
                Err(error) if !warned => {
                    eprintln!("acul-shell config: {error}. Keeping current settings.");
                    warned = true;
                }
                _ => {}
            }
            if watch.accepted && watch.sample.is_some() {
                warned = false;
            }
            if !startup {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            startup = false;
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{Error, LIMIT, Settings, TEMPLATE, Watch, env, fs, parse, path, read, seed};
    use std::path::Path;
    use std::time::Duration;

    fn with_file(test: impl FnOnce(&Path)) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = env::temp_dir().join(format!(
            "acul-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let file = path(Some(root.clone()), None).unwrap();
        seed(&file).unwrap();
        test(&file);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_absolute_config_roots_are_used() {
        let home = Some("/home/test".into());
        assert_eq!(
            path(Some("relative".into()), home.clone()).unwrap(),
            Path::new("/home/test/.config/acul-shell/config.toml")
        );
        assert_eq!(
            path(Some("/override".into()), home).unwrap(),
            Path::new("/override/acul-shell/config.toml")
        );
        assert!(path(None, Some("relative".into())).is_none());
        assert!(path(None, None).is_none());
    }

    #[test]
    fn embedded_template_and_omitted_tables_match_defaults() {
        let terminal = parse("sync_alacritty = true").unwrap();
        assert!(terminal.exports_enabled());
        assert!(terminal.sync_alacritty);
        assert!(!terminal.sync_niri);
        for input in [TEMPLATE, "", "[background]"] {
            assert_eq!(parse(input).unwrap(), Settings::default());
        }
    }

    #[test]
    fn star_edits_reload_with_defaults_for_omitted_fields() {
        with_file(|file| {
            let mut watch = Watch::default();
            fs::write(file, "[stars]\nenabled = false").unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            let disabled = watch.poll(file).unwrap().unwrap().stars;
            assert!(!disabled.enabled);
            assert_eq!(disabled.speed, 1.0);
            fs::write(file, "[stars]\nspeed = 0.25\nsparkle_frequency = 4.0").unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            let stars = watch.poll(file).unwrap().unwrap().stars;
            assert!(stars.enabled);
            assert_eq!(stars.speed, 0.25);
            assert_eq!(stars.sparkle_frequency, 4.0);
        });
    }

    #[test]
    fn invalid_fields_are_rejected_without_disclosing_values() {
        for input in [
            "[stars]\nspeed = nan",
            "[stars]\nspeed = 0.1",
            "[stars]\nsparkle_frequency = 4.1",
            "[stars]\nsparkle_frequency = inf",
            "[stars]\nunknown = 1",
            "unknown = 1",
            "[location]\nlatitude = 52.52",
            "[location]\nlatitude = 52.52\nlongitude = nan",
            "[location]\nlatitude = inf\nlongitude = 10.1",
            "[location]\nlatitude = -90.1\nlongitude = 10.1",
            "[location]\nlatitude = 52.52\nlongitude = 181.0",
            "[location]\nlatitude = 52.52\nlongitude = 12.0\ncity = 'Berlin'",
            "[background]\ninterval_seconds = 0",
            "[background]\ncrossfade_ms = -1",
            "[background]\ncrossfade_ms = 0.5",
            "[background]\ninterval_seconds = 86401",
            "[background]\nenabled = true\ndirectory = '~/pictures'",
            "[background]\nenabled = true",
        ] {
            let error = parse(input).unwrap_err();
            assert!(!format!("{error} {error:?}").contains("52.52"));
        }
    }

    #[test]
    fn seed_preserves_read_only_files_and_reload_retains_last_good_edit() {
        with_file(|file| {
            assert_eq!(read(file).unwrap(), TEMPLATE);
            fs::write(file, "[location]\nlatitude = 52.52\nlongitude = 13.405").unwrap();
            let mut permissions = file.metadata().unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(file, permissions).unwrap();
            seed(file).unwrap();
            let mut watch = Watch::default();
            assert!(watch.poll(file).unwrap().is_none());
            let accepted = watch.poll(file).unwrap().unwrap();
            let location = accepted.location().unwrap();
            assert_eq!(location.latitude(), 52.52);
            assert_eq!(location.longitude(), 13.405);
            assert!(!format!("{accepted:?}").contains("52.52"));
            assert!(watch.poll(file).unwrap().is_none());
            fs::remove_file(file).unwrap();
            assert!(watch.poll(file).is_err());
            fs::write(file, "[location").unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            assert!(matches!(watch.poll(file), Err(Error::Format)));
            assert_eq!(watch.current, Some(accepted));
            let replacement = file.with_extension("tmp");
            fs::write(&replacement, TEMPLATE).unwrap();
            fs::rename(replacement, file).unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            assert_eq!(watch.poll(file).unwrap(), Some(Settings::default()));
            assert!(watch.poll(file).unwrap().is_none());
        });
    }

    #[test]
    fn missing_directory_recovers_without_editing_the_file() {
        with_file(|file| {
            let folder = file.with_file_name("images");
            fs::write(
                file,
                format!(
                    "[background]\nenabled = true\ndirectory = '{}'",
                    folder.display()
                ),
            )
            .unwrap();
            let mut watch = Watch::default();
            assert!(watch.poll(file).unwrap().is_none());
            assert!(matches!(watch.poll(file), Err(Error::Directory)));
            fs::create_dir(&folder).unwrap();
            let loaded = watch.poll(file).unwrap().unwrap();
            let background = loaded.background().unwrap();
            assert_eq!(background.directory(), folder);
            assert_eq!(background.interval(), Duration::from_secs(300));
            assert_eq!(background.crossfade(), Duration::from_millis(650));
            for ms in [0, 1300] {
                let config = parse(&format!(
                    "[background]\nenabled = true\ndirectory = '{}'\ncrossfade_ms = {ms}",
                    folder.display()
                ))
                .unwrap();
                assert_eq!(
                    config.background().unwrap().crossfade(),
                    Duration::from_millis(ms)
                );
            }
        });
    }

    #[test]
    fn reads_are_bounded_and_interrupted_edits_restart_debounce() {
        with_file(|file| {
            let mut watch = Watch::default();
            fs::write(file, "[location]\nlatitude = 90.0\nlongitude = -180.0").unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            fs::write(file, vec![b' '; LIMIT as usize + 1]).unwrap();
            assert!(matches!(watch.poll(file), Err(Error::Size)));
            fs::write(file, "[location]\nlatitude = 90.0\nlongitude = -180.0").unwrap();
            assert!(watch.poll(file).unwrap().is_none());
            assert!(watch.poll(file).unwrap().is_some());
        });
    }
}
