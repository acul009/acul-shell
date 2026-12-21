//! One supervised pactl subscription, one coalesced refresh and serialized writes.
use super::{Change, Device, Devices, Direction, Event, Id, Message};
use iced::futures::{SinkExt, Stream, channel::mpsc::Sender};
use serde::Deserialize;
use std::{collections::BTreeMap, io, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::mpsc,
    time,
};

#[derive(Deserialize)]
struct Info {
    default_sink_name: Option<String>,
    default_source_name: Option<String>,
}

#[derive(Deserialize)]
struct Channel {
    value: u32,
}

#[derive(Deserialize)]
struct Record {
    index: u32,
    name: String,
    description: Option<String>,
    mute: bool,
    volume: BTreeMap<String, Channel>,
    // pactl uses this key for both a sink's monitor and a source's parent sink.
    #[serde(alias = "monitor_of_sink")]
    monitor_source: Option<String>,
}

impl Record {
    fn device(self) -> Option<Device> {
        if self.index == u32::MAX
            || self.name.is_empty()
            || self.name.starts_with('-')
            || self.name.len() > 255
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || self.volume.len() > 32
            || self.volume.values().any(|c| c.value > 0x7fff_ffff)
        {
            return None;
        }
        let max = self.volume.values().map(|c| c.value).max()?;
        let label = self
            .description
            .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
            .unwrap_or_else(|| self.name.clone())
            .chars()
            .take(128)
            .collect();
        Some(Device {
            id: Id {
                index: self.index,
                name: self.name,
            },
            label,
            volume: ((u64::from(max) * 100 + 32768) / 65536) as u32,
            muted: self.mute,
        })
    }
}

fn parse(info: Info, sinks: Vec<Record>, sources: Vec<Record>) -> Devices {
    let outputs: Vec<_> = sinks.into_iter().filter_map(Record::device).collect();
    let output = outputs
        .iter()
        .find(|d| Some(&d.id.name) == info.default_sink_name.as_ref())
        .map(|d| d.id.clone());
    let inputs: Vec<_> = sources
        .into_iter()
        .filter(|d| {
            !d.name.ends_with(".monitor")
                && d.monitor_source
                    .as_deref()
                    .is_none_or(|m| matches!(m, "" | "n/a" | "null" | "(null)"))
        })
        .filter_map(Record::device)
        .collect();
    let input = inputs
        .iter()
        .find(|d| Some(&d.id.name) == info.default_source_name.as_ref())
        .map(|d| d.id.clone());
    Devices {
        outputs,
        output,
        inputs,
        input,
        ..Default::default()
    }
}

fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    crate::allocator::prepare_child(cmd.as_std_mut());
    cmd.env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    cmd
}

async fn run(program: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let mut child = command(program).args(args).spawn()?;
    let result = time::timeout(Duration::from_secs(2), async {
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .expect("piped stdout")
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::other("oversize pactl response"));
        }
        if !child.wait().await?.success() {
            return Err(io::Error::other("pactl failed"));
        }
        Ok(bytes)
    })
    .await
    .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
    if result.is_err() {
        let _ = child.kill().await;
    }
    result
}

async fn read(program: &Path) -> io::Result<Devices> {
    let info = run(program, &["--format=json", "info"]).await?;
    let sinks = run(program, &["--format=json", "list", "sinks"]).await?;
    let sources = run(program, &["--format=json", "list", "sources"]).await?;
    Ok(parse(
        serde_json::from_slice(&info)?,
        serde_json::from_slice(&sinks)?,
        serde_json::from_slice(&sources)?,
    ))
}

async fn write(program: &Path, change: &Change) -> io::Result<()> {
    match change {
        Change::Volume(t, percent) => {
            let action = match t.direction {
                Direction::Input => "set-source-volume",
                Direction::Output => "set-sink-volume",
            };
            run(
                program,
                &[action, &t.id.name, &format!("{}%", (*percent).min(100))],
            )
            .await?;
        }
        Change::Mute(t, mute) => {
            let action = match t.direction {
                Direction::Input => "set-source-mute",
                Direction::Output => "set-sink-mute",
            };
            run(
                program,
                &[action, &t.id.name, if *mute { "1" } else { "0" }],
            )
            .await?;
        }
        Change::Select(t) => {
            let action = match t.direction {
                Direction::Input => "set-default-source",
                Direction::Output => "set-default-sink",
            };
            run(program, &[action, &t.id.name]).await?;
        }
    }
    Ok(())
}

