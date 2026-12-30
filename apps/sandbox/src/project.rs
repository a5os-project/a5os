//! The copy of a Git project and what comes back from it. Host Git never opens the
//! copy once the agent could have changed it, because its configuration runs commands.
use crate::bwrap::HELPER;
use crate::door::{self, Limits, Request};
use crate::policy::{Policy, Project, Store};
use crate::session::{self, Purpose};
use crate::workspace::{Runtime, home};
use crate::{Res, clean, signals};
use rustix::fs::{Mode, OFlags, openat};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const EXPORT_BYTES: u64 = 1 << 30;
const EXPORT_FILES: usize = 10_000;
const MINUTES: Duration = Duration::from_secs(600);
const SHORT: Limits = Limits {
    bytes: 1 << 16,
    time: Duration::from_secs(60),
};

/// Git on the person's own repository, without its hooks or helpers.
fn git(dir: &Path) -> Command {
    let mut command = signals::command("/usr/bin/git");
    for (name, _) in std::env::vars_os() {
        if name.as_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    command.env("GIT_TERMINAL_PROMPT", "0").arg("-C").arg(dir);
    for setting in [
        "core.hooksPath=/dev/null",
        "core.fsmonitor=false",
        "submodule.recurse=false",
        "fetch.fsckObjects=true",
        "fetch.prune=false",
    ] {
        command.args(["-c", setting]);
    }
    command
}

fn answer(command: &mut Command) -> Res<String> {
    let output = command.output().map_err(|e| format!("git: {e}"))?;
    if !output.status.success() {
        return Err(clean(&String::from_utf8_lossy(&output.stderr), 500).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}

fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The repository around `dir`, or nothing outside one.
pub fn find(dir: &Path, name: &str) -> Res<Option<Project>> {
    let Ok(top) = answer(git(dir).args(["rev-parse", "--show-toplevel"])) else {
        return Ok(None);
    };
    if top.is_empty() {
        return Ok(None);
    }
    let source = fs::canonicalize(top)?;
    if source.starts_with(home()?.join("Agents/sandboxes")) {
        return Err("This is another workspace's copy. Export it first.".into());
    }
    let base = answer(git(&source).args(["rev-parse", "--verify", "HEAD^{commit}"]))
        .map_err(|_| "This repository has no commits yet.")?;
    Ok(Some(Project {
        source,
        base,
        branch: format!("agent/{name}"),
    }))
}

/// Folders with the repository's objects, including those it borrows itself.
pub fn objects(source: &Path) -> Res<Vec<PathBuf>> {
    let arguments = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "objects",
    ];
    let mut found = vec![fs::canonicalize(answer(git(source).args(arguments))?)?];
    let mut next = 0;
    while next < found.len() {
        let dir = found[next].clone();
        next += 1;
        let Ok(list) = File::open(dir.join("info/alternates")) else {
            continue;
        };
        for line in BufReader::new(list).lines() {
            let line = line?;
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let path = fs::canonicalize(dir.join(line))?;
            if !found.contains(&path) {
                found.push(path);
            }
        }
        if found.len() > 16 {
            return Err("This repository borrows objects from too many others.".into());
        }
    }
    Ok(found)
}

/// Fills a new, empty `tree`. Files are checked out later, inside, because the
/// repository's filters could run commands.
pub fn copy(store: &Store, project: &Project) -> Res<()> {
    let (source, tree) = (&project.source, store.tree());
    let mut clone = git(source);
    clone.args([
        "clone",
        "--quiet",
        "--shared",
        "--no-checkout",
        "--template=",
    ]);
    answer(
        clone
            .args(["--origin", "origin", "--"])
            .arg(source)
            .arg(&tree),
    )?;
    answer(git(&tree).args(["remote", "remove", "origin"]))?;
    let branch = format!("refs/heads/{}", project.branch);
    let old = answer(git(&tree).args(["for-each-ref", "--format=%(refname)", "refs/heads"]))?;
    for name in old.lines() {
        answer(git(&tree).args(["update-ref", "-d", name]))?;
    }
    answer(git(&tree).args(["update-ref", &branch, &project.base]))?;
    answer(git(&tree).args(["symbolic-ref", "HEAD", &branch]))?;
    let mut borrowed = Vec::new();
    for path in objects(source)? {
        borrowed.extend(path.as_os_str().as_bytes());
        borrowed.push(b'\n');
    }
    fs::write(tree.join(".git/objects/info/alternates"), borrowed)?;
    for key in ["user.name", "user.email"] {
        if let Ok(value) = answer(git(source).args(["config", "--get", key])) {
            let file = store.home().join(".gitconfig");
            answer(
                git(source)
                    .args(["config", "--file"])
                    .arg(file)
                    .args([key, &value]),
            )?;
        }
    }
    // Keeps the commit from being pruned while the copy borrows it.
    answer(git(source).args(["update-ref", &keep(&store.name), &project.base]))?;
    Ok(())
}

fn keep(name: &str) -> String {
    format!("refs/a5os/sandbox/{name}")
}

/// Runs inside on every start. Only a copy without files needs it.
pub fn checkout(door: &Path) -> Res<()> {
    let script = "[ -e .git/index ] || git reset --quiet --hard";
    let limits = Limits {
        bytes: 1 << 16,
        time: MINUTES,
    };
    door::output(door, &["/bin/sh", "-c", script], limits)
        .map_err(|e| format!("Could not check out the project. {e}"))?;
    Ok(())
}

/// Uses the running workspace, or a short sandbox without grants or network. Either
/// way the agent's files are only opened inside.
fn with_door<T>(store: &Store, act: impl FnOnce(&Path) -> Res<T>) -> Res<T> {
    let policy = store.load()?;
    let runtime = Runtime::path(&store.name)?;
    if runtime.running() {
        return act(&runtime.door());
    }
    let _lock = store.lock()?;
    let runtime = Runtime::create(&store.name)?;
    let result = session::open(store, &policy, &runtime, Purpose::Files)
        .and_then(|session| act(&session.sandbox.door));
    runtime.remove();
    result
}

/// A file without a name, so a canceled export leaves nothing behind.
fn scratch(store: &Store) -> Res<File> {
    let flags = OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC;
    let mode = Mode::from_raw_mode(0o600);
    Ok(openat(rustix::fs::CWD, &store.root, flags, mode)?.into())
}

fn exported(store: &Store) -> Vec<String> {
    let text = fs::read_to_string(store.root.join("exported")).unwrap_or_default();
    text.lines()
        .filter(|l| is_commit(l))
        .map(Into::into)
        .collect()
}

pub fn export(name: &str) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    let policy = store.load()?;
    let project = policy
        .project
        .ok_or("This workspace has no Git project. Use --files DIR.")?;
    let source = &project.source;
    let branch = format!("refs/heads/{}", project.branch);
    let mut bundle = scratch(&store)?;
    let (tip, changes) = with_door(&store, |door| {
        let tip = door::output(door, &["git", "rev-parse", "--verify", &branch], SHORT)?;
        let tip = String::from_utf8(tip)?.trim().to_owned();
        if !is_commit(&tip) {
            return Err("The workspace did not name a commit.".into());
        }
        let range = format!("{}..{branch}", project.base);
        let create = Request::run(["git", "bundle", "create", "--quiet", "-", &range]);
        let limits = Limits {
            bytes: EXPORT_BYTES,
            time: MINUTES,
        };
        if tip != project.base {
            let (code, errors) = door::run(door, &create, io::empty(), &mut bundle, limits)?;
            if code != 0 {
                return Err(format!("Could not export. {errors}").into());
            }
        }
        Ok((tip, uncommitted(door)))
    })?;
    if changes > 0 {
        eprintln!("{changes} uncommitted changes stay in the workspace.");
    }
    if tip == project.base {
        return Err("There are no commits to export.".into());
    }
    if exported(&store).contains(&tip) {
        println!("Nothing new since the last export.");
        return Ok(());
    }
    let mut number = 1;
    let target = loop {
        let target = match number {
            1 => project.branch.clone(),
            _ => format!("{}-{number}", project.branch),
        };
        let full = format!("refs/heads/{target}");
        if answer(git(source).args(["show-ref", "--verify", &full])).is_err() {
            break target;
        }
        number += 1;
    };
    let mut fetch = git(source);
    fetch.args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head"]);
    fetch.args(["--no-recurse-submodules", "--no-auto-maintenance"]);
    fetch.arg(format!("/proc/self/fd/{}", bundle.as_raw_fd()));
    fetch.arg(format!("{branch}:refs/heads/{target}"));
    let files = [bundle.into()];
    crate::sandbox::inherit(&mut fetch, &files);
    answer(&mut fetch).map_err(|e| format!("Git refused the export. {e}"))?;
    let range = format!("{}..refs/heads/{target}", project.base);
    let count = answer(git(source).args(["rev-list", "--count", &range]))?;
    let mut list = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(store.root.join("exported"))?;
    writeln!(list, "{tip}")?;
    let plural = if count == "1" { "commit" } else { "commits" };
    println!(
        "Created branch {target} in {} ({count} {plural}). Review before merging.",
        source.display()
    );
    Ok(())
}

fn uncommitted(door: &Path) -> usize {
    let status = door::output(door, &["git", "status", "--porcelain"], SHORT);
    status.map_or(0, |s| {
        s.split(|b| *b == b'\n').filter(|l| !l.is_empty()).count()
    })
}

/// Copies one file in. The program inside opens the destination, so a link planted
/// there leads nowhere else.
pub fn put(name: &str, path: &Path) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.metadata()?.is_file() {
        return Err("Choose one regular file.".into());
    }
    let base = path.file_name().and_then(|n| n.to_str());
    let base = base
        .filter(|n| clean(n, 255) == *n)
        .ok_or("Unexpected file name.")?;
    let script = r#"mkdir -p "$HOME/inbox" && cat > "$HOME/inbox/$1""#;
    let request = Request::run(["/bin/sh", "-c", script, "put", base]);
    let limits = Limits {
        bytes: 1 << 16,
        time: MINUTES,
    };
    let copy = |door: &Path| door::run(door, &request, file, &mut io::sink(), limits);
    match with_door(&store, copy)? {
        (0, _) => println!("Copied to ~/inbox/{base} in {name}"),
        (_, errors) => return Err(format!("Could not copy the file. {errors}").into()),
    }
    Ok(())
}

