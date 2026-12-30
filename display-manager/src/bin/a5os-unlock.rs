//! Single-use, unprivileged PAM client for the GNOME Shell lock screen.
use nix::unistd::{Uid, User};
use pam_client2::{Context, ConversationHandler, ErrorCode, Flag};
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use std::ffi::{CStr, CString};
use std::io::Read;
use std::os::fd::AsFd;
use std::process::ExitCode;
use zeroize::Zeroizing;

// Linux-PAM's PAM_MAX_RESP_SIZE. Never accept a truncated password.
const LIMIT: usize = 512;

struct Password {
    bytes: Zeroizing<Vec<u8>>,
    answered: bool,
    invalid: bool,
}

impl Password {
    fn read(input: impl Read) -> Option<Self> {
        let mut bytes = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
        input
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.is_empty() || bytes.len() > LIMIT || bytes.contains(&0) {
            return None;
        }
        Some(Self {
            bytes,
            answered: false,
            invalid: false,
        })
    }
}

impl ConversationHandler for Password {
    fn prompt_echo_on(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        self.invalid = true;
        Err(ErrorCode::CONV_ERR)
    }

    fn prompt_echo_off(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        if self.answered {
            self.invalid = true;
            return Err(ErrorCode::CONV_ERR);
        }
        self.answered = true;
        CString::new(self.bytes.as_slice()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn text_info(&mut self, _: &CStr) {}
    fn error_msg(&mut self, _: &CStr) {}
}

// Runs only after the right password. One that has become too old while the
// session was open still belongs to the person who left their work here. Sign-in
// asks for a new one. An expired account stays out.
fn may_unlock(account: Result<(), ErrorCode>) -> bool {
    matches!(account, Ok(()) | Err(ErrorCode::NEW_AUTHTOK_REQD))
}

fn verify() -> Option<()> {
    set_dumpable_behavior(DumpableBehavior::NotDumpable).ok()?;
    let uid = Uid::current();
    if uid.is_root() || uid != Uid::effective() || std::env::args_os().len() != 1 {
        return None;
    }
    // Never use $USER, a supplied name, or a name selected in the greeter.
    let user = User::from_uid(uid).ok()??;
    // Read the private pipe directly, avoiding the process-wide stdin buffer.
    let stdin = std::io::stdin();
    let pipe = std::fs::File::from(stdin.as_fd().try_clone_to_owned().ok()?);
    if !std::os::unix::fs::FileTypeExt::is_fifo(&pipe.metadata().ok()?.file_type()) {
        return None;
    }
    let password = Password::read(pipe)?;
    let mut pam = Context::new("a5os-unlock", Some(&user.name), password).ok()?;
    let flags = Flag::DISALLOW_NULL_AUTHTOK | Flag::SILENT;
    pam.authenticate(flags).ok()?;
    if !pam.conversation().answered || pam.user().ok()? != user.name {
        return None;
    }
    let account = pam.acct_mgmt(flags).map_err(|error| error.code());
    if !may_unlock(account) {
        return None;
    }
    (!pam.conversation().invalid && pam.user().ok()? == user.name).then_some(())
}

fn main() -> ExitCode {
    if verify().is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_empty_embedded_nul_and_overlong_responses() {
        for input in [&b""[..], b"bad\0input", &[b'x'; LIMIT + 1]] {
            assert!(Password::read(input).is_none());
        }
    }

    #[test]
    fn an_old_password_unlocks_but_an_expired_account_does_not() {
        assert!(may_unlock(Ok(())));
        assert!(may_unlock(Err(ErrorCode::NEW_AUTHTOK_REQD)));
        for code in [
            ErrorCode::ACCT_EXPIRED,
            ErrorCode::AUTHTOK_EXPIRED,
            ErrorCode::AUTH_ERR,
            ErrorCode::PERM_DENIED,
            ErrorCode::USER_UNKNOWN,
            ErrorCode::ABORT,
        ] {
            assert!(!may_unlock(Err(code)), "{code:?}");
        }
    }

    #[test]
    fn only_one_secret_challenge_is_supported() {
        let mut password = Password::read(&b"fixture"[..]).unwrap();
        assert_eq!(
            password.prompt_echo_off(c"").unwrap().as_bytes(),
            b"fixture"
        );
        assert!(password.prompt_echo_off(c"").is_err());
        assert!(password.invalid);
        let mut password = Password::read(&b"fixture"[..]).unwrap();
        assert!(password.prompt_echo_on(c"").is_err());
        assert!(password.invalid);
    }
}
