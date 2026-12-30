//! Files, through Harbor and by path. Every path is resolved to the real file
//! and must stay inside the visible part of the home folder. An agent also gets
//! nothing from the folders that agents write.
use crate::{
    broker::fit,
    copies::{self, Workspaces},
    process::output,
};
use a5os_actions::{Caller, Code, Error, Result, file_path};
use gio::{glib, prelude::*};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    time::Duration,
};

const HARBOR: &str = "io.github.andershfranzen.Harbor";
const NAMES: &str = "io.github.andershfranzen.Harbor.FileNames";
const MAX_TEXT: usize = 32 * 1024;
/// Where sandboxed agents keep their project copies and private homes. Handing
/// such a file to a program outside would hand it the agent's own bytes.
const SANDBOXES: &str = "Agents/sandboxes";

type Match = (String, String, String, String, i64);

pub async fn search(bus: &gio::DBusConnection, query: &str, limit: u32) -> Result<Value> {
    let reply = bus
        .call_future(
            Some(HARBOR),
            "/io/github/andershfranzen/Harbor/FileNames",
            NAMES,
            "Find",
            Some(&(query, limit).to_variant()),
            Some(glib::VariantTy::new("(a(ssssx)b)").unwrap()),
            gio::DBusCallFlags::NONE,
            -1,
        )
        .await
        .map_err(|_| Error::new(Code::Unavailable, "File search is not available."))?;
    let (rows, mut complete) = reply.get::<(Vec<Match>, bool)>().expect("checked type");
    let home = glib::home_dir();
    let mut matches: Vec<_> = rows
        .into_iter()
        .filter_map(|(uri, name, kind, content, _)| {
            let path = file_path(&uri)?;
            let inside = visible_part(&path, &home)?;
            if inside.starts_with(SANDBOXES) {
                return None;
            }
            Some(json!({
                "uri": uri,
                "name": name,
                "folder": short(inside.parent()?),
                "kind": kind,
                "type": content,
            }))
        })
        .collect();
    complete &= !fit(&mut matches);
    Ok(json!({"matches": matches, "complete": complete}))
}

/// The part below `home`, unless it is outside or has a hidden component.
fn visible_part(path: &Path, home: &Path) -> Option<PathBuf> {
    let inside = path.strip_prefix(home).ok()?;
    inside
        .components()
        .all(|part| {
            matches!(part, Component::Normal(name) if !name.as_encoded_bytes().starts_with(b"."))
        })
        .then(|| inside.to_owned())
}

fn short(inside: &Path) -> String {
    Path::new("~").join(inside).to_string_lossy().into_owned()
}

/// The path as the person knows it.
pub fn display(path: &Path) -> String {
    match real_home().and_then(|home| Some(short(path.strip_prefix(home).ok()?))) {
        Some(text) => text,
        None => path.to_string_lossy().into_owned(),
    }
}

fn real_home() -> Option<PathBuf> {
    fs::canonicalize(glib::home_dir()).ok()
}

/// One message for every reason, so that it does not tell them apart.
fn missing() -> Error {
    Error::new(
        Code::NotFound,
        "There is no such visible file in the home folder.",
    )
}

/// Refuses before anyone is asked. This looks only at the words of the request,
/// so the answer says nothing about what exists.
pub fn check_request(path: &Path, caller: Caller) -> Result<()> {
    let homes = [Some(glib::home_dir()), real_home()];
    let mut homes = homes.into_iter().flatten();
    if caller != Caller::Person && homes.any(|home| path.starts_with(home.join(SANDBOXES))) {
        return Err(Error::new(
            Code::Denied,
            "Files in a sandboxed workspace cannot be used here. Ask the person to open them.",
        ));
    }
    Ok(())
}

/// Whether agents write here, by the real path of both.
fn in_sandboxes(real: &Path, home: &Path) -> bool {
    let folder = home.join(SANDBOXES);
    real.starts_with(&folder)
        || fs::canonicalize(folder).is_ok_and(|folder| real.starts_with(folder))
}

/// One exact file, opened and resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    /// Changes when the path leads to another file, and when the file does.
    pub identity: String,
    /// An agent can still change the file, so its app gets a private copy.
    pub copied: bool,
}

/// Between the identity of a file and that of its content. No path has it.
const CONTENT: char = '\n';

