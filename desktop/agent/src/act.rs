//! The tools that read and use an app's own interface.
use crate::atspi::{Area, Bus, Fault, Snapshot};
use crate::desktop::{Desktop, Place, Watching, hold};
use crate::launch;
use crate::tree::{self, Id, Item, Node, Refs, quote, role, state};
use crate::wake::Wake;
use rustix::event::{PollFd, PollFlags, poll};
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAYBE: &str =
    "The app did not answer, so the press may have happened. Read the tree before you try again.";
const PIXELS: &str = "Use capture and click instead.";
const SECRET: &str = "hides its text. Ask the user to type it themselves with agent-view";

/// Checked arguments of one call.
pub struct Args<'a>(pub &'a Map<String, Value>);

impl<'a> Args<'a> {
    pub fn text(&self, name: &str) -> Option<&'a str> {
        self.0.get(name)?.as_str()
    }
    pub fn number(&self, name: &str) -> Option<u64> {
        self.0.get(name)?.as_u64()
    }
    fn flag(&self, name: &str) -> bool {
        self.0.get(name).and_then(Value::as_bool).unwrap_or(false)
    }
    fn millis(&self, default: u64) -> Duration {
        Duration::from_millis(self.number("timeout_ms").unwrap_or(default))
    }
    fn need(&self, names: &[&str]) -> Result<(), String> {
        if names.iter().any(|name| self.0.contains_key(*name)) {
            return Ok(());
        }
        Err(format!("Missing {}.", names.join(" or ")))
    }
}

pub struct Session {
    pub desktop: Desktop,
    pub wake: Arc<Wake>,
    /// The request being answered, so that only its own cancellation stops it.
    pub request: String,
    pub launchers: Vec<PathBuf>,
    bus: Option<Rc<Bus>>,
    lock: PathBuf,
    refs: Refs,
}

impl Session {
    pub fn new(desktop: Desktop, wake: Arc<Wake>, launchers: Vec<PathBuf>) -> Self {
        let (request, refs) = (String::new(), Refs::default());
        Self {
            desktop,
            wake,
            request,
            launchers,
            bus: None,
            lock: PathBuf::new(),
            refs,
        }
    }

    fn bus(&mut self) -> Result<Rc<Bus>, String> {
        if let Some(bus) = self.bus.as_ref().filter(|bus| !bus.closed()) {
            return Ok(bus.clone());
        }
        let (address, lock) = self.desktop.bus()?;
        let bus = Rc::new(Bus::connect(
            &address,
            self.desktop.unit().as_deref(),
            self.wake.clone(),
        )?);
        self.lock = lock;
        self.bus = Some(bus.clone());
        Ok(bus)
    }

    fn read(&self, bus: &Bus, window: Option<&str>) -> Result<Snapshot, String> {
        let found = bus.windows(window, &self.request)?;
        self.wake.check(&self.request)?;
        Ok(found)
    }

    pub fn tree(&mut self, args: &Args) -> Result<String, String> {
        let bus = self.bus()?;
        let window = args.text("window");
        let mut found = match args.text("root") {
            Some(name) => self.below(&bus, name)?,
            None => self.read(&bus, window)?,
        };
        let interactive = args.flag("interactive");
        let items: Vec<_> = found
            .windows
            .iter()
            .map(|node| Item::new(node, interactive))
            .collect();
        let max = args.number("max_lines").unwrap_or(200) as usize;
        let mut lines = tree::render(&items, max, &mut self.refs);
        if args.text("root").is_none() {
            let blind = |title: &str| {
                format!(
                    "window {} has no accessible content. Use capture.",
                    quote(title, 80)
                )
            };
            let empty = found
                .windows
                .iter()
                .filter(|node| Item::new(node, false).children.is_empty());
            lines.extend(empty.map(|node| blind(&node.name)));
            let title = window.unwrap_or_default().to_lowercase();
            for place in self.desktop.places()? {
                let known = found
                    .windows
                    .iter()
                    .any(|node| node.name.trim() == place.title.trim());
                if !known && place.title.to_lowercase().contains(&title) {
                    lines.push(blind(&place.title));
                }
            }
        }
        lines.append(&mut found.notes);
        if lines.is_empty() {
            return Err("No matching window. Call windows for the open ones.".into());
        }
        Ok(lines.join("\n"))
    }

