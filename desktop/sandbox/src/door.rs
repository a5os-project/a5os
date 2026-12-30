//! The door into a sandbox. Host commands connect to a socket that only `inner`
//! serves. The agent can take over `inner`, so replies are bytes with a length limit
//! and never descriptors, paths or commands.
use crate::{Res, clean};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{Shutdown, shutdown};
use rustix::termios::{OptionalActions, Termios, isatty, tcgetattr, tcgetwinsize, tcsetattr};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const LIMIT: usize = 64 * 1024;
pub const REQUEST: u8 = b'R';
pub const DATA: u8 = b'D';
pub const ERRORS: u8 = b'E';
pub const CLOSE: u8 = b'C';
pub const WINDOW: u8 = b'W';
pub const EXIT: u8 = b'X';
pub const FAILED: u8 = b'F';

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Request {
    Run {
        argv: Vec<String>,
        cwd: Option<PathBuf>,
        tty: Option<Tty>,
    },
    Port {
        port: u16,
    },
    Socket {
        path: PathBuf,
    },
    /// Any address that the workspace itself can reach.
    Host {
        name: String,
        port: u16,
    },
}

impl Request {
    pub fn run<S: Into<String>>(argv: impl IntoIterator<Item = S>) -> Self {
        Self::Run {
            argv: argv.into_iter().map(Into::into).collect(),
            cwd: None,
            tty: None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Tty {
    pub rows: u16,
    pub cols: u16,
    pub term: String,
}

pub fn send(stream: &mut impl Write, kind: u8, data: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(5 + data.len());
    frame.push(kind);
    frame.extend((data.len() as u32).to_le_bytes());
    frame.extend(data);
    stream.write_all(&frame)
}

/// The next frame, or nothing once the other side has closed.
pub fn receive(stream: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    if stream.read(&mut head[..1])? == 0 {
        return Ok(None);
    }
    stream.read_exact(&mut head[1..])?;
    let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > LIMIT {
        return Err(io::Error::other("Oversized frame"));
    }
    let mut data = vec![0; length];
    stream.read_exact(&mut data)?;
    Ok(Some((head[0], data)))
}

/// Sends everything from `input` as frames, then says that no more follows.
pub fn forward(mut input: impl Read, output: &Mutex<UnixStream>, kind: u8) -> io::Result<()> {
    let mut buffer = vec![0; LIMIT / 2];
    loop {
        let count = match input.read(&mut buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // A terminal reports this error once its last program has left.
            Ok(0) | Err(_) => return Ok(()),
            Ok(count) => count,
        };
        send(&mut *output.lock().unwrap(), kind, &buffer[..count])?;
    }
}

pub fn open(door: &Path, request: &Request) -> Res<UnixStream> {
    let mut stream = UnixStream::connect(door).map_err(|_| "The workspace is not running.")?;
    send(&mut stream, REQUEST, &serde_json::to_vec(request)?)?;
    Ok(stream)
}

/// Connects to a server inside. An error means that nothing answered there.
pub fn connect(door: &Path, request: &Request) -> Res<UnixStream> {
    let mut stream = open(door, request)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    match receive(&mut stream)? {
        Some((DATA, data)) if data.is_empty() => {
            stream.set_read_timeout(None)?;
            Ok(stream)
        }
        Some((FAILED, data)) => Err(clean(&String::from_utf8_lossy(&data), 300).into()),
        _ => Err("Unexpected reply from the workspace.".into()),
    }
}

/// Copies between a connection from `connect`, or its counterpart inside, and an
/// ordinary one until either side ends.
pub fn relay(framed: UnixStream, plain: impl Into<OwnedFd>) -> io::Result<()> {
    let plain = File::from(plain.into());
    let mut output = plain.try_clone()?;
    let writer = Mutex::new(framed.try_clone()?);
    let copy = thread::spawn(move || {
        if forward(&plain, &writer, DATA).is_ok() {
            let _ = send(&mut *writer.lock().unwrap(), CLOSE, &[]);
        }
    });
    let mut reader = &framed;
    let mut open = true;
    while let Ok(Some((kind, data))) = receive(&mut reader) {
        match kind {
            DATA if output.write_all(&data).is_ok() => {}
            CLOSE => {
                open = false;
                let _ = shutdown(&output, Shutdown::Write);
            }
            _ => break,
        }
    }
    // Without a close message, the other side is gone and nothing more can be sent.
    if open {
        let _ = shutdown(&output, Shutdown::Both);
    }
    let _ = copy.join();
    framed.shutdown(std::net::Shutdown::Both)
}

pub struct Limits {
    pub bytes: u64,
    pub time: Duration,
}

/// Runs one command inside without a terminal. Returns its exit code and the start of
/// its error output, made safe to print.
pub fn run(
    door: &Path,
    request: &Request,
    input: impl Read + Send + 'static,
    output: &mut dyn Write,
    limits: Limits,
) -> Res<(i32, String)> {
    let mut stream = open(door, request)?;
    let writer = Mutex::new(stream.try_clone()?);
    thread::spawn(move || {
        if forward(input, &writer, DATA).is_ok() {
            let _ = send(&mut *writer.lock().unwrap(), CLOSE, &[]);
        }
    });
    let (deadline, mut total, mut errors) = (Instant::now() + limits.time, 0, Vec::new());
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("The workspace took too long to answer.".into());
        }
        stream.set_read_timeout(Some(left))?;
        let (kind, data) = match receive(&mut stream) {
            Ok(Some(frame)) => frame,
            Ok(None) => return Err("The workspace stopped answering.".into()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e.into()),
        };
        match kind {
            DATA => {
                total += data.len() as u64;
                if total > limits.bytes {
                    return Err("The workspace sent more than the limit allows.".into());
                }
                output.write_all(&data)?;
            }
            ERRORS if errors.len() < 4096 => errors.extend(data),
            ERRORS => {}
            EXIT => {
                let code = data.first().copied().unwrap_or(1).into();
                return Ok((code, clean(&String::from_utf8_lossy(&errors), 1000)));
            }
            FAILED => return Err(clean(&String::from_utf8_lossy(&data), 300).into()),
            _ => return Err("Unexpected reply from the workspace.".into()),
        }
    }
}

/// Like `run` with collected output and no input, where any failure is an error.
pub fn output(door: &Path, argv: &[&str], limits: Limits) -> Res<Vec<u8>> {
    let mut data = Vec::new();
    match run(
        door,
        &Request::run(argv.iter().copied()),
        io::empty(),
        &mut data,
        limits,
    )? {
        (0, _) => Ok(data),
        (code, errors) => Err(format!("{} failed ({code}). {errors}", argv[0]).into()),
    }
}

struct Raw(Termios);

impl Drop for Raw {
    fn drop(&mut self) {
        let _ = tcsetattr(io::stdin(), OptionalActions::Now, &self.0);
    }
}

fn window() -> Tty {
    let size = tcgetwinsize(io::stdout())
        .ok()
        .filter(|s| s.ws_row > 0 && s.ws_col > 0);
    Tty {
        rows: size.map_or(24, |s| s.ws_row),
        cols: size.map_or(80, |s| s.ws_col),
        term: std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".into()),
    }
}

/// Runs a command on a terminal allocated inside and connects it to this one. Signals
/// must already be blocked with [`crate::signals::block`].
pub fn terminal(door: &Path, argv: Vec<String>) -> Res<i32> {
    if !isatty(io::stdin()) || !isatty(io::stdout()) {
        return Err("Run this command in a terminal.".into());
    }
    let request = Request::Run {
        argv,
        cwd: None,
        tty: Some(window()),
    };
    let mut stream = open(door, &request)?;
    let saved = tcgetattr(io::stdin())?;
    let mut raw = saved.clone();
    raw.make_raw();
    let _restore = Raw(saved);
    tcsetattr(io::stdin(), OptionalActions::Now, &raw)?;
    let writer = Arc::new(Mutex::new(stream.try_clone()?));
    let input = writer.clone();
    // Stops with the program. Whatever is typed next belongs to someone else, such as
    // the prompt for a sign-in token.
    let (ended, running) = io::pipe()?;
    let typing = Typing {
        ended,
        input: io::stdin(),
    };
    let typing = thread::spawn(move || forward(typing, &input, DATA));
    let resize = writer.clone();
    crate::signals::watch(move |signal| {
        let mut stream = resize.lock().unwrap();
        if signal == libc::SIGWINCH {
            let _ = send(
                &mut *stream,
                WINDOW,
                &serde_json::to_vec(&window()).unwrap(),
            );
        } else {
            // The loop below ends, so callers can still clean up.
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    });
    let result = show(&mut stream);
    drop(running);
    let _ = typing.join();
    result
}

/// Standard input until the other end of `ended` closes.
struct Typing {
    ended: io::PipeReader,
    input: io::Stdin,
}

impl Read for Typing {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut sources = [
            PollFd::new(&self.ended, PollFlags::IN),
            PollFd::new(&self.input, PollFlags::IN),
        ];
        poll(&mut sources, None)?;
        if !sources[0].revents().is_empty() {
            return Ok(0);
        }
        // Not through the buffer of `Stdin`, which could keep part of the next answer.
        Ok(rustix::io::read(&self.input, buffer)?)
    }
}

fn show(stream: &mut UnixStream) -> Res<i32> {
    let mut output = io::stdout();
    loop {
        match receive(stream)? {
            Some((DATA, data)) => {
                output.write_all(&data)?;
                output.flush()?;
            }
            Some((EXIT, data)) => return Ok(data.first().copied().unwrap_or(1).into()),
            Some((FAILED, data)) => {
                return Err(clean(&String::from_utf8_lossy(&data), 300).into());
            }
            Some(_) => return Err("Unexpected reply from the workspace.".into()),
            None => return Err("Disconnected from the workspace.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_their_limits() {
        let mut wire = Vec::new();
        send(&mut wire, DATA, b"text").unwrap();
        send(&mut wire, CLOSE, b"").unwrap();
        let mut input = &wire[..];
        assert_eq!(receive(&mut input).unwrap(), Some((DATA, b"text".to_vec())));
        assert_eq!(receive(&mut input).unwrap(), Some((CLOSE, vec![])));
        assert_eq!(receive(&mut input).unwrap(), None);
        assert!(receive(&mut &wire[..7]).is_err());
        let large = [&[DATA][..], &(LIMIT as u32 + 1).to_le_bytes()].concat();
        assert!(receive(&mut &large[..]).is_err());
        assert!(receive(&mut &[DATA, 255, 255, 255, 255][..]).is_err());
    }
}