/// Open first and check what was opened, so no link can change in between.
/// `flags` decides whether the file can be read or only looked at. `reviewed`
/// is the identity of the file that the person saw, if they saw one.
fn open(
    path: &Path,
    flags: i32,
    caller: Caller,
    reviewed: Option<&str>,
) -> Result<(File, fs::Metadata, Target)> {
    let found = || {
        let home = real_home()?;
        visible_part(path, &glib::home_dir()).or_else(|| visible_part(path, &home))?;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(flags | libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(path)
            .ok()?;
        let real = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
        visible_part(&real, &home)?;
        if caller != Caller::Person && in_sandboxes(&real, &home) {
            return None;
        }
        // The person must be able to read the exact name.
        if real.to_str()?.chars().any(char::is_control) {
            return None;
        }
        let metadata = file.metadata().ok()?;
        let identity = identity(&metadata, &real);
        let target = Target {
            path: real,
            identity,
            copied: false,
        };
        Some((file, metadata, target))
    };
    // `document` compares the content.
    let reviewed = reviewed.map(|text| text.split(CONTENT).next().unwrap_or(text));
    match (found(), reviewed) {
        (Some(found), None) => Ok(found),
        (Some(found), Some(reviewed)) if found.2.identity == reviewed => Ok(found),
        // It was there and allowed when the person looked.
        (_, Some(_)) => Err(changed(caller)),
        (None, None) => Err(missing()),
    }
}

/// The time of the last change cannot be set back, unlike the time that `ls`
/// shows. A folder also changes with every file in it, so there only the folder
/// itself counts.
fn identity(metadata: &fs::Metadata, real: &Path) -> String {
    let content = if metadata.is_dir() {
        String::new()
    } else {
        let (size, seconds) = (metadata.size(), metadata.ctime());
        format!("{size}:{seconds}.{:09}", metadata.ctime_nsec())
    };
    let (device, inode) = (metadata.dev(), metadata.ino());
    format!("{device}:{inode}:{content}:{}", real.display())
}

fn changed(caller: Caller) -> Error {
    let message = match caller {
        Caller::Person => "This file changed after you reviewed it. Ask again.",
        _ => "The file changed after the person allowed this. Ask again.",
    };
    Error::new(Code::NotFound, message)
}

/// Files can be on a slow disk or a network, so stay off the main thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    gio::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(missing()))
}

/// The real file or folder behind a requested path.
pub async fn resolve(path: &Path, caller: Caller, reviewed: Option<&str>) -> Result<Target> {
    let (path, reviewed) = (path.to_owned(), reviewed.map(str::to_owned));
    blocking(move || {
        let (_, _, target) = open(&path, libc::O_PATH, caller, reviewed.as_deref())?;
        Ok(target)
    })
    .await
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub target: Target,
    /// What the app opens.
    pub path: PathBuf,
    /// Decides which app opens it.
    pub content_type: String,
}

/// A file that may be handed to its default app. Everything here comes from the
/// one open file, so nobody can swap it between two of these checks.
pub async fn document(path: &Path, caller: Caller, reviewed: Option<&str>) -> Result<Document> {
    let (path, reviewed) = (path.to_owned(), reviewed.map(str::to_owned));
    blocking(move || {
        let (mut file, metadata, mut target) = open(&path, 0, caller, reviewed.as_deref())?;
        if metadata.is_dir() {
            return Ok(Document {
                path: target.path.clone(),
                target,
                content_type: "inode/directory".into(),
            });
        }
        if !metadata.is_file() {
            return Err(missing());
        }
        let workspaces = Workspaces::read(&real_home().ok_or_else(missing)?.join(SANDBOXES));
        target.copied = workspaces.can_change(&file, &metadata, &target.path);
        let whole = if target.copied {
            // Only the copy for the app has to be written.
            let name = reviewed.as_ref().and(target.path.file_name());
            Some(copies::content(
                &mut file,
                &workspaces,
                name.map(Path::new),
            )?)
        } else {
            None
        };
        let checked = check_content(caller, &mut file, &mut target, whole.as_ref());
        let checked = checked.and_then(|content_type| match &reviewed {
            Some(reviewed) if *reviewed != target.identity => Err(changed(caller)),
            _ => Ok(content_type),
        });
        match checked {
            Ok(content_type) => Ok(Document {
                path: whole
                    .and_then(|whole| whole.copy)
                    .unwrap_or_else(|| target.path.clone()),
                target,
                content_type,
            }),
            Err(error) => {
                if let Some(whole) = whole {
                    whole.discard();
                }
                Err(error)
            }
        }
    })
    .await
}