    pub fn find(&mut self, args: &Args) -> Result<String, String> {
        args.need(&["name", "role"])?;
        let bus = self.bus()?;
        let found = match args.text("root") {
            Some(name) => self.below(&bus, name)?,
            None => self.read(&bus, args.text("window"))?,
        };
        let mut matches = matching(&found.windows, args.text("name"), args.text("role"));
        matches.retain(|found| found.exact || !args.flag("exact"));
        matches.sort_by_key(|found| !found.exact);
        let limit = args.number("limit").unwrap_or(10) as usize;
        let mut lines: Vec<_> = matches
            .iter()
            .take(limit)
            .map(|found| found.line(&mut self.refs))
            .collect();
        if matches.len() > limit {
            lines.push(format!(
                "… {} more matches. Add role or window, or raise limit.",
                matches.len() - limit
            ));
        }
        if lines.is_empty() {
            lines.push("No match. Lists expose only the rows they have drawn, so scroll or search in the app.".into());
        }
        lines.extend(found.notes);
        Ok(lines.join("\n"))
    }

    /// Reads the element behind a ref and refuses if it is no longer the same.
    fn current(&mut self, bus: &Bus, name: &str) -> Result<Node, String> {
        Ok(self.below(bus, name)?.windows.remove(0))
    }

    fn below(&mut self, bus: &Bus, name: &str) -> Result<Snapshot, String> {
        let was = self.refs.get(name)?;
        let found = bus
            .below(&was.id, &self.request)
            .map_err(|fault| match fault {
                Fault::Gone => format!("{name} no longer exists. Read the tree again."),
                Fault::Silent => "The app stopped responding.".into(),
                Fault::Other(error) => error,
            })?;
        let node = &found.windows[0];
        if (node.role, &node.name) != (was.role, &was.name) {
            let was = Node {
                role: was.role,
                name: was.name,
                states: u64::MAX,
                ..Node::default()
            };
            let title =
                |node: &Node| format!("{} {}", tree::role_name(node.role), quote(&node.name, 80));
            return Err(format!(
                "{name} was {} and is now {}. Read the tree again.",
                title(&was),
                title(node)
            ));
        }
        if !node.is(state::SHOWING) {
            return Err(format!("{name} is hidden. Read the tree again."));
        }
        Ok(found)
    }

