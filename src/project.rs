use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub type Key = u32;
pub const TITLE: usize = 120;
pub const OWNER: usize = 80;
pub const REASON: usize = 200;
pub const NOTES: usize = 4096;
pub const DEPTH: usize = 24;
const MAX_ITEMS: usize = 1024;
const MAX_LINKS: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Idea,
    Todo,
    Doing,
    Done,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idea => "Idea",
            Self::Todo => "To do",
            Self::Doing => "Doing",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: Key,
    pub parent: Option<Key>,
    pub title: String,
    pub notes: String,
    pub stage: Stage,
    pub owner: String,
    pub blocker: String,
    pub needs: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    version: u8,
    next_id: Key,
    pub name: String,
    pub items: Vec<Item>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: 1,
            name: "Untitled project".into(),
            items: vec![],
        }
    }
}

#[derive(Clone, Copy)]
pub enum Place {
    Root,
    Child(Key),
    Peer(Key),
}

#[derive(Clone, Copy, Debug)]
pub enum Move {
    Up,
    Down,
    Indent,
    Outdent,
    Under(Option<Key>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Title,
    Notes,
    Owner,
    Blocker,
}

pub enum Change {
    Name(String),
    Add(Place, String, Stage),
    Move(Key, Move),
    Delete(Key),
    Set(Key, Field, String),
    Stage(Key, Stage),
    Link(Key, Key),
    Unlink(Key, Key),
}

#[derive(Debug)]
pub struct Graph {
    by_id: HashMap<Key, usize>,
    pub depth: Vec<usize>,
    pub end: Vec<usize>,
    pub children: Vec<Vec<usize>>,
    pub dependents: Vec<Vec<usize>>,
    pub blocked: Vec<bool>,
    pub tasks: usize,
    pub done: usize,
    pub blocked_tasks: usize,
}

fn check_text(text: &str, max: usize, multiline: bool) -> Result<()> {
    ensure!(
        text.chars().count() <= max,
        "Text exceeds {max} characters."
    );
    ensure!(
        text.chars().all(|c| {
            (!c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}'))
                || (multiline && matches!(c, '\n' | '\r' | '\t'))
        }),
        "Text contains unsupported control characters."
    );
    Ok(())
}

fn check_name(text: &str) -> Result<()> {
    ensure!(!text.trim().is_empty(), "Enter a name.");
    check_text(text, TITLE, false)
}

impl Project {
    pub fn named(name: String) -> Result<Self> {
        check_name(&name)?;
        Ok(Self {
            name,
            ..Default::default()
        })
    }

    fn text_bytes(&self) -> usize {
        self.name.len()
            + self
                .items
                .iter()
                .map(|i| i.title.len() + i.notes.len() + i.owner.len() + i.blocker.len())
                .sum::<usize>()
    }

    pub fn validate(&self) -> Result<Graph> {
        ensure!(
            self.version == 1,
            "Unsupported Outline version {}.",
            self.version
        );
        check_name(&self.name)?;
        ensure!(self.next_id > 0, "Invalid next item ID.");
        ensure!(
            self.items.len() <= MAX_ITEMS,
            "Up to {MAX_ITEMS} items per project."
        );
        ensure!(
            self.text_bytes() <= 2 * 1024 * 1024,
            "Project text exceeds 2 MiB."
        );
        for item in &self.items {
            check_name(&item.title)?;
            check_text(&item.notes, NOTES, true)?;
            check_text(&item.owner, OWNER, false)?;
            check_text(&item.blocker, REASON, false)?;
        }
        Graph::build(self)
    }

    fn insert(&mut self, graph: &Graph, place: Place, title: String, stage: Stage) -> Result<Key> {
        let (at, parent) = match place {
            Place::Root => (self.items.len(), None),
            Place::Child(key) => (graph.end[graph.index(key)?], Some(key)),
            Place::Peer(key) => {
                let i = graph.index(key)?;
                (graph.end[i], self.items[i].parent)
            }
        };
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .context("Project has no available item IDs.")?;
        self.items.insert(
            at,
            Item {
                id,
                parent,
                title,
                stage,
                notes: String::new(),
                owner: String::new(),
                blocker: String::new(),
                needs: vec![],
            },
        );
        Ok(id)
    }

