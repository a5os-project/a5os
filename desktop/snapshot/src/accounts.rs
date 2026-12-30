//! Going back must not bring back an old password, a removed person or a right
//! that someone lost. People, their groups and every password come from the
//! system that is left. Accounts of services come from the snapshot, because
//! its files belong to those numbers.
use crate::{Result, run};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::path::Path;

/// Other things that let someone in, or that a person set up. Copied whole.
const CARRIED: [&str; 6] = [
    "etc/NetworkManager/system-connections",
    "etc/security/opasswd",
    "root/.ssh",
    "var/lib/AccountsService",
    "var/lib/bluetooth",
    "var/lib/fprint",
];
const FILES: [&str; 6] = ["passwd", "shadow", "group", "gshadow", "subuid", "subgid"];

type Line = Vec<String>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Tables([Vec<Line>; 6]);

impl Tables {
    fn read(root: &Path) -> Result<Self> {
        let mut tables = Self::default();
        for (table, name) in tables.0.iter_mut().zip(FILES) {
            *table = match fs::read_to_string(root.join("etc").join(name)) {
                Ok(text) => parse(&text),
                Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
                Err(error) => return Err(format!("/etc/{name}: {error}")),
            };
        }
        Ok(tables)
    }

    /// Whether these files are complete enough to sign in with.
    fn usable(&self) -> bool {
        let [users, shadow, groups, gshadow, ..] = &self.0;
        let named = |table: &[Line], name| table.iter().any(|line| line[0] == name);
        let shaped = |table: &[Line], fields| table.iter().all(|line| line.len() == fields);
        shaped(users, 7)
            && shaped(shadow, 9)
            && shaped(groups, 4)
            && shaped(gshadow, 4)
            && [users, shadow, groups].iter().all(|t| named(t, "root"))
            && users.iter().any(person)
            && users
                .iter()
                .filter(|line| person(line))
                .all(|line| named(shadow, &line[0]))
    }
}

fn parse(text: &str) -> Vec<Line> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.split(':').map(str::to_owned).collect())
        .collect()
}

fn text(table: &[Line]) -> String {
    table.iter().map(|line| line.join(":") + "\n").collect()
}

/// Debian numbers people and their own groups from 1000 to 60000.
fn person(line: &Line) -> bool {
    line.get(2)
        .and_then(|id| id.parse().ok())
        .is_some_and(|id: u32| (1000..=60000).contains(&id))
}

fn names(table: &[Line], people: bool) -> HashSet<&str> {
    let wanted = table.iter().filter(|line| person(line) == people);
    wanted.map(|line| line[0].as_str()).collect()
}

fn index(table: &[Line]) -> HashMap<&str, &Line> {
    table.iter().map(|line| (line[0].as_str(), line)).collect()
}

/// Services and their numbers from the snapshot, people from now. A service that
/// is new since then stays if nothing else uses its number.
fn combine(now: &[Line], then: &[Line]) -> Vec<Line> {
    let people = names(now, true);
    let mut lines: Vec<Line> = then
        .iter()
        .filter(|line| !person(line) && !people.contains(line[0].as_str()))
        .cloned()
        .collect();
    let taken: HashSet<_> = lines
        .iter()
        .flat_map(|line| [line[0].clone(), line[2].clone()])
        .collect();
    lines.extend(
        now.iter()
            .filter(|line| person(line) || !(taken.contains(&line[0]) || taken.contains(&line[2])))
            .cloned(),
    );
    lines
}

/// Today's password, or none. A lock that keeps the old hash could be undone.
fn secret(name: &str, now: &HashMap<&str, &Line>, then: &HashMap<&str, &Line>) -> Option<Line> {
    if let Some(line) = now.get(name) {
        return Some((*line).clone());
    }
    let mut line = (*then.get(name)?).clone();
    if !line[1].is_empty() && !line[1].trim_start_matches(['!', '*']).is_empty() {
        line[1] = "!*".into();
    }
    Some(line)
}

fn members(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').filter(|name| !name.is_empty())
}

