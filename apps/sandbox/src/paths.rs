//! Which folders a person may share, and mount points in folders the agent wrote.
use crate::Res;
use rustix::fs::{AtFlags, Mode, OFlags, ResolveFlags, mkdirat, openat2, unlinkat};
use rustix::io::Errno;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileTypeExt;
use std::path::{Component, Path, PathBuf};

/// These hold system state, sockets or other people's files.
const SYSTEM: &[&str] = &[
    "/boot", "/dev", "/etc", "/proc", "/root", "/run", "/snap", "/sys", "/tmp", "/usr", "/var",
];
/// Checking a larger folder for sockets would delay every start.
const MAX_ENTRIES: usize = 500_000;

#[derive(Clone, Copy, PartialEq)]
pub enum Access {
    Read,
    Write,
}

pub fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// The real path of a folder that is safe to share, or the reason it is not.
pub fn check_grant(home: &Path, path: &Path, access: Access) -> Res<PathBuf> {
    let shown = path.display().to_string();
    let real = fs::canonicalize(path).map_err(|e| format!("{shown}: {e}"))?;
    let refuse = |why: &str| Err(format!("Cannot share {shown}. {why}").into());
    if !real.is_dir() {
        return refuse("It is not a folder. Use agent-sandbox put for one file.");
    }
    if home.starts_with(&real) {
        return refuse("It contains your home folder.");
    }
    if let Ok(inside) = real.strip_prefix(home) {
        // Settings, sign-ins, keys and browser profiles live in hidden folders.
        let first = inside.components().next().map(Component::as_os_str);
        let first = first.unwrap_or_default().to_string_lossy();
        if first.starts_with('.') || first == "snap" || first == "Agents" {
            return refuse("It can hold settings, sign-ins or other workspaces.");
        }
    } else if real.parent().is_none() || SYSTEM.iter().any(|s| overlap(&real, Path::new(s))) {
        return refuse("It belongs to the system.");
    } else if real == Path::new("/home") {
        return refuse("It holds everyone's home folders.");
    }
    if access == Access::Write && real.ancestors().any(|p| p.join(".git").exists()) {
        return refuse("It is in a Git repository. Start the workspace there instead.");
    }
    let mut left = MAX_ENTRIES;
    if let Some(why) = scan(&real, access, &mut left)? {
        return refuse(&why);
    }
    Ok(real)
}

/// A read-only mount still allows connecting to a socket, so none may be inside.
fn scan(dir: &Path, access: Access, left: &mut usize) -> Res<Option<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // The agent has the same permissions, so it cannot look inside either.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        *left -= 1;
        if *left == 0 {
            return Ok(Some(
                "It has too many files to check. Share a smaller folder.".into(),
            ));
        }
        let (kind, path) = (entry.file_type()?, entry.path());
        let name = entry.file_name();
        if kind.is_socket() || kind.is_fifo() {
            return Ok(Some(format!(
                "{} connects to a running program.",
                path.display()
            )));
        }
        if matches!(
            name.to_str(),
            Some(".ssh" | ".gnupg" | ".aws" | ".password-store")
        ) {
            return Ok(Some(format!("{} can hold keys.", path.display())));
        }
        if access == Access::Write && name == ".git" {
            return Ok(Some(format!("{} is a Git repository.", dir.display())));
        }
        if kind.is_dir()
            && let Some(why) = scan(&path, access, left)?
        {
            return Ok(Some(why));
        }
    }
    Ok(None)
}

/// Opens an already resolved path. A link that appeared since then is an error.
pub fn open_exact(path: &Path) -> Res<OwnedFd> {
    openat2(
        rustix::fs::CWD,
        path,
        OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    )
    .map_err(|e| format!("{}: {e}", path.display()).into())
}

fn planted(root: &Path, inside: &Path, error: Errno) -> Box<dyn std::error::Error + Send + Sync> {
    let at = root.join(inside);
    format!(
        "{}: {error}. The workspace put something in the way.",
        at.display()
    )
    .into()
}

