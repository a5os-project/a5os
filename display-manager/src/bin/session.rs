//! Check the installed lock adapter before PAM and again at desktop handoff.
#[path = "session/desktop.rs"]
mod desktop;
#[path = "session/guard.rs"]
mod guard;
#[path = "../sleeps.rs"]
mod sleeps;

use elf::{ElfBytes, endian::AnyEndian};
use gtk::{gio, glib};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SHELL: &str = "/usr/lib/gnome-shell/libshell-51.so";
const LIB: &str = "/usr/lib/a5os-greeter";
const MODE: &str = "/usr/share/gnome-shell/modes/a5os.json";
// Debian supports PAM services only here. If one is missing, PAM continues
// with "other", which lets root sign in and ignores nologin.
const PAM: &str = "/etc/pam.d";
// Modules that improve the desktop without any part in locking, in the order in
// which the session lists them.
const OPTIONAL: [&str; 3] = ["background.js", "dateMenu.js", "layout.js"];
type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Digests = BTreeMap<String, String>;
// Every reviewed revision of a module, so that a machine keeps signing in
// on either side of a Debian update.
type Revisions = BTreeMap<String, Vec<String>>;

#[derive(Deserialize)]
struct Reviewed {
    resources: Revisions,
    overlays: Digests,
    wallpaper: OptionalOverlay,
    date_menu: OptionalOverlay,
    layout: OptionalOverlay,
}

#[derive(Deserialize)]
struct OptionalOverlay {
    resource: String,
    overlay: String,
}

fn verify<S: AsRef<str>>(path: &str, data: &[u8], accepted: &[S]) -> Result<()> {
    let digest = glib::compute_checksum_for_data(glib::ChecksumType::Sha256, data)
        .ok_or("Cannot compute a checksum")?;
    if !accepted.iter().any(|known| digest == known.as_ref()) {
        return Err(format!("Unreviewed GNOME Shell module {path}").into());
    }
    Ok(())
}

fn shell_resources(bytes: glib::Bytes) -> Result<gio::Resource> {
    // Read the resource section as data. Never load the library into our process.
    let elf = ElfBytes::<AnyEndian>::minimal_parse(&bytes)?;
    let section = elf
        .section_header_by_name(".gresource.shell_js_resources")?
        .ok_or("Missing GNOME Shell resources")?;
    let (data, compression) = elf.section_data(&section)?;
    if compression.is_some() || data.is_empty() {
        return Err("Invalid GNOME Shell resource section".into());
    }
    let start = usize::try_from(section.sh_offset)?;
    Ok(gio::Resource::from_data(&glib::Bytes::from_bytes(
        &bytes,
        start..start + data.len(),
    ))?)
}

fn check_modules(resources: &gio::Resource, expected: &Revisions) -> Result<()> {
    for (path, accepted) in expected {
        let data = resources.lookup_data(
            &format!("/org/gnome/shell/{path}"),
            gio::ResourceLookupFlags::NONE,
        )?;
        verify(path, &data, accepted)?;
    }
    Ok(())
}

// Require exactly the reviewed tree, including directories. Never follow
// links or ignore unreadable entries in a resource overlay.
fn check_tree(root: &Path, mut remaining: Revisions) -> Result<()> {
    if !root.symlink_metadata()?.is_dir() {
        return Err("Invalid A5OS Shell overlay".into());
    }
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let dir = entry.file_name();
        if !entry.file_type()?.is_dir() || !matches!(dir.to_str(), Some("gdm" | "misc" | "ui")) {
            return Err("Unexpected A5OS Shell overlay directory".into());
        }
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            let path = file.path();
            let name = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("Invalid overlay name")?;
            let accepted = remaining
                .remove(name)
                .ok_or("Unexpected A5OS Shell overlay")?;
            if !file.file_type()?.is_file() {
                return Err(format!("Invalid overlay {name}").into());
            }
            verify(name, &fs::read(&path)?, &accepted)?;
        }
    }
    if !remaining.is_empty() {
        return Err("Incomplete A5OS Shell overlay".into());
    }
    Ok(())
}

// Keep each optional optimization independent of the lock checks. Use the
// stock resource whenever the upstream or packaged file has changed.
fn check_optional(
    resources: &gio::Resource,
    lib: &Path,
    name: &str,
    reviewed: &OptionalOverlay,
) -> Result<()> {
    let path = lib.join(name);
    if !path.symlink_metadata()?.is_file() {
        return Err("Invalid optional overlay".into());
    }
    let original = resources.lookup_data(
        &format!("/org/gnome/shell/ui/{name}"),
        gio::ResourceLookupFlags::NONE,
    )?;
    verify(name, &original, &[&reviewed.resource])?;
    verify(name, &fs::read(path)?, &[&reviewed.overlay])
}

