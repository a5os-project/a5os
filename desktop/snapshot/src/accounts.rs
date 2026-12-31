//! Going back must not bring back an old password, a removed person or a group that
//! someone lost. People, their groups and every password come from the system that is
//! left. Accounts of services come from the snapshot, because its files belong to
//! those numbers. One that was removed since then returns without any way to sign in.
//!
//! Each line is judged by itself. An odd one never decides about other people.
use crate::paths::inside;
use crate::{Result, run};
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, lchown};
use std::path::Path;

/// Other things that let someone in, or that a person set up. Copied whole.
const CARRIED: [&str; 5] = [
    "etc/NetworkManager/system-connections",
    "etc/security/opasswd",
    "var/lib/AccountsService",
    "var/lib/bluetooth",
    "var/lib/fprint",
];
const FILES: [&str; 6] = ["passwd", "shadow", "group", "gshadow", "subuid", "subgid"];
/// How many fields a line has, and which of them are numbers.
const SHAPES: [(usize, &[usize]); 6] = [
    (7, &[2, 3]),
    (9, &[]),
    (4, &[2]),
    (4, &[]),
    (3, &[]),
    (3, &[]),
];
const LOCKED: &str = "!*";

type Line = Vec<String>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Table {
    lines: Vec<Line>,
    /// Names on lines that cannot be read.
    broken: HashSet<String>,
    /// Comments, and the `+` lines of a directory service.
    other: Vec<String>,
    /// The accounts with number 0. Every system has one, usually called root.
    roots: HashSet<String>,
}

impl Table {
    /// These files can hold any bytes, such as a name in an old encoding. Every byte
    /// becomes one character here and the same byte again in the new file.
    fn parse(data: &[u8], (fields, numbers): (usize, &[usize])) -> Self {
        let text: String = data.iter().map(|byte| char::from(*byte)).collect();
        let mut table = Self::default();
        for row in text.lines().filter(|row| !row.trim().is_empty()) {
            if row.starts_with(['+', '-', '#']) {
                table.other.push(row.to_owned());
                continue;
            }
            let line: Line = row.split(':').map(str::to_owned).collect();
            let name = line[0].clone();
            let good = line.len() == fields
                && !name.is_empty()
                && !row.contains(|c| c < ' ' || c == '\x7f')
                && numbers.iter().all(|at| line[*at].parse::<u32>().is_ok());
            if !good {
                table.broken.insert(name);
            } else if table.get(&name).is_none() {
                table.lines.push(line);
            }
        }
        table
    }

    fn data(&self) -> Vec<u8> {
        let rows = self.lines.iter().map(|line| line.join(":"));
        let text: String = rows
            .chain(self.other.iter().cloned())
            .map(|row| row + "\n")
            .collect();
        text.chars()
            .map(|c| u8::try_from(c).unwrap_or(b'?'))
            .collect()
    }

