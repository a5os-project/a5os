//! Check the installed A5OS session mode for GNOME Shell 51 and its parts.
use serde_json::Value;
use std::{env, error::Error, fs, path::Path};

// The package installs this file as it is. GNOME's own user mode supplies
// everything that it leaves out, including the light, dark and high-contrast
// resources that the components style on top of.
const MODE: &str = include_str!("../../../packages/a5os-session/a5os.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn components(mode: &Value) -> impl Iterator<Item = &str> {
    let ids = mode["enabledExtensions"].as_array().into_iter().flatten();
    // The lock decoration runs only while locked, never from this mode.
    ids.filter_map(Value::as_str).chain(["lock@a5os"])
}

fn read(path: &Path) -> Result<Value> {
    let data = fs::read(path).map_err(|e| format!("Missing {}: {e}", path.display()))?;
    Ok(serde_json::from_slice(&data)?)
}

fn verify(shell: &Path) -> Result<()> {
    let mode: Value = serde_json::from_str(MODE)?;
    if read(&shell.join("modes/a5os.json"))? != mode {
        return Err("The A5OS session mode has changed".into());
    }
    for id in components(&mode) {
        let dir = shell.join("extensions").join(id);
        let meta = read(&dir.join("metadata.json"))?;
        if meta["uuid"] != id
            || !meta["shell-version"]
                .as_array()
                .is_some_and(|v| v.iter().any(|s| s == "51"))
            || !dir.join("extension.js").is_file()
        {
            return Err(format!("Missing or incompatible GNOME 51 component {id}").into());
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, shell] if cmd == "verify" => verify(Path::new(shell)),
        _ => Err("Usage: session verify GNOME_SHELL_DIR".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mode_extends_the_gnome_user_mode() {
        let mode: Value = serde_json::from_str(MODE).unwrap();
        assert_eq!(mode["parentMode"], "user");
        // A5OS Welcome greets new accounts instead of the GNOME tour.
        assert_eq!(mode["showWelcomeDialog"], false);
        let ids: Vec<_> = components(&mode).collect();
        let listed = mode["enabledExtensions"].as_array().unwrap();
        assert_eq!(ids.len(), listed.len() + 1);
        // Only our own parts. Lumen kept its name. It is also in the personal list,
        // which GNOME ignores after a crash.
        let ours = |id: &&str| id.ends_with("@a5os") || *id == "lumen@local";
        assert!(ids.iter().all(ours));
        assert!(ids.contains(&"lumen@local"));
        assert!(!listed.contains(&json!("lock@a5os")));
    }

    #[test]
    fn verify_requires_the_mode_and_matching_components() {
        let root = env::temp_dir().join(format!("a5os-session-{}", std::process::id()));
        let file = root.join("modes/a5os.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mode: Value = serde_json::from_str(MODE).unwrap();
        for id in components(&mode) {
            let dir = root.join("extensions").join(id);
            fs::create_dir_all(&dir).unwrap();
            let metadata = json!({"uuid": id, "shell-version": ["51"]});
            fs::write(dir.join("metadata.json"), metadata.to_string()).unwrap();
            fs::write(dir.join("extension.js"), "").unwrap();
        }
        assert!(verify(&root).is_err());
        for damaged in ["", "{}", r#"{"parentMode":"user","enabledExtensions":[]}"#] {
            fs::write(&file, damaged).unwrap();
            assert!(verify(&root).is_err());
        }
        fs::write(&file, MODE).unwrap();
        verify(&root).unwrap();
        let lock = root.join("extensions/lock@a5os");
        fs::remove_file(lock.join("extension.js")).unwrap();
        assert!(verify(&root).is_err());
        fs::write(lock.join("extension.js"), "").unwrap();
        for metadata in [
            json!({"uuid":"lock@a5os","shell-version":["50"]}),
            json!({"uuid":"other@a5os","shell-version":["51"]}),
            json!({"uuid":"lock@a5os","shell-version":"51"}),
        ] {
            fs::write(lock.join("metadata.json"), metadata.to_string()).unwrap();
            assert!(verify(&root).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