struct Installed {
    reviewed: Reviewed,
    optional: Vec<&'static str>,
    // A Debian update changed a lock module before A5OS reviewed it. The
    // session then loads every reviewed module, not a mixture of the two.
    unreviewed: Option<String>,
}

// Without this parent a mode has no unlock dialog, and Shell drops a request
// to lock while the desktop stays open. If the file is absent, Shell uses its
// own user mode, which can lock.
fn check_mode(path: &Path) -> Result<()> {
    let data = match fs::read(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        data => data?,
    };
    let mode: serde_json::Value = serde_json::from_slice(&data)?;
    if mode["parentMode"] != "user" {
        return Err("The A5OS session mode cannot lock the screen".into());
    }
    Ok(())
}

fn check_installed(lib: &Path, pam: &Path, mode: &Path) -> Result<Installed> {
    let reviewed: Reviewed = serde_json::from_str(include_str!("../../packaging/reviewed.json"))?;
    // SAFETY: this is a fixed, system-owned shared library. Package updates
    // replace its inode rather than modifying the mapped file in place.
    let shell = unsafe { memmap2::Mmap::map(&fs::File::open(SHELL)?)? };
    let resources = shell_resources(glib::Bytes::from_owned(shell))?;
    let unreviewed = check_modules(&resources, &reviewed.resources)
        .err()
        .map(|error| error.to_string());

    let mut frozen = reviewed.resources.clone();
    frozen.retain(|path, _| !reviewed.overlays.contains_key(path));
    let overlays = reviewed.overlays.iter();
    let overlays = overlays
        .map(|(path, digest)| (path.clone(), vec![digest.clone()]))
        .collect();
    check_tree(&lib.join("shell"), overlays)?;
    check_tree(&lib.join("reviewed"), frozen)?;
    let helper = lib.join("a5os-unlock");
    for path in [
        &helper,
        &lib.join("unlock.js"),
        &pam.join("a5os-unlock"),
        &pam.join("a5os-greetd"),
    ] {
        if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
            return Err(format!("Invalid A5OS component {}", path.display()).into());
        }
    }
    nix::unistd::access(&helper, nix::unistd::AccessFlags::X_OK)?;
    check_mode(mode)?;
    let mut optional = Vec::new();
    let specs = [&reviewed.wallpaper, &reviewed.date_menu, &reviewed.layout];
    for (name, spec) in OPTIONAL.into_iter().zip(specs) {
        if check_optional(&resources, lib, name, spec).is_ok() {
            optional.push(name);
        }
    }
    Ok(Installed {
        reviewed,
        optional,
        unreviewed,
    })
}

// Every file that the running lock depends on.
fn files(reviewed: &Reviewed) -> Vec<PathBuf> {
    let lib = Path::new(LIB);
    let mut files = vec![SHELL.into(), lib.join("unlock.js"), lib.join("a5os-unlock")];
    for path in reviewed.resources.keys() {
        let tree = if reviewed.overlays.contains_key(path) {
            "shell"
        } else {
            "reviewed"
        };
        files.push(lib.join(tree).join(path));
    }
    files
}

fn lock_overlays(installed: &Installed) -> String {
    let mut value = format!("/org/gnome/shell={LIB}/shell");
    // The lock modules that A5OS reviews but otherwise leaves to Debian.
    if installed.unreviewed.is_some() {
        value += &format!(":/org/gnome/shell={LIB}/reviewed");
    }
    value
}

fn optional_overlay(name: &str) -> String {
    format!(":/org/gnome/shell/ui/{name}={LIB}/{name}")
}

fn overlays(installed: &Installed) -> String {
    let optional = installed.optional.iter().map(|name| optional_overlay(name));
    lock_overlays(installed) + &optional.collect::<String>()
}