    /// The one element to act on. Never guesses between several.
    fn target(
        &mut self,
        bus: &Bus,
        found: &Snapshot,
        args: &Args,
        field: bool,
    ) -> Result<Node, String> {
        args.need(&["ref", "name"])?;
        if let Some(name) = args.text("ref") {
            let node = self.current(bus, name)?;
            return if node.enabled() {
                Ok(node)
            } else {
                Err(format!("{name} is disabled."))
            };
        }
        let title = args.text("window").map(str::to_lowercase);
        let windows: Vec<_> = found
            .windows
            .iter()
            .filter(|node| {
                title
                    .as_ref()
                    .is_none_or(|title| node.name.to_lowercase().contains(title))
            })
            .cloned()
            .collect();
        let (name, wanted) = (args.text("name").unwrap_or_default(), args.text("role"));
        let mut matches = matching(&windows, Some(name), wanted);
        let usable = |node: &Node| {
            node.name == name
                && if field {
                    node.is(state::EDITABLE)
                } else {
                    node.control()
                }
        };
        let exact: Vec<_> = matches.iter().filter(|found| usable(found.node)).collect();
        let ready: Vec<_> = exact.iter().filter(|found| found.node.enabled()).collect();
        if let [only] = ready[..] {
            return Ok(only.node.clone());
        }
        let problem = match (ready.len(), exact.len()) {
            (0, 0) => format!(
                "No {} is named exactly {}.",
                if field { "text field" } else { "control" },
                quote(name, 80)
            ),
            (0, _) => format!("{} is disabled.", quote(name, 80)),
            (count, _) => format!(
                "{count} controls are named {}. Use a ref, role or window.",
                quote(name, 80)
            ),
        };
        if ready.len() > 1 {
            matches.retain(|found| usable(found.node));
        }
        matches.sort_by_key(|found| !found.exact);
        let near = matches
            .iter()
            .take(10)
            .map(|found| found.line(&mut self.refs));
        let lines = std::iter::once(problem).chain(near);
        Err(lines
            .chain(found.notes.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n"))
    }

    pub fn press(&mut self, args: &Args) -> Result<String, String> {
        let bus = self.bus()?;
        let before = self.read(&bus, None)?;
        let node = self.target(&bus, &before, args, false)?;
        let _lock = hold(&self.lock)?;
        let listening = bus.listen();
        let seen = self.wake.events();
        let title = tree::line(&node, &mut self.refs);
        let how = match node.pressable() {
            Some((id, index)) => match bus.act(id, index) {
                Ok(true) => "its own action",
                Ok(false) => return Err(format!("{title} refused the press.")),
                Err(Fault::Gone) => {
                    return Err(format!("{title} no longer exists. Nothing was pressed."));
                }
                Err(Fault::Silent) => return Err(MAYBE.into()),
                Err(Fault::Other(error)) => return Err(error),
            },
            None => self.press_with_keys(&bus, &node, &title)?,
        };
        self.settle(seen)?;
        drop(listening);
        let after = self.read(&bus, None)?;
        let mut lines = vec![format!("Pressed {title} with {how}.")];
        if after.notes.is_empty() {
            lines.extend(tree::changes(
                &before.windows,
                &after.windows,
                &mut self.refs,
            ));
            if lines.len() == 1 {
                lines.push("Nothing visible to accessibility changed.".into());
            }
        } else {
            // Comparing with half a tree would report open windows as closed.
            lines.extend(after.notes);
            lines.push("Read the tree again to see the result.".into());
        }
        Ok(lines.join("\n"))
    }

    /// Lets an app react: up to 500 ms for a first event, then 100 ms of quiet.
    fn settle(&self, seen: u64) -> Result<(), String> {
        let start = Instant::now();
        let last = start + Duration::from_secs(2);
        let mut more = self
            .wake
            .wait(&self.request, seen, start + Duration::from_millis(500))?;
        while more && Instant::now() < last {
            let seen = self.wake.events();
            let quiet = Instant::now() + Duration::from_millis(100);
            more = self.wake.wait(&self.request, seen, quiet.min(last))?;
        }
        Ok(())
    }

    /// GTK gives rows and check buttons no action. It also leaves padding out of
    /// the positions it reports, so a click could land on a neighbor. Keyboard
    /// focus is exact, because the control itself confirms it.
    fn press_with_keys(&self, bus: &Bus, node: &Node, title: &str) -> Result<&'static str, String> {
        self.focus(bus, node, title)?;
        if node.is(state::EDITABLE) {
            return Ok("keyboard focus");
        }
        let (key, how) = match node.role {
            role::LIST_ITEM | role::MENU_ITEM | role::TABLE_ROW | role::TREE_ITEM => {
                ("Return", "Return")
            }
            _ => ("space", "the space bar"),
        };
        self.desktop.screen("key", &[key])?;
        Ok(how)
    }

    fn focused(&self, bus: &Bus, id: &Id) -> bool {
        bus.states(id)
            .is_ok_and(|states| states >> state::FOCUSED & 1 == 1)
    }

    /// Gives a control keyboard focus and checks that it has it.
    fn focus(&self, bus: &Bus, node: &Node, title: &str) -> Result<(), String> {
        let gone = |_| format!("{title} no longer exists. Nothing was pressed.");
        let above = bus.above(&node.id).map_err(gone)?;
        let (window, _) = above
            .last()
            .ok_or_else(|| format!("{title} is a window."))?;
        let window = bus.element(window, &self.request).map_err(gone)?;
        let place = self.place(bus, &window)?;
        self.desktop.screen("focus", &[&place.id.to_string()])?;
        if self.focused(bus, &node.id) {
            return Ok(());
        }
        let seen = self.wake.events();
        if bus.grab_focus(&node.id).is_ok() {
            self.wake.wait(
                &self.request,
                seen,
                Instant::now() + Duration::from_millis(300),
            )?;
            if self.focused(bus, &node.id) {
                return Ok(());
            }
        }
        if !node.is(state::FOCUSABLE) {
            return Err(format!(
                "{title} has no press action and takes no focus. {PIXELS}"
            ));
        }
        let mut at = deepest_focus(&window);
        let mut stuck = 0;
        for _ in 0..80 {
            for key in self.toward(bus, node, &above, at.as_ref())? {
                let seen = self.wake.events();
                self.desktop.screen("key", &[key])?;
                self.wake.wait(
                    &self.request,
                    seen,
                    Instant::now() + Duration::from_millis(150),
                )?;
            }
            if self.focused(bus, &node.id) {
                return Ok(());
            }
            let now = self
                .wake
                .focus()
                .map(|(bus, path)| Id { bus, path })
                .filter(|id| id.bus == node.id.bus);
            stuck = if now == at { stuck + 1 } else { 0 };
            if stuck == 3 {
                break;
            }
            at = now;
        }
        Err(format!(
            "The keyboard did not reach {title}. Focus may have moved, but nothing was pressed. {PIXELS}"
        ))
    }

    /// The next keys on the way to a control.
    fn toward(
        &self,
        bus: &Bus,
        node: &Node,
        above: &[(Id, u32)],
        at: Option<&Id>,
    ) -> Result<&'static [&'static str], String> {
        let Some(at) = at else {
            return Ok(&["Tab"]);
        };
        let here = bus.above(at).unwrap_or_default();
        let list = above
            .iter()
            .position(|(_, role)| role::LISTS.contains(role));
        if let Some(list) = list {
            let id = &above[list].0;
            if at == id {
                return Ok(&["ctrl+Down"]);
            }
            if let Some(level) = here.iter().position(|(other, _)| other == id) {
                let row = if list == 0 {
                    &node.id
                } else {
                    &above[list - 1].0
                };
                let current = if level == 0 { at } else { &here[level - 1].0 };
                let rows = bus.children(id).unwrap_or_default();
                let index = |id: &Id| rows.iter().position(|row| row == id);
                // Control moves focus without selecting the rows on the way. A
                // list view acts on its selection, so there it has to follow.
                return Ok(match (index(row) < index(current), node.view_item) {
                    (true, false) => &["ctrl+Up"],
                    (false, false) => &["ctrl+Down"],
                    (true, true) => &["Up"],
                    (false, true) => &["Down"],
                });
            }
        }
        if here.iter().any(|(_, role)| role::LISTS.contains(role)) {
            // Tab would select each row of this other list in turn.
            return Ok(&["ctrl+End", "Tab"]);
        }
        let current = bus.element(at, &self.request).ok();
        Ok(match current {
            Some(current) if current.role == role::TERMINAL => {
                return Err(format!("A terminal has keyboard focus. {PIXELS}"));
            }
            // Tab would become part of the text.
            Some(current) if current.is(state::MULTI_LINE) => &["ctrl+Tab"],
            _ => &["Tab"],
        })
    }