/// Opens something below `dir`, which the agent can write, without following any link.
fn below(dir: impl AsFd, name: &Path, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    let created = flags.contains(OFlags::CREATE);
    openat2(
        dir.as_fd(),
        name,
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(if created { 0o600 } else { 0 }),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    )
}

/// Opens a folder below `root` and creates what is missing.
fn folder(root: &Path, inside: &Path) -> Res<OwnedFd> {
    let mut dir = open_exact(root)?;
    for part in inside.components() {
        let Component::Normal(name) = part else {
            return Err("Unexpected path in the workspace.".into());
        };
        match mkdirat(&dir, name, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(planted(root, inside, e)),
        }
        let flags = OFlags::PATH | OFlags::DIRECTORY;
        dir = below(&dir, name.as_ref(), flags).map_err(|e| planted(root, inside, e))?;
    }
    Ok(dir)
}

fn split(inside: &Path) -> Res<(&Path, &Path)> {
    match (inside.parent(), inside.file_name()) {
        (Some(parent), Some(name)) => Ok((parent, name.as_ref())),
        _ => Err("Unexpected path in the workspace.".into()),
    }
}

/// Creates a mount point below `root`, which the agent can write. A link planted there
/// before a restart must not make the host create anything elsewhere.
pub fn mount_point(root: &Path, inside: &Path, file: bool) -> Res<()> {
    if !file {
        return folder(root, inside).map(drop);
    }
    let (parent, name) = split(inside)?;
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::NONBLOCK;
    let made = below(folder(root, parent)?, name, flags).map_err(|e| planted(root, inside, e))?;
    if !fs::File::from(made).metadata()?.is_file() {
        return Err(planted(root, inside, Errno::INVAL));
    }
    Ok(())
}

/// Writes a new private file below `root`. It takes the place of a file or link there.
pub fn place_file(root: &Path, inside: &Path, data: &[u8]) -> Res<()> {
    let (parent, name) = split(inside)?;
    let dir = folder(root, parent)?;
    match unlinkat(&dir, name, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => {}
        Err(e) => return Err(planted(root, inside, e)),
    }
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
    let file = below(&dir, name, flags).map_err(|e| planted(root, inside, e))?;
    Ok(fs::File::from(file).write_all(data)?)
}

/// Whether a file below `root` still has exactly this content.
pub fn unchanged(root: &Path, inside: &Path, data: &[u8]) -> bool {
    let read = || -> Res<bool> {
        let flags = OFlags::RDONLY | OFlags::NONBLOCK;
        let file = fs::File::from(below(open_exact(root)?, inside, flags)?);
        let mut found = Vec::new();
        if file.metadata()?.is_file() {
            file.take(data.len() as u64 + 1).read_to_end(&mut found)?;
        }
        Ok(found == data)
    };
    read().unwrap_or(false)
}

/// Removes a file or link below `root`.
pub fn remove_file(root: &Path, inside: &Path) -> Res<()> {
    let (parent, name) = split(inside)?;
    let mut dir = open_exact(root)?;
    if !parent.as_os_str().is_empty() {
        dir = below(&dir, parent, OFlags::PATH | OFlags::DIRECTORY)?;
    }
    Ok(unlinkat(dir, name, AtFlags::empty())?)
}