// GLib uses the first overlay that contains a file, so the lock has to lead.
// Only the optional modules may follow. The screen locks with or without them,
// so neither a missing nor a changed one is a reason to refuse a desktop.
fn selects_lock(value: &str, installed: &Installed) -> bool {
    let Some(mut rest) = value.strip_prefix(&lock_overlays(installed)) else {
        return false;
    };
    for name in OPTIONAL {
        rest = rest.strip_prefix(&optional_overlay(name)).unwrap_or(rest);
    }
    rest.is_empty()
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let installed = check_installed(Path::new(LIB), Path::new(PAM), Path::new(MODE));
    if let Ok(installed) = &installed
        && let Some(change) = &installed.unreviewed
    {
        eprintln!("{change}. Using the complete reviewed lock screen until A5OS is updated.");
    }
    let result = installed.and_then(|installed| match arguments[..] {
        [] => desktop::run(&installed),
        ["--health"] => Ok(ExitCode::SUCCESS),
        ["--before-shell"] => guard::before(&installed).map(|()| ExitCode::SUCCESS),
        ["--after-shell"] => guard::after(&installed).map(|()| ExitCode::SUCCESS),
        _ => Err("Usage: session [--health | --before-shell | --after-shell]".into()),
    });
    result.unwrap_or_else(|error| {
        let reason = error.to_string();
        if matches!(arguments[..], ["--before-shell" | "--after-shell"]) {
            return guard::refuse(&reason);
        }
        eprintln!("{reason}");
        if arguments.is_empty() {
            guard::show(&reason);
        }
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_installed_shell_against_reviewed_interfaces() {
        let mut reviewed: Reviewed =
            serde_json::from_str(include_str!("../../packaging/reviewed.json")).unwrap();
        let data = glib::Bytes::from_owned(fs::read(SHELL).unwrap());
        assert_eq!(reviewed.resources.len(), 8);
        assert_eq!(reviewed.overlays.len(), 4);
        assert!(reviewed.overlays.contains_key("ui/screenShield.js"));
        assert!(reviewed.resources.values().flatten().all(|d| d.len() == 64));
        let shell = shell_resources(data).unwrap();
        // The installed revision is accepted in any position. Dropping it
        // while others remain must fail.
        for revisions in reviewed.resources.values_mut() {
            revisions.insert(0, "0".repeat(64));
        }
        check_modules(&shell, &reviewed.resources).unwrap();
        reviewed
            .resources
            .get_mut("ui/screenShield.js")
            .unwrap()
            .truncate(1);
        assert!(check_modules(&shell, &reviewed.resources).is_err());
        assert!(shell_resources(glib::Bytes::from_static(b"incomplete")).is_err());
    }

    #[test]
    fn only_the_lock_decides_whether_a_desktop_may_start() {
        let mut installed = Installed {
            reviewed: serde_json::from_str(include_str!("../../packaging/reviewed.json")).unwrap(),
            optional: OPTIONAL.to_vec(),
            unreviewed: None,
        };
        let all = overlays(&installed);
        let lock = lock_overlays(&installed);
        let [background, menu, layout] = OPTIONAL.map(optional_overlay);
        for value in [
            all.clone(),
            lock.clone(),
            format!("{lock}{layout}"),
            format!("{lock}{background}{layout}"),
            format!("{lock}{menu}"),
        ] {
            assert!(selects_lock(&value, &installed), "{value}");
        }
        for value in [
            String::new(),
            layout[1..].to_string(),
            format!("{}:{lock}", &layout[1..]),
            format!("{lock}/other"),
            format!("{lock}:"),
            format!("{lock}{layout}{layout}"),
            format!("{lock}:/org/gnome/shell/ui/layout.js=/tmp/layout.js"),
            format!("{all}:/org/gnome/shell/ui/screenShield.js={LIB}/layout.js"),
            format!("{lock}:/org/gnome/shell={LIB}/reviewed"),
        ] {
            assert!(!selects_lock(&value, &installed), "{value}");
        }
        // After an unreviewed update the complete reviewed set is required.
        installed.unreviewed = Some("changed".into());
        assert!(!selects_lock(&all, &installed));
        assert!(selects_lock(&overlays(&installed), &installed));
    }

    #[test]
    fn the_session_mode_must_be_able_to_lock() {
        let path = std::env::temp_dir().join(format!("a5os-mode-{}", std::process::id()));
        assert!(check_mode(&path).is_ok());
        for (data, ok) in [
            (r#"{"parentMode":"user","enabledExtensions":[]}"#, true),
            (r#"{"enabledExtensions":[]}"#, false),
            (r#"{"parentMode":"restrictive"}"#, false),
            ("{", false),
        ] {
            fs::write(&path, data).unwrap();
            assert_eq!(check_mode(&path).is_ok(), ok, "{data}");
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn overlay_trees_must_be_complete_and_unmodified() {
        let root = std::env::temp_dir().join(format!("a5os-overlay-{}", std::process::id()));
        fs::create_dir_all(root.join("gdm")).unwrap();
        let digest = |data: &[u8]| {
            glib::compute_checksum_for_data(glib::ChecksumType::Sha256, data)
                .unwrap()
                .to_string()
        };
        let expected = Revisions::from([(
            "gdm/authPrompt.js".into(),
            vec![digest(b"older"), digest(b"newer")],
        )]);
        let file = root.join("gdm/authPrompt.js");
        assert!(check_tree(&root, expected.clone()).is_err());
        for (data, ok) in [("older", true), ("newer", true), ("other", false)] {
            fs::write(&file, data).unwrap();
            assert_eq!(check_tree(&root, expected.clone()).is_ok(), ok, "{data}");
        }
        fs::write(&file, "newer").unwrap();
        fs::write(root.join("gdm/extra.js"), "extra").unwrap();
        assert!(check_tree(&root, expected.clone()).is_err());
        fs::remove_file(root.join("gdm/extra.js")).unwrap();
        fs::rename(&file, root.join("moved")).unwrap();
        std::os::unix::fs::symlink("../moved", &file).unwrap();
        assert!(check_tree(&root, expected).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