/// The type that decides which app opens the file, if one may. `whole` is the content
/// of a file that can change, which then belongs to its identity.
fn check_content(
    caller: Caller,
    file: &mut File,
    target: &mut Target,
    whole: Option<&copies::Content>,
) -> Result<String> {
    let start = match whole {
        Some(whole) => whole.start.clone(),
        None => {
            let mut start = Vec::new();
            file.take(4096)
                .read_to_end(&mut start)
                .map_err(|_| missing())?;
            start
        }
    };
    let name = Some(&target.path);
    let (by_name, unsure) = gio::content_type_guess(name, None::<&[u8]>);
    let (by_content, _) = gio::content_type_guess(None::<&Path>, Some(start.as_slice()));
    // As GLib does for a file: a name that says enough wins.
    let content_type = if unsure {
        gio::content_type_guess(name, Some(start.as_slice())).0
    } else {
        by_name.clone()
    };
    // A misleading name must not hide what is inside, or the reverse.
    let kinds = [content_type.as_str(), by_name.as_str(), by_content.as_str()];
    if start.starts_with(b"#!") || kinds.iter().any(|kind| runs(kind)) {
        return Err(Error::new(
            Code::Denied,
            "Programs, scripts, launchers and packages cannot be opened this way.",
        ));
    }
    if caller != Caller::Person && kinds.iter().any(|kind| is_page(kind)) {
        return Err(Error::new(
            Code::Denied,
            "Agents cannot open web pages, SVG or other XML files.",
        ));
    }
    if caller != Caller::Person && leads_away(&kinds, &start) {
        return Err(Error::new(
            Code::Denied,
            "Agents cannot open playlists, torrents or other files that lead to an address.",
        ));
    }
    if let Some(whole) = whole {
        let hash = &whole.hash;
        target.identity = format!("{}{CONTENT}{hash}:{content_type}", target.identity);
    }
    Ok(content_type.into())
}

fn runs(kind: &str) -> bool {
    const TYPES: &[&str] = &[
        // Most script and Windows types are subtypes of this one.
        "application/x-executable",
        "application/x-sharedlib",
        "application/x-pie-executable",
        "application/x-desktop",
        "application/x-php",
        "application/x-powershell",
        "application/x-bat",
        "application/x-msi",
        "application/x-mswinurl",
        "application/x-ms-shortcut",
        "application/x-java-jnlp-file",
        "application/java-archive",
        "application/x-java-archive",
        "application/vnd.debian.binary-package",
        "application/x-deb",
        "application/x-rpm",
        "application/vnd.flatpak",
        "application/vnd.flatpak.ref",
        "application/vnd.flatpak.repo",
        "application/vnd.snap",
        "application/vnd.android.package-archive",
    ];
    TYPES
        .iter()
        .any(|parent| gio::content_type_is_a(kind, parent))
}

/// Agent-written pages would run with the reach of the person's browser.
fn is_page(kind: &str) -> bool {
    const TYPES: &[&str] = &[
        "text/html",
        "application/xml",
        "application/x-mimearchive",
        "image/svg+xml-compressed",
    ];
    TYPES
        .iter()
        .any(|parent| gio::content_type_is_a(kind, parent))
}

/// An app would fetch what these name, and so send whatever the agent put there.
/// A player finds out by content, so the name of a video changes nothing.
fn leads_away(kinds: &[&str], start: &[u8]) -> bool {
    const TYPES: &[&str] = &[
        "audio/x-mpegurl",
        "application/vnd.apple.mpegurl",
        "audio/x-scpls",
        "audio/x-ms-asx",
        "application/ram",
        "application/x-cue",
        "application/x-quicktime-media-link",
        "application/x-bittorrent",
    ];
    let listed = |kind: &&str| {
        TYPES
            .iter()
            .any(|parent| gio::content_type_is_a(kind, parent))
    };
    let media = |kind: &&str| kind.starts_with("audio/") || kind.starts_with("video/");
    kinds.iter().any(listed) || kinds.iter().any(media) && is_text(start) || is_torrent(start)
}

/// Sound and video always have zero bytes near the start.
fn is_text(start: &[u8]) -> bool {
    let wide = start.starts_with(b"\xff\xfe") || start.starts_with(b"\xfe\xff");
    wide || !start.contains(&0)
}

