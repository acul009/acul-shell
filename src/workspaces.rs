//! One niri event stream for every bar. Focus requests use separate sockets.
use std::io;
use std::thread;
use std::time::Duration;

use iced::futures::{Stream, stream};
use niri_ipc::socket::Socket;
use niri_ipc::state::{EventStreamStatePart, WorkspacesState};
use niri_ipc::{Action, Request, Response, Workspace, WorkspaceReferenceArg};
use tokio::sync::watch;

/// A complete niri snapshot ordered by output, workspace index and ID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot(Vec<Workspace>);

impl Snapshot {
    /// The focused workspace may have no associated display.
    pub fn focused_output(&self) -> Option<&str> {
        self.0
            .iter()
            .find(|workspace| workspace.is_focused)?
            .output
            .as_deref()
    }

    /// Unassociated bars stay empty even when niri has unassigned workspaces.
    pub fn for_output(&self, output: Option<&str>) -> &[Workspace] {
        let Some(name) = output else { return &[] };
        let start = self
            .0
            .partition_point(|ws| ws.output.as_deref() < Some(name));
        let end = self
            .0
            .partition_point(|ws| ws.output.as_deref() <= Some(name));
        &self.0[start..end]
    }
}

/// Stream changed snapshots, clearing stale workspaces on disconnect.
pub fn listen() -> impl Stream<Item = Snapshot> {
    // Only the latest complete snapshot matters if the UI falls behind.
    let (sender, receiver) = watch::channel(Snapshot::default());
    thread::spawn(move || {
        let mut disconnected = false;
        while !sender.is_closed() {
            if let Err(error) = follow(&sender, &mut disconnected) {
                if !disconnected {
                    eprintln!("Niri workspace stream unavailable, retrying: {error}");
                    disconnected = true;
                }
                publish(&sender, Vec::new());
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
    stream::unfold(receiver, |mut receiver| async move {
        receiver.changed().await.ok()?;
        let workspaces = receiver.borrow_and_update().clone();
        Some((workspaces, receiver))
    })
}

fn follow(sender: &watch::Sender<Snapshot>, disconnected: &mut bool) -> io::Result<()> {
    let mut socket = Socket::connect()?;
    send(&mut socket, Request::EventStream)?;
    let mut read = socket.read_events();
    let mut state = WorkspacesState::default();
    // The blocking niri reader observes cancellation on its next event or disconnect.
    while !sender.is_closed() {
        let event = read()?;
        if state.apply(event).is_none() {
            *disconnected = false;
            publish(sender, state.workspaces.values().cloned().collect());
        }
    }
    Ok(())
}

fn publish(sender: &watch::Sender<Snapshot>, mut next: Vec<Workspace>) {
    next.sort_unstable_by(|a, b| {
        a.output
            .cmp(&b.output)
            .then(a.idx.cmp(&b.idx))
            .then(a.id.cmp(&b.id))
    });
    let next = Snapshot(next);
    sender.send_if_modified(|previous| {
        if *previous == next {
            return false;
        }
        *previous = next;
        true
    });
}

fn send(socket: &mut Socket, request: Request) -> io::Result<()> {
    match socket.send(request)?.map_err(io::Error::other)? {
        Response::Handled => Ok(()),
        response => Err(io::Error::other(format!(
            "Unexpected niri response: {response:?}"
        ))),
    }
}

/// Request focus by stable workspace ID on a separate socket.
pub async fn focus(id: u64) {
    let result = tokio::task::spawn_blocking(move || {
        let request = Request::Action(Action::FocusWorkspace {
            reference: WorkspaceReferenceArg::Id(id),
        });
        send(&mut Socket::connect()?, request)
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("Could not focus workspace {id}: {error}"),
        Err(error) => eprintln!("Niri focus worker failed: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Snapshot, publish};
    use niri_ipc::Workspace;
    use tokio::sync::watch;

    fn workspace(output: Option<&str>, idx: u8, id: u64) -> Workspace {
        Workspace {
            output: output.map(str::to_owned),
            idx,
            id,
            name: None,
            is_urgent: false,
            is_active: idx == 1,
            is_focused: output == Some("B") && idx == 1,
            active_window_id: None,
        }
    }

    #[test]
    fn groups_local_indices_without_leaking_unassigned_workspaces() {
        let (sender, receiver) = watch::channel(Snapshot::default());
        publish(
            &sender,
            vec![
                workspace(Some("B"), 1, 31),
                workspace(Some("A"), 2, 3),
                workspace(None, 1, 7),
                workspace(Some("A"), 1, 98),
            ],
        );
        let all = receiver.borrow();
        assert_eq!(all.focused_output(), Some("B"));
        let a = all.for_output(Some("A"));
        assert_eq!(a.iter().map(|w| w.id).collect::<Vec<_>>(), [98, 3]);
        assert!(a[0].is_active && !a[0].is_focused);
        let b = all.for_output(Some("B"));
        assert_eq!(b.len(), 1);
        assert!(b[0].is_active && b[0].is_focused);
        assert!(all.for_output(None).is_empty());
        assert!(all.for_output(Some("missing")).is_empty());
    }

    #[test]
    fn suppresses_duplicates_and_clears_on_disconnect() {
        let (sender, mut receiver) = watch::channel(Snapshot::default());
        let a = workspace(Some("A"), 1, 55);
        let b = workspace(Some("A"), 2, 2);
        publish(&sender, vec![a.clone(), b.clone()]);
        receiver.borrow_and_update();
        publish(&sender, vec![b, a]);
        assert!(!receiver.has_changed().expect("sender remains connected"));
        publish(&sender, Vec::new());
        assert!(receiver.has_changed().expect("sender remains connected"));
        assert!(receiver.borrow().0.is_empty());
    }
}