    fn get(&self, name: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line[0] == name)
    }

    /// A file without any of them is cut off or empty. Then a missing name proves nothing.
    fn whole(&self) -> bool {
        self.roots.iter().any(|name| self.get(name).is_some())
    }

    /// Whether today's file fails to say anything about this name.
    fn silent(&self, name: &str) -> bool {
        self.get(name).is_none() && (self.broken.contains(name) || !self.whole())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Tables([Table; 6]);

impl Tables {
    /// A file that cannot be read counts as empty.
    fn read(root: &Path) -> Self {
        let mut tables = Self::default();
        for ((table, name), shape) in tables.0.iter_mut().zip(FILES).zip(SHAPES) {
            *table = Table::parse(
                &fs::read(root.join("etc").join(name)).unwrap_or_default(),
                shape,
            );
        }
        tables
    }

    /// Learn who has number 0. If today's file names nobody, the snapshot's does.
    fn with_roots(&self, then: &Self) -> Self {
        let mut tables = self.clone();
        for (names, files) in [(0, 0..2), (2, 2..4)] {
            let roots = |from: &Self| -> HashSet<String> {
                let lines = from.0[names].lines.iter();
                lines
                    .filter(|line| line[2] == "0")
                    .map(|line| line[0].clone())
                    .collect()
            };
            let mut known = roots(self);
            if known.is_empty() {
                known = roots(then);
            }
            for table in &mut tables.0[files] {
                table.roots.clone_from(&known);
            }
        }
        tables
    }
}

/// Debian numbers people and their own groups from 1000 to 60000.
fn person(line: &Line) -> bool {
    line[2]
        .parse()
        .is_ok_and(|id: u32| (1000..=60000).contains(&id))
}

fn names(lines: &[Line], people: bool) -> HashSet<String> {
    lines
        .iter()
        .filter(|line| person(line) == people)
        .map(|line| line[0].clone())
        .collect()
}

/// Services and their numbers from the snapshot, people from now. A service that
/// is new since then stays if nothing else uses its name or number.
fn combine(people: Vec<Line>, now: &[Line], then: &[Line]) -> Vec<Line> {
    let known: HashSet<String> = people.iter().map(|line| line[0].clone()).collect();
    let mut lines: Vec<Line> = then
        .iter()
        .filter(|line| !person(line) && !known.contains(&line[0]))
        .cloned()
        .collect();
    let taken: HashSet<_> = lines
        .iter()
        .flat_map(|line| [line[0].clone(), line[2].clone()])
        .collect();
    lines.extend(
        now.iter()
            .filter(|line| !person(line) && !taken.contains(&line[0]) && !taken.contains(&line[2]))
            .cloned(),
    );
    lines.extend(people);
    lines
}

fn locked(line: &Line) -> Line {
    let mut line = line.clone();
    line[1] = LOCKED.into();
    line
}

fn members(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').filter(|name| !name.is_empty())
}

/// The new files, and the people whose password had to come from the snapshot because
/// today's files do not say what it is.
fn merge(now: &Tables, then: &Tables) -> (Tables, Vec<String>) {
    let now = &now.with_roots(then);
    let [users, shadow, groups, gshadow, subuid, subgid] = &now.0;
    let [
        old_users,
        old_shadow,
        old_groups,
        old_gshadow,
        old_subuid,
        old_subgid,
    ] = &then.0;

    // Someone whose own line is unreadable is still there. If the whole file is damaged,
    // the passwords of today tell who is.
    let mut people: Vec<Line> = users
        .lines
        .iter()
        .filter(|line| person(line))
        .cloned()
        .collect();
    let missing = |line: &&Line| {
        let name = &line[0];
        let listed = shadow.get(name).is_some() || shadow.silent(name);
        person(line) && users.silent(name) && (users.broken.contains(name) || listed)
    };
    people.extend(old_users.lines.iter().filter(missing).cloned());
    let mut new_users = combine(people, &users.lines, &old_users.lines);
    for user in new_users.iter_mut().filter(|line| !person(line)) {
        // A password can also be in this file. Never take that from the snapshot.
        user[1] = users
            .get(&user[0])
            .map_or_else(|| "x".into(), |line| line[1].clone());
    }
    let (people, services) = (names(&new_users, true), names(&new_users, false));

    let mut unsure = Vec::new();
    let mut new_shadow = Vec::new();
    for name in new_users.iter().map(|line| &line[0]) {
        let root = shadow.roots.contains(name);
        let exists = people.contains(name) || root || users.get(name).is_some();
        if let Some(line) = shadow.get(name) {
            new_shadow.push(line.clone());
        } else if let Some(old) = old_shadow.get(name) {
            if !exists {
                new_shadow.push(locked(old));
            } else if shadow.silent(name) {
                new_shadow.push(old.clone());
                if people.contains(name) || root {
                    unsure.push(name.clone());
                }
            }
        }
    }

    // Services keep the groups that the snapshot's packages gave them. A person is
    // only in the groups that they are in today.
    let mut own: Vec<Line> = groups
        .lines
        .iter()
        .filter(|line| person(line))
        .cloned()
        .collect();
    let used: HashSet<&String> = new_users
        .iter()
        .filter(|line| person(line))
        .map(|line| &line[3])
        .collect();
    own.extend(
        old_groups
            .lines
            .iter()
            .filter(|line| person(line) && groups.silent(&line[0]) && used.contains(&line[2]))
            .cloned(),
    );
    let mut new_groups = combine(own, &groups.lines, &old_groups.lines);
    for group in &mut new_groups {
        let (today, before) = (groups.get(&group[0]), old_groups.get(&group[0]));
        let list = |line: Option<&Line>| line.map_or_else(String::new, |line| line[3].clone());
        let from_people = if groups.silent(&group[0]) {
            list(before)
        } else {
            list(today)
        };
        let from_services = list(before.or(today));
        let all: Vec<_> = members(&from_services)
            .filter(|name| services.contains(*name))
            .chain(members(&from_people).filter(|name| people.contains(*name)))
            .collect();
        group[3] = all.join(",");
    }
    let own_groups = keep_primary_groups(
        &mut new_users,
        &mut new_groups,
        &groups.lines,
        &old_groups.lines,
    );

    let new_gshadow = new_groups
        .iter()
        .filter_map(|group| {
            let name = &group[0];
            let mut line = match (gshadow.get(name), old_gshadow.get(name)) {
                (Some(line), _) => line.clone(),
                (None, Some(old)) => {
                    let mut line = locked(old);
                    line[2].clear();
                    line
                }
                (None, None) if own_groups.contains(name) => {
                    vec![name.clone(), LOCKED.into(), String::new(), String::new()]
                }
                (None, None) => return None,
            };
            line[3].clone_from(&group[3]);
            Some(line)
        })
        .collect();

    let ranges = |now: &Table, then: &Table| {
        let old = then.lines.iter().filter(|line| {
            now.get(&line[0]).is_none()
                && (services.contains(&line[0])
                    || people.contains(&line[0]) && now.silent(&line[0]))
        });
        now.lines.iter().chain(old).cloned().collect()
    };
    let lines = [
        new_users,
        new_shadow,
        new_groups,
        new_gshadow,
        ranges(subuid, old_subuid),
        ranges(subgid, old_subgid),
    ];
    let mut tables = now.clone();
    for (table, lines) in tables.0.iter_mut().zip(lines) {
        table.lines = lines;
    }
    (tables, unsure)
}

/// A number can belong to another group in the snapshot. Someone whose own group has
/// the number that was once docker's must not end up in docker. Returns new groups.
fn keep_primary_groups(
    users: &mut [Line],
    groups: &mut Vec<Line>,
    now: &[Line],
    then: &[Line],
) -> HashSet<String> {
    let mut made = HashSet::new();
    for user in users.iter_mut().filter(|line| person(line)) {
        let today = now
            .iter()
            .find(|line| line[2] == user[3])
            .map(|line| line[0].clone());
        let there = groups
            .iter()
            .find(|line| line[2] == user[3])
            .map(|line| line[0].clone());
        if there == today {
            continue;
        }
        let same_name = today
            .as_ref()
            .and_then(|name| groups.iter().find(|line| &line[0] == name));
        if let Some(group) = same_name {
            user[3] = group[2].clone();
        } else if there.is_some() {
            let used: HashSet<&String> = groups
                .iter()
                .chain(now)
                .chain(then)
                .map(|line| &line[2])
                .collect();
            let free = (1000..=60000)
                .map(|id: u32| id.to_string())
                .find(|id| !used.contains(id));
            let name = today.unwrap_or_else(|| format!("{}-group", user[0]));
            let Some(free) = free else { continue };
            user[3].clone_from(&free);
            made.insert(name.clone());
            groups.push(vec![name, "x".into(), free, String::new()]);
        }
    }
    made
}

/// What the person has to know afterwards.
#[derive(Debug, Default, PartialEq)]
pub struct Carried {
    /// People whose password is the one from the snapshot.
    pub unsure: Vec<String>,
    /// People whose shell does not exist in the restored system, with that shell.
    pub shells: Vec<(String, String)>,
}

/// Bring today's accounts from `now` into the prepared system `then`. `waiting` lists
/// shells that an earlier return had to replace.
pub fn carry(now: &Path, then: &Path, waiting: &[(String, String)]) -> Result<Carried> {
    let (today, before) = (Tables::read(now), Tables::read(then));
    let (mut merged, unsure) = merge(&today, &before);
    let mut carried = Carried {
        unsure,
        shells: Vec::new(),
    };
    for user in merged.0[0].lines.iter_mut().filter(|line| person(line)) {
        let bash = ["/bin/bash", "/bin/sh"]
            .into_iter()
            .find(|shell| inside(then, Path::new(shell)).is_some());
        let wish = waiting
            .iter()
            .find(|(name, _)| *name == user[0])
            .map(|(_, shell)| shell.clone());
        let wish = wish
            .filter(|_| Some(user[6].as_str()) == bash)
            .unwrap_or_else(|| user[6].clone());
        if inside(then, Path::new(&wish)).is_some() || wish.is_empty() {
            user[6] = wish;
        } else if let Some(bash) = bash {
            carried.shells.push((user[0].clone(), wish));
            user[6] = bash.into();
        }
    }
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
        fs::write(&new, table.data()).map_err(failed)?;
        fs::rename(&new, &path).map_err(failed)?;
    }
    for name in CARRIED {
        replace(&now.join(name), &then.join(name))?;
    }
    keys(now, then, &today.0[0], &merged.0[0])?;
    Ok(carried)
}