/// A dictionary with a length before its first key. `announce` can be missing.
fn is_torrent(start: &[u8]) -> bool {
    let Some(rest) = start.strip_prefix(b"d") else {
        return false;
    };
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    (1..=4).contains(&digits) && rest.get(digits) == Some(&b':')
}

pub fn uri(path: &Path) -> String {
    gio::File::for_path(path).uri().into()
}

/// Recognize one page. The helper gets an open file, never a path, and the
/// file must still be the one that was approved. It runs the decoders in a
/// sandbox of their own, so that a flaw in one cannot reach anything else.
pub async fn recognize(path: &Path, caller: Caller, approved: &str, page: u32) -> Result<Value> {
    let (path, approved) = (path.to_owned(), approved.to_owned());
    let file = blocking(move || {
        let (file, metadata, _) = open(&path, 0, caller, Some(&approved))?;
        if !metadata.is_file() {
            return Err(missing());
        }
        Ok(OwnedFd::from(file))
    })
    .await?;
    let helper = std::env::current_exe()
        .ok()
        .and_then(|own| Some(own.parent()?.join("recognize")))
        .ok_or_else(missing)?;
    let page = page.to_string();
    let bytes = output(
        &[helper.as_os_str(), page.as_ref()],
        Some(file),
        Duration::from_secs(80),
    )
    .await?
    .ok_or_else(|| {
        Error::new(
            Code::NotFound,
            "This page could not be read. It may not exist, or the file is not a PDF or an image.",
        )
    })?;
    Ok(page_text(&String::from_utf8_lossy(&bytes)))
}

fn page_text(text: &str) -> Value {
    // Control characters would take six bytes each in the result.
    let mut text: String = text
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect();
    let end = text.floor_char_boundary(MAX_TEXT);
    let truncated = end < text.len();
    text.truncate(end);
    json!({"text": text, "truncated": truncated})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_outside_paths_have_no_visible_part() {
        let home = Path::new("/home/a");
        let part = |path: &str| visible_part(Path::new(path), home);
        assert_eq!(part("/home/a/b/c.pdf"), Some("b/c.pdf".into()));
        assert_eq!(part("/home/a"), Some("".into()));
        for path in [
            "/home/ab/c",
            "/home",
            "/etc/passwd",
            "/home/a/.ssh/id",
            "/home/a/b/.c",
            "/home/a/../b",
        ] {
            assert_eq!(part(path), None, "{path}");
        }
    }

    #[test]
    fn text_with_the_name_of_a_video_leads_away() {
        let video = ["video/mp4", "video/mp4", "text/plain"];
        for text in [
            &b"#EXTM3U\nhttp://a/\n"[..],
            b"[playlist]\nFile1=http://a/\n",
            b"# mpv EDL v0\nhttp://a/\n",
            b"ffconcat version 1.0\nfile http://a/\n",
            b"\xff\xfe#\0E\0X\0T\0M\x003\0U\0",
        ] {
            assert!(leads_away(&video, text));
        }
        assert!(!leads_away(&video, b"\0\0\0\x20ftypisom\0\0\x02\0"));
        assert!(!leads_away(&["audio/mpeg"; 3], b"ID3\x04\0\0\0\0\x02"));
        let document = ["application/pdf"; 3];
        assert!(!leads_away(&document, b"%PDF-1.7\n"));
        for torrent in [
            &b"d8:announce30:http://a/e"[..],
            b"d10:created by1:x",
            b"d4:infod",
        ] {
            assert!(leads_away(&document, torrent));
        }
        for text in [&b"d"[..], b"d: a note", b"dear 4:info", b"d12345:x", b""] {
            assert!(!leads_away(&["text/plain"; 3], text), "{text:?}");
        }
    }

    #[test]
    fn recognized_text_is_cut_at_a_character() {
        let result = page_text(&"é\u{c}".repeat(MAX_TEXT));
        assert_eq!(result["truncated"], true);
        let text = result["text"].as_str().unwrap();
        assert!(text.len() <= MAX_TEXT && text.starts_with("é é"));
        assert!(page_text(&"\"".repeat(MAX_TEXT)).to_string().len() <= 64 * 1024 + 64);
        assert_eq!(
            page_text("a\nb"),
            json!({"text": "a\nb", "truncated": false})
        );
    }
}
