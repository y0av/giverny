//! The control socket: scripts and tools of the user's own list the tabs,
//! read their screens and type into them (docs/control-socket.md).
//!
//! Off unless `control.socket` is on, and then a unix socket only this user
//! can open. Giverny never listens on the network.
//!
//! Connections are served on their own threads, straight from each terminal,
//! so they work while the window is hidden or the screen locked. What only
//! the app knows (titles, agent states) it publishes with [`Control::publish`];
//! what only the app can do (start or park one) it takes from
//! [`Control::requests`].

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use eframe::egui::{Key, Modifiers};
use giverny_term::TermMode;
use giverny_term::input;
use giverny_term::session::{ScreenView, SessionHandle};
use serde::Deserialize;
use serde_json::{Value, json};

/// Raised when a change would break a client written for the one before.
pub const PROTOCOL: u32 = 1;

/// How often a connection looks for changes to push.
const PUSH_EVERY: Duration = Duration::from_millis(80);
/// Between text and the Enter that submits it: Claude Code takes an Enter
/// arriving with the text as one more line of it.
const BEFORE_ENTER: Duration = Duration::from_millis(150);
const MAX_REQUEST: u64 = 1024 * 1024;
const MAX_CONNECTIONS: usize = 16;
const MAX_HISTORY: usize = 5000;

pub fn socket_path() -> PathBuf {
    giverny_claude::hooks::socket_path().with_file_name(
        match std::env::var("XDG_RUNTIME_DIR").is_ok_and(|d| !d.is_empty()) {
            true => "giverny-control.sock".to_string(),
            // SAFETY: getuid cannot fail.
            false => format!("giverny-control-{}.sock", unsafe { libc::getuid() }),
        },
    )
}

/// What the app publishes, shared with every connection.
#[derive(Default)]
struct Board {
    /// The `tabs` document, and a count of its changes.
    tabs: Value,
    revision: u64,
    sessions: HashMap<u64, SessionHandle>,
}

type Shared = Arc<parking_lot::Mutex<Board>>;

/// Something only the app can do.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// Start a parked or not yet started tab.
    Start(u64),
    /// Close an idle agent's terminal, keeping its conversation to resume.
    Park(u64),
}

pub struct Control {
    path: PathBuf,
    board: Shared,
    requests: Receiver<Request>,
    stop: Arc<AtomicBool>,
}

impl Control {
    /// Listen at `path`. `wake` is called when a request waits for the app.
    pub fn start(path: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> anyhow::Result<Self> {
        if UnixStream::connect(&path).is_ok() {
            anyhow::bail!("another Giverny has {}", path.display());
        }
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let board = Shared::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, requests) = crossbeam_channel::unbounded();
        let served = (board.clone(), stop.clone());
        std::thread::Builder::new()
            .name("giverny control".into())
            .spawn(move || {
                let (board, stop) = served;
                let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
                let open = Arc::new(AtomicUsize::new(0));
                for stream in listener.incoming() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if !same_user(&stream) || open.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                        continue;
                    }
                    let conn = Connection {
                        board: board.clone(),
                        stop: stop.clone(),
                        requests: tx.clone(),
                        wake: wake.clone(),
                    };
                    let open = open.clone();
                    open.fetch_add(1, Ordering::AcqRel);
                    let counted = open.clone();
                    let spawned = std::thread::Builder::new()
                        .name("giverny control client".into())
                        .spawn(move || {
                            conn.serve(stream);
                            counted.fetch_sub(1, Ordering::AcqRel);
                        });
                    if spawned.is_err() {
                        open.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            })?;
        tracing::info!("control socket: listening on {}", path.display());
        Ok(Self {
            path,
            board,
            requests,
            stop,
        })
    }

    /// The tabs as they are now, and the terminals running in them.
    pub fn publish(&self, tabs: Value, sessions: HashMap<u64, SessionHandle>) {
        let mut board = self.board.lock();
        if board.tabs != tabs {
            board.tabs = tabs;
            board.revision += 1;
        }
        board.sessions = sessions;
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // The listener is blocked in accept: one last connection ends it.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
        self.board.lock().sessions.clear();
    }
}

