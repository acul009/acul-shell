//! Single-instance control socket for shortcuts invoked by niri.

use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{env, io};

use clap::{Parser, Subcommand, ValueEnum};
use iced::futures::{SinkExt, Stream};

/// Without a subcommand the process starts the shell.
#[derive(Parser)]
#[command(version, about = "Start the shell or control the running instance")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Commands shared by the CLI and the running shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Open the launcher on the focused display.
    Show { target: Target },
    /// Dismiss the launcher.
    Hide { target: Target },
    /// Open or dismiss the launcher.
    Toggle { target: Target },
    /// Stop the running shell.
    Quit,
}

/// Surface addressed by a visibility command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Target {
    Launcher,
}

fn path() -> io::Result<PathBuf> {
    let dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR must be an absolute path"))?;
    Ok(dir.join("acul-shell.sock"))
}

impl Command {
    pub const SHOW: Self = Self::Show {
        target: Target::Launcher,
    };
    pub const HIDE: Self = Self::Hide {
        target: Target::Launcher,
    };
    pub const TOGGLE: Self = Self::Toggle {
        target: Target::Launcher,
    };

    fn payload(self) -> &'static [u8] {
        match self {
            Self::SHOW => b"show launcher",
            Self::HIDE => b"hide launcher",
            Self::TOGGLE => b"toggle launcher",
            Self::Quit => b"quit",
        }
    }

    /// Send a single datagram to the running instance.
    pub fn send(self) -> io::Result<()> {
        self.send_to(&path()?)
    }

    fn send_to(self, path: &Path) -> io::Result<()> {
        let socket = UnixDatagram::unbound()?;
        socket.set_nonblocking(true)?;
        match socket.send_to(self.payload(), path) {
            Ok(_) => Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                Err(io::Error::new(e.kind(), "acul-shell is not running"))
            }
            Err(e) => Err(e),
        }
    }
}

/// Owns the instance lock and removes only the socket it bound.
pub struct Guard {
    // The lock file stays on disk so competing processes always lock the same inode.
    _lock: File,
    path: PathBuf,
    identity: (u64, u64),
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(meta) = self.path.symlink_metadata()
            && meta.file_type().is_socket()
            && (meta.dev(), meta.ino()) == self.identity
            && let Err(e) = fs::remove_file(&self.path)
        {
            eprintln!("Could not remove {}: {e}", self.path.display());
        }
    }
}

/// Cloneable subscription input identified by its socket path.
#[derive(Clone)]
pub struct Listener {
    path: PathBuf,
    socket: Arc<UnixDatagram>,
}

impl Hash for Listener {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.path.hash(state);
    }
}

/// Acquire the instance lock before replacing any stale socket.
pub fn bind() -> io::Result<(Guard, Listener)> {
    bind_at(path()?)
}

fn bind_at(path: PathBuf) -> io::Result<(Guard, Listener)> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "acul-shell is already running",
            ));
        }
        Err(fs::TryLockError::Error(e)) => return Err(e),
    }
    let socket = match UnixDatagram::bind(&path) {
        Err(err) if err.kind() == io::ErrorKind::AddrInUse => {
            if !path.symlink_metadata()?.file_type().is_socket()
                || !matches!(UnixDatagram::unbound()?.connect(&path), Err(e) if e.kind() == io::ErrorKind::ConnectionRefused)
            {
                return Err(err);
            }
            fs::remove_file(&path)?;
            UnixDatagram::bind(&path)?
        }
        result => result?,
    };
    let meta = path.symlink_metadata()?;
    let guard = Guard {
        _lock: lock,
        path: path.clone(),
        identity: (meta.dev(), meta.ino()),
    };
    socket.set_nonblocking(true)?;
    Ok((
        guard,
        Listener {
            path,
            socket: Arc::new(socket),
        },
    ))
}

