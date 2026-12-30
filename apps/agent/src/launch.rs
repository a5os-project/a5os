//! Turns the desktop ID of an installed app into a command. The protocol never
//! accepts a path to a program or a command line.
use gio::glib::{self, KeyFile, KeyFileFlags};
use std::path::{Path, PathBuf};

const ENTRY: &str = "Desktop Entry";

/// System and Flatpak launchers. A launcher in the home directory could be
/// written by the agent itself.
pub fn directories(usr: &Path) -> Vec<PathBuf> {
    let mut all = vec![usr.join("share/applications")];
    all.extend(
        [
            "/usr/local/share/applications",
            "/usr/share/applications",
            "/var/lib/flatpak/exports/share/applications",
        ]
        .map(PathBuf::from),
    );
    all
}

pub fn command(directories: &[PathBuf], app: &str, files: &[&str]) -> Result<Vec<String>, String> {
    let plain = app
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !plain || app.starts_with('.') || !app.ends_with(".desktop") {
        return Err("app must be a desktop ID such as org.a5os.Calculator.desktop.".into());
    }
    for file in files {
        if !Path::new(file).is_absolute() || !Path::new(file).exists() {
            return Err(format!(
                "{file} is not an absolute path to an existing file."
            ));
        }
    }
    let path = directories
        .iter()
        .map(|directory| directory.join(app))
        .find(|path| path.is_file());
    let path = path.ok_or_else(|| format!("{app} is not installed for all users."))?;
    let entry = KeyFile::new();
    entry
        .load_from_file(&path, KeyFileFlags::NONE)
        .map_err(|error| error.message().to_owned())?;
    let text = |key: &str| {
        entry
            .string(ENTRY, key)
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let on = |key: &str| entry.boolean(ENTRY, key).unwrap_or(false);
    if text("Type") != "Application" || on("Hidden") {
        return Err(format!("{app} is not an app."));
    }
    // A terminal would run any command without the review of the client's shell.
    if on("Terminal")
        || text("Categories")
            .split(';')
            .any(|category| category == "TerminalEmulator")
    {
        return Err(format!(
            "{app} opens a terminal. Use agent-screen NAME launch in your shell instead."
        ));
    }
    let words = glib::shell_parse_argv(text("Exec"))
        .map_err(|_| format!("{app} has no usable command."))?;
    let name = entry
        .locale_string(ENTRY, "Name", None)
        .map(|name| name.to_string())
        .unwrap_or_default();
    let icon = text("Icon");
    let mut command = Vec::new();
    let mut opened = files.is_empty();
    for word in words {
        let word = word
            .to_str()
            .ok_or_else(|| format!("{app} has no usable command."))?;
        match word {
            "%f" | "%F" | "%u" | "%U" => {
                if files.len() > 1 && matches!(word, "%f" | "%u") {
                    return Err(format!("{app} opens one file at a time."));
                }
                let uri = matches!(word, "%u" | "%U");
                command.extend(files.iter().map(|file| value(file, uri)));
                opened = true;
            }
            "%i" if icon.is_empty() => {}
            "%i" => command.extend(["--icon".into(), icon.clone()]),
            _ => {
                let (word, used) = expand(word, files, &name, &path)?;
                opened |= used;
                command.push(word);
            }
        }
    }
    if !opened {
        return Err(format!("{app} does not open files."));
    }
    if command.first().is_none_or(String::is_empty) {
        return Err(format!("{app} has no usable command."));
    }
    Ok(command)
}

fn value(file: &str, uri: bool) -> String {
    let encoded = uri
        .then(|| glib::filename_to_uri(file, None).ok())
        .flatten();
    encoded.map_or_else(|| file.to_owned(), Into::into)
}

/// Field codes inside a longer argument. Values never become new arguments.
fn expand(word: &str, files: &[&str], name: &str, path: &Path) -> Result<(String, bool), String> {
    let mut out = String::new();
    let mut opened = false;
    let mut letters = word.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some('%') => out.push('%'),
            Some('c') => out += name,
            Some('k') => out += &path.to_string_lossy(),
            Some(code @ ('f' | 'F' | 'u' | 'U')) => {
                if files.len() > 1 {
                    return Err("This app opens one file at a time.".into());
                }
                out += &files
                    .first()
                    .map(|file| value(file, matches!(code, 'u' | 'U')))
                    .unwrap_or_default();
                opened = !files.is_empty();
            }
            _ => {}
        }
    }
    Ok((out, opened))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_graphical_apps_start() {
        let root = std::env::temp_dir().join(format!("a5os-agent-launch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let write = |name: &str, body: &str| {
            std::fs::write(
                root.join(name),
                format!("[Desktop Entry]\nType=Application\nName=My App\n{body}\n"),
            )
            .unwrap();
        };
        write(
            "many.desktop",
            "Exec=tool --title %c \"two words\" %% $(id) %U\nIcon=x",
        );
        write("one.desktop", "Exec=tool --file=%f %i");
        write("none.desktop", "Exec=tool %k");
        write("shell.desktop", "Exec=sh\nTerminal=true");
        write(
            "term.desktop",
            "Exec=ghostty\nCategories=System;TerminalEmulator;",
        );
        write("gone.desktop", "Exec=tool\nHidden=true");
        write("empty.desktop", "Name=x");
        std::fs::write(
            root.join("link.desktop"),
            "[Desktop Entry]\nType=Link\nURL=https://example.invalid\n",
        )
        .unwrap();
        let directories = [PathBuf::from("/nonexistent"), root.clone()];
        let run = |app: &str, files: &[&str]| command(&directories, app, files);
        let file = root.join("one.desktop").to_string_lossy().into_owned();
        let files = [file.as_str(), "/"];
        assert_eq!(
            run("many.desktop", &files).unwrap(),
            [
                "tool",
                "--title",
                "My App",
                "two words",
                "%",
                "$(id)",
                &format!("file://{file}"),
                "file:///"
            ]
        );
        assert_eq!(
            run("one.desktop", &files[..1]).unwrap(),
            ["tool", &format!("--file={file}")]
        );
        assert_eq!(run("one.desktop", &[]).unwrap(), ["tool", "--file="]);
        assert!(run("none.desktop", &[]).unwrap()[1].ends_with("/none.desktop"));
        for (app, files, error) in [
            ("one.desktop", &files[..], "one file"),
            ("none.desktop", &files[..1], "does not open files"),
            ("many.desktop", &["relative"], "absolute"),
            ("many.desktop", &["/nonexistent"], "existing"),
            ("shell.desktop", &[], "terminal"),
            ("term.desktop", &[], "terminal"),
            ("gone.desktop", &[], "not an app"),
            ("link.desktop", &[], "not an app"),
            ("empty.desktop", &[], "no usable command"),
            ("other.desktop", &[], "not installed"),
            ("../many.desktop", &[], "desktop ID"),
            ("tool", &[], "desktop ID"),
            ("tool; id.desktop", &[], "desktop ID"),
        ] {
            let result = run(app, files).unwrap_err();
            assert!(result.contains(error), "{app}: {result}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
