// Local hints only. PAM always decides whether an account may sign in.
use std::{fs, io};

pub struct Accounts {
    pub names: Vec<String>,
    greeter_uid: Option<u32>,
}

impl Accounts {
    pub fn local() -> io::Result<Self> {
        let accounts = Self::parse(
            &fs::read_to_string("/etc/passwd")?,
            &fs::read_to_string("/etc/login.defs")?,
        );
        let uid = rustix::process::geteuid();
        if uid.is_root() || Some(uid.as_raw()) != accounts.greeter_uid {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(accounts)
    }

    fn parse(passwd: &str, defs: &str) -> Self {
        let setting = |key: &str, default| {
            defs.lines()
                .find_map(|line| {
                    let mut fields = line.split_whitespace();
                    (fields.next()? == key).then(|| fields.next()?.parse::<u32>().ok())?
                })
                .unwrap_or(default)
        };
        let range = setting("UID_MIN", 1000)..=setting("UID_MAX", 60000);
        let mut greeter_uid = None;
        let mut names = Vec::new();
        for row in passwd.lines() {
            let mut fields = row.split(':');
            let [Some(name), _, Some(uid), _, _, _, Some(shell), None] =
                std::array::from_fn(|_| fields.next())
            else {
                continue;
            };
            let Ok(uid) = uid.parse::<u32>() else {
                continue;
            };
            if name == "_greetd" {
                greeter_uid = Some(uid);
            } else if uid != 0
                && range.contains(&uid)
                && !name.is_empty()
                && !name.chars().any(char::is_control)
                && !matches!(shell.rsplit('/').next(), Some("nologin" | "false"))
            {
                names.push(name.to_string());
            }
        }
        Self { names, greeter_uid }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const USERS: &str = "root:x:0:0::/root:/bin/bash
_greetd:x:123:123::/var/lib/greetd:/usr/sbin/nologin
daemon:x:999:999::/:/bin/sh
nobody:x:65534:65534::/:/bin/sh
service:x:1001:1001::/:/bin/false
bot:x:1002:1002::/:/bin/nologin
bad:x:invalid
mira:x:1000:1000::/home/mira:/bin/bash";

    #[test]
    fn only_interactive_local_users() {
        let accounts = Accounts::parse(USERS, "");
        assert_eq!(accounts.names, ["mira"]);
        assert_eq!(accounts.greeter_uid, Some(123));
        assert!(Accounts::parse(USERS, "UID_MIN 2000").names.is_empty());
        let multiple = format!("{USERS}\nleo:x:2000:100::/home/leo:/bin/sh");
        assert_eq!(
            Accounts::parse(&multiple, "UID_MAX 2000").names,
            ["mira", "leo"]
        );
    }
}
