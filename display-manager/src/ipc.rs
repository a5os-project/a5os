// greetd-ipc(7). Only the worker thread touches the socket.
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;
use zeroize::Zeroizing;

pub type Answer = Zeroizing<String>;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request<'a> {
    CreateSession {
        username: &'a str,
    },
    PostAuthMessageResponse {
        response: Option<Answer>,
    },
    CancelSession,
    StartSession {
        cmd: &'static [&'static str],
        env: &'static [&'static str],
    },
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Secret,
    Visible,
    Info,
    Error,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Success,
    Error {
        error_type: String,
    },
    AuthMessage {
        auth_message_type: Kind,
        auth_message: String,
    },
}

pub fn connect() -> io::Result<UnixStream> {
    let path = std::env::var_os("GREETD_SOCK").ok_or(io::ErrorKind::NotFound)?;
    let socket = UnixStream::connect(path)?;
    if !rustix::net::sockopt::socket_peercred(&socket)?
        .uid
        .is_root()
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    socket.set_read_timeout(Some(Duration::from_secs(90)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(socket)
}

pub fn exchange(socket: &mut UnixStream, request: Request<'_>) -> io::Result<Response> {
    // Preallocate for worst-case JSON escaping so no old allocation retains a reply.
    let capacity = match &request {
        Request::PostAuthMessageResponse {
            response: Some(text),
        } => 128 + text.len() * 6,
        _ => 512,
    };
    let mut frame = Zeroizing::new(Vec::with_capacity(capacity + 4));
    frame.extend_from_slice(&[0; 4]);
    serde_json::to_writer(&mut *frame, &request)?;
    drop(request);
    let len = u32::try_from(frame.len() - 4).map_err(|_| io::ErrorKind::InvalidInput)?;
    frame[..4].copy_from_slice(&len.to_ne_bytes());
    socket.write_all(&frame)?;
    drop(frame);

    let mut header = [0; 4];
    socket.read_exact(&mut header)?;
    let len = u32::from_ne_bytes(header) as usize;
    if !(1..=65536).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; len];
    socket.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}
