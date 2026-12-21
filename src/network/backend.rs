//! NetworkManager is authoritative for state. Only the open menu reads sysfs.
use super::{Link, Sample, Status};
use iced::futures::{FutureExt, SinkExt, Stream, StreamExt};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::time::{Duration, Instant};
use zbus::{
    Connection, MatchRule, MessageStream,
    fdo::DBusProxy,
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue},
};

const NAME: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const DEADLINE: Duration = Duration::from_secs(4);

fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | ".." | "lo") && !name.contains(['/', '\0'])
}

pub(super) fn read_counters(root: &Path, interface: &str) -> Option<Sample> {
    if !valid_name(interface) {
        return None;
    }
    let dir = root.join(interface).join("statistics");
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
    };
    Some(Sample {
        bytes: [read("rx_bytes")?, read("tx_bytes")?],
        time: Instant::now(),
    })
}

struct Monitor {
    bus: Connection,
    owner: String,
    owners: MessageStream,
    events: MessageStream,
}

impl Monitor {
    async fn new(bus: Connection) -> zbus::Result<Self> {
        let owners = MessageStream::for_match_rule(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender("org.freedesktop.DBus")?
                .interface("org.freedesktop.DBus")?
                .member("NameOwnerChanged")?
                .arg(0, NAME)?
                .build(),
            &bus,
            Some(4),
        )
        .await?;
        let owner = DBusProxy::new(&bus)
            .await?
            .get_name_owner(NAME.try_into()?)
            .await?
            .to_string();
        let events = MessageStream::for_match_rule(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(owner.as_str())?
                .path_namespace(ROOT)?
                .build(),
            &bus,
            Some(128),
        )
        .await?;
        Ok(Self {
            bus,
            owner,
            owners,
            events,
        })
    }

    async fn property<T>(&self, path: &str, interface: &str, key: &str) -> zbus::Result<T>
    where
        T: TryFrom<OwnedValue>,
        T::Error: Into<zbus::Error>,
    {
        let value: OwnedValue = self
            .bus
            .call_method(
                Some(self.owner.as_str()),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(interface, key),
            )
            .await?
            .body()
            .deserialize()?;
        value.try_into().map_err(Into::into)
    }

    async fn addresses(&self, path: &str) -> zbus::Result<Vec<IpAddr>> {
        let mut addresses = Vec::new();
        for (key, interface) in [
            ("Ip4Config", "org.freedesktop.NetworkManager.IP4Config"),
            ("Ip6Config", "org.freedesktop.NetworkManager.IP6Config"),
        ] {
            let config: OwnedObjectPath = self.property(path, DEVICE, key).await?;
            if config.as_str() == "/" {
                continue;
            }
            let data: Vec<HashMap<String, OwnedValue>> = self
                .property(config.as_str(), interface, "AddressData")
                .await?;
            for mut entry in data {
                if let Some(value) = entry.remove("address")
                    && let Ok(raw) = String::try_from(value)
                    && let Ok(address) = raw.parse::<IpAddr>()
                    && !address.is_loopback()
                {
                    addresses.push(address);
                }
            }
        }
        addresses.sort_unstable();
        addresses.dedup();
        Ok(addresses)
    }

