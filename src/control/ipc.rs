//! Local control channel: `snowlearner say|summary|quit` talks to the running
//! app over 127.0.0.1. This is how Wayland users (no global hotkeys) bind a
//! system shortcut, and it doubles as a single-instance guard.

use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Challenge,
    Summary,
    Dismiss,
    /// Help with the phrase being asked (#461).
    Assist,
    /// Open the control panel window.
    Menu,
    /// Pause/resume the frost mage (meetings, focus time).
    Pause,
    /// Magic hand for 15 s: pick up the mage or the warrior (for desktops where
    /// holding Ctrl+Alt can't be detected, e.g. Wayland).
    Grab,
    Quit,
    /// Open the control panel on the PROGRESSO tab.
    Progress,
    /// Ambient listening on or off (#462).
    Ambient,
    /// The word card, open or closed (#464).
    Flashcard,
    /// Read the deck again: a lesson set was added or removed (#620).
    Reload,
}

impl Command {
    pub fn parse(line: &str) -> Option<Command> {
        match line.trim() {
            "challenge" | "say" => Some(Command::Challenge),
            "summary" => Some(Command::Summary),
            "dismiss" => Some(Command::Dismiss),
            "assist" => Some(Command::Assist),
            "menu" => Some(Command::Menu),
            "pause" => Some(Command::Pause),
            "grab" => Some(Command::Grab),
            "quit" => Some(Command::Quit),
            "progress" => Some(Command::Progress),
            "ambient" => Some(Command::Ambient),
            "flashcard" => Some(Command::Flashcard),
            "reload" => Some(Command::Reload),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Command::Challenge => "challenge",
            Command::Summary => "summary",
            Command::Dismiss => "dismiss",
            Command::Assist => "assist",
            Command::Menu => "menu",
            Command::Pause => "pause",
            Command::Grab => "grab",
            Command::Quit => "quit",
            Command::Progress => "progress",
            Command::Ambient => "ambient",
            Command::Flashcard => "flashcard",
            Command::Reload => "reload",
        }
    }
}

const GREETING: &str = "snowlearner";
/// Asked by an update to see the new version is up (#576).
const PING: &str = "ping";

/// The control port, taken by this instance before anything else starts.
/// [`Claimed::serve`] answers commands on it once the app is ready.
pub struct Claimed {
    listener: TcpListener,
}

/// Takes the port. It fails when another snowlearner holds it, but also when
/// another program does or the system reserved it (WSL in mirrored mode
/// reserves a range of Windows ports), so the caller says which applies.
pub fn claim(port: u16) -> std::io::Result<Claimed> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map(|listener| Claimed { listener })
}

impl Claimed {
    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.listener.local_addr().map_or(0, |addr| addr.port())
    }

    /// Serves commands on a background thread.
    pub fn serve(self, on_command: impl Fn(Command) + Send + 'static) -> Result<SocketAddr> {
        let listener = self.listener;
        let addr = listener.local_addr()?;
        std::thread::Builder::new().name("ipc".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let reply = match Command::parse(&line) {
                    // Only whether the app is up (#576): it never reaches the app.
                    None if line.trim() == PING => format!("{GREETING} ok\n"),
                    Some(cmd) => {
                        on_command(cmd);
                        format!("{GREETING} ok\n")
                    }
                    None => format!("{GREETING} error unknown command {:?}\n", line.trim()),
                };
                let _ = (&stream).write_all(reply.as_bytes());
            }
        })?;
        Ok(addr)
    }
}

/// [`claim`] and [`Claimed::serve`] in one step.
pub fn serve(port: u16, on_command: impl Fn(Command) + Send + 'static) -> Result<SocketAddr> {
    claim(port)
        .with_context(|| format!("port {port} is taken (another snowlearner, another program or a reserved range)"))?
        .serve(on_command)
}

/// Sends one command to the running app.
pub fn send(port: u16, cmd: Command) -> Result<()> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).with_context(|| {
        format!("snowlearner is not running (nothing on 127.0.0.1:{port}) — start it with `snowlearner`")
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    // A program that is not snowlearner may reset the connection instead of
    // answering (#356): say what that means, not only the OS error.
    let foreign = || format!("port {port} is used by another program; change `ipc_port` in the config");
    stream.write_all(format!("{}\n", cmd.as_str()).as_bytes()).with_context(foreign)?;
    let mut reply = String::new();
    BufReader::new(&stream).read_line(&mut reply).with_context(foreign)?;
    match reply.trim() {
        r if r == format!("{GREETING} ok") => Ok(()),
        r if r.starts_with(GREETING) => bail!("app refused the command: {r}"),
        r => bail!("port {port} is used by another program (got {r:?}); change `ipc_port` in the config"),
    }
}

/// Whether a snowlearner answers on `port`, whatever its version: one that
/// does not know [`PING`] still greets.
pub fn answers(port: u16) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(800)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reply = String::new();
    stream.write_all(format!("{PING}\n").as_bytes()).is_ok()
        && BufReader::new(&stream).read_line(&mut reply).is_ok()
        && reply.starts_with(GREETING)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn commands_round_trip_to_the_running_instance() {
        let (tx, rx) = mpsc::channel();
        let addr = serve(0, move |c| tx.send(c).unwrap()).unwrap();
        for cmd in [
            Command::Challenge,
            Command::Summary,
            Command::Assist,
            Command::Menu,
            Command::Pause,
            Command::Ambient,
            Command::Flashcard,
            Command::Reload,
            Command::Quit,
        ] {
            send(addr.port(), cmd).unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), cmd);
        }
    }

    #[test]
    fn a_second_instance_cannot_bind_the_same_port() {
        let addr = serve(0, |_| {}).unwrap();
        assert!(claim(addr.port()).is_err());
    }

    #[test]
    fn sending_with_nothing_listening_explains_how_to_start() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let err = format!("{:#}", send(port, Command::Challenge).unwrap_err());
        assert!(err.contains("not running"), "{err}");
    }

    #[test]
    fn a_foreign_program_on_the_port_is_detected() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let _ = s.write_all(b"HTTP/1.1 400 Bad Request\n");
            }
        });
        let err = format!("{:#}", send(port, Command::Challenge).unwrap_err());
        assert!(err.contains("another program"), "{err}");
    }

    #[test]
    fn a_program_that_resets_the_connection_is_called_foreign() {
        // #356: closing with the command still unread resets the connection,
        // which surfaced as a raw "forcibly closed" OS error.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((s, _)) = listener.accept() {
                std::thread::sleep(Duration::from_millis(50));
                drop(s);
            }
        });
        let err = format!("{:#}", send(port, Command::Challenge).unwrap_err());
        assert!(err.contains("another program"), "{err}");
    }

    #[test]
    fn a_ping_is_answered_without_reaching_the_app() {
        let (tx, rx) = mpsc::channel();
        let addr = serve(0, move |c| tx.send(c).unwrap()).unwrap();
        assert!(answers(addr.port()));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "nothing for the app");
        let closed = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        assert!(!answers(closed));
    }

    #[test]
    fn say_is_an_alias_for_challenge() {
        assert_eq!(Command::parse("say\n"), Some(Command::Challenge));
        assert_eq!(Command::parse("dance"), None);
    }
}