/// Runs inside: writes regular files from `~/outbox` as name, size and content.
pub fn pack() -> Res<()> {
    fn walk(dir: &Path, top: &Path, output: &mut dyn Write) -> Res<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let (kind, path) = (entry.file_type()?, entry.path());
            if kind.is_dir() {
                walk(&path, top, output)?;
            } else if kind.is_file() {
                let name = path.strip_prefix(top)?.as_os_str().as_bytes();
                let file = File::open(&path)?;
                let size = file.metadata()?.len();
                output.write_all(&u16::try_from(name.len())?.to_le_bytes())?;
                output.write_all(name)?;
                output.write_all(&size.to_le_bytes())?;
                if io::copy(&mut file.take(size), output)? != size {
                    return Err("A file changed while it was read.".into());
                }
            }
        }
        Ok(())
    }
    let top = home()?.join("outbox");
    if !top.is_dir() {
        return Err("There is no ~/outbox in the workspace.".into());
    }
    let mut output = BufWriter::new(io::stdout().lock());
    walk(&top, &top, &mut output)?;
    Ok(output.flush()?)
}

/// `dir` must be new or empty. Agent-written files then cannot join a folder where
/// their names mean something, such as a home folder.
fn unpack(mut input: impl Read, dir: &Path) -> Res<usize> {
    fs::create_dir_all(dir)?;
    if fs::read_dir(dir)?.next().is_some() {
        return Err("Choose a new or empty folder.".into());
    }
    for count in 0..=EXPORT_FILES {
        let mut length = [0; 2];
        if input.read(&mut length[..1])? == 0 {
            return Ok(count);
        }
        input.read_exact(&mut length[1..])?;
        let mut name = vec![0; u16::from_le_bytes(length).into()];
        input.read_exact(&mut name)?;
        let mut size = [0; 8];
        input.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        let name = String::from_utf8(name)?;
        // Hidden names configure programs that open the folder.
        let plain =
            |c: Component| matches!(c, Component::Normal(n) if !n.as_bytes().starts_with(b"."));
        if name.is_empty()
            || clean(&name, 4096) != name
            || !Path::new(&name).components().all(plain)
        {
            return Err(format!("Refused the file name {}.", clean(&name, 100)).into());
        }
        let path = dir.join(&name);
        fs::create_dir_all(path.parent().ok_or("Unexpected file name.")?)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        if io::copy(&mut (&mut input).take(size), &mut file)? != size {
            return Err("The workspace stopped in the middle of a file.".into());
        }
    }
    Err("There are too many files in ~/outbox.".into())
}