    async fn snapshot(&self) -> zbus::Result<Status> {
        let primary: OwnedObjectPath = self.property(ROOT, NAME, "PrimaryConnection").await?;
        let devices: Vec<OwnedObjectPath> = self.property(ROOT, NAME, "Devices").await?;
        let mut candidates = Vec::new();
        for device in devices {
            let path = device.as_str();
            if self.property::<u32>(path, DEVICE, "DeviceType").await? != 1 {
                continue;
            }
            let mut interface: String = self.property(path, DEVICE, "Interface").await?;
            if !valid_name(&interface) {
                continue;
            }
            let carrier: bool = match self.property(path, WIRED, "Carrier").await {
                Err(zbus::Error::MethodError(name, _, _))
                    if matches!(
                        name.as_str(),
                        "org.freedesktop.DBus.Error.UnknownInterface"
                            | "org.freedesktop.DBus.Error.UnknownProperty"
                    ) =>
                {
                    continue;
                }
                result => result?,
            };
            let active = self.property::<u32>(path, DEVICE, "State").await? == 100;
            let mut preferred = false;
            if active {
                let active_path: OwnedObjectPath =
                    self.property(path, DEVICE, "ActiveConnection").await?;
                preferred = primary.as_str() != "/" && primary == active_path;
                let ip_name: String = self.property(path, DEVICE, "IpInterface").await?;
                if valid_name(&ip_name) {
                    interface = ip_name;
                }
            }
            candidates.push((
                preferred,
                Link {
                    interface,
                    path: path.to_owned(),
                    active,
                    carrier,
                    speed: 0,
                    addresses: Vec::new(),
                },
            ));
        }
        let Some(mut link) = choose(candidates) else {
            return Ok(Status::Missing);
        };
        if link.carrier {
            link.speed = self.property(&link.path, WIRED, "Speed").await?;
        }
        if link.active {
            link.addresses = self.addresses(&link.path).await?;
        }
        Ok(Status::Wired(link))
    }

    async fn changed(&mut self) -> bool {
        loop {
            let message =
                iced::futures::future::select(self.owners.next(), self.events.next()).await;
            let iced::futures::future::Either::Right((Some(Ok(event)), _)) = message else {
                return false;
            };
            if event.header().member().is_some_and(|key| {
                matches!(
                    key.as_str(),
                    "PropertiesChanged" | "DeviceAdded" | "DeviceRemoved"
                )
            }) {
                return true;
            }
        }
    }
}

fn choose(candidates: Vec<(bool, Link)>) -> Option<Link> {
    fn rank((primary, link): &(bool, Link)) -> (bool, bool, bool, &str, &str) {
        (
            !primary,
            !link.active,
            !link.carrier,
            &link.interface,
            &link.path,
        )
    }
    candidates
        .into_iter()
        .min_by(|a, b| rank(a).cmp(&rank(b)))
        .map(|(_, link)| link)
}

