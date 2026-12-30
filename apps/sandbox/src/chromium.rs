//! Runs inside in place of Chromium's program. It asks the supervisor for a browser and
//! either hands its pipe to Playwright or takes one screenshot.
use crate::Res;
use crate::bwrap::SHARED;
use crate::host::read_line;
use crate::relay;
use base64::prelude::{BASE64_STANDARD, Engine};
use rustix::net::{Shutdown, shutdown};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;
use std::time::Duration;

fn open() -> Res<UnixStream> {
    let mut stream = UnixStream::connect(format!("{SHARED}/host"))?;
    stream.write_all(b"browser\n")?;
    match read_line(&mut stream)?.as_str() {
        "ok" => Ok(stream),
        problem => Err(problem.trim_start_matches("error ").into()),
    }
}

/// Playwright and others choose options for a browser on their own computer. Here the
/// supervisor has chosen them all, so only the two ways of use matter.
pub fn main(args: &[String]) -> Res<()> {
    let option = |name: &str| args.iter().find_map(|a| a.strip_prefix(name));
    if option("--remote-debugging-pipe").is_some() {
        return pipe();
    }
    let page = args
        .iter()
        .find(|a| a.starts_with("http://") || a.starts_with("https://"));
    match (option("--screenshot="), page) {
        (Some(path), Some(page)) => {
            let picture = screenshot(page)?;
            // Chromium would have made this folder for its profile.
            fs::create_dir_all(Path::new(path).parent().ok_or("Unexpected path")?)?;
            Ok(fs::write(path, picture)?)
        }
        _ => Err(
            "The browser runs without a window here. Use agent-browser or agent-playwright.".into(),
        ),
    }
}

fn pipe() -> Res<()> {
    let stream = open()?;
    // SAFETY: a program started with this option gets its pipe on 3 and 4.
    let (input, output) = unsafe { (OwnedFd::from_raw_fd(3), OwnedFd::from_raw_fd(4)) };
    let mut sender = File::from(OwnedFd::from(stream.try_clone()?));
    thread::spawn(move || {
        let _ = relay::pass(&mut File::from(input), &mut sender);
        let _ = shutdown(&sender, Shutdown::Write);
    });
    relay::pass(
        &mut File::from(OwnedFd::from(stream)),
        &mut File::from(output),
    )?;
    Ok(())
}

struct Page {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    session: Option<String>,
    number: u64,
}

impl Page {
    fn message(&mut self) -> Res<Value> {
        let mut data = Vec::new();
        self.reader.read_until(0, &mut data)?;
        if data.pop() != Some(0) {
            return Err("The browser stopped.".into());
        }
        Ok(serde_json::from_slice(&data)?)
    }

    /// Sends a command and returns its result. Reports whether the page loaded meanwhile.
    fn call(&mut self, method: &str, params: Value, loaded: &mut bool) -> Res<Value> {
        self.number += 1;
        let mut command = json!({"id": self.number, "method": method, "params": params});
        if let Some(session) = &self.session {
            command["sessionId"] = json!(session);
        }
        let mut data = serde_json::to_vec(&command)?;
        data.push(0);
        self.stream.write_all(&data)?;
        loop {
            let mut message = self.message()?;
            *loaded |= message["method"] == "Page.loadEventFired";
            if message["id"] == self.number {
                if let Some(error) = message.get("error") {
                    return Err(format!("{method}: {}", error["message"]).into());
                }
                return Ok(message["result"].take());
            }
        }
    }
}

fn screenshot(page: &str) -> Res<Vec<u8>> {
    let stream = open()?;
    stream.set_read_timeout(Some(Duration::from_secs(45)))?;
    let mut browser = Page {
        reader: BufReader::new(stream.try_clone()?),
        stream,
        session: None,
        number: 0,
    };
    let mut loaded = false;
    let created = browser.call(
        "Target.createTarget",
        json!({"url": "about:blank"}),
        &mut loaded,
    )?;
    let target = json!({"targetId": created["targetId"], "flatten": true});
    let attached = browser.call("Target.attachToTarget", target, &mut loaded)?;
    browser.session = attached["sessionId"].as_str().map(Into::into);
    browser.call("Page.enable", json!({}), &mut loaded)?;
    loaded = false;
    let result = browser.call("Page.navigate", json!({"url": page}), &mut loaded)?;
    if let Some(error) = result["errorText"].as_str().filter(|e| !e.is_empty()) {
        return Err(format!("{page}: {error}").into());
    }
    while !loaded {
        loaded = browser.message()?["method"] == "Page.loadEventFired";
    }
    let picture = browser.call(
        "Page.captureScreenshot",
        json!({"format": "png"}),
        &mut loaded,
    )?;
    Ok(BASE64_STANDARD.decode(picture["data"].as_str().ok_or("No picture")?)?)
}