pub fn export_files(name: &str, dir: &Path) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    let mut data = scratch(&store)?;
    let limits = Limits {
        bytes: EXPORT_BYTES,
        time: MINUTES,
    };
    let request = Request::run([HELPER, "pack"]);
    let read = |door: &Path| door::run(door, &request, io::empty(), &mut data, limits);
    let (code, errors) = with_door(&store, read)?;
    if code != 0 {
        return Err(format!("Could not export. {errors}").into());
    }
    data.rewind()?;
    let count = unpack(BufReader::new(data), dir)?;
    println!("Copied {count} files to {}", dir.display());
    Ok(())
}

pub fn remove(name: &str) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    if !store.exists() {
        return Err(format!("No sandboxed workspace named {name}.").into());
    }
    if Runtime::path(name)?.running() {
        return Err(format!("Stop it first with agent-stop {name}.").into());
    }
    let policy = store.load();
    let project = policy
        .as_ref()
        .ok()
        .and_then(|p: &Policy| p.project.clone());
    if let Some(project) = &project {
        match with_door(&store, |door| unexported(door, &store, project)) {
            Ok((commits, changes)) => {
                for line in &commits {
                    println!("Not exported: {line}");
                }
                if changes > 0 {
                    println!("Not committed: {changes} changes");
                }
            }
            Err(error) => println!("Could not check for unexported work. {error}"),
        }
    }
    print!("Delete {name} and everything in it? Type its name to confirm: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().take(100).read_line(&mut line)?;
    if line.trim() != name {
        return Err("Nothing was deleted.".into());
    }
    let _lock = store.lock()?;
    unlock_folders(&store.root)?;
    fs::remove_dir_all(&store.root)?;
    if let Some(project) = project {
        let _ = answer(git(&project.source).args(["update-ref", "-d", &keep(name)]));
    }
    println!("Deleted {name}");
    Ok(())
}