fn merge(now: &Tables, then: &Tables) -> Tables {
    let [users, shadow, groups, gshadow, subuid, subgid] = &now.0;
    let [
        old_users,
        old_shadow,
        old_groups,
        old_gshadow,
        old_subuid,
        old_subgid,
    ] = &then.0;
    let new_users = combine(users, old_users);
    let people = names(&new_users, true);
    let services = names(&new_users, false);

    let (secrets, old_secrets) = (index(shadow), index(old_shadow));
    let new_shadow = new_users
        .iter()
        .filter_map(|line| secret(&line[0], &secrets, &old_secrets))
        .collect();

    // Services keep the groups that the snapshot's packages gave them. A person is
    // only in the groups that they are in today.
    let (today, before) = (index(groups), index(old_groups));
    let mut new_groups = combine(groups, old_groups);
    for group in &mut new_groups {
        let name = group[0].as_str();
        let listed =
            |table: &HashMap<&str, &Line>| table.get(name).map_or("", |line| &line[3]).to_owned();
        let (current, old) = (listed(&today), listed(&before));
        let source = if before.contains_key(name) {
            &old
        } else {
            &current
        };
        let list: Vec<_> = members(source)
            .filter(|member| services.contains(member))
            .chain(members(&current).filter(|member| people.contains(member)))
            .collect();
        group[3] = list.join(",");
    }

    let (secrets, old_secrets) = (index(gshadow), index(old_gshadow));
    let new_gshadow = new_groups
        .iter()
        .filter_map(|group| {
            let mut line = secret(&group[0], &secrets, &old_secrets)?;
            if !secrets.contains_key(group[0].as_str()) {
                line[2].clear();
            }
            line[3].clone_from(&group[3]);
            Some(line)
        })
        .collect();

    let ranges = |now: &[Line], then: &[Line]| {
        let known: HashSet<_> = now.iter().map(|line| line[0].as_str()).collect();
        let old = then.iter().filter(|line| {
            services.contains(line[0].as_str()) && !known.contains(line[0].as_str())
        });
        now.iter().chain(old).cloned().collect()
    };
    let (new_subuid, new_subgid) = (ranges(subuid, old_subuid), ranges(subgid, old_subgid));
    Tables([
        new_users,
        new_shadow,
        new_groups,
        new_gshadow,
        new_subuid,
        new_subgid,
    ])
}

/// Bring today's accounts from `now` into the prepared system `then`. Returns false
/// if today's files are damaged. Then the snapshot's accounts stay, and the person
/// has to be told that its passwords count again.
pub fn carry(now: &Path, then: &Path) -> Result<bool> {
    let tables = Tables::read(now)?;
    if !tables.usable() {
        return Ok(false);
    }
    let merged = merge(&tables, &Tables::read(then)?);
    for (table, name) in merged.0.iter().zip(FILES) {
        let path = then.join("etc").join(name);
        // The backup copies of passwd and its like hold old passwords too.
        remove(&then.join("etc").join(format!("{name}-")))?;
        let like = [&path, &now.join("etc").join(name)]
            .into_iter()
            .find_map(|path| fs::metadata(path).ok());
        let Some(like) = like else { continue };
        let new = then.join("etc").join(format!("{name}.a5os-new"));
        remove(&new)?;
        let failed = |error| format!("/etc/{name}: {error}");
        fs::write(&new, "").map_err(failed)?;
        fs::set_permissions(&new, fs::Permissions::from_mode(like.mode() & 0o777))
            .map_err(failed)?;
        chown(&new, Some(like.uid()), Some(like.gid())).map_err(failed)?;
        fs::write(&new, text(table)).map_err(failed)?;
        fs::rename(&new, &path).map_err(failed)?;
    }
    for name in CARRIED {
        let (from, to) = (now.join(name), then.join(name));
        remove(&to)?;
        if fs::symlink_metadata(&from).is_ok() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|error| format!("/{name}: {error}"))?;
            }
            run(
                "cp",
                &[
                    "-a".as_ref(),
                    "--reflink=auto".as_ref(),
                    from.as_os_str(),
                    to.as_os_str(),
                ],
            )?;
        }
    }
    Ok(true)
}