    pub fn set_text(&mut self, args: &Args) -> Result<String, String> {
        let text = args.text("text").ok_or("Missing text.")?;
        let bus = self.bus()?;
        let before = self.read(&bus, None)?;
        let node = self.target(&bus, &before, args, true)?;
        let title = format!("{} {}", tree::role_name(node.role), quote(&node.name, 80));
        if node.hidden || node.role == role::PASSWORD {
            return Err(format!("{title} {SECRET} {} --control.", self.desktop.name));
        }
        if !node.is(state::EDITABLE) {
            return Err(format!("{title} is not an editable text field."));
        }
        let _lock = hold(&self.lock)?;
        let listening = bus.listen();
        let seen = self.wake.events();
        let direct = bus.set_text(&node.id, text).map_err(|fault| match fault {
            Fault::Silent => {
                "The app did not answer, so the text may have changed. Read the tree.".into()
            }
            Fault::Gone => format!("{title} no longer exists. Nothing was changed."),
            Fault::Other(error) => error,
        })?;
        if !direct {
            // Return submits many forms, and Tab leaves the field.
            if text.chars().any(char::is_control) {
                return Err(format!(
                    "{title} only takes typed text without line breaks. Use type_text and key."
                ));
            }
            self.focus(&bus, &node, &title)?;
            self.desktop.screen("key", &["ctrl+a"])?;
            if text.is_empty() {
                self.desktop.screen("key", &["BackSpace"])?;
            } else {
                self.desktop.screen("type", &[text])?;
            }
        }
        self.settle(seen)?;
        drop(listening);
        let now = bus
            .element(&node.id, &self.request)
            .map_err(|_| format!("{title} disappeared after the change."))?;
        if now.hidden {
            return Ok(format!(
                "Set {title}. It hides its text, so the result was not checked."
            ));
        }
        let content = bus.text(&node.id, -1).unwrap_or_default();
        if content.trim_end_matches('\n') != text.trim_end_matches('\n') {
            return Err(format!(
                "{title} now contains {} instead.",
                quote(&content, 200)
            ));
        }
        Ok(format!("Set {}", tree::line(&now, &mut self.refs)))
    }