/// Whether someone listens at `path`.
pub fn listening(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

/// The file's mode already keeps others out; this holds where the directory
/// is shared and the file was open for the instant before its mode was set.
fn same_user(stream: &UnixStream) -> bool {
    let fd = stream.as_raw_fd();
    #[cfg(target_os = "linux")]
    let peer = {
        let mut cred = libc::ucred {
            pid: 0,
            uid: u32::MAX,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: a live fd, and a buffer of the size we pass.
        let rc = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        (rc == 0).then_some(cred.uid)
    };
    #[cfg(not(target_os = "linux"))]
    let peer = {
        let (mut uid, mut gid) = (u32::MAX, 0);
        // SAFETY: a live fd and two valid out pointers.
        let rc = unsafe { libc::getpeereid(fd, &mut uid, &mut gid) };
        (rc == 0).then_some(uid)
    };
    // SAFETY: getuid cannot fail.
    peer == Some(unsafe { libc::getuid() })
}

#[derive(Deserialize)]
struct Call {
    #[serde(default)]
    id: Value,
    #[serde(flatten)]
    op: Op,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    Hello,
    Tabs,
    /// Push `tabs` events from here on.
    Watch,
    Screen {
        tab: u64,
        #[serde(default)]
        history: usize,
    },
    /// Push `screen` events for one tab; no tab stops them.
    Follow {
        tab: Option<u64>,
        #[serde(default)]
        history: usize,
    },
    Input {
        tab: u64,
        text: String,
        #[serde(default)]
        submit: bool,
    },
    Keys {
        tab: u64,
        keys: Vec<String>,
    },
    Start {
        tab: u64,
    },
    Park {
        tab: u64,
    },
}

/// What a connection asked to be pushed.
#[derive(Default)]
struct Wants {
    tabs: bool,
    screen: Option<(u64, usize)>,
    /// Counts `follow` calls, so asking again sends the screen again.
    asked: u64,
}

struct Connection {
    board: Shared,
    stop: Arc<AtomicBool>,
    requests: Sender<Request>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Connection {
    fn serve(&self, stream: UnixStream) {
        let Ok(writer) = stream.try_clone() else {
            return;
        };
        // A client that stops reading loses its connection, not our memory.
        let _ = writer.set_write_timeout(Some(Duration::from_secs(5)));
        let writer = Arc::new(parking_lot::Mutex::new(writer));
        let wants = Arc::new(parking_lot::Mutex::new(Wants::default()));
        let gone = Arc::new(AtomicBool::new(false));
        let pusher = {
            let (board, stop) = (self.board.clone(), self.stop.clone());
            let (writer, wants, gone) = (writer.clone(), wants.clone(), gone.clone());
            std::thread::Builder::new()
                .name("giverny control push".into())
                .spawn(move || push(&board, &stop, &writer, &wants, &gone))
        };
        let mut reader = BufReader::new(stream);
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut reader).take(MAX_REQUEST).read_until(b'\n', &mut line) {
                Ok(n) if n > 0 && line.ends_with(b"\n") => {}
                _ => break,
            }
            if self.stop.load(Ordering::Acquire) {
                break;
            }
            let reply = match serde_json::from_slice::<Call>(&line) {
                Ok(call) => match self.answer(call.op, &wants) {
                    Ok(result) => json!({"id": call.id, "ok": true, "result": result}),
                    Err(err) => json!({"id": call.id, "ok": false, "error": err}),
                },
                Err(err) => {
                    json!({"id": null, "ok": false, "error": format!("bad request: {err}")})
                }
            };
            if !send(&writer, &reply) {
                break;
            }
        }
        gone.store(true, Ordering::Release);
        let _ = writer.lock().shutdown(std::net::Shutdown::Both);
        if let Ok(pusher) = pusher {
            let _ = pusher.join();
        }
    }

    fn session(&self, tab: u64) -> Result<SessionHandle, String> {
        self.board
            .lock()
            .sessions
            .get(&tab)
            .cloned()
            .ok_or_else(|| format!("tab {tab} is not running"))
    }

    fn answer(&self, op: Op, wants: &parking_lot::Mutex<Wants>) -> Result<Value, String> {
        match op {
            Op::Hello => Ok(json!({
                "protocol": PROTOCOL,
                "version": env!("CARGO_PKG_VERSION"),
                "pid": std::process::id(),
            })),
            Op::Tabs => Ok(self.board.lock().tabs.clone()),
            Op::Watch => {
                wants.lock().tabs = true;
                Ok(Value::Null)
            }
            Op::Screen { tab, history } => Ok(screen_json(
                tab,
                &self.session(tab)?.screen(history.min(MAX_HISTORY)),
            )),
            Op::Follow { tab, history } => {
                let mut wants = wants.lock();
                wants.screen = tab.map(|t| (t, history.min(MAX_HISTORY)));
                wants.asked += 1;
                Ok(Value::Null)
            }
            Op::Input { tab, text, submit } => {
                let session = self.session(tab)?;
                session.type_bytes(encode_text(&text, session.mode()));
                if submit {
                    std::thread::sleep(BEFORE_ENTER);
                    session.type_bytes(
                        input::encode_key(Key::Enter, Modifiers::NONE, session.mode())
                            .unwrap_or_else(|| b"\r".to_vec()),
                    );
                }
                Ok(Value::Null)
            }
            Op::Keys { tab, keys } => {
                let session = self.session(tab)?;
                let mode = session.mode();
                // All or nothing: half a chord list is not what was asked.
                let bytes = keys
                    .iter()
                    .map(|k| encode_chord(k, mode).ok_or_else(|| format!("unknown key {k:?}")))
                    .collect::<Result<Vec<_>, _>>()?;
                session.type_bytes(bytes.concat());
                Ok(Value::Null)
            }
            Op::Start { tab } => {
                let _ = self.requests.send(Request::Start(tab));
                (self.wake)();
                Ok(Value::Null)
            }
            Op::Park { tab } => {
                let parkable = self.board.lock().tabs["tabs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| t["id"] == tab && t["parkable"] == true);
                if !parkable {
                    return Err(format!("tab {tab} has no agent at rest to park"));
                }
                // Checked again there: it may have started work since.
                let _ = self.requests.send(Request::Park(tab));
                (self.wake)();
                Ok(Value::Null)
            }
        }
    }
}

/// One line is typed, so a `/command` is one; more is pasted, so its line
/// ends do not submit it half way.
fn encode_text(text: &str, mode: TermMode) -> Vec<u8> {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.contains(['\r', '\n']) {
        input::encode_paste(text, mode)
    } else {
        input::sanitize_text(text)
    }
}

/// `escape`, `ctrl+c`, `shift+tab`, `up`, or a single character.
fn encode_chord(chord: &str, mode: TermMode) -> Option<Vec<u8>> {
    let mut mods = Modifiers::NONE;
    let mut rest = chord;
    while let Some((head, tail)) = rest.split_once('+').filter(|(_, tail)| !tail.is_empty()) {
        match head.to_ascii_lowercase().as_str() {
            "ctrl" => {
                mods.ctrl = true;
                // What egui sets for Ctrl off the Mac, where encoders look.
                mods.command = !cfg!(target_os = "macos");
            }
            "alt" => mods.alt = true,
            "shift" => mods.shift = true,
            _ => return None,
        }
        rest = tail;
    }
    let mut chars = rest.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && !mods.any()
    {
        return Some(input::sanitize_text(c.encode_utf8(&mut [0; 4]))).filter(|b| !b.is_empty());
    }
    let key = match rest.to_ascii_lowercase().as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "space" => Key::Space,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        other if other.chars().count() == 1 => Key::from_name(&other.to_ascii_uppercase())?,
        _ => return None,
    };
    if key == Key::Space && !mods.any() {
        return Some(b" ".to_vec());
    }
    input::encode_key(key, mods, mode)
}

fn screen_json(tab: u64, view: &ScreenView) -> Value {
    json!({
        "tab": tab,
        "cols": view.cols,
        "rows": view.rows,
        "history": view.history,
        "alt_screen": view.alt_screen,
        "cursor": view.cursor.map(|(row, col)| [row, col]),
        "lines": view.lines,
    })
}

fn send(writer: &parking_lot::Mutex<UnixStream>, msg: &Value) -> bool {
    let mut line = msg.to_string();
    line.push('\n');
    writer.lock().write_all(line.as_bytes()).is_ok()
}

/// A connection's own watch over what it asked to be told about.
fn push(
    board: &Shared,
    stop: &AtomicBool,
    writer: &parking_lot::Mutex<UnixStream>,
    wants: &parking_lot::Mutex<Wants>,
    gone: &AtomicBool,
) {
    let mut tabs_seen = None;
    // The follow call and terminal revision last looked at, and what it had.
    let mut looked: Option<(u64, u64)> = None;
    let mut sent: Option<ScreenView> = None;
    let mut asked_seen = 0;
    while !gone.load(Ordering::Acquire) {
        if stop.load(Ordering::Acquire) {
            let _ = writer.lock().shutdown(std::net::Shutdown::Both);
            return;
        }
        let (want_tabs, screen, asked) = {
            let w = wants.lock();
            (w.tabs, w.screen, w.asked)
        };
        if asked != asked_seen {
            (looked, sent, asked_seen) = (None, None, asked);
        }
        let mut out = Vec::new();
        let session = {
            let board = board.lock();
            if want_tabs && tabs_seen != Some(board.revision) {
                tabs_seen = Some(board.revision);
                out.push(json!({"event": "tabs", "data": board.tabs}));
            }
            screen.map(|(tab, history)| (tab, history, board.sessions.get(&tab).cloned()))
        };
        match session {
            Some((tab, history, Some(session))) => {
                // Read before the screen, so a change in between is seen
                // next time rather than missed.
                let revision = session.revision();
                if looked != Some((asked, revision)) {
                    looked = Some((asked, revision));
                    let view = session.screen(history);
                    if sent.as_ref() != Some(&view) {
                        out.push(json!({"event": "screen", "data": screen_json(tab, &view)}));
                        sent = Some(view);
                    }
                }
            }
            // Parked or closed: a session started later counts from nothing.
            _ => (looked, sent) = (None, None),
        }
        if !out.iter().all(|msg| send(writer, msg)) {
            let _ = writer.lock().shutdown(std::net::Shutdown::Both);
            return;
        }
        std::thread::sleep(PUSH_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giverny_term::pty::{GridSize, SpawnCfg};
    use giverny_term::render::theme::Theme;
    use giverny_term::session::TermSession;

    struct Client(BufReader<UnixStream>);

    impl Client {
        fn new(path: &Path) -> Self {
            let stream = UnixStream::connect(path).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            Client(BufReader::new(stream))
        }

        fn ask(&mut self, line: &str) {
            let stream = self.0.get_mut();
            stream.write_all(format!("{line}\n").as_bytes()).unwrap();
        }

        /// The first message `wanted` accepts.
        fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
            loop {
                let mut line = String::new();
                assert!(self.0.read_line(&mut line).unwrap() > 0, "closed");
                let msg = serde_json::from_str(&line).unwrap();
                if wanted(&msg) {
                    return msg;
                }
            }
        }

        fn call(&mut self, line: &str) -> Value {
            self.ask(line);
            self.until(|m| m.get("ok").is_some())
        }
    }

    fn cat() -> TermSession {
        let cfg = SpawnCfg {
            shell: Some(("/bin/cat".into(), Vec::new())),
            cwd: "/".into(),
            env_extra: Vec::new(),
            tab_id: "giverny-7".into(),
            nonce: "n".into(),
            claude_config_dir: None,
            size: GridSize {
                cols: 40,
                rows: 10,
                cell_width: 9,
                cell_height: 18,
            },
        };
        TermSession::spawn(
            &cfg,
            eframe::egui::Context::default(),
            Theme::monet_dark(),
            None,
        )
        .unwrap()
    }

    #[test]
    fn a_client_lists_follows_types_and_starts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.sock");
        let control = Control::start(path.clone(), || {}).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(
            Control::start(path.clone(), || {}).is_err(),
            "a live socket is not taken over"
        );

        let session = cat();
        control.publish(json!({"tabs": [1]}), HashMap::from([(7, session.handle())]));
        let mut client = Client::new(&path);
        assert_eq!(
            client.call(r#"{"id":1,"op":"hello"}"#)["result"]["protocol"],
            PROTOCOL
        );
        assert_eq!(
            client.call(r#"{"id":"x","op":"tabs"}"#),
            json!({"id": "x", "ok": true, "result": {"tabs": [1]}})
        );
        assert_eq!(client.call(r#"{"op":"nonsense"}"#)["ok"], false);
        assert_eq!(client.call(r#"{"op":"screen","tab":8}"#)["ok"], false);

        client.call(r#"{"op":"watch"}"#);
        control.publish(json!({"tabs": [2]}), HashMap::from([(7, session.handle())]));
        client.until(|m| m["event"] == "tabs" && m["data"]["tabs"][0] == 2);

        client.call(r#"{"op":"follow","tab":7}"#);
        client.ask(r#"{"op":"input","tab":7,"text":"hello there","submit":true}"#);
        // Echoed by the terminal, then printed by cat once Enter arrived.
        client.until(|m| {
            m["event"] == "screen"
                && m["data"]["lines"].as_array().is_some_and(|l| {
                    l.iter()
                        .filter(|l| l.as_str().unwrap().contains("hello there"))
                        .count()
                        == 2
                })
        });
        assert!(session.had_user_input());

        client.call(r#"{"op":"start","tab":3}"#);
        assert_eq!(control.requests(), [Request::Start(3)]);

        control.publish(
            json!({"tabs": [{"id": 3, "parkable": true}, {"id": 4, "parkable": false}]}),
            HashMap::new(),
        );
        assert_eq!(client.call(r#"{"op":"park","tab":3}"#)["ok"], true);
        assert_eq!(client.call(r#"{"op":"park","tab":4}"#)["ok"], false);
        assert_eq!(client.call(r#"{"op":"park","tab":5}"#)["ok"], false);
        assert_eq!(control.requests(), [Request::Park(3)]);

        drop(control);
        assert!(!path.exists());
        let mut rest = String::new();
        assert!(client.0.read_to_string(&mut rest).is_ok(), "hung up");
        session.shutdown();
    }

    #[test]
    fn chords_encode_as_the_keys_would_and_unknown_ones_are_refused() {
        let legacy = TermMode::empty();
        let chord = |c: &str| encode_chord(c, legacy);
        assert_eq!(chord("escape").unwrap(), b"\x1b");
        assert_eq!(chord("ctrl+c").unwrap(), b"\x03");
        assert_eq!(chord("shift+tab").unwrap(), b"\x1b[Z");
        assert_eq!(chord("up").unwrap(), b"\x1b[A");
        assert_eq!(chord("1").unwrap(), b"1");
        assert_eq!(chord("+").unwrap(), b"+");
        assert_eq!(
            encode_chord("escape", TermMode::DISAMBIGUATE_ESC_CODES).unwrap(),
            b"\x1b[27u"
        );
        for bad in ["", "hyper+c", "\x1b", "nokey"] {
            assert_eq!(chord(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn one_line_is_typed_and_more_is_pasted() {
        let mode = TermMode::BRACKETED_PASTE;
        assert_eq!(encode_text("/clear\n", mode), b"/clear");
        assert_eq!(encode_text("a\nb", mode), b"\x1b[200~a\rb\x1b[201~");
        assert_eq!(encode_text("\x1b[31mred", mode), b"[31mred");
    }
}
