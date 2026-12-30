//! `/run/a5os/host`, the only requests a workspace can make of its supervisor.
//!
//! One line of at most 1 KiB, answered by `ok` or `error REASON`.
//! `state WORD[ MESSAGE]` reports to the top bar. WORD is `working`, `waiting`, `done`
//! or `clear`. After `browser`, the connection carries a DevTools pipe.
use crate::{Res, clean};
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;
use std::time::{Duration, SystemTime};

const LINE: usize = 1024;

pub fn listen(
    listener: UnixListener,
    report: impl Fn(&str) + Send + 'static,
    browser: impl Fn(UnixStream) + Send + 'static,
) {
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let answer = match serve(&mut stream) {
                Ok(Answer::Browser) => {
                    browser(stream);
                    continue;
                }
                Ok(Answer::Status(status)) => {
                    report(&status);
                    "ok\n".into()
                }
                Err(error) => format!("error {error}\n"),
            };
            let _ = stream.write_all(answer.as_bytes());
            // One at a time and not too fast, because each report reaches the top bar.
            thread::sleep(Duration::from_millis(100));
        }
    });
}

enum Answer {
    Status(String),
    Browser,
}

fn serve(stream: &mut UnixStream) -> Res<Answer> {
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    let line = read_line(stream)?;
    if line == "browser" {
        return Ok(Answer::Browser);
    }
    let request = line.strip_prefix("state ").ok_or("Unknown request")?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    Ok(Answer::Status(status(request, now.as_secs())?))
}

/// One byte at a time, because a later operation owns what follows the line.
pub fn read_line(stream: &mut impl Read) -> Res<String> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        match stream.read(&mut byte)? {
            0 => break,
            _ if byte[0] == b'\n' => break,
            _ => line.push(byte[0]),
        }
        if line.len() > LINE {
            return Err(io::Error::other("Request too long").into());
        }
    }
    Ok(String::from_utf8(line).map_err(|_| "Expected UTF-8")?)
}

/// systemd's status text for a report. A message can only ever be part of that text.
fn status(request: &str, now: u64) -> Res<String> {
    let (word, message) = request.split_once(' ').unwrap_or((request, ""));
    match word {
        "clear" if message.is_empty() => Ok(String::new()),
        "working" | "waiting" | "done" => Ok(format!("{word} {now} {}", clean(message, 120))
            .trim_end()
            .to_owned()),
        _ => Err("Use working, waiting, done or clear".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_words_and_one_clean_line_get_out() {
        assert_eq!(
            status("waiting Which one?", 5).unwrap(),
            "waiting 5 Which one?"
        );
        assert_eq!(status("done", 5).unwrap(), "done 5");
        assert_eq!(status("clear", 5).unwrap(), "");
        let status = status(&format!("working a\rSTOPPING=1\t{}", "x".repeat(500)), 5).unwrap();
        assert!(!status.contains(char::is_control) && status.len() < 140);
        for request in ["", "ready", "clear now", "Working", "stopping 1"] {
            assert!(super::status(request, 5).is_err(), "{request}");
        }
        assert!(read_line(&mut &vec![b'x'; 2000][..]).is_err());
        assert!(read_line(&mut &[0xff, b'\n'][..]).is_err());
    }
}
