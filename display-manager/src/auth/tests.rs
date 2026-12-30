use super::*;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::io::{Read, Write};

fn script(responses: &[Value], handle: impl Fn(Event) + Send + 'static) -> (Outcome, Vec<Value>) {
    let (mut client, mut peer) = UnixStream::pair().unwrap();
    for message in responses {
        let data = serde_json::to_vec(message).unwrap();
        peer.write_all(&(data.len() as u32).to_ne_bytes()).unwrap();
        peer.write_all(&data).unwrap();
    }
    peer.shutdown(std::net::Shutdown::Write).unwrap();
    let (tx, mut rx) = futures_channel::mpsc::unbounded();
    let ui = std::thread::spawn(move || {
        gtk::glib::MainContext::new().block_on(async {
            while let Some(event) = rx.next().await {
                handle(event);
            }
        });
    });
    let outcome = login(&mut client, "mira", &tx).unwrap();
    drop(tx);
    ui.join().unwrap();
    drop(client);
    let mut requests = Vec::new();
    let mut len = [0; 4];
    while peer.read_exact(&mut len).is_ok() {
        let mut data = vec![0; u32::from_ne_bytes(len) as usize];
        peer.read_exact(&mut data).unwrap();
        requests.push(serde_json::from_slice(&data).unwrap());
    }
    assert_eq!(requests.len(), responses.len());
    assert_eq!(
        requests[0],
        json!({"type":"create_session","username":"mira"})
    );
    (outcome, requests)
}

fn prompt(kind: &str) -> Value {
    json!({"type":"auth_message","auth_message_type":kind,"auth_message":"Test prompt"})
}

fn success() -> Value {
    json!({"type":"success"})
}

#[test]
fn multi_step_pam_then_only_the_a5os_session() {
    let (outcome, requests) = script(
        &[
            prompt("info"),
            prompt("error"),
            prompt("visible"),
            prompt("secret"),
            success(),
            success(),
        ],
        |event| match event {
            Event::Notice(message) => assert_eq!(message, "Test prompt"),
            Event::Ask(Prompt::Visible(_), tx) => tx.send(Answer::new("text".into())).unwrap(),
            Event::Ask(Prompt::Secret(_), tx) => tx.send(Answer::new("test\"\\\n".into())).unwrap(),
            _ => panic!("unexpected event"),
        },
    );
    assert_eq!(outcome, Outcome::Started);
    for (request, value) in
        requests[1..5]
            .iter()
            .zip([None, None, Some("text"), Some("test\"\\\n")])
    {
        assert_eq!(
            request,
            &json!({"type":"post_auth_message_response", "response":value})
        );
    }
    assert_eq!(requests[5]["type"], "start_session");
    assert_eq!(
        requests[5]["cmd"],
        json!(["/usr/lib/a5os-greeter/launch", "desktop"])
    );
    let mut env = requests[5]["env"].as_array().unwrap().clone();
    let slept = env.pop().unwrap();
    let slept = slept
        .as_str()
        .unwrap()
        .strip_prefix("A5OS_SLEEPS=")
        .unwrap();
    assert!(!sleeps::since(slept));
    assert_eq!(
        json!(env),
        json!([
            "XDG_SESSION_TYPE=wayland",
            "XDG_CURRENT_DESKTOP=A5OS:GNOME",
            "XDG_SESSION_DESKTOP=a5os",
            "DESKTOP_SESSION=a5os",
            "GNOME_SHELL_SESSION_MODE=a5os",
        ])
    );
}

#[test]
fn switch_cancels_the_conversation() {
    let (outcome, requests) = script(&[prompt("secret"), success()], |_| {});
    assert_eq!(outcome, Outcome::Cancelled);
    assert_eq!(requests[1], json!({"type":"cancel_session"}));
}

#[test]
fn no_unattended_login_on_immediate_success() {
    let (outcome, requests) = script(&[success(), success()], |event| {
        assert!(matches!(event, Event::Ask(Prompt::Confirm, _)));
    });
    assert_eq!(outcome, Outcome::Cancelled);
    assert_eq!(requests[1]["type"], "cancel_session");
}

#[test]
fn rejection_never_starts_a_session() {
    let failure = json!({"type":"error","error_type":"auth_error","description":"ignored"});
    let (outcome, requests) = script(&[prompt("secret"), failure, success()], |event| {
        let Event::Ask(_, tx) = event else { panic!() };
        tx.send(Answer::default()).unwrap();
    });
    assert_eq!(outcome, Outcome::Rejected);
    assert_eq!(requests[2]["type"], "cancel_session");
}

#[test]
fn no_automatic_retry_loop_or_false_handoff() {
    let failure = json!({"type":"error","error_type":"auth_error"});
    let (outcome, _) = script(&[failure.clone(), success()], |_| panic!());
    assert_eq!(outcome, Outcome::Unavailable);
    let (outcome, requests) = script(&[success(), failure, success()], |event| {
        let Event::Ask(Prompt::Confirm, tx) = event else {
            panic!()
        };
        tx.send(Answer::default()).unwrap();
    });
    assert_eq!(outcome, Outcome::Unavailable);
    assert_eq!(requests[2]["type"], "cancel_session");
}

#[test]
fn invalid_or_truncated_frames_fail_closed() {
    for (size, bytes) in [(0, ""), (65537, ""), (50, "{}"), (2, "{}")] {
        let (mut client, mut peer) = UnixStream::pair().unwrap();
        peer.write_all(&u32::to_ne_bytes(size)).unwrap();
        peer.write_all(bytes.as_bytes()).unwrap();
        peer.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(ipc::exchange(&mut client, Request::CancelSession).is_err());
    }
}
