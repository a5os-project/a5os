//! Calls to `agents@a5os` in GNOME Shell. A lock screen, a disabled extension
//! or any error means no.
use crate::caller::Identity;
use a5os_actions::{Client, Code, Error, Result};
use gio::{glib, prelude::*};

const SHELL: &str = "org.gnome.Shell";
const DESKTOP: (&str, &str) = ("/org/a5os/Agents/Desktop", "org.a5os.Agents.Desktop");
const PROMPT: (&str, &str) = ("/org/a5os/Agents/Prompt", "org.a5os.Agents.Prompt");
/// Longer than the dialog's own limits, so that Shell always answers first.
const PERSON_MS: i32 = 300_000;
/// The dialog refuses more. A shortened argument is not the exact argument.
const MAX_DETAILS: usize = 8;
const MAX_DETAIL: usize = 500;

pub type Window = (String, String, String, String, u32, bool, bool);

#[derive(Clone)]
pub struct Bridge(pub gio::DBusConnection);

pub enum Answer {
    Allowed,
    /// No, and the client loses everything it had.
    Blocked,
}

pub struct Question {
    pub title: String,
    pub details: Vec<(String, String)>,
    /// Whether the answer is remembered.
    pub grant: bool,
}

impl Bridge {
    pub async fn call<T: glib::variant::FromVariant>(
        &self,
        method: &str,
        args: Option<glib::Variant>,
        timeout: i32,
    ) -> Result<T> {
        let (path, interface) = DESKTOP;
        self.0
            .call_future(
                Some(SHELL),
                path,
                interface,
                method,
                args.as_ref(),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                timeout,
            )
            .await
            .ok()
            .and_then(|reply| reply.try_child_get::<T>(0).ok().flatten())
            .ok_or_else(off)
    }

    /// True only in an unlocked session with the extension on.
    pub async fn ready(&self) -> Result<()> {
        if self.call("Ready", None, 2000).await? {
            Ok(())
        } else {
            Err(off())
        }
    }

    /// Only `Allowed` is a yes. Dropping the future takes the dialog away.
    pub async fn confirm(&self, identity: &Identity, question: Question) -> Result<Answer> {
        if question.details.len() > MAX_DETAILS
            || question
                .details
                .iter()
                .any(|(_, value)| value.chars().count() > MAX_DETAIL)
        {
            return Err(Error::invalid("The request is too long to show in full."));
        }
        let (client, workspace) = match &identity.client {
            Client::Label(name) => (name.as_str(), ""),
            Client::Workspace(name) => ("", name.as_str()),
        };
        let kind = if question.grant { "grant" } else { "once" };
        let mut pending = Pending {
            bus: self.0.clone(),
            id: Some(glib::uuid_string_random().into()),
        };
        let args = (
            pending.id.as_deref().unwrap(),
            kind,
            client,
            workspace,
            question.title,
            question.details,
        )
            .to_variant();
        let (path, interface) = PROMPT;
        let reply = self
            .0
            .call_future(
                Some(SHELL),
                path,
                interface,
                "Confirm",
                Some(&args),
                Some(glib::VariantTy::new("(s)").unwrap()),
                gio::DBusCallFlags::NO_AUTO_START,
                PERSON_MS,
            )
            .await;
        let Ok(reply) = reply else {
            return Err(Error::new(
                Code::NoApproval,
                "The desktop could not ask the person.",
            ));
        };
        pending.id = None;
        let (answer,) = reply.get::<(String,)>().unwrap_or_default();
        Err(match answer.as_str() {
            "allowed" => return Ok(Answer::Allowed),
            "blocked" => return Ok(Answer::Blocked),
            "denied" => refusal(),
            "busy" => Error::new(Code::Busy, "Another request is waiting for the person."),
            "locked" | "closed" => off(),
            _ => Error::new(Code::NoApproval, "The person did not answer in time."),
        })
    }
}

/// What a client hears after any no from the person.
pub fn refusal() -> Error {
    Error::new(Code::Denied, "The person did not allow this.")
}

fn off() -> Error {
    Error::new(
        Code::Unavailable,
        "Desktop actions are unavailable while the screen is locked or the agents extension is off.",
    )
}

/// Withdraws the dialog unless Shell already answered.
struct Pending {
    bus: gio::DBusConnection,
    id: Option<String>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            let (path, interface) = PROMPT;
            self.bus.call(
                Some(SHELL),
                path,
                interface,
                "Withdraw",
                Some(&(id,).to_variant()),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                2000,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
}