    pub fn wait_for(&mut self, args: &Args) -> Result<String, String> {
        args.need(&["name", "role", "window"])?;
        let bus = self.bus()?;
        let (name, wanted, window) = (args.text("name"), args.text("role"), args.text("window"));
        let goal = args.text("state").unwrap_or("present");
        let only_window = name.is_none() && wanted.is_none();
        if only_window && !matches!(goal, "present" | "absent") {
            return Err(format!("state {goal} needs name or role."));
        }
        let until = Instant::now() + args.millis(10_000);
        let _listening = bus.listen();
        let _watching: Watching = self.desktop.watch(self.wake.clone())?;
        loop {
            let seen = self.wake.events();
            let began = Instant::now();
            let found = self.read(&bus, window)?;
            let late = Instant::now() >= until;
            let mut near = Vec::new();
            if only_window {
                let title = window.unwrap_or_default().to_lowercase();
                let places = self.desktop.places()?;
                let open: Vec<_> = places
                    .iter()
                    .filter(|place| place.title.to_lowercase().contains(&title))
                    .collect();
                if open.is_empty() == (goal == "absent")
                    && (goal == "present" || found.windows.is_empty())
                {
                    return Ok(match open.first() {
                        Some(place) => format!("window {} is open.", quote(&place.title, 80)),
                        None => "No such window is open.".into(),
                    });
                }
                near.extend(
                    places
                        .iter()
                        .map(|place| format!("window {}", quote(&place.title, 80))),
                );
            } else {
                let mut matches = matching(&found.windows, name, wanted);
                let exact = matches.iter().filter(|found| found.exact);
                let met: Vec<_> = exact
                    .clone()
                    .filter(|found| meets(found.node, goal))
                    .collect();
                if goal == "absent" && exact.count() == 0 && found.notes.is_empty() {
                    return Ok("No such element is showing.".into());
                }
                if goal != "absent" && !met.is_empty() {
                    let lines: Vec<_> = met
                        .iter()
                        .take(5)
                        .map(|found| found.line(&mut self.refs))
                        .collect();
                    return Ok(lines.join("\n"));
                }
                if late {
                    matches.sort_by_key(|found| !found.exact);
                    near.extend(
                        matches
                            .iter()
                            .take(5)
                            .map(|found| found.line(&mut self.refs)),
                    );
                }
            }
            if late {
                let mut lines = vec![format!("Timed out waiting for this to be {goal}. Closest:")];
                if near.is_empty() {
                    near.push("nothing similar".into());
                }
                lines.extend(near);
                lines.extend(found.notes);
                return Err(lines.join("\n"));
            }
            if self.wake.wait(&self.request, seen, until)? {
                // Combine bursts, and spend at most half the time reading.
                let rest = began
                    .elapsed()
                    .min(Duration::from_secs(1))
                    .max(Duration::from_millis(50));
                self.wake
                    .wait(&self.request, u64::MAX, until.min(Instant::now() + rest))?;
            }
        }
    }

