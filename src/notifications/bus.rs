//! Freedesktop notification methods. Keep client content out of diagnostics.
use super::{ACTIVE, Command, Notice, Request, Signal, Snapshot, State};
use iced::futures::StreamExt;
use iced::widget::image::Handle;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, fdo};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

struct Interface(mpsc::Sender<Request>);

fn sender(header: &Header<'_>) -> fdo::Result<String> {
    header
        .sender()
        .map(ToString::to_string)
        .ok_or_else(|| fdo::Error::AccessDenied("Missing sender".into()))
}

fn busy() -> fdo::Error {
    fdo::Error::LimitsExceeded("Notification service busy".into())
}

fn image(data: &OwnedValue) -> Option<Handle> {
    let Value::Structure(fields) = &**data else {
        return None;
    };
    let [
        Value::I32(w),
        Value::I32(h),
        Value::I32(stride),
        Value::Bool(alpha),
        Value::I32(8),
        Value::I32(channels),
        Value::Array(bytes),
    ] = fields.fields()
    else {
        return None;
    };
    if !(1..=256).contains(w) || !(1..=256).contains(h) || *channels != if *alpha { 4 } else { 3 } {
        return None;
    }
    let stride = usize::try_from(*stride).ok()?;
    let width = *w as usize * *channels as usize;
    if !(width..=4096).contains(&stride) {
        return None;
    }
    let mut rgba = Vec::with_capacity((*w * *h * 4) as usize);
    for row in 0..*h as usize {
        let start = row * stride;
        let line = bytes.inner().get(start..start + width)?;
        for pixel in line.chunks_exact(*channels as usize) {
            for byte in pixel {
                let Value::U8(byte) = byte else { return None };
                rgba.push(*byte);
            }
            if !alpha {
                rgba.push(255);
            }
        }
    }
    Some(Handle::from_rgba(*w as u32, *h as u32, rgba))
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Interface {
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["body", "actions"]
    }

    #[zbus(out_args("name", "vendor", "version", "spec_version"))]
    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("acul-shell", "acul", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[allow(clippy::too_many_arguments)] // The D-Bus method signature is standardized.
    async fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        _app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, OwnedValue>,
        expire_timeout: i32,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<u32> {
        let permit = self.0.try_reserve().map_err(|_| busy())?;
        if expire_timeout < -1 || !actions.len().is_multiple_of(2) {
            return Err(fdo::Error::InvalidArgs(
                "Invalid expiry or action pair".into(),
            ));
        }
        if actions.len() > 16
            || actions.iter().any(|a| a.len() > 256)
            || app_name.len() > 256
            || summary.len() > 256
            || body.len() > 4096
        {
            return Err(fdo::Error::LimitsExceeded("Notification too large".into()));
        }
        let critical = hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2);
        let flag = |name: &str| {
            hints
                .get(name)
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or_default()
        };
        let notice = Notice {
            sender: sender(&header)?,
            replaces: replaces_id,
            app: app_name.to_owned(),
            title: summary.to_owned(),
            body: body.to_owned(),
            actions: actions
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[k, v]| (k.to_string(), v.to_string()))
                .collect(),
            icon: hints
                .get("image-data")
                .or_else(|| hints.get("image_data"))
                .and_then(image),
            critical,
            resident: flag("resident"),
            transient: flag("transient"),
            timeout: match expire_timeout {
                0 => None,
                _ if critical => None,
                -1 => Some(Duration::from_secs(5)),
                ms => Some(Duration::from_millis(ms as u64)),
            },
        };
        drop(hints);
        let (reply, result) = oneshot::channel();
        permit.send(Request::Notify(notice, reply));
        result.await.map_err(|_| busy())?
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        let (reply, result) = oneshot::channel();
        self.0
            .try_send(Request::Close(sender(&header)?, id, reply))
            .map_err(|_| busy())?;
        result.await.map_err(|_| busy())?
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

async fn write_signals(
    emitter: SignalEmitter<'_>,
    mut batches: mpsc::Receiver<Vec<Signal>>,
) -> zbus::Result<()> {
    while let Some(batch) = batches.recv().await {
        for signal in batch {
            let send = async {
                match signal {
                    Signal::Action(id, key) => Interface::action_invoked(&emitter, id, &key).await,
                    Signal::Closed(id, reason) => {
                        Interface::notification_closed(&emitter, id, reason).await
                    }
                }
            };
            tokio::time::timeout(Duration::from_secs(2), send)
                .await
                .map_err(|_| zbus::Error::Failure("Signal delivery timeout".into()))??;
        }
    }
    Ok(())
}

pub(super) async fn serve(
    connection: Connection,
    state: &mut State,
    updates: &watch::Sender<Arc<Snapshot>>,
    commands: &mut mpsc::Receiver<Command>,
) -> zbus::Result<()> {
    let (sender, mut requests) = mpsc::channel(ACTIVE);
    connection
        .object_server()
        .at(PATH, Interface(sender))
        .await?;
    let proxy = fdo::DBusProxy::new(&connection).await?;
    let mut lost = proxy.receive_name_lost_with_args(&[(0, NAME)]).await?;
    connection
        .request_name_with_flags(NAME, fdo::RequestNameFlags::DoNotQueue.into())
        .await?;
    state.generation += 1;
    updates.send_replace(state.snapshot(true));
    let (writer, batches) = mpsc::channel(ACTIVE);
    let send = write_signals(SignalEmitter::new(&connection, PATH)?, batches);
    tokio::pin!(send);
    loop {
        let deadline = state.deadline();
        let wait = async {
            if let Some(at) = deadline {
                tokio::time::sleep_until(at.into()).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        // One mutation can produce an ordered batch (action followed by close).
        let permit = writer
            .try_reserve()
            .map_err(|_| zbus::Error::Failure("Signal queue full".into()))?;
        let mut signals = Vec::new();
        tokio::select! {
            result = &mut send => return result,
            _ = lost.next() => return Ok(()),
            _ = wait => state.expire(Instant::now(), &mut signals),
            Some(request) = requests.recv() => state.request(request,Instant::now(),&mut signals),
            Some(command) = commands.recv() => state.command(command,Instant::now(),&mut signals),
        }
        if !signals.is_empty() {
            permit.send(signals);
        }
        // Timer-only updates and rejected requests must not trigger redraws.
        updates.send_if_modified(|previous| {
            if previous.dnd == state.dnd
                && previous.items.len() == state.rows.len()
                && previous
                    .items
                    .iter()
                    .zip(&state.rows)
                    .all(|(item, row)| Arc::ptr_eq(item, &row.item))
            {
                return false;
            }
            *previous = state.snapshot(true);
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::listen;
    use std::env;

    #[test]
    fn invalid_icons_are_ignored() {
        let malformed = Value::from((257, 1, 4, true, 8, 4, vec![1u8, 2, 3, 4]));
        assert!(image(&malformed.try_into().unwrap()).is_none());
        let padded = Value::from((1, 1, 4, false, 8, 3, vec![1u8, 2, 3]));
        assert!(image(&padded.try_into().unwrap()).is_some());
    }

    #[test]
    #[ignore = "requires dbus-run-session"]
    fn notifications_private_bus() {
        // Even an unqualified --include-ignored must not claim the live name.
        const GUARD: &str = "ACUL_TEST_PARENT_BUS";
        let Ok(parent) = env::var(GUARD) else {
            let status = std::process::Command::new("dbus-run-session")
                .arg("--")
                .arg(env::current_exe().unwrap())
                .args(["notifications_private_bus", "--ignored"])
                .env(
                    GUARD,
                    env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default(),
                )
                .env_remove("DBUS_SESSION_BUS_ADDRESS")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        };
        let address = env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
        assert!(address.starts_with("unix:path=/tmp/dbus-") && address != parent);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(5), exercise(&address))
                    .await
                    .unwrap();
            });
    }

    async fn exercise(address: &str) {
        let (sender, mut updates) = mpsc::channel(8);
        let owner = tokio::spawn(async move {
            let mut events = std::pin::pin!(listen());
            while let Some(event) = events.next().await {
                if sender.send(event).await.is_err() {
                    break;
                }
            }
        });
        let ready = updates.recv().await.unwrap();
        assert!(ready.snapshot.available);
        let client = zbus::connection::Builder::address(address)
            .unwrap()
            .build()
            .await
            .unwrap();
        let other = zbus::connection::Builder::address(address)
            .unwrap()
            .build()
            .await
            .unwrap();
        assert!(matches!(
            other
                .request_name_with_flags(NAME, fdo::RequestNameFlags::DoNotQueue.into())
                .await,
            Err(zbus::Error::NameTaken)
        ));
        let proxy = zbus::Proxy::new(&client, NAME, PATH, NAME).await.unwrap();
        let mut closed = proxy.receive_signal("NotificationClosed").await.unwrap();
        let id: u32 = proxy
            .call(
                "Notify",
                &(
                    "Test",
                    0u32,
                    "",
                    "Title",
                    "Body",
                    vec!["open", "Open"],
                    HashMap::<String, OwnedValue>::new(),
                    0i32,
                ),
            )
            .await
            .unwrap();
        assert_ne!(id, 0);
        let event = updates.recv().await.unwrap();
        let item = &event.snapshot.items[0];
        assert_eq!(item.app, "Test");
        assert_eq!(item.title, "Title");
        assert_eq!(item.body, "Body");
        assert!(item.timestamp <= chrono::Local::now());
        assert!(item.unread);
        let foreign = zbus::Proxy::new(&other, NAME, PATH, NAME).await.unwrap();
        assert!(
            foreign
                .call::<_, _, ()>("CloseNotification", &(id,))
                .await
                .is_err()
        );
        event.client.send(Command::Read(vec![item.key]));
        assert!(!updates.recv().await.unwrap().snapshot.items[0].unread);
        proxy
            .call::<_, _, ()>("CloseNotification", &(id,))
            .await
            .unwrap();
        let signal = closed.next().await.unwrap();
        assert_eq!(signal.body().deserialize::<(u32, u32)>().unwrap(), (id, 3));
        owner.abort();
    }
}