    fn relocate(&mut self, graph: &Graph, start: usize, movement: Move) -> Result<()> {
        let end = graph.end[start];
        let parent = self.items[start].parent;
        let previous = || {
            self.items[..start]
                .iter()
                .rposition(|item| item.parent == parent)
                .context("There is no preceding sibling.")
        };
        let (mut at, new_parent) = match movement {
            Move::Up => (previous()?, parent),
            Move::Down => {
                ensure!(
                    self.items.get(end).is_some_and(|i| i.parent == parent),
                    "There is no following sibling."
                );
                (graph.end[end], parent)
            }
            Move::Indent => (start, Some(self.items[previous()?].id)),
            Move::Outdent => {
                let p = graph.index(parent.context("This item is already at the top level.")?)?;
                (graph.end[p], self.items[p].parent)
            }
            Move::Under(None) => (self.items.len(), None),
            Move::Under(Some(key)) => {
                let target = graph.index(key)?;
                ensure!(
                    !(start..end).contains(&target),
                    "A branch cannot contain itself or move into a descendant."
                );
                (graph.end[target], Some(key))
            }
        };
        // The insertion point was measured before removing the whole contiguous branch.
        if at >= end {
            at -= end - start;
        }
        let mut branch: Vec<_> = self.items.drain(start..end).collect();
        branch[0].parent = new_parent;
        self.items.splice(at..at, branch);
        Ok(())
    }

    fn delete(&mut self, graph: &Graph, start: usize) -> Result<Option<Key>> {
        let end = graph.end[start];
        for target in start..end {
            for &other in &graph.dependents[target] {
                ensure!(
                    (start..end).contains(&other),
                    "Unlink #{} from #{} “{}” before deleting this branch.",
                    self.items[target].id,
                    self.items[other].id,
                    self.items[other].title
                );
            }
        }
        self.items.drain(start..end);
        Ok(self
            .items
            .get(start)
            .or_else(|| self.items.last())
            .map(|i| i.id))
    }
}

impl Graph {
    fn build(project: &Project) -> Result<Self> {
        let items = &project.items;
        let count = items.len();
        let mut graph = Self {
            by_id: HashMap::new(),
            depth: vec![0; count],
            end: vec![count; count],
            children: vec![vec![]; count],
            dependents: vec![vec![]; count],
            blocked: vec![false; count],
            tasks: 0,
            done: 0,
            blocked_tasks: 0,
        };
        let mut ancestors: Vec<usize> = Vec::new();
        for (i, node) in items.iter().enumerate() {
            ensure!(
                node.id > 0
                    && node.id < project.next_id
                    && graph.by_id.insert(node.id, i).is_none(),
                "Invalid or duplicate ID #{}.",
                node.id
            );
            while ancestors.last().map(|&p| items[p].id) != node.parent {
                let Some(closed) = ancestors.pop() else {
                    bail!(
                        "Missing parent, invalid order or hierarchy cycle at #{}.",
                        node.id
                    );
                };
                graph.end[closed] = i;
            }
            ensure!(ancestors.len() < DEPTH, "Up to {DEPTH} levels per branch.");
            graph.depth[i] = ancestors.len();
            if let Some(&parent) = ancestors.last() {
                graph.children[parent].push(i);
            }
            ancestors.push(i);
        }

        let mut incoming = vec![0usize; count];
        for (i, node) in items.iter().enumerate() {
            ensure!(
                node.needs.len() <= MAX_LINKS,
                "Up to {MAX_LINKS} prerequisites per item."
            );
            let mut unique = HashSet::new();
            graph.blocked[i] = !node.blocker.trim().is_empty();
            incoming[i] += usize::from(node.parent.is_some());
            for &need in &node.needs {
                ensure!(need != node.id, "An item cannot depend on itself.");
                ensure!(unique.insert(need), "Already linked to #{need}.");
                let target = graph.index(need)?;
                graph.dependents[target].push(i);
                incoming[target] += 1;
                graph.blocked[i] |= items[target].stage != Stage::Done;
            }
            if node.stage != Stage::Idea {
                graph.tasks += 1;
                graph.blocked_tasks += usize::from(graph.blocked[i]);
            }
            if node.stage == Stage::Done {
                ensure!(
                    !graph.blocked[i],
                    "Done task #{} “{}” has an open prerequisite or blocker. Resolve it or reopen this task first.",
                    node.id,
                    node.title
                );
                graph.done += 1;
            }
        }

        // Treat parent → child and item → prerequisite as one directed graph for cycle checks.
        let mut ready: Vec<_> = (0..count).filter(|&i| incoming[i] == 0).collect();
        let mut seen = 0;
        while let Some(i) = ready.pop() {
            seen += 1;
            let needs = items[i].needs.iter().map(|key| graph.by_id[key]);
            for target in graph.children[i].iter().copied().chain(needs) {
                incoming[target] -= 1;
                if incoming[target] == 0 {
                    ready.push(target);
                }
            }
        }
        ensure!(
            seen == count,
            "This would create a cycle between branches or prerequisites."
        );
        Ok(graph)
    }

