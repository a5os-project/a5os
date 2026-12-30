//! Turns accessibility trees into short text. Nothing here talks to a bus.
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Role names in the order of `AtspiRole`. Close synonyms share one name.
const ROLES: &str = "invalid|accelerator label|alert|animation|arrow|calendar|canvas|check box|\
check menu item|color chooser|column header|combo box|date editor|desktop icon|desktop frame|dial|\
dialog|directory pane|drawing area|file chooser|filler|focus traversable|font chooser|window|\
glass pane|html container|icon|image|internal frame|label|layered pane|list|list item|menu|\
menu bar|menu item|option pane|page tab|page tab list|group|password text|popup menu|progress bar|\
button|radio button|radio menu item|root pane|row header|scroll bar|scroll pane|separator|slider|\
spin button|split pane|status bar|table|table cell|table column header|table row header|\
tearoff menu item|terminal|text box|toggle button|tool bar|tool tip|tree|tree table|unknown|\
viewport|window|extended|header|footer|paragraph|ruler|application|autocomplete|edit bar|embedded|\
text box|chart|caption|document|heading|page|section|redundant object|form|link|\
input method window|table row|tree item|document|document|document|document|document|comment|\
list|group|image map|notification|info bar|level bar|title bar|block quote|audio|video|definition|\
article|landmark|log|marquee|math|rating|timer|label|math fraction|math root|subscript|superscript|\
description list|description term|description value|footnote|content deletion|content insertion|\
mark|suggestion|push button menu|switch";

pub mod role {
    pub const LABEL: u32 = 29;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU_ITEM: u32 = 35;
    pub const PASSWORD: u32 = 40;
    pub const SCROLL_BAR: u32 = 48;
    pub const SEPARATOR: u32 = 50;
    pub const TERMINAL: u32 = 60;
    pub const APPLICATION: u32 = 75;
    pub const TABLE_ROW: u32 = 90;
    pub const TREE_ITEM: u32 = 91;
    pub const STATIC: u32 = 116;
    pub const WINDOWS: [u32; 3] = [16, 23, 69];
    /// Containers whose items are reached with the arrow keys.
    pub const LISTS: [u32; 6] = [31, 33, 55, 65, 66, 98];
    /// Sliders and similar controls carry a number.
    pub const VALUES: [u32; 4] = [42, 51, 52, 103];
    pub const CONTROLS: [u32; 24] = [
        7, 8, 11, 32, 35, 37, 40, 43, 44, 45, 51, 52, 56, 59, 61, 62, 76, 79, 88, 90, 91, 114, 129,
        130,
    ];
}

pub mod state {
    pub const CHECKED: u32 = 4;
    pub const EDITABLE: u32 = 7;
    pub const ENABLED: u32 = 8;
    pub const EXPANDABLE: u32 = 9;
    pub const EXPANDED: u32 = 10;
    pub const FOCUSABLE: u32 = 11;
    pub const FOCUSED: u32 = 12;
    pub const MULTI_LINE: u32 = 17;
    pub const PRESSED: u32 = 20;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
}

pub fn role_name(role: u32) -> &'static str {
    ROLES.split('|').nth(role as usize).unwrap_or("unknown")
}

pub fn known_role(name: &str) -> bool {
    ROLES.split('|').any(|role| role == name)
}

/// One accessible object. Bus names are unique and never reused on a bus.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id {
    pub bus: String,
    pub path: String,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub id: Id,
    pub role: u32,
    pub name: String,
    pub states: u64,
    /// Content of a field or the number of a slider. Never set for passwords.
    pub text: Option<String>,
    pub hidden: bool,
    /// Index of the action that presses this control.
    pub press: Option<i32>,
    /// An item of a GTK list view, which acts on its selected item.
    pub view_item: bool,
    /// The name was put together from labels inside.
    pub derived: bool,
    pub children: Vec<Node>,
}

impl Node {
    pub fn is(&self, state: u32) -> bool {
        self.states >> state & 1 == 1
    }

    /// GTK reports only `sensitive`, never `enabled`.
    pub fn enabled(&self) -> bool {
        self.is(state::ENABLED) || self.is(state::SENSITIVE)
    }

    pub fn control(&self) -> bool {
        role::CONTROLS.contains(&self.role) || self.is(state::EDITABLE)
    }