fn unexported(door: &Path, store: &Store, project: &Project) -> Res<(Vec<String>, usize)> {
    let mut list = vec![
        "git",
        "log",
        "--format=%h %s",
        "--max-count=50",
        "--ignore-missing",
    ];
    list.extend([
        "HEAD",
        "--branches",
        "--glob=refs/stash*",
        "--not",
        &project.base,
    ]);
    let done = exported(store);
    list.extend(done.iter().map(String::as_str));
    let text = door::output(door, &list, SHORT)?;
    let text = String::from_utf8_lossy(&text);
    let commits = text.lines().map(|l| clean(l, 100)).collect();
    Ok((commits, uncommitted(door)))
}

/// Tools and overlays leave folders that their owner cannot list. Nothing runs in the
/// workspace while its lock is held, so no link can take a folder's place here.
fn unlock_folders(dir: &Path) -> Res<()> {
    let mut permissions = fs::symlink_metadata(dir)?.permissions();
    if permissions.mode() & 0o700 != 0o700 {
        permissions.set_mode(0o700);
        fs::set_permissions(dir, permissions)?;
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            unlock_folders(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(files: &[(&str, u64, &[u8])]) -> Vec<u8> {
        let mut data = Vec::new();
        for (name, size, content) in files {
            data.extend((name.len() as u16).to_le_bytes());
            data.extend(name.as_bytes());
            data.extend(size.to_le_bytes());
            data.extend(*content);
        }
        data
    }

    #[test]
    fn exported_files_stay_in_their_folder() {
        let top = std::env::temp_dir().join(format!("a5os-unpack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let good = packed(&[
            ("a.txt", 2, b"hi"),
            ("sub/b.sh", 1, b"x"),
            ("empty", 0, b""),
        ]);
        assert_eq!(unpack(&good[..], &top.join("good")).unwrap(), 3);
        assert_eq!(fs::read(top.join("good/sub/b.sh")).unwrap(), b"x");
        let mode = fs::metadata(top.join("good/sub/b.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0);
        assert!(unpack(&good[..], &top.join("good")).is_err());
        for (index, name) in [
            "../x",
            "/etc/x",
            "a/../../x",
            ".bashrc",
            "a/.git/config",
            "",
            "./a",
            "a\nb",
            "a\u{202e}b",
        ]
        .iter()
        .enumerate()
        {
            let dir = top.join(format!("bad{index}"));
            assert!(
                unpack(&packed(&[(name, 1, b"x")])[..], &dir).is_err(),
                "{name:?}"
            );
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{name:?}");
        }
        for (index, data) in [
            packed(&[("a", 9, b"short")]),
            packed(&[("a", 1, b"x"), ("a", 1, b"y")]),
            vec![255, 255, 1],
            vec![1],
        ]
        .iter()
        .enumerate()
        {
            assert!(unpack(&data[..], &top.join(format!("cut{index}"))).is_err());
        }
        assert!(!top.join("x").exists());
        fs::remove_dir_all(top).unwrap();
    }
}
