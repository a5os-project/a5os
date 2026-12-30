//! Paths of a system that is not the running one. Its absolute links point into itself.
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Where `path` of the system below `root` really is, or None if it does not exist.
pub fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let parts = |path: &Path| -> Vec<_> {
        path.components()
            .rev()
            .map(|part| part.as_os_str().to_owned())
            .collect()
    };
    let (mut todo, mut at, mut links) = (parts(path), root.to_owned(), 0);
    while let Some(part) = todo.pop() {
        match Path::new(&part).components().next()? {
            Component::RootDir => at = root.to_owned(),
            Component::ParentDir if at != root => drop(at.pop()),
            Component::Normal(name) => {
                let next = at.join(name);
                if fs::symlink_metadata(&next).ok()?.is_symlink() {
                    links += 1;
                    if links > 40 {
                        return None;
                    }
                    todo.extend(parts(&fs::read_link(&next).ok()?));
                } else {
                    at = next;
                }
            }
            _ => {}
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn links_never_leave_the_system() {
        let root = std::env::temp_dir().join(format!("a5os-paths-{}", std::process::id()));
        fs::create_dir_all(root.join("usr/bin")).unwrap();
        fs::write(root.join("usr/bin/dash"), "").unwrap();
        symlink("usr/bin", root.join("bin")).unwrap();
        symlink("/usr/bin/dash", root.join("usr/bin/sh")).unwrap();
        symlink("../../../../usr/bin/sh", root.join("usr/bin/up")).unwrap();
        symlink("loop", root.join("usr/bin/loop")).unwrap();
        for name in ["/bin/sh", "/bin/dash", "bin/up"] {
            assert_eq!(
                inside(&root, Path::new(name)),
                Some(root.join("usr/bin/dash")),
                "{name}"
            );
        }
        for name in ["/bin/loop", "/bin/none", "/etc/passwd"] {
            assert_eq!(inside(&root, Path::new(name)), None, "{name}");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