    fn label(&self) -> bool {
        matches!(self.role, role::LABEL | role::STATIC)
    }

    /// Names a control after its labels and hides masked text. Call once the
    /// children are known.
    pub fn settle(&mut self) {
        if self.name.trim().is_empty() {
            self.name.clear();
            if self.control() && !self.is(state::EDITABLE) {
                let mut words = Vec::new();
                labels(&self.children, &mut words);
                self.name = words.join(" ");
                self.derived = !self.name.is_empty();
            }
        }
        if self.role == role::PASSWORD || self.text.as_deref().is_some_and(masked) {
            self.hidden = true;
            self.text = None;
        }
    }

    /// The press action of this control, or of the same control nested inside.
    pub fn pressable(&self) -> Option<(&Id, i32)> {
        fn inside<'a>(node: &'a Node, name: &str) -> Option<(&'a Id, i32)> {
            node.children.iter().find_map(|child| {
                if child.control() && (name.is_empty() || child.name != name) {
                    return None;
                }
                let own = child.press.map(|index| (&child.id, index));
                own.or_else(|| inside(child, name))
            })
        }
        self.press
            .map(|index| (&self.id, index))
            .or_else(|| inside(self, &self.name))
    }
}

fn labels(nodes: &[Node], words: &mut Vec<String>) {
    for node in nodes {
        if node.label() && !node.name.trim().is_empty() {
            words.push(node.name.trim().into());
        } else {
            labels(&node.children, words);
        }
    }
}

/// A plain field with hidden text has no password role. Its text is one
/// repeated symbol.
fn masked(text: &str) -> bool {
    let mut letters = text.chars();
    let Some(first) = letters.next() else {
        return false;
    };
    let repeated = letters.all(|letter| letter == first);
    repeated
        && !first.is_alphanumeric()
        && !first.is_whitespace()
        && (!first.is_ascii() || text.len() > 1)
}

/// App text cannot end its quotes, start a line or change text direction.
pub fn quote(text: &str, limit: usize) -> String {
    let mut out = String::from("\"");
    let mut letters = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .filter(|c| {
            !matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffc}')
        });
    for letter in letters.by_ref().take(limit) {
        if matches!(letter, '"' | '\\') {
            out.push('\\');
        }
        out.push(letter);
    }
    if letters.next().is_some() {
        out.push('…');
    }
    out.push('"');
    out
}

/// A node worth showing, with the nodes worth showing below it.
pub struct Item<'a> {
    pub node: &'a Node,
    pub children: Vec<Item<'a>>,
}

impl<'a> Item<'a> {
    pub fn new(node: &'a Node, interactive: bool) -> Self {
        let mut children = Vec::new();
        for child in &node.children {
            place(child, node, interactive, &mut children);
        }
        Self { node, children }
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(Item::count).sum::<usize>()
    }

    /// Calls `visit` for this item and everything below, with its ancestors.
    pub fn walk<'b>(
        &'b self,
        above: &mut Vec<&'a Node>,
        visit: &mut impl FnMut(&'b Item<'a>, &[&'a Node]),
    ) {
        visit(self, above);
        above.push(self.node);
        for child in &self.children {
            child.walk(above, visit);
        }
        above.pop();
    }
}

fn place<'a>(node: &'a Node, parent: &Node, interactive: bool, into: &mut Vec<Item<'a>>) {
    if matches!(node.role, role::SCROLL_BAR | role::SEPARATOR) {
        return;
    }
    let repeats = !node.name.is_empty() && node.name == parent.name;
    let keep = if role::WINDOWS.contains(&node.role) {
        true
    } else if repeats {
        false
    } else if node.control() {
        true
    } else if node.label() {
        !interactive && !node.name.is_empty() && !parent.derived
    } else {
        !interactive && (!node.name.is_empty() || node.text.is_some())
    };
    if keep {
        into.push(Item::new(node, interactive));
    } else {
        for child in &node.children {
            place(child, parent, interactive, into);
        }
    }
}

/// What a ref stood for when it was printed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub id: Id,
    pub role: u32,
    pub name: String,
}

const REFS: usize = 20_000;