async fn events(
    mut reader: BufReader<tokio::process::ChildStdout>,
    tx: mpsc::Sender<()>,
) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = (&mut reader)
            .take(4096)
            .read_until(b'\n', &mut line)
            .await?;
        if size == 0 || size == 4096 {
            return Err(io::Error::other("pactl subscription interrupted"));
        }
        if let Ok(event) = std::str::from_utf8(&line)
            && matches!(
                event.split_whitespace().nth(3),
                Some("server" | "sink" | "source")
            )
        {
            let _ = tx.try_send(());
        }
    }
}

fn reconcile(devices: &mut Devices, mut next: Devices, epoch: &mut u64) {
    for direction in [Direction::Output, Direction::Input] {
        let slot = direction as usize;
        if devices.current(direction).map(|d| &d.id) != next.current(direction).map(|d| &d.id)
            || devices.epochs[slot] == 0
        {
            *epoch += 1;
            next.epochs[slot] = *epoch;
        } else {
            next.epochs[slot] = devices.epochs[slot];
        }
    }
    *devices = next;
}

async fn watch(
    program: &Path,
    output: &mut Sender<Message>,
    mut dirty: mpsc::Receiver<()>,
    epoch: &mut u64,
    retry: &mut u64,
) -> io::Result<()> {
    let (tx, mut requests) = mpsc::channel(1);
    let mut devices = Devices::default();
    let mut first = Some(tx);
    let mut completed = false;
    loop {
        reconcile(&mut devices, read(program).await?, epoch);
        if let Some(tx) = first.take() {
            output
                .send(Message(Event::Ready(tx)))
                .await
                .map_err(io::Error::other)?;
        }
        output
            .send(Message(Event::Snapshot(
                Box::new(devices.clone()),
                completed,
            )))
            .await
            .map_err(io::Error::other)?;
        *retry = 1;
        completed = false;
        tokio::select! {
            biased;
            _ = dirty.recv() => {
                time::sleep(Duration::from_millis(32)).await;
                let _ = dirty.try_recv();
            }
            request = requests.recv() => {
                let Some(change) = request else { return Ok(()) };
                if devices.accepts(&change) {
                    write(program, &change).await?;
                }
                completed = true;
            }
        }
    }
}

