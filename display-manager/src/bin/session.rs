//! Check the installed lock adapter before PAM and again at desktop handoff.
#[path = "session/desktop.rs"]
mod desktop;

use elf::{ElfBytes, endian::AnyEndian};
use gtk::{gio, glib};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const SHELL: &str = "/usr/lib/gnome-shell/libshell-51.so";
const LIB: &str = "/usr/lib/a5os-greeter";
type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Digests = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Reviewed {
    resources: Digests,
    overlays: Digests,
    wallpaper: OptionalOverlay,
    date_menu: OptionalOverlay,
}

#[derive(Deserialize)]
struct OptionalOverlay {
    resource: String,
    overlay: String,
}

fn verify(path: &str, data: &[u8], digest: &str) -> Result<()> {
    if glib::compute_checksum_for_data(glib::ChecksumType::Sha256, data).as_deref() != Some(digest)
    {
        return Err(format!("Unreviewed GNOME Shell module {path}").into());
    }
    Ok(())
}

fn check_shell(bytes: glib::Bytes, expected: &Digests) -> Result<gio::Resource> {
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
    let resources =
        gio::Resource::from_data(&glib::Bytes::from_bytes(&bytes, start..start + data.len()))?;
    for (path, digest) in expected {
        let data = resources.lookup_data(
            &format!("/org/gnome/shell/{path}"),
            gio::ResourceLookupFlags::NONE,
        )?;
        verify(path, &data, digest)?;
    }
    Ok(resources)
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
    verify(name, &original, &reviewed.resource)?;
    verify(name, &fs::read(path)?, &reviewed.overlay)
}

fn check_installed(lib: &Path) -> Result<Vec<&'static str>> {
    let reviewed: Reviewed = serde_json::from_str(include_str!("../../packaging/reviewed.json"))?;
    // SAFETY: this is a fixed, system-owned shared library. Package updates
    // replace its inode rather than modifying the mapped file in place.
    let shell = unsafe { memmap2::Mmap::map(&fs::File::open(SHELL)?)? };
    let resources = check_shell(glib::Bytes::from_owned(shell), &reviewed.resources)?;

    // Require exactly the reviewed tree, including directories. Never follow
    // links or ignore unreadable entries in a resource overlay.
    let shell = lib.join("shell");
    let mut remaining = reviewed.overlays;
    if !shell.symlink_metadata()?.is_dir() {
        return Err("Invalid A5OS Shell overlay".into());
    }
    for entry in fs::read_dir(&shell)? {
        let entry = entry?;
        let dir = entry.file_name();
        if !entry.file_type()?.is_dir() || !matches!(dir.to_str(), Some("misc" | "ui")) {
            return Err("Unexpected A5OS Shell overlay directory".into());
        }
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            let path = file.path();
            let name = path
                .strip_prefix(&shell)?
                .to_str()
                .ok_or("Invalid overlay name")?;
            let digest = remaining
                .remove(name)
                .ok_or("Unexpected A5OS Shell overlay")?;
            if !file.file_type()?.is_file() {
                return Err(format!("Invalid overlay {name}").into());
            }
            verify(name, &fs::read(&path)?, &digest)?;
        }
    }
    if !remaining.is_empty() {
        return Err("Incomplete A5OS Shell overlay".into());
    }
    for name in [
        "a5os-unlock",
        "unlock.js",
        "../pam.d/a5os-unlock",
        "../pam.d/a5os-greetd",
    ] {
        let path = lib.join(name);
        if !path.symlink_metadata()?.is_file() {
            return Err(format!("Invalid A5OS component {name}").into());
        }
        if name == "a5os-unlock" {
            nix::unistd::access(&path, nix::unistd::AccessFlags::X_OK)?;
        }
    }
    let mut optional = Vec::new();
    for (name, spec) in [
        ("background.js", &reviewed.wallpaper),
        ("dateMenu.js", &reviewed.date_menu),
    ] {
        if check_optional(&resources, lib, name, spec).is_ok() {
            optional.push(name);
        }
    }
    Ok(optional)
}

fn main() -> Result<ExitCode> {
    let health = match std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [mode] if mode == "--health" => true,
        [] => false,
        _ => return Err("Usage: session [--health]".into()),
    };
    let optional = check_installed(Path::new(LIB))?;
    if health {
        Ok(ExitCode::SUCCESS)
    } else {
        desktop::run(&optional)
    }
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
        assert_eq!(reviewed.overlays.len(), 3);
        check_shell(data.clone(), &reviewed.resources).unwrap();
        reviewed
            .resources
            .get_mut("ui/screenShield.js")
            .unwrap()
            .clear();
        assert!(check_shell(data, &reviewed.resources).is_err());
        assert!(check_shell(glib::Bytes::from_static(b"incomplete"), &reviewed.resources).is_err());
    }
}