    pub fn launch(&mut self, args: &Args) -> Result<String, String> {
        let app = args.text("app").ok_or("Missing app.")?;
        let files: Vec<_> = args
            .0
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let command = launch::command(&self.launchers, app, &files)?;
        let bus = self.bus()?;
        let known: Vec<_> = self
            .desktop
            .places()?
            .iter()
            .map(|place| place.id)
            .collect();
        let _listening = bus.listen();
        let _watching: Watching = self.desktop.watch(self.wake.clone())?;
        let words: Vec<_> = command.iter().map(String::as_str).collect();
        let reply = self.desktop.screen("launch", &words)?;
        let pid = String::from_utf8_lossy(&reply)
            .trim()
            .parse()
            .ok()
            .and_then(Pid::from_raw);
        let pid = pid.ok_or("Update a5os-desktop to use this tool.")?;
        let limit = args.millis(10_000);
        if limit.is_zero() {
            return Ok(format!(
                "Started {app}. Use wait_for to see when its window opens."
            ));
        }
        // An app that is already gone has no pidfd.
        if let Ok(process) = pidfd_open(pid, PidfdFlags::empty()) {
            let wake = self.wake.clone();
            std::thread::spawn(move || {
                let _ = poll(&mut [PollFd::new(&process, PollFlags::IN)], None);
                wake.event(None);
            });
        }
        let mut until = Instant::now() + limit;
        let mut exited = false;
        let place = loop {
            let seen = self.wake.events();
            if let Some(place) = self
                .desktop
                .places()?
                .into_iter()
                .find(|place| !known.contains(&place.id))
            {
                break place;
            }
            if !exited && rustix::process::test_kill_process(pid).is_err() {
                // It may have asked a running copy to open the window.
                exited = true;
                until = until.min(Instant::now() + Duration::from_secs(1));
            }
            if Instant::now() >= until {
                return Err(if exited {
                    format!(
                        "{app} exited without opening a window. A copy may already be open. Call windows."
                    )
                } else {
                    format!(
                        "{app} is running but opened no window within {} ms.",
                        limit.as_millis()
                    )
                });
            }
            self.wake.wait(&self.request, seen, until)?;
        };
        // The window appears on screen shortly before its content is readable.
        let ready = Instant::now() + Duration::from_secs(2);
        loop {
            let seen = self.wake.events();
            let title = self
                .desktop
                .places()?
                .into_iter()
                .find(|now| now.id == place.id)
                .unwrap_or(place.clone())
                .title;
            let found = self.read(&bus, None)?;
            let window = found
                .windows
                .iter()
                .find(|node| node.name.trim() == title.trim() && !node.children.is_empty());
            if let Some(window) = window {
                return Ok(format!("Opened {}", tree::line(window, &mut self.refs)));
            }
            if !self.wake.wait(&self.request, seen, ready)? {
                return Ok(format!(
                    "Opened window {}. It has no accessible content yet. Try ui_tree or capture.",
                    quote(&title, 80)
                ));
            }
        }
    }

    /// The X11 window of an accessible window. They share only a title and,
    /// outside Flatpak, a process.
    fn place(&self, bus: &Bus, window: &Node) -> Result<Place, String> {
        let mut places = self.desktop.places()?;
        places.retain(|place| place.title.trim() == window.name.trim());
        if places.len() > 1
            && let Some(pid) = bus.pid(&window.id)
        {
            places.retain(|place| place.pid == pid);
        }
        match <[Place; 1]>::try_from(places) {
            Ok([place]) => Ok(place),
            Err(places) if places.is_empty() => Err(format!(
                "window {} is not on screen.",
                quote(&window.name, 80)
            )),
            Err(_) => Err(format!(
                "Several windows are named {}. {PIXELS}",
                quote(&window.name, 80)
            )),
        }
    }

    pub fn capture(&mut self, args: &Args) -> Result<(Vec<u8>, String), String> {
        let sides = ["x", "y", "width", "height"];
        let mut note = "";
        let (x, y, width, height) = if let Some(name) = args.text("ref") {
            let bus = self.bus()?;
            let node = self.current(&bus, name)?;
            let (area, exact) = self.area(&bus, &node)?;
            if !exact {
                note = " This toolkit reports rough positions, so the image contains the control and may show more.";
            }
            area
        } else if let Some(title) = args.text("window") {
            let mut places = self.desktop.places()?;
            if places.iter().any(|place| place.title == title) {
                places.retain(|place| place.title == title);
            }
            let title = title.to_lowercase();
            let open: Vec<_> = places.iter().map(|place| quote(&place.title, 80)).collect();
            places.retain(|place| place.title.to_lowercase().contains(&title));
            let [place] = &places[..] else {
                let count = places.len();
                return Err(format!(
                    "{count} windows match. Open windows: {}",
                    open.join(", ")
                ));
            };
            (place.x, place.y, place.width, place.height)
        } else {
            let mut numbers = [0; 4];
            for (number, side) in numbers.iter_mut().zip(sides) {
                let missing = || {
                    format!("Missing {side}. Use ref, window, or all of x, y, width and height.")
                };
                *number = args.number(side).ok_or_else(missing)? as i32;
            }
            numbers.into()
        };
        let (left, top) = (x.clamp(0, 9999), y.clamp(0, 9999));
        let size =
            |start: i32, origin: i32, size: i32| (origin + size - start).clamp(1, 9999).to_string();
        let area = [
            left.to_string(),
            top.to_string(),
            size(left, x, width),
            size(top, y, height),
        ];
        let image = self
            .desktop
            .screen("crop", &area.each_ref().map(String::as_str))?;
        Ok((
            image,
            format!("Origin {left},{top}. Add it to image coordinates before clicking.{note}"),
        ))
    }