/// SSH keys open a door without a password. Everyone whose home folder goes back gets
/// the keys of today, and an account that was removed since then gets none.
fn keys(now: &Path, then: &Path, today: &Table, users: &Table) -> Result<()> {
    for user in &users.lines {
        let Some(home) =
            inside(then, Path::new(&user[5])).filter(|home| home != then && home.is_dir())
        else {
            continue;
        };
        let from = today
            .get(&user[0])
            .and_then(|line| inside(now, Path::new(&line[5])))
            .map_or_else(|| now.join("nonexistent"), |home| home.join(".ssh"));
        replace(&from, &home.join(".ssh"))?;
        if let (Ok(uid), Ok(gid)) = (user[2].parse(), user[3].parse()) {
            own(&home.join(".ssh"), uid, gid);
        }
    }
    Ok(())
}

/// A service can have another number in the snapshot.
fn own(path: &Path, uid: u32, gid: u32) {
    let _ = lchown(path, Some(uid), Some(gid));
    if fs::symlink_metadata(path).is_ok_and(|data| data.is_dir()) {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            own(&entry.path(), uid, gid);
        }
    }
}

fn replace(from: &Path, to: &Path) -> Result<()> {
    remove(to)?;
    if fs::symlink_metadata(from).is_err() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    run(
        "cp",
        &[
            "-a".as_ref(),
            "--reflink=auto".as_ref(),
            from.as_os_str(),
            to.as_os_str(),
        ],
    )
    .map(drop)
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

    impl Table {
        fn data_text(&self) -> String {
            String::from_utf8(self.data()).unwrap()
        }
    }

    fn tables(files: [&str; 6]) -> Tables {
        let mut tables = Tables::default();
        for ((table, text), shape) in tables.0.iter_mut().zip(files).zip(SHAPES) {
            *table = Table::parse(text.as_bytes(), shape);
        }
        tables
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

    fn line(table: &Table, name: &str) -> Option<String> {
        table.get(name).map(|line| line.join(":"))
    }

    #[test]
    fn people_passwords_and_groups_stay_current() {
        let Tables([users, shadow, groups, gshadow, subuid, _]) = merge(&now(), &then()).0;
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
        assert!(!shadow.data_text().contains("OLD") && !gshadow.data_text().contains("GROUP"));
    }

    #[test]
    fn services_keep_the_numbers_of_the_snapshot() {
        let Tables([users, shadow, groups, ..]) = merge(&now(), &then()).0;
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
        let numbers: Vec<_> = users.lines.iter().map(|line| &line[2]).collect();
        assert_eq!(numbers.len(), numbers.iter().collect::<HashSet<_>>().len());
    }

    #[test]
    fn going_back_and_forth_changes_nothing_for_people() {
        let there = merge(&now(), &then()).0;
        let back = merge(&there, &now()).0;
        for (table, before) in back.0.iter().zip(&now().0) {
            for name in ["root", "mira", "noor", "sudo", "colord"] {
                assert_eq!(line(table, name), line(before, name));
            }
        }
        assert_eq!(merge(&there, &there).0, there);
    }

    /// Someone who left stays away, whatever the account with number 0 is called.
    #[test]
    fn root_can_have_another_name() {
        let (mut today, mut before) = (now(), then());
        for table in today.0.iter_mut().chain(&mut before.0) {
            for line in table.lines.iter_mut().filter(|line| line[0] == "root") {
                line[0] = "admin".into();
            }
        }
        let (tables, unsure) = merge(&today, &before);
        assert!(unsure.is_empty());
        for table in &tables.0 {
            assert_eq!(line(table, "olga"), None);
        }
        assert_eq!(tables.0[2].get("sudo").unwrap()[3], "noor");
        assert!(line(&tables.0[1], "admin").unwrap().contains("ROOT"));
        // Without today's names, the snapshot tells who that is.
        today.0[0] = Table::default();
        assert_eq!(line(&merge(&today, &before).0.0[1], "olga"), None);
        today.0[1] = Table::default();
        let unsure = merge(&today, &before).1;
        assert_eq!(unsure, ["admin", "mira", "olga"]);
    }

    #[test]
    fn damaged_files_only_count_for_what_they_do_not_say() {
        // Without today's passwords, the old ones have to do, and the person is told.
        let mut damaged = now();
        damaged.0[1] = Table::parse(b"mira:$y$NEW:2:0:99999:7:::\n", SHAPES[1]);
        let (tables, unsure) = merge(&damaged, &then());
        assert_eq!(unsure, ["root"]);
        assert!(tables.0[1].get("mira").unwrap()[1].contains("NEW"));
        damaged.0[1] = Table::default();
        let (tables, unsure) = merge(&damaged, &then());
        assert_eq!(unsure, ["root", "mira"]);
        assert!(
            tables.0[0].get("olga").is_none(),
            "today's people are known"
        );
        // An empty passwd. Today's passwords tell who is still there.
        let mut damaged = now();
        damaged.0[0] = Table::default();
        let (tables, unsure) = merge(&damaged, &then());
        assert!(unsure.is_empty() && tables.0[0].get("olga").is_none());
        assert!(
            tables.0[0].get("mira").is_some()
                && tables.0[1].get("mira").unwrap()[1].contains("NEW")
        );
        // Nothing at all. Then everyone from the snapshot can sign in again.
        let (tables, unsure) = merge(&Tables::default(), &then());
        assert_eq!(unsure, ["root", "mira", "olga"]);
        assert_eq!(tables.0[2].get("sudo").unwrap()[3], "mira,olga");
        // One damaged group does not empty it, and does not touch the others.
        let mut damaged = now();
        damaged.0[2].lines.retain(|line| line[0] != "audio");
        damaged.0[2].broken.insert("audio".into());
        let (tables, _) = merge(&damaged, &then());
        assert_eq!(tables.0[2].get("audio").unwrap()[3], "colord,mira");
        assert_eq!(tables.0[2].get("sudo").unwrap()[3], "noor");
    }
}

/// The same rules, through the files as they lie on a disk.
#[cfg(test)]
mod files {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Systems(PathBuf);

    impl Drop for Systems {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const NAMES: [&str; 4] = ["passwd", "shadow", "group", "gshadow"];
    const NOW: [&str; 4] = [
        "root:x:0:0:root:/root:/bin/bash\nmira:x:1000:1000::/home/mira:/bin/bash\n",
        "root:!:1::::::\nmira:$y$NEW:2:0:99999:7:::\n",
        "root:x:0:\nsudo:x:27:mira\nmira:x:1000:\n",
        "root:*::\nsudo:*::mira\nmira:!::\n",
    ];
    const THEN: [&str; 4] = [
        "root:x:0:0:root:/root:/bin/bash\ngit:x:990:990::/var/lib/git:/bin/bash\n\
         mira:x:1000:1000::/home/mira:/bin/bash\nolga:x:1001:1001::/home/olga:/bin/bash\n",
        "root:!:1::::::\ngit::1::::::\nmira:$y$OLD:1:0:99999:7:::\nolga:$y$OLGA:1:0:99999:7:::\n",
        "root:x:0:\nsudo:x:27:mira,olga\ndocker:x:995:olga\ngit:x:990:\nmira:x:1000:\nolga:x:1001:\n",
        "root:*::\nsudo:*::mira,olga\ndocker:!::olga\ngit:::\nmira:!::\nolga:!::\n",
    ];

    impl Systems {
        fn new(now: [&str; 4], then: [&str; 4]) -> Self {
            static NUMBER: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "a5os-accounts-{}-{}",
                std::process::id(),
                NUMBER.fetch_add(1, Ordering::Relaxed)
            );
            let this = Self(std::env::temp_dir().join(name));
            for (system, files) in [("now", now), ("then", then)] {
                fs::create_dir_all(this.0.join(system).join("etc")).unwrap();
                fs::create_dir_all(this.0.join(system).join("bin")).unwrap();
                fs::write(this.0.join(system).join("bin/bash"), "").unwrap();
                for (file, text) in NAMES.iter().zip(files) {
                    fs::write(this.0.join(system).join("etc").join(file), text).unwrap();
                }
            }
            this
        }

        fn put(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn carry(&self) {
            carry(&self.0.join("now"), &self.0.join("then"), &[]).unwrap();
        }

        fn line(&self, file: &str, name: &str) -> Option<String> {
            let text = fs::read(self.0.join("then/etc").join(file)).unwrap();
            let text = String::from_utf8_lossy(&text).into_owned();
            text.lines()
                .find(|line| line.starts_with(&format!("{name}:")))
                .map(str::to_owned)
        }
    }

    #[test]
    fn an_odd_line_never_brings_old_passwords_back() {
        for (file, odd) in [
            (0, "+\n"),
            (0, "# note\n"),
            (0, "broken:x\n"),
            (1, "daemon:*\n"),
            (1, "+\n"),
            (2, "# note\n"),
            (3, "x\n"),
        ] {
            let mut now = NOW.map(str::to_owned);
            now[file] = format!("{odd}{}", now[file]);
            let systems = Systems::new([&now[0], &now[1], &now[2], &now[3]], THEN);
            systems.carry();
            assert!(
                systems.line("shadow", "mira").unwrap().contains("$y$NEW"),
                "{odd:?} in {}",
                NAMES[file]
            );
            assert_eq!(
                systems.line("passwd", "olga"),
                None,
                "{odd:?} in {}",
                NAMES[file]
            );
            assert_eq!(
                systems.line("group", "sudo").unwrap(),
                "sudo:x:27:mira",
                "{odd:?} in {}",
                NAMES[file]
            );
        }
    }

    #[test]
    fn a_short_line_in_the_snapshot_is_skipped() {
        for file in 0..4 {
            let mut then = THEN.map(str::to_owned);
            then[file] = format!("short\n:\n{}", then[file]);
            let systems = Systems::new(NOW, [&then[0], &then[1], &then[2], &then[3]]);
            systems.carry();
            assert!(systems.line("shadow", "mira").unwrap().contains("$y$NEW"));
            assert!(systems.line("passwd", "git").is_some());
        }
    }

    #[test]
    fn a_name_in_another_encoding_survives() {
        let mut passwd = NOW[0].as_bytes().to_vec();
        passwd.extend(b"jo:x:1002:1002:J\xf8rgen:/home/jo:/bin/bash\n");
        passwd.extend("asa:x:1003:1003:Åsa:/home/asa:/bin/bash\n".as_bytes());
        let systems = Systems::new(NOW, THEN);
        fs::write(systems.0.join("now/etc/passwd"), &passwd).unwrap();
        systems.carry();
        let text = fs::read(systems.0.join("then/etc/passwd")).unwrap();
        assert!(text.windows(7).any(|part| part == b"J\xf8rgen:"));
        assert!(systems.line("passwd", "asa").unwrap().contains(":Åsa:"));
    }

    #[test]
    fn a_service_that_was_removed_returns_locked() {
        let systems = Systems::new(NOW, THEN);
        systems.put("then/var/lib/git/.ssh/authorized_keys", "ssh-ed25519 OLD");
        systems.carry();
        assert_eq!(
            systems
                .line("shadow", "git")
                .unwrap()
                .split(':')
                .nth(1)
                .unwrap(),
            "!*"
        );
        assert_eq!(
            systems
                .line("gshadow", "git")
                .unwrap()
                .split(':')
                .nth(1)
                .unwrap(),
            "!*"
        );
        assert!(!systems.0.join("then/var/lib/git/.ssh").exists());
    }

    #[test]
    fn a_service_has_the_keys_of_today() {
        let git = "git:x:990:990::/var/lib/git:/bin/bash\n";
        let now = [
            &format!("{}{git}", NOW[0]),
            &format!("{}git:!:1::::::\n", NOW[1]),
            NOW[2],
            NOW[3],
        ];
        let systems = Systems::new(now, THEN);
        systems.put(
            "then/var/lib/git/.ssh/authorized_keys",
            "ssh-ed25519 REVOKED",
        );
        systems.put("now/var/lib/git/.ssh/authorized_keys", "ssh-ed25519 TODAY");
        systems.carry();
        let keys =
            fs::read_to_string(systems.0.join("then/var/lib/git/.ssh/authorized_keys")).unwrap();
        assert_eq!(keys, "ssh-ed25519 TODAY");
    }

    #[test]
    fn a_reused_group_number_gives_no_right() {
        // The docker group is gone, and its number now belongs to Mira's own group.
        let now = [
            "root:x:0:0:root:/root:/bin/bash\nmira:x:1000:995::/home/mira:/bin/bash\n",
            NOW[1],
            "root:x:0:\nsudo:x:27:mira\nartists:x:995:\n",
            "root:*::\nsudo:*::mira\nartists:!::\n",
        ];
        let systems = Systems::new(now, THEN);
        systems.carry();
        let number = systems
            .line("passwd", "mira")
            .unwrap()
            .split(':')
            .nth(3)
            .unwrap()
            .to_owned();
        assert_eq!(systems.line("group", "docker").unwrap(), "docker:x:995:");
        assert_ne!(number, "995");
        assert_eq!(
            systems.line("group", "artists").unwrap(),
            format!("artists:x:{number}:")
        );
    }

    #[test]
    fn a_shell_that_does_not_exist_yet_becomes_bash_until_it_does() {
        let now = [
            &NOW[0].replace("/home/mira:/bin/bash", "/home/mira:/usr/bin/fish"),
            NOW[1],
            NOW[2],
            NOW[3],
        ];
        let systems = Systems::new(now, THEN);
        systems.carry();
        assert!(
            systems
                .line("passwd", "mira")
                .unwrap()
                .ends_with(":/bin/bash")
        );
        // A shell behind an absolute link, as Debian's alternatives make them, does exist.
        let systems = Systems::new(now, THEN);
        systems.put("then/usr/bin/fish-real", "");
        fs::create_dir_all(systems.0.join("then/etc/alternatives")).unwrap();
        std::os::unix::fs::symlink(
            "/usr/bin/fish-real",
            systems.0.join("then/etc/alternatives/fish"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            "/etc/alternatives/fish",
            systems.0.join("then/usr/bin/fish"),
        )
        .unwrap();
        systems.carry();
        assert!(
            systems
                .line("passwd", "mira")
                .unwrap()
                .ends_with(":/usr/bin/fish")
        );
    }

    #[test]
    fn the_own_shell_returns_with_the_system_that_has_it() {
        // Mira went back earlier, which replaced fish. This system has it again.
        let systems = Systems::new(NOW, THEN);
        systems.put("then/usr/bin/fish", "");
        let (now, then) = (systems.0.join("now"), systems.0.join("then"));
        let waiting = [("mira".to_owned(), "/usr/bin/fish".to_owned())];
        assert_eq!(carry(&now, &then, &waiting).unwrap(), Carried::default());
        assert!(
            systems
                .line("passwd", "mira")
                .unwrap()
                .ends_with(":/usr/bin/fish")
        );
        // Going back once more without it keeps the wish.
        let systems = Systems::new(NOW, THEN);
        let (now, then) = (systems.0.join("now"), systems.0.join("then"));
        assert_eq!(carry(&now, &then, &waiting).unwrap().shells, waiting);
    }
}
