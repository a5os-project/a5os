use crate::ipc::{self, Answer, Kind, Request, Response};
use crate::sleeps;
use futures_channel::mpsc::UnboundedSender;
use std::{io, os::unix::net::UnixStream, sync::mpsc};

pub enum Prompt {
    Secret(String),
    Visible(String),
    Confirm,
}

pub enum Event {
    Ask(Prompt, mpsc::Sender<Answer>),
    Notice(String),
    Finished(Outcome),
}

#[derive(PartialEq, Eq, Debug)]
pub enum Outcome {
    Cancelled,
    Rejected,
    Unavailable,
    Incompatible,
    Started,
}

// Avoid starting a conversation when a damaged installation would send the
// user straight back to the login screen. The session launcher repeats the
// check after PAM to cover upgrades.
fn compatible() -> bool {
    std::process::Command::new("/usr/lib/a5os-greeter/session")
        .arg("--health")
        .stdin(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

// With several accounts nothing else runs until someone picks a name. Find
// out first, so they never type into a prompt that cannot sign them in.
pub fn precheck(events: UnboundedSender<Event>) {
    std::thread::spawn(move || {
        if !compatible() {
            let _ = events.unbounded_send(Event::Finished(Outcome::Incompatible));
        }
    });
}

pub fn begin(username: String, events: UnboundedSender<Event>) {
    std::thread::spawn(move || {
        if !compatible() {
            let _ = events.unbounded_send(Event::Finished(Outcome::Incompatible));
            return;
        }
        let result = ipc::connect().and_then(|mut socket| login(&mut socket, &username, &events));
        let _ = events.unbounded_send(Event::Finished(result.unwrap_or(Outcome::Unavailable)));
    });
}

fn ask(events: &UnboundedSender<Event>, prompt: Prompt) -> Option<Answer> {
    // Dropping the sender (F2 or closing the window) cancels this prompt.
    let (tx, rx) = mpsc::channel();
    events.unbounded_send(Event::Ask(prompt, tx)).ok()?;
    rx.recv().ok()
}

fn login(
    socket: &mut UnixStream,
    username: &str,
    events: &UnboundedSender<Event>,
) -> io::Result<Outcome> {
    use Request::*;
    use Response::*;
    let mut response = ipc::exchange(socket, CreateSession { username })?;
    let mut answered = false;
    let mut slept = sleeps::now();
    let outcome = loop {
        match response {
            AuthMessage {
                auth_message_type: kind,
                auth_message: message,
            } => {
                let answer = match kind {
                    Kind::Info | Kind::Error => {
                        let _ = events.unbounded_send(Event::Notice(message));
                        None
                    }
                    Kind::Secret | Kind::Visible => {
                        let prompt = if kind == Kind::Secret {
                            Prompt::Secret(message)
                        } else {
                            Prompt::Visible(message)
                        };
                        let Some(value) = ask(events, prompt) else {
                            break Outcome::Cancelled;
                        };
                        answered = true;
                        slept = sleeps::now();
                        Some(value)
                    }
                };
                response = ipc::exchange(socket, PostAuthMessageResponse { response: answer })?;
            }
            Error { error_type } if answered && error_type == "auth_error" => {
                break Outcome::Rejected;
            }
            Error { .. } => break Outcome::Unavailable,
            Success => {
                // A passwordless PAM success must never turn startup into autologin.
                if !answered {
                    if ask(events, Prompt::Confirm).is_none() {
                        break Outcome::Cancelled;
                    }
                    slept = sleeps::now();
                }
                // A sleep since the last answer locks the new session.
                let slept = format!("{}={slept}", sleeps::VARIABLE);
                let session = StartSession {
                    cmd: &["/usr/lib/a5os-greeter/launch", "desktop"],
                    env: &[
                        "XDG_SESSION_TYPE=wayland",
                        "XDG_CURRENT_DESKTOP=A5OS:GNOME",
                        "XDG_SESSION_DESKTOP=a5os",
                        "DESKTOP_SESSION=a5os",
                        "GNOME_SHELL_SESSION_MODE=a5os",
                        &slept,
                    ],
                };
                if matches!(ipc::exchange(socket, session)?, Success) {
                    return Ok(Outcome::Started);
                }
                break Outcome::Unavailable;
            }
        }
    };
    // A failed PAM worker may already be gone. Always consume the cancel reply.
    ipc::exchange(socket, CancelSession)?;
    Ok(outcome)
}

#[cfg(test)]
mod tests;