pub(super) fn listen() -> impl Stream<Item = Status> {
    iced::stream::channel(1, async move |mut sender| {
        let mut delay = 1;
        loop {
            let connect = async { Monitor::new(Connection::system().await?).await };
            if let Ok(Ok(mut monitor)) = tokio::time::timeout(DEADLINE, connect).await {
                let mut last = None;
                while let Ok(Ok(status)) = tokio::time::timeout(DEADLINE, monitor.snapshot()).await
                {
                    delay = 1;
                    if monitor.owners.next().now_or_never().is_some() {
                        break;
                    }
                    if last.as_ref() != Some(&status) {
                        if sender.send(status.clone()).await.is_err() {
                            return;
                        }
                        last = Some(status);
                    }
                    if !monitor.changed().await {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    // Drain the coalesced burst before requesting another snapshot.
                    for _ in 0..128 {
                        if !matches!(monitor.events.next().now_or_never(), Some(Some(Ok(_)))) {
                            break;
                        }
                    }
                }
            }
            if sender.send(Status::Unavailable).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
    };
    use zbus::connection::Builder;
    use zbus::zvariant::Str;

    #[test]
    fn wired_selection_prefers_primary_then_active_then_carrier() {
        let candidate = |name: &str, active, carrier| Link {
            interface: name.into(),
            path: name.into(),
            active,
            carrier,
            speed: 0,
            addresses: vec![],
        };
        let disconnected = candidate("a", false, false);
        let connected = candidate("b", false, true);
        let activated = candidate("c", true, true);
        let primary = candidate("d", true, true);
        let mut devices = vec![(false, disconnected), (false, connected.clone())];
        assert_eq!(choose(devices.clone()), Some(connected));
        devices.push((false, activated.clone()));
        assert_eq!(choose(devices.clone()), Some(activated));
        devices.push((true, primary.clone()));
        assert_eq!(choose(devices), Some(primary));
        assert_eq!(choose(vec![]), None);
    }

    #[test]
    fn counters_require_a_safe_interface_and_a_complete_pair() {
        let root = std::env::temp_dir().join(format!("acul-net-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let stats = root.join("eth0/statistics");
        fs::create_dir_all(&stats).unwrap();
        fs::write(stats.join("rx_bytes"), "1024\n").unwrap();
        assert!(read_counters(&root, "eth0").is_none());
        fs::write(stats.join("tx_bytes"), "64\n").unwrap();
        assert_eq!(read_counters(&root, "eth0").unwrap().bytes, [1024, 64]);
        for bad in ["", "lo", ".", "..", "/eth0", "eth0/../eth0"] {
            assert!(!valid_name(bad));
        }
        fs::remove_dir_all(root).unwrap();
    }

    struct Manager;
    struct Device;
    struct Wired;
    struct Config;
    const DEVICE_PATH: &str = "/org/freedesktop/NetworkManager/Devices/1";
    const CONFIG_PATH: &str = "/org/freedesktop/NetworkManager/IP4Config/1";
    #[zbus::interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        #[zbus(property)]
        fn primary_connection(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/active").unwrap()
        }
        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![OwnedObjectPath::try_from(DEVICE_PATH).unwrap()]
        }
    }
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Device {
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            1
        }
        #[zbus(property)]
        fn state(&self) -> u32 {
            100
        }
        #[zbus(property)]
        fn interface(&self) -> &str {
            "eth0"
        }
        #[zbus(property)]
        fn ip_interface(&self) -> &str {
            "eth0"
        }
        #[zbus(property)]
        fn active_connection(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/active").unwrap()
        }
        #[zbus(property)]
        fn ip4_config(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from(CONFIG_PATH).unwrap()
        }
        #[zbus(property)]
        fn ip6_config(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/").unwrap()
        }
    }
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wired")]
    impl Wired {
        #[zbus(property)]
        fn carrier(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn speed(&self) -> u32 {
            1000
        }
    }
    #[zbus::interface(name = "org.freedesktop.NetworkManager.IP4Config")]
    impl Config {
        #[zbus(property)]
        fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
            vec![HashMap::from([(
                "address".into(),
                Str::from("192.0.2.1").into(),
            )])]
        }
    }

    struct PrivateBus(Child);
    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    #[test]
    #[ignore = "requires dbus-daemon and a private Unix socket"]
    fn network_private_bus() {
        let mut daemon = PrivateBus(
            Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let addr = BufReader::new(daemon.0.stdout.take().unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let service = Builder::address(addr.as_str())
                    .unwrap()
                    .serve_at(ROOT, Manager)
                    .unwrap()
                    .serve_at(DEVICE_PATH, Device)
                    .unwrap()
                    .serve_at(DEVICE_PATH, Wired)
                    .unwrap()
                    .serve_at(CONFIG_PATH, Config)
                    .unwrap()
                    .name(NAME)
                    .unwrap()
                    .build()
                    .await
                    .unwrap();
                let client = Builder::address(addr.as_str())
                    .unwrap()
                    .build()
                    .await
                    .unwrap();
                let mut monitor = Monitor::new(client).await.unwrap();
                let Status::Wired(link) = monitor.snapshot().await.unwrap() else {
                    panic!("missing wired adapter")
                };
                assert_eq!(link.addresses, ["192.0.2.1".parse::<IpAddr>().unwrap()]);
                assert_eq!(link.speed, 1000);
                service
                    .emit_signal(
                        None::<&str>,
                        ROOT,
                        NAME,
                        "DeviceAdded",
                        &OwnedObjectPath::try_from(DEVICE_PATH).unwrap(),
                    )
                    .await
                    .unwrap();
                assert!(
                    tokio::time::timeout(DEADLINE, monitor.changed())
                        .await
                        .unwrap()
                );
                service.release_name(NAME).await.unwrap();
                assert!(
                    !tokio::time::timeout(DEADLINE, monitor.changed())
                        .await
                        .unwrap()
                );
            });
    }
}