/// Accept only complete command datagrams.
pub fn listen(listener: &Listener) -> impl Stream<Item = Command> + use<> {
    let socket = listener.socket.clone();
    iced::stream::channel(1, async move |mut output| {
        let socket = match socket
            .try_clone()
            .and_then(tokio::net::UnixDatagram::from_std)
        {
            Ok(socket) => socket,
            Err(e) => {
                eprintln!("Could not start shell command listener: {e}");
                return;
            }
        };
        // Longer than every accepted command, so truncation cannot turn data into a command.
        let mut buffer = [0; 64];
        loop {
            let size = match socket.recv(&mut buffer).await {
                Ok(size) => size,
                Err(e) => {
                    eprintln!("Could not read shell command: {e}");
                    break;
                }
            };
            let Some(command) = [Command::SHOW, Command::HIDE, Command::TOGGLE, Command::Quit]
                .into_iter()
                .find(|command| command.payload() == &buffer[..size])
            else {
                continue;
            };
            if output.send(command).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    fn with_socket(test: impl FnOnce(PathBuf)) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("acul-ipc-{}-{id}-{timestamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        test(dir.join("test.sock"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cli_starts_or_quits() {
        assert!(
            Cli::try_parse_from(["acul-shell"])
                .unwrap()
                .command
                .is_none()
        );
        assert!(matches!(
            Cli::try_parse_from(["acul-shell", "quit"]).unwrap().command,
            Some(Command::Quit)
        ));
        assert!(Cli::try_parse_from(["acul-shell", "invalid"]).is_err());
    }

    #[test]
    fn launcher_commands_require_a_valid_target() {
        for action in ["show", "hide", "toggle"] {
            assert!(Cli::try_parse_from(["acul-shell", action]).is_err());
            assert!(Cli::try_parse_from(["acul-shell", action, "invalid"]).is_err());
        }
    }

    #[test]
    fn command_payloads_match_the_socket_protocol() {
        assert_eq!(Command::SHOW.payload(), b"show launcher");
        assert_eq!(Command::HIDE.payload(), b"hide launcher");
        assert_eq!(Command::TOGGLE.payload(), b"toggle launcher");
        assert_eq!(Command::Quit.payload(), b"quit");
    }

    #[test]
    fn launcher_commands_round_trip_through_the_socket() {
        with_socket(|path| {
            let (_guard, listener) = bind_at(path.clone()).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let mut stream = std::pin::pin!(listen(&listener));
                for action in ["show", "hide", "toggle"] {
                    let cli = Cli::try_parse_from(["acul-shell", action, "launcher"]).unwrap();
                    let command = cli.command.unwrap();
                    command.send_to(&path).unwrap();
                    let message =
                        tokio::time::timeout(std::time::Duration::from_secs(2), stream.next())
                            .await
                            .unwrap();
                    assert_eq!(message, Some(command));
                }
            });
        });
    }

    #[test]
    fn concurrent_starters_have_one_owner() {
        with_socket(|path| {
            let barrier = Barrier::new(2);
            let start = || {
                barrier.wait();
                bind_at(path.clone())
            };
            let (first, second) = std::thread::scope(|scope| {
                let other = scope.spawn(start);
                (start(), other.join().unwrap())
            });
            let ((Ok(owner), Err(error)) | (Err(error), Ok(owner))) = (first, second) else {
                panic!("expected exactly one owner");
            };
            assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
            Command::Quit.send_to(&path).unwrap();
            drop(owner);
            assert!(!path.exists());
        });
    }

    #[test]
    fn replaces_only_stale_sockets_and_preserves_replacements() {
        with_socket(|path| {
            let live = UnixDatagram::bind(&path).unwrap();
            assert!(bind_at(path.clone()).is_err());
            drop(live);
            assert_eq!(
                Command::Quit.send_to(&path).unwrap_err().kind(),
                io::ErrorKind::ConnectionRefused
            );
            let owner = bind_at(path.clone()).unwrap();
            fs::remove_file(&path).unwrap();
            let replacement = UnixDatagram::bind(&path).unwrap();
            drop(owner);
            Command::Quit.send_to(&path).unwrap();
            drop(replacement);
            fs::remove_file(&path).unwrap();
            fs::write(&path, "keep").unwrap();
            assert!(bind_at(path.clone()).is_err());
            assert_eq!(fs::read_to_string(path).unwrap(), "keep");
        });
    }

    #[test]
    fn receives_only_complete_commands() {
        with_socket(|path| {
            assert_eq!(
                Command::Quit.send_to(&path).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            let (_guard, listener) = bind_at(path.clone()).unwrap();
            let sender = UnixDatagram::unbound().unwrap();
            sender.send_to(b"qu", &path).unwrap();
            sender.send_to(&b"quit".repeat(32), &path).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let mut stream = std::pin::pin!(listen(&listener));
                assert!(
                    tokio::time::timeout(std::time::Duration::from_millis(20), stream.next())
                        .await
                        .is_err()
                );
                Command::Quit.send_to(&path).unwrap();
                let next =
                    tokio::time::timeout(std::time::Duration::from_secs(2), stream.next()).await;
                assert!(matches!(next, Ok(Some(Command::Quit))));
            });
        });
    }
}