fn remove(path: &Path) -> Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(data) if data.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => return Ok(()),
    };
    result.map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(files: [&str; 6]) -> Tables {
        Tables(files.map(parse))
    }

    fn then() -> Tables {
        tables([
            "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1::/usr/sbin:/usr/sbin/nologin\n\
             colord:x:105:110::/var/lib/colord:/usr/sbin/nologin\nbackup:x:34:34::/var/backups:/bin/sh\n\
             mira:x:1000:1000:Mira:/home/mira:/bin/bash\nolga:x:1001:1001:Olga:/home/olga:/bin/bash\n",
            "root:!:1::::::\ndaemon:*:1::::::\ncolord:!:1::::::\nbackup:$y$OLDSERVICE:1::::::\n\
             mira:$y$OLD:1:0:99999:7:::\nolga:$y$OLGA:1:0:99999:7:::\n",
            "root:x:0:\nsudo:x:27:mira,olga\naudio:x:29:mira,colord\ncolord:x:110:\nlp:x:7:colord\n\
             mira:x:1000:\nolga:x:1001:\n",
            "root:*::\nsudo:$y$GROUP::mira,olga\naudio:*:mira:mira,colord\ncolord:!::\nlp:*::colord\n\
             mira:!::\nolga:!::\n",
            "mira:100000:65536\nolga:165536:65536\n",
            "mira:100000:65536\nolga:165536:65536\n",
        ])
    }

    /// Mira has a new password and lost sudo. Olga is gone. Noor is new and got
    /// Olga's number. The root password was set. colord came back with another number.
    fn now() -> Tables {
        tables([
            "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1::/usr/sbin:/usr/sbin/nologin\n\
             colord:x:106:111::/var/lib/colord:/usr/sbin/nologin\nnewer:x:107:112::/:/usr/sbin/nologin\n\
             clash:x:105:113::/:/usr/sbin/nologin\n\
             mira:x:1000:1000:Mira:/home/mira:/bin/zsh\nnoor:x:1001:1001:Noor:/home/noor:/bin/bash\n",
            "root:$y$ROOT:2::::::\ndaemon:*:1::::::\ncolord:!:2::::::\nnewer:!:2::::::\nclash:!:2::::::\n\
             mira:$y$NEW:2:0:99999:7:::\nnoor:$y$NOOR:2:0:99999:7:::\n",
            "root:x:0:\nsudo:x:27:noor\naudio:x:29:mira\ncolord:x:111:\nnewer:x:112:mira\n\
             mira:x:1000:\nnoor:x:1001:\n",
            "root:*::\nsudo:*::noor\naudio:*::mira\ncolord:!::\nnewer:!::mira\nmira:!::\nnoor:!::\n",
            "mira:100000:65536\nnoor:165536:65536\n",
            "mira:100000:65536\nnoor:165536:65536\n",
        ])
    }

    fn line(table: &[Line], name: &str) -> Option<String> {
        index(table).get(name).map(|line| line.join(":"))
    }

    #[test]
    fn people_passwords_and_groups_stay_current() {
        let Tables([users, shadow, groups, gshadow, subuid, _]) = merge(&now(), &then());
        assert_eq!(line(&shadow, "mira").unwrap(), "mira:$y$NEW:2:0:99999:7:::");
        assert!(line(&users, "mira").unwrap().ends_with("/bin/zsh"));
        for table in [&users, &shadow, &groups, &gshadow, &subuid] {
            assert_eq!(line(table, "olga"), None);
        }
        assert_eq!(
            line(&users, "noor").unwrap(),
            "noor:x:1001:1001:Noor:/home/noor:/bin/bash"
        );
        assert_eq!(line(&groups, "sudo").unwrap(), "sudo:x:27:noor");
        assert_eq!(line(&gshadow, "sudo").unwrap(), "sudo:*::noor");
        assert_eq!(line(&groups, "audio").unwrap(), "audio:x:29:colord,mira");
        assert_eq!(line(&shadow, "root").unwrap(), "root:$y$ROOT:2::::::");
        assert!(!text(&shadow).contains("OLD") && !text(&gshadow).contains("GROUP"));
    }

    #[test]
    fn services_keep_the_numbers_of_the_snapshot() {
        let Tables([users, shadow, groups, ..]) = merge(&now(), &then());
        assert!(
            line(&users, "colord")
                .unwrap()
                .starts_with("colord:x:105:110:")
        );
        assert_eq!(line(&groups, "colord").unwrap(), "colord:x:110:");
        // Newer services stay unless their number is taken.
        assert!(line(&users, "newer").is_some() && line(&users, "clash").is_none());
        assert_eq!(line(&groups, "newer").unwrap(), "newer:x:112:mira");
        // This one was removed since. Its password does not come back with it.
        assert_eq!(line(&shadow, "backup").unwrap(), "backup:!*:1::::::");
        let numbers: Vec<_> = users.iter().map(|line| &line[2]).collect();
        assert_eq!(numbers.len(), numbers.iter().collect::<HashSet<_>>().len());
    }

    #[test]
    fn going_back_and_forth_changes_nothing_for_people() {
        let there = merge(&now(), &then());
        let back = merge(&there, &now());
        for (table, before) in back.0.iter().zip(&now().0) {
            for name in ["root", "mira", "noor", "sudo", "colord"] {
                assert_eq!(line(table, name), line(before, name));
            }
        }
        assert_eq!(merge(&there, &there), there);
    }

    #[test]
    fn damaged_files_are_not_used() {
        assert!(now().usable() && then().usable());
        for (table, damage) in [
            (0, ""),
            (0, "root:x:0:0:root:/root:/bin/bash\n"),
            (0, "root:x:0"),
            (1, ""),
            (1, "root:!:1::::::\n"),
            (2, "\0\0\0"),
        ] {
            let mut tables = now();
            tables.0[table] = parse(damage);
            assert!(!tables.usable(), "table {table} with {damage:?}");
        }
    }
}
