//! One niri event stream for every bar. Focus requests use separate sockets.
use std::io;
use std::thread;
use std::time::Duration;

use iced::futures::{Stream, stream};
use niri_ipc::socket::Socket;
use niri_ipc::state::{EventStreamStatePart, WorkspacesState};
use niri_ipc::{Action, Request, Response, Workspace, WorkspaceReferenceArg};
use tokio::sync::watch;

use crate::Message;

pub fn listen() -> impl Stream<Item = Message> {
    // Only the latest complete snapshot matters if the UI falls behind.
    let (sender, receiver) = watch::channel(Vec::new());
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
        Some((Message::Workspaces(workspaces), receiver))
    })
}

fn follow(sender: &watch::Sender<Vec<Workspace>>, disconnected: &mut bool) -> io::Result<()> {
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

fn publish(sender: &watch::Sender<Vec<Workspace>>, mut next: Vec<Workspace>) {
    next.sort_unstable_by(|a, b| {
        a.output
            .cmp(&b.output)
            .then(a.idx.cmp(&b.idx))
            .then(a.id.cmp(&b.id))
    });
    sender.send_if_modified(|previous| {
        if *previous == next {
            return false;
        }
        *previous = next;
        true
    });
}

/// Select the contiguous group from a published snapshot. Unassociated bars stay empty.
pub fn for_output<'a>(all: &'a [Workspace], output: Option<&str>) -> &'a [Workspace] {
    let Some(name) = output else { return &[] };
    let start = all.partition_point(|ws| ws.output.as_deref() < Some(name));
    let end = all.partition_point(|ws| ws.output.as_deref() <= Some(name));
    &all[start..end]
}

fn send(socket: &mut Socket, request: Request) -> io::Result<()> {
    match socket.send(request)?.map_err(io::Error::other)? {
        Response::Handled => Ok(()),
        response => Err(io::Error::other(format!(
            "Unexpected niri response: {response:?}"
        ))),
    }
}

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
    use super::{for_output, publish};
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
        let (sender, receiver) = watch::channel(Vec::new());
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
        let a = for_output(&all, Some("A"));
        assert_eq!(a.iter().map(|w| w.id).collect::<Vec<_>>(), [98, 3]);
        assert!(a[0].is_active && !a[0].is_focused);
        let b = for_output(&all, Some("B"));
        assert_eq!(b.len(), 1);
        assert!(b[0].is_active && b[0].is_focused);
        assert!(for_output(&all, None).is_empty());
        assert!(for_output(&all, Some("missing")).is_empty());
    }

    #[test]
    fn suppresses_duplicates_and_clears_on_disconnect() {
        let (sender, mut receiver) = watch::channel(Vec::new());
        let a = workspace(Some("A"), 1, 55);
        let b = workspace(Some("A"), 2, 2);
        publish(&sender, vec![a.clone(), b.clone()]);
        receiver.borrow_and_update();
        publish(&sender, vec![b, a]);
        assert!(!receiver.has_changed().expect("sender remains connected"));
        publish(&sender, Vec::new());
        assert!(receiver.has_changed().expect("sender remains connected"));
        assert!(receiver.borrow().is_empty());
    }
}