    pub fn index(&self, id: Key) -> Result<usize> {
        self.by_id
            .get(&id)
            .copied()
            .with_context(|| format!("Item #{id} is missing."))
    }
}

#[derive(Debug)]
pub struct State {
    pub project: Project,
    pub graph: Graph,
    pub selected: Option<Key>,
}

impl State {
    pub fn new(project: Project) -> Result<Self> {
        let graph = project.validate()?;
        let selected = project.items.first().map(|i| i.id);
        Ok(Self {
            project,
            graph,
            selected,
        })
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
            .and_then(|key| self.graph.by_id.get(&key).copied())
    }

    pub fn branch_rows(&self, folded: &HashSet<Key>) -> Vec<usize> {
        let mut rows = vec![];
        let mut i = 0;
        while i < self.project.items.len() {
            rows.push(i);
            i = if folded.contains(&self.project.items[i].id) {
                self.graph.end[i]
            } else {
                i + 1
            };
        }
        rows
    }

    pub fn ancestors(&self, mut i: usize) -> Vec<usize> {
        let mut path = vec![];
        while let Some(key) = self.project.items[i].parent {
            i = self.graph.by_id[&key];
            path.push(i);
        }
        path.reverse();
        path
    }

    pub fn index(&self, id: Key) -> usize {
        self.graph.by_id[&id]
    }

    pub fn describe(&self, i: usize) -> String {
        let item = &self.project.items[i];
        let mut text = format!("#{}  ·  {}", item.id, item.stage.label());
        if self.graph.blocked[i] {
            text.push_str("  ·  Blocked");
        }
        if !item.owner.trim().is_empty() {
            text.push_str(&format!("  ·  {}", item.owner));
        }
        text
    }

    pub fn blockers(&self, i: usize) -> Vec<&str> {
        let node = &self.project.items[i];
        let mut reasons = vec![];
        if !node.blocker.trim().is_empty() {
            reasons.push(node.blocker.as_str());
        }
        for &need in &node.needs {
            let other = &self.project.items[self.index(need)];
            if other.stage != Stage::Done {
                reasons.push(&other.title);
            }
        }
        reasons
    }

    pub fn changed(&self, change: Change) -> Result<Self> {
        let mut project = self.project.clone();
        let graph = &self.graph;
        let selected = match change {
            Change::Name(name) => {
                project.name = name;
                self.selected
            }
            Change::Add(place, name, stage) => Some(project.insert(graph, place, name, stage)?),
            Change::Move(id, how) => {
                project.relocate(graph, graph.index(id)?, how)?;
                Some(id)
            }
            Change::Delete(id) => project.delete(graph, graph.index(id)?)?,
            Change::Set(id, field, value) => {
                let item = &mut project.items[graph.index(id)?];
                match field {
                    Field::Title => item.title = value,
                    Field::Notes => item.notes = value,
                    Field::Owner => item.owner = value,
                    Field::Blocker => item.blocker = value,
                }
                Some(id)
            }
            Change::Stage(id, stage) => {
                project.items[graph.index(id)?].stage = stage;
                Some(id)
            }
            Change::Link(id, target) => {
                project.items[graph.index(id)?].needs.push(target);
                Some(id)
            }
            Change::Unlink(id, target) => {
                let needs = &mut project.items[graph.index(id)?].needs;
                ensure!(
                    needs.contains(&target),
                    "This prerequisite is no longer linked."
                );
                needs.retain(|&key| key != target);
                Some(id)
            }
        };
        let graph = project.validate()?;
        Ok(Self {
            project,
            graph,
            selected,
        })
    }
}

#[derive(Default)]
pub struct History {
    undo: VecDeque<State>,
    redo: Vec<State>,
    group: Option<(Key, Field)>,
}

impl History {
    pub fn apply(&mut self, state: &mut State, edit: Change) -> Result<()> {
        let group = match edit {
            Change::Set(key, field, _) if field != Field::Title => Some((key, field)),
            _ => None,
        };
        let next = state.changed(edit)?;
        let previous = std::mem::replace(state, next);
        if group.is_none() || group != self.group {
            self.undo.push_back(previous);
        }
        self.redo.clear();
        self.group = group;
        while self.undo.len() > 24
            || self
                .undo
                .iter()
                .map(|s| s.project.text_bytes())
                .sum::<usize>()
                > 12 * 1024 * 1024
        {
            self.undo.pop_front();
        }
        Ok(())
    }

    pub fn available(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }

    pub fn travel(&mut self, state: &mut State, redo: bool) -> bool {
        self.group = None;
        if redo {
            let Some(next) = self.redo.pop() else {
                return false;
            };
            self.undo.push_back(std::mem::replace(state, next));
        } else {
            let Some(previous) = self.undo.pop_back() else {
                return false;
            };
            self.redo.push(std::mem::replace(state, previous));
        }
        true
    }
}