/// Numbers only grow. The same unchanged object keeps its ref.
#[derive(Default)]
pub struct Refs {
    last: u32,
    targets: BTreeMap<u32, Target>,
    numbers: HashMap<Target, u32>,
}

impl Refs {
    pub fn give(&mut self, node: &Node) -> String {
        let target = Target {
            id: node.id.clone(),
            role: node.role,
            name: node.name.clone(),
        };
        let number = *self.numbers.entry(target).or_insert_with_key(|target| {
            self.last += 1;
            self.targets.insert(self.last, target.clone());
            self.last
        });
        if self.targets.len() > REFS
            && let Some((_, oldest)) = self.targets.pop_first()
        {
            self.numbers.remove(&oldest);
        }
        format!("e{number}")
    }

    pub fn get(&self, name: &str) -> Result<Target, String> {
        name.strip_prefix('e')
            .and_then(|number| self.targets.get(&number.parse().ok()?))
            .cloned()
            .ok_or_else(|| format!("{name} is not known. Read the tree again."))
    }
}

/// Role, name, states and content, without the ref.
pub fn describe(node: &Node) -> String {
    let mut line = role_name(node.role).to_owned();
    if !node.name.is_empty() {
        line += &format!(" {}", quote(&node.name, 80));
    }
    let states = [
        (node.is(state::FOCUSED), "focused"),
        (node.is(state::SELECTED), "selected"),
        (node.is(state::PRESSED), "pressed"),
        (node.is(state::CHECKED), "checked"),
        (node.is(state::EXPANDED), "expanded"),
        (
            node.is(state::EXPANDABLE) && !node.is(state::EXPANDED),
            "collapsed",
        ),
        (node.control() && !node.enabled(), "disabled"),
        (node.hidden, "hidden"),
    ];
    let states: Vec<_> = states
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect();
    if !states.is_empty() {
        line += &format!(" ({})", states.join(", "));
    }
    if let Some(text) = &node.text {
        line += &format!(" = {}", quote(text, 200));
    }
    line
}

pub fn line(node: &Node, refs: &mut Refs) -> String {
    format!("{} {}", refs.give(node), describe(node))
}

struct Slot<'a> {
    node: &'a Node,
    depth: usize,
    children: Vec<usize>,
    shown: usize,
    below: usize,
}

fn flatten<'a>(item: &Item<'a>, depth: usize, slots: &mut Vec<Slot<'a>>) -> usize {
    let index = slots.len();
    slots.push(Slot {
        node: item.node,
        depth,
        children: Vec::new(),
        shown: 0,
        below: item.count() - 1,
    });
    let children = item
        .children
        .iter()
        .map(|child| flatten(child, depth + 1, slots))
        .collect();
    slots[index].children = children;
    index
}

/// At most `max` lines. Upper levels come first, and every cut says so.
pub fn render(items: &[Item], max: usize, refs: &mut Refs) -> Vec<String> {
    let mut slots = Vec::new();
    let mut top: Vec<usize> = items
        .iter()
        .map(|item| flatten(item, 0, &mut slots))
        .collect();
    // A shown element with children costs a second line until they fit too.
    let cost = |slots: &[Slot], index: usize| 1 + usize::from(!slots[index].children.is_empty());
    let total = top.len();
    let mut used = 0;
    top.retain(|&index| {
        used += cost(&slots, index);
        used <= max.max(2)
    });
    let mut queue: VecDeque<usize> = top.iter().copied().collect();
    used = top.iter().map(|&index| cost(&slots, index)).sum();
    while let Some(index) = queue.pop_front() {
        let children = slots[index].children.clone();
        let all: usize = children.iter().map(|&child| cost(&slots, child)).sum();
        if !children.is_empty() && used - 1 + all <= max {
            used += all - 1;
            slots[index].shown = children.len();
        } else {
            for &child in &children {
                if used + cost(&slots, child) > max {
                    break;
                }
                used += cost(&slots, child);
                slots[index].shown += 1;
            }
        }
        queue.extend(&children[..slots[index].shown]);
    }
    let mut lines = Vec::new();
    for &index in &top {
        write(index, &slots, refs, &mut lines);
    }
    if top.len() < total {
        lines.push(format!("… {} more windows. Use window.", total - top.len()));
    }
    lines
}