    /// Where an element is on screen, and whether that is exact.
    ///
    /// GTK adds up offsets between content boxes and so loses the padding and
    /// border of every ancestor. A child has to fit inside its parent, which
    /// limits what can be missing. The area grows by that limit.
    fn area(&self, bus: &Bus, node: &Node) -> Result<(Area, bool), String> {
        let gone = |_| "The element disappeared. Read the tree again.".to_owned();
        let above = bus.above(&node.id).map_err(gone)?;
        let Some((top, _)) = above.last() else {
            let place = self.place(bus, node)?;
            return Ok(((place.x, place.y, place.width, place.height), true));
        };
        let window = bus.element(top, &self.request).map_err(gone)?;
        let place = self.place(bus, &window)?;
        let origin = bus.extents(top).map_err(gone)?;
        let (x, y, width, height) = bus.extents(&node.id).map_err(gone)?;
        let (x, y) = (place.x + x - origin.0, place.y + y - origin.1);
        if bus.toolkit(&node.id).as_deref() != Some("GTK") {
            return Ok(((x, y, width, height), true));
        }
        let (mut wide, mut high) = (0, 0);
        for (parent, _) in &above {
            let outer = bus.extents(parent).map_err(gone)?;
            let (mut right, mut bottom) = (0, 0);
            for child in bus.children(parent).map_err(gone)? {
                let showing = bus
                    .states(&child)
                    .is_ok_and(|states| states >> state::SHOWING & 1 == 1);
                let Some(inner) = bus.extents(&child).ok().filter(|_| showing) else {
                    continue;
                };
                let end = (inner.0 - outer.0 + inner.2, inner.1 - outer.1 + inner.3);
                if end.0 <= outer.2 && end.1 <= outer.3 {
                    (right, bottom) = (right.max(end.0), bottom.max(end.1));
                }
            }
            (wide, high) = (wide + outer.2 - right, high + outer.3 - bottom);
        }
        // Popovers can reach outside their window. Everything else stays in it.
        let inside = |start: i32, size: i32, extra: i32, from: i32, all: i32| {
            if start + size <= from + all {
                (size + extra).min(from + all - start)
            } else {
                size + extra
            }
        };
        let width = inside(x, width, wide, place.x, place.width);
        let height = inside(y, height, high, place.y, place.height);
        Ok(((x, y, width, height), false))
    }
}

struct Match<'a> {
    node: &'a Node,
    exact: bool,
    above: Vec<&'a Node>,
}

impl Match<'_> {
    fn line(&self, refs: &mut Refs) -> String {
        let named = self.above.iter().rev().filter(|node| !node.name.is_empty());
        let above: Vec<_> = named
            .map(|node| format!("{} {}", tree::role_name(node.role), quote(&node.name, 40)))
            .collect();
        let line = tree::line(self.node, refs);
        if above.is_empty() {
            line
        } else {
            format!("{line} in {}", above.join(", "))
        }
    }
}

fn matching<'a>(windows: &'a [Node], name: Option<&str>, role: Option<&str>) -> Vec<Match<'a>> {
    let mut found = Vec::new();
    for window in windows {
        Item::new(window, false).walk(&mut Vec::new(), &mut |item, above| {
            if let Some(exact) = tree::rank(item.node, name, role) {
                found.push(Match {
                    node: item.node,
                    exact,
                    above: above.to_vec(),
                });
            }
        });
    }
    found
}

fn meets(node: &Node, goal: &str) -> bool {
    let checked = node.is(state::CHECKED) || node.is(state::PRESSED);
    match goal {
        "present" => true,
        "enabled" => node.enabled(),
        "disabled" => !node.enabled(),
        "checked" => checked,
        "unchecked" => !checked,
        "selected" => node.is(state::SELECTED),
        "focused" => node.is(state::FOCUSED),
        _ => false,
    }
}

fn deepest_focus(node: &Node) -> Option<Id> {
    let below = node.children.iter().find_map(deepest_focus);
    below.or_else(|| node.is(state::FOCUSED).then(|| node.id.clone()))
}
