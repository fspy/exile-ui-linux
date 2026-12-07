use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::model::{Event, Ipc, SharedState};

pub fn socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join(format!("exileui-{}.sock", uid()))
}

fn uid() -> u32 {
    // avoid a libc dependency: /proc/self is always available on Linux
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(1000)
}

pub fn bind() -> Result<UnixListener> {
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        bail!("another exileui daemon is already running");
    }
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path).with_context(|| format!("bind {}", path.display()))
}

pub fn spawn_server(listener: UnixListener, tx: Sender<Event>, shared: SharedState) {
    std::thread::Builder::new()
        .name("ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                let shared = shared.clone();
                std::thread::spawn(move || handle(stream, tx, shared));
            }
        })
        .expect("spawn ipc");
}

fn handle(mut stream: UnixStream, tx: Sender<Event>, shared: SharedState) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    let mut parts = buf.trim().splitn(2, ' ');
    let verb = parts.next().unwrap_or("");
    let arg = parts.next();
    let reply = match verb {
        "" => "error: empty command".to_string(),
        "status" => shared.lock().map(|s| s.status.clone()).unwrap_or_default(),
        "quit" => {
            let _ = tx.send(Event::Ipc(Ipc::Status));
            "ok".into()
        }
        _ => match Ipc::from_verb(verb, arg) {
            Some(cmd) => {
                let _ = tx.send(Event::Ipc(cmd));
                "ok".into()
            }
            None => format!("error: unknown command '{verb}'"),
        },
    };
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(b"\n");
}

pub fn send(verb: &str, arg: Option<&str>) -> Result<String> {
    let mut s = UnixStream::connect(socket_path()).context("is the daemon running?")?;
    let line = match arg {
        Some(a) => format!("{verb} {a}"),
        None => verb.to_string(),
    };
    s.write_all(line.as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out.trim().to_string())
}