/// Files in `/etc` that only one of the person's groups may read. Those groups stay
/// active inside, so each of these is covered.
pub fn group_only(dir: &Path, found: &mut Vec<(PathBuf, bool)>) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(data) = entry.metadata() else {
            continue;
        };
        let (path, mode) = (entry.path(), data.permissions().mode());
        if data.is_dir() {
            if mode & 0o005 != 0o005 {
                if fs::read_dir(&path).is_ok() {
                    found.push((path, true));
                }
            } else {
                group_only(&path, found);
            }
        } else if data.is_file() && mode & 0o004 == 0 && fs::File::open(&path).is_ok() {
            found.push((path, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("a5os-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        fs::canonicalize(path).unwrap()
    }

    #[test]
    fn grants_refuse_secrets_sockets_and_links_to_them() {
        let top = scratch("grants");
        let home = top.join("home");
        for dir in [
            ".ssh",
            ".config/app",
            "docs/sub",
            "repo/.git",
            "repo/src",
            "Agents/x",
            "snap/b",
        ] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        let check = |path: &str, access| check_grant(&home, &home.join(path), access);
        assert_eq!(check("docs", Access::Read).unwrap(), home.join("docs"));
        assert!(check("docs", Access::Write).is_ok());
        assert!(check("repo", Access::Read).is_ok());
        for path in [
            "",
            "..",
            ".ssh",
            ".config/app",
            "Agents",
            "Agents/x",
            "snap/b",
            "missing",
        ] {
            assert!(check(path, Access::Read).is_err(), "{path}");
        }
        for path in ["repo", "repo/src"] {
            assert!(check(path, Access::Write).is_err(), "{path}");
        }
        for path in [
            "/",
            "/etc",
            "/run/user",
            "/tmp",
            "/usr/share",
            "/var/log",
            "/home",
        ] {
            assert!(
                check_grant(&home, Path::new(path), Access::Read).is_err(),
                "{path}"
            );
        }
        symlink(home.join(".ssh"), home.join("keys")).unwrap();
        assert!(check("keys", Access::Read).is_err());
        fs::create_dir_all(home.join("backup/.gnupg")).unwrap();
        assert!(check("backup", Access::Read).is_err());
        let _socket = UnixListener::bind(home.join("docs/sub/agent.sock")).unwrap();
        assert!(check("docs", Access::Read).is_err());
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn mount_points_never_leave_the_private_home() {
        let top = scratch("mounts");
        let (home, victim) = (top.join("home"), top.join("victim"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&victim).unwrap();
        mount_point(&home, Path::new("a/b/c"), false).unwrap();
        mount_point(&home, Path::new("a/b/c"), false).unwrap();
        mount_point(&home, Path::new("bin/tool"), true).unwrap();
        mount_point(&home, Path::new("bin/tool"), true).unwrap();
        assert!(home.join("a/b/c").is_dir() && home.join("bin/tool").is_file());
        symlink(&victim, home.join("out")).unwrap();
        symlink("../victim", home.join("a/up")).unwrap();
        symlink(victim.join("new"), home.join("bin/link")).unwrap();
        for (path, file) in [
            ("out/x", false),
            ("a/up/x", false),
            ("out", false),
            ("bin/link", true),
            ("out/f", true),
            ("../victim/x", false),
            ("a/b", true),
        ] {
            assert!(mount_point(&home, Path::new(path), file).is_err(), "{path}");
        }
        assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn placed_files_replace_links_and_never_follow_them() {
        let top = scratch("placed");
        let (home, victim) = (top.join("home"), top.join("victim"));
        fs::create_dir_all(home.join("dir/auth")).unwrap();
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("auth"), "canary").unwrap();
        symlink(victim.join("auth"), home.join("auth")).unwrap();
        symlink(&victim, home.join("out")).unwrap();
        let (auth, out) = (Path::new("auth"), Path::new("out/auth"));
        assert!(!unchanged(&home, auth, b"canary") && !unchanged(&home, out, b"canary"));
        for _ in 0..2 {
            place_file(&home, auth, b"one").unwrap();
        }
        assert!(unchanged(&home, auth, b"one"));
        for other in ["on", "one more", ""] {
            assert!(!unchanged(&home, auth, other.as_bytes()), "{other}");
        }
        for path in ["out/auth", "dir/auth", "../victim/auth", ".."] {
            assert!(place_file(&home, path.as_ref(), b"x").is_err(), "{path}");
        }
        for path in ["out/auth", "../victim/auth"] {
            assert!(remove_file(&home, path.as_ref()).is_err(), "{path}");
        }
        rustix::fs::mknodat(
            rustix::fs::CWD,
            home.join("pipe"),
            rustix::fs::FileType::Fifo,
            Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert!(!unchanged(&home, Path::new("pipe"), b"one"));
        remove_file(&home, auth).unwrap();
        assert!(!home.join("auth").exists());
        assert_eq!(fs::read(victim.join("auth")).unwrap(), b"canary");
        fs::remove_dir_all(top).unwrap();
    }
}