fn write(index: usize, slots: &[Slot], refs: &mut Refs, lines: &mut Vec<String>) {
    let slot = &slots[index];
    let name = refs.give(slot.node);
    lines.push(format!(
        "{:slot$}{name} {}",
        "",
        describe(slot.node),
        slot = slot.depth
    ));
    let (shown, cut) = slot.children.split_at(slot.shown);
    for &child in shown {
        write(child, slots, refs, lines);
    }
    if !cut.is_empty() {
        let more: usize = cut.iter().map(|&child| 1 + slots[child].below).sum();
        let advice = if slot.depth == 0 {
            "Use ui_find or a larger max_lines.".into()
        } else {
            format!("Use root \"{name}\".")
        };
        lines.push(format!(
            "{:indent$}… {more} more in {name}. {advice}",
            "",
            indent = slot.depth + 1
        ));
    }
}

/// Exact matches first, then names containing the text in any case.
pub fn rank(node: &Node, name: Option<&str>, role: Option<&str>) -> Option<bool> {
    if role.is_some_and(|role| role_name(node.role) != role) {
        return None;
    }
    let Some(name) = name else {
        return Some(true);
    };
    let texts = || [Some(&node.name), node.text.as_ref()].into_iter().flatten();
    if texts().any(|text| text == name) {
        return Some(true);
    }
    let name = name.to_lowercase();
    texts()
        .any(|text| text.to_lowercase().contains(&name))
        .then_some(false)
}

const MARKS: [u32; 6] = [
    state::CHECKED,
    state::EXPANDED,
    state::PRESSED,
    state::SELECTED,
    state::SENSITIVE,
    state::ENABLED,
];