pub(super) fn listen() -> impl Stream<Item = Message> {
    iced::stream::channel(4, async move |mut output| {
        let program = Path::new("pactl");
        let mut retry = 1;
        let mut epoch = 0;
        loop {
            if let Ok(mut child) = command(program).arg("subscribe").spawn() {
                let reader = BufReader::new(child.stdout.take().expect("piped subscription"));
                let (tx, rx) = mpsc::channel(1);
                tokio::select! {
                    _ = events(reader, tx) => {}
                    _ = watch(program, &mut output, rx, &mut epoch, &mut retry) => {}
                }
                let _ = child.kill().await;
            }
            if output.send(Message(Event::Offline)).await.is_err() {
                return;
            }
            time::sleep(Duration::from_secs(retry)).await;
            retry = (retry * 2).min(30);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::State;

    fn fixture(name: &str, index: u32) -> Record {
        serde_json::from_value(serde_json::json!({
            "name":name, "index":index, "description":"Lautsprecher", "mute":true,
            "volume":{"front-left":{"value":32768},"front-right":{"value":81920}},
            "monitor_source":null
        }))
        .unwrap()
    }

    fn snapshot(index: u32) -> Devices {
        parse(
            Info {
                default_sink_name: Some("sink.1".into()),
                default_source_name: None,
            },
            vec![fixture("sink.1", index)],
            vec![],
        )
    }

    #[test]
    fn reads_boosted_multichannel_audio_and_filters_monitor_sources() {
        let mut fake = fixture("capture", 8);
        fake.monitor_source = Some("sink.1".to_owned());
        let devices = parse(
            Info {
                default_sink_name: Some("sink.1".into()),
                default_source_name: Some("capture".into()),
            },
            vec![fixture("sink.1", 1)],
            vec![fake, fixture("sink.1.monitor", 9), fixture("mic", 10)],
        );
        assert!(devices.input.is_none());
        assert_eq!(devices.inputs.len(), 1);
        assert_eq!(devices.inputs[0].id.name, "mic");
        let output = devices.current(Direction::Output).unwrap();
        assert_eq!(output.volume, 125);
        assert!(output.muted);
        assert_eq!(output.label, "Lautsprecher");
        assert!(fixture("--help", 1).device().is_none());
        assert!(fixture("good", u32::MAX).device().is_none());
        assert!(serde_json::from_str::<Record>("{}").is_err());
    }

    #[test]
    fn microphone_selection_tracks_the_default_and_rejects_stale_requests() {
        let snapshot = |name: &str| {
            parse(
                Info {
                    default_sink_name: Some("speaker".into()),
                    default_source_name: Some(name.into()),
                },
                vec![fixture("speaker", 1)],
                vec![fixture("mic", 2), fixture("usb", 3)],
            )
        };
        let mut devices = Devices::default();
        let mut epoch = 0;
        reconcile(&mut devices, snapshot("mic"), &mut epoch);
        let output = Change::Select(devices.target(Direction::Output).unwrap());
        let mic = devices.target(Direction::Input).unwrap();
        let usb = Change::Select(crate::sound::Target {
            id: devices.inputs[1].id.clone(),
            ..mic.clone()
        });
        assert!(devices.accepts(&usb));
        assert!(!usb.supersedes(&output));
        assert!(usb.supersedes(&Change::Select(mic.clone())));
        reconcile(&mut devices, snapshot("usb"), &mut epoch);
        assert_eq!(devices.current(Direction::Input).unwrap().id.name, "usb");
        assert!(devices.accepts(&output));
        assert!(!devices.accepts(&usb));
        assert!(!devices.accepts(&Change::Mute(mic, false)));
    }

    #[test]
    fn touchpad_scroll_accumulates_and_middle_click_toggles_mute() {
        let (sender, mut requests) = mpsc::channel(1);
        let mut state = State::default();
        state.update(Message(Event::Ready(sender)));
        let mut epoch = 0;
        reconcile(&mut state.devices, snapshot(1), &mut epoch);
        let delta = iced::mouse::ScrollDelta::Pixels { x: 0., y: -30. };
        state.update(Message::wheel(delta));
        assert!(requests.try_recv().is_err());
        state.update(Message::wheel(delta));
        assert!(matches!(requests.try_recv(), Ok(Change::Volume(..))));
        state.update(Message::TOGGLE_MUTE);
        let echo = state.devices.clone();
        state.update(Message(Event::Snapshot(Box::new(echo), true)));
        assert!(matches!(requests.try_recv(), Ok(Change::Mute(..))));
    }

    #[test]
    fn drag_coalesces_echoes_and_rejects_replaced_devices() {
        let (sender, mut requests) = mpsc::channel(1);
        let mut state = State::default();
        state.update(Message(Event::Ready(sender)));
        let mut epoch = 0;
        reconcile(&mut state.devices, snapshot(1), &mut epoch);
        let t = state.devices.target(Direction::Output).unwrap();
        let change = |v| Message(Event::Change(Change::Volume(t.clone(), v)));
        state.update(change(10));
        state.update(change(70));
        state.update(change(40));
        assert!(matches!(requests.try_recv(), Ok(Change::Volume(_, 10))));
        let mut echo = state.devices.clone();
        reconcile(&mut echo, snapshot(1), &mut epoch);
        state.update(Message(Event::Snapshot(Box::new(echo), true)));
        assert!(matches!(requests.try_recv(), Ok(Change::Volume(_, 40))));
        state.update(change(60));
        let mut switched = state.devices.clone();
        reconcile(&mut switched, snapshot(2), &mut epoch);
        state.update(Message(Event::Snapshot(Box::new(switched), true)));
        state.update(change(80));
        assert!(requests.try_recv().is_err());
        let _ = state.view();
    }

    #[tokio::test]
    async fn missing_tool_reports_unavailable() {
        assert_eq!(
            read(Path::new("/nonexistent/fake-pactl"))
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }
}