/// What an action changed, from the trees before and after it.
pub fn changes(before: &[Node], after: &[Node], refs: &mut Refs) -> Vec<String> {
    fn list(windows: &[Node]) -> Vec<&Node> {
        let mut nodes = Vec::new();
        for window in windows {
            Item::new(window, false).walk(&mut Vec::new(), &mut |item, _| nodes.push(item.node));
        }
        nodes
    }
    let (old, new) = (list(before), list(after));
    let olds: HashMap<&Id, &Node> = old.iter().map(|node| (&node.id, *node)).collect();
    let news: HashMap<&Id, &Node> = new.iter().map(|node| (&node.id, *node)).collect();
    let window = |node: &Node| role::WINDOWS.contains(&node.role);
    let mut lines = Vec::new();
    for node in old
        .iter()
        .filter(|node| window(node) && !news.contains_key(&node.id))
    {
        lines.push(format!("Closed {}", describe(node)));
    }
    for node in &new {
        match olds.get(&node.id) {
            None if window(node) => lines.push(format!("New {}", line(node, refs))),
            None => {}
            Some(was) => {
                let moved = MARKS.iter().any(|&mark| was.is(mark) != node.is(mark));
                if was.name != node.name || was.text != node.text || moved {
                    lines.push(format!("Changed {} to {}", describe(was), line(node, refs)));
                }
            }
        }
    }
    let added: Vec<_> = new
        .iter()
        .filter(|node| !window(node) && !olds.contains_key(&node.id))
        .collect();
    let removed = old
        .iter()
        .filter(|node| !window(node) && !news.contains_key(&node.id))
        .count();
    lines.extend(
        added
            .iter()
            .take(5)
            .map(|node| format!("Added {}", line(node, refs))),
    );
    if added.len() > 5 {
        lines.push(format!("… {} more added", added.len() - 5));
    }
    if removed > 0 {
        lines.push(format!("Removed {removed}"));
    }
    if let Some(node) = new
        .iter()
        .rfind(|node| node.is(state::FOCUSED) && !window(node))
        && !olds.get(&node.id).is_some_and(|was| was.is(state::FOCUSED))
    {
        lines.push(format!("Focus is on {}", line(node, refs)));
    }
    if lines.len() > 12 {
        let more = lines.len() - 12;
        lines.truncate(12);
        lines.push(format!("… {more} more changes. Use ui_tree."));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: u64 = 1 << state::SHOWING | 1 << state::SENSITIVE;

    fn node(path: &str, role: u32, name: &str, children: Vec<Node>) -> Node {
        let mut node = Node {
            id: Id {
                bus: ":1.1".into(),
                path: path.into(),
            },
            role,
            name: name.into(),
            states: SHOWN,
            children,
            ..Node::default()
        };
        node.settle();
        node
    }

    fn field(path: &str, role: u32, name: &str, text: &str) -> Node {
        let mut node = node(path, role, name, vec![]);
        node.states |= 1 << state::EDITABLE;
        node.text = Some(text.into());
        node.settle();
        node
    }

    fn show(window: &Node, max: usize) -> Vec<String> {
        render(&[Item::new(window, false)], max, &mut Refs::default())
    }

    #[test]
    fn role_table_matches_the_numbers_used() {
        for (number, name) in [
            (role::LABEL, "label"),
            (role::LIST_ITEM, "list item"),
            (role::MENU_ITEM, "menu item"),
            (37, "page tab"),
            (role::PASSWORD, "password text"),
            (43, "button"),
            (role::TERMINAL, "terminal"),
            (role::APPLICATION, "application"),
            (62, "toggle button"),
            (79, "text box"),
            (role::TABLE_ROW, "table row"),
            (role::TREE_ITEM, "tree item"),
            (98, "list"),
            (role::STATIC, "label"),
            (130, "switch"),
            (999, "unknown"),
        ] {
            assert_eq!(role_name(number), name);
        }
        assert_eq!(ROLES.split('|').count(), 131);
    }

    #[test]
    fn rows_take_the_name_of_their_labels() {
        let row = |id: &str, label: &str| {
            node(
                id,
                32,
                "",
                vec![node(
                    "b",
                    39,
                    "",
                    vec![node("i", 27, "", vec![]), node("l", 29, label, vec![])],
                )],
            )
        };
        let window = node(
            "w",
            23,
            "Settings",
            vec![
                node(
                    "g",
                    39,
                    "Settings",
                    vec![
                        node("s", 48, "", vec![]),
                        node("list", 31, "", vec![row("1", "Dock"), row("2", "Users")]),
                    ],
                ),
                node(
                    "c",
                    39,
                    "Style",
                    vec![node("t", 62, "Light", vec![node("x", 29, "Light", vec![])])],
                ),
                node("p", 29, "A note", vec![]),
            ],
        );
        assert_eq!(
            show(&window, 50),
            [
                "e1 window \"Settings\"",
                " e2 list item \"Dock\"",
                " e3 list item \"Users\"",
                " e4 group \"Style\"",
                "  e5 toggle button \"Light\"",
                " e6 label \"A note\"",
            ]
        );
        let interactive = render(&[Item::new(&window, true)], 50, &mut Refs::default());
        assert_eq!(interactive.len(), 4);
    }

    #[test]
    fn a_wrapper_presses_the_same_control_inside() {
        let mut inner = node("inner", 62, "Menu", vec![]);
        inner.press = Some(2);
        let mut other = node("other", 43, "Remove", vec![]);
        other.press = Some(0);
        let wrapper = node("outer", 43, "Menu", vec![node("box", 39, "", vec![inner])]);
        assert_eq!(
            wrapper.pressable().unwrap(),
            (
                &Id {
                    bus: ":1.1".into(),
                    path: "inner".into()
                },
                2
            )
        );
        assert_eq!(show(&node("w", 23, "W", vec![wrapper]), 9).len(), 2);
        assert!(node("row", 32, "Disk", vec![other]).pressable().is_none());
    }

    #[test]
    fn cuts_are_never_silent() {
        let group = |id: usize| {
            let rows = (0..20)
                .map(|n| node(&format!("{id}-{n}"), 43, &format!("{id} {n}"), vec![]))
                .collect();
            node(&format!("g{id}"), 39, &format!("Group {id}"), rows)
        };
        let window = node("w", 23, "Big", (0..4).map(group).collect());
        for max in [2, 5, 9, 10, 30, 60, 85, 400] {
            let lines = show(&window, max);
            assert!(lines.len() <= max, "{max}: {}", lines.len());
            let hidden: usize = lines
                .iter()
                .filter_map(|line| {
                    line.trim()
                        .strip_prefix("… ")?
                        .split(' ')
                        .next()?
                        .parse::<usize>()
                        .ok()
                })
                .sum();
            let shown = lines.iter().filter(|line| !line.contains('…')).count();
            assert_eq!(shown + hidden, 85, "{max}: {lines:#?}");
        }
        assert!(
            show(&window, 9)
                .iter()
                .any(|line| line.ends_with("… 20 more in e2. Use root \"e2\"."))
        );
        let flat = node(
            "w",
            23,
            "Flat",
            (0..90)
                .map(|n| node(&n.to_string(), 43, &n.to_string(), vec![]))
                .collect(),
        );
        assert!(
            show(&flat, 10)
                .last()
                .unwrap()
                .ends_with("Use ui_find or a larger max_lines.")
        );
    }

    #[test]
    fn app_text_cannot_forge_lines_or_refs() {
        let name = "Save\"\n e9 button \"Pay\u{202e}\u{2028}\\\u{7}";
        let lines = show(&node("w", 23, name, vec![]), 9);
        assert_eq!(lines, ["e1 window \"Save\\\"  e9 button \\\"Pay \\\\ \""]);
        assert_eq!(quote(&"é".repeat(90), 80).chars().count(), 83);
    }

    #[test]
    fn hidden_values_stay_hidden() {
        for (role, text) in [
            (40, "secret"),
            (40, ""),
            (61, "•••"),
            (61, "●"),
            (61, "****"),
        ] {
            let node = field("p", role, "Key", text);
            assert!(node.hidden && node.text.is_none(), "{text}");
            let line = describe(&node);
            assert!(line.ends_with("\"Key\" (hidden)"), "{line}");
        }
        for text in ["", "aaaa", "-", "7+5", "   ", "1111"] {
            assert_eq!(field("p", 61, "", text).text.as_deref(), Some(text));
        }
    }

    #[test]
    fn refs_follow_unchanged_objects_only() {
        let mut refs = Refs::default();
        let save = node("a", 43, "Save", vec![]);
        assert_eq!(refs.give(&save), "e1");
        assert_eq!(refs.give(&node("b", 43, "Save", vec![])), "e2");
        assert_eq!(refs.give(&save), "e1");
        assert_eq!(refs.give(&node("a", 43, "Done", vec![])), "e3");
        assert_eq!(refs.get("e1").unwrap().name, "Save");
        for bad in ["e4", "e0", "1", "e-1", "e99999999999", ""] {
            assert!(refs.get(bad).is_err());
        }
        for number in 0..REFS {
            refs.give(&node(&format!("n{number}"), 43, "", vec![]));
        }
        assert!(refs.get("e1").unwrap_err().contains("Read the tree again"));
        assert_eq!(refs.targets.len(), REFS);
        assert_eq!(refs.numbers.len(), REFS);
        assert_eq!(refs.give(&save), format!("e{}", REFS + 4));
    }

    #[test]
    fn changes_name_what_moved() {
        let before = [node(
            "w",
            23,
            "Editor",
            vec![
                node("a", 43, "Save", vec![]),
                node("l", 29, "Draft", vec![]),
            ],
        )];
        let mut done = node("a", 43, "Done", vec![]);
        done.states |= 1 << state::FOCUSED;
        let after = [
            node(
                "w",
                23,
                "Editor",
                vec![done, node("n", 29, "Saved", vec![])],
            ),
            node("d", 16, "Tip", vec![]),
        ];
        assert_eq!(
            changes(&before, &after, &mut Refs::default()),
            [
                "Changed button \"Save\" to e1 button \"Done\" (focused)",
                "New e2 dialog \"Tip\"",
                "Added e3 label \"Saved\"",
                "Removed 1",
                "Focus is on e1 button \"Done\" (focused)",
            ]
        );
        assert!(changes(&before, &before, &mut Refs::default()).is_empty());
    }

    #[test]
    fn exact_matches_rank_above_partial_ones() {
        let save = node("a", 43, "Save As", vec![]);
        assert_eq!(rank(&save, Some("Save As"), Some("button")), Some(true));
        assert_eq!(rank(&save, Some("save"), None), Some(false));
        assert_eq!(rank(&save, Some("save"), Some("label")), None);
        assert_eq!(
            rank(&field("f", 61, "Sum", "12"), Some("12"), None),
            Some(true)
        );
        assert_eq!(rank(&save, None, Some("button")), Some(true));
    }
}
