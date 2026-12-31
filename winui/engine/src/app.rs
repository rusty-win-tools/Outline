use anyhow::{Context, Result, bail, ensure};
use rusty_outline_engine::{
    diagram::{self, Diagram, HEIGHT, WIDTH},
    export::Format,
    project::{Change, Key, Move, Place, Project, Stage, State},
    storage,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    path::{Component, Path, PathBuf},
};

#[derive(Default)]
pub struct Engine {
    active: Option<Book>,
}

struct Book {
    path: Option<PathBuf>,
    state: State,
    previous: VecDeque<State>,
    future: VecDeque<State>,
    edit_group: Option<(Key, u64)>,
    folded: HashSet<Key>,
    focus_links: bool,
    pending: Option<State>,
}

#[derive(Deserialize)]
struct Details {
    id: Key,
    title: String,
    stage: Stage,
    notes: String,
    owner: String,
    blocker: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    State,
    Save,
    Prepare {
        paths: [PathBuf; 1],
    },
    Cancel,
    Open {
        confirmed: bool,
    },
    New {
        name: String,
        confirmed: bool,
    },
    Rename {
        name: String,
    },
    Add {
        place: String,
        id: Option<Key>,
        title: String,
        stage: Stage,
    },
    Edit {
        #[serde(flatten)]
        details: Details,
        group: Option<u64>,
    },
    Move {
        id: Key,
        direction: String,
        target: Option<Key>,
    },
    Link {
        id: Key,
        target: Key,
    },
    Unlink {
        id: Key,
        target: Key,
    },
    Delete {
        id: Key,
        confirmed: bool,
    },
    Select {
        id: Key,
    },
    Fold {
        id: Key,
    },
    ExpandAll,
    Toggle {
        id: Key,
    },
    FocusLinks {
        focused: bool,
    },
    Undo,
    Redo,
    Preview {
        format: String,
    },
    Export {
        format: String,
        folder: PathBuf,
        name: String,
        draft: Option<Details>,
    },
}

fn local(path: &Path) -> Result<()> {
    ensure!(
        crate::store::local(path) && !path.components().any(|p| p == Component::ParentDir),
        "Choose a file on a local drive."
    );
    Ok(())
}

fn export_name(name: &str) -> Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    ensure!(
        !device
            && !name.trim().is_empty()
            && name.encode_utf16().count() <= 200
            && !name.ends_with([' ', '.'])
            && !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
            && !name.chars().any(char::is_control),
        "Enter an unused filename without a folder or extension."
    );
    Ok(())
}

fn remember(stack: &mut VecDeque<State>, state: State) {
    stack.push_back(state);
    let mut bytes = 0;
    let keep = stack
        .iter()
        .rev()
        .take(24)
        .take_while(|s| {
            bytes += s.project.name.len()
                + s.project
                    .items
                    .iter()
                    .map(|i| i.title.len() + i.owner.len() + i.notes.len() + i.blocker.len())
                    .sum::<usize>();
            bytes <= 12 * 1024 * 1024
        })
        .count();
    stack.drain(..stack.len() - keep);
}

impl Engine {
    pub fn handle(&mut self, request: &Value) -> Result<Value> {
        let book = if let Some(book) = &mut self.active {
            book
        } else {
            let path = crate::data_dir()?.join("project.json");
            self.active
                .insert(Book::new(storage::read_local(&path)?, Some(path)))
        };
        if request["op"] != "open" {
            book.pending = None;
        }
        book.handle(serde_json::from_value(request.clone())?)
    }
}

impl Book {
    fn new(state: State, path: Option<PathBuf>) -> Self {
        Self {
            state,
            path,
            previous: VecDeque::new(),
            future: VecDeque::new(),
            edit_group: None,
            folded: HashSet::new(),
            focus_links: false,
            pending: None,
        }
    }

    fn store(&self, next: &Project, switching: bool) -> Result<Option<PathBuf>> {
        if let Some(path) = &self.path {
            ensure!(
                storage::read_local(path)?.project == self.state.project,
                "Another window changed this project. Save a copy and reopen Outline."
            );
            if switching {
                return storage::replace(path, &self.state.project, next);
            }
            storage::save_local(path, next)?;
        }
        Ok(None)
    }

    fn reveal(&mut self) {
        let graph = &self.state.graph;
        self.folded
            .retain(|&id| graph.index(id).is_ok_and(|i| !graph.children[i].is_empty()));
        if let Some(i) = self.state.selected_index() {
            for p in self.state.ancestors(i) {
                self.folded.remove(&self.state.project.items[p].id);
            }
        }
    }

    fn edited(&self, details: Details) -> Result<State> {
        let mut project = self.state.project.clone();
        let row = &mut project.items[self.state.graph.index(details.id)?];
        row.title = details.title;
        row.notes = details.notes;
        row.owner = details.owner;
        row.stage = details.stage;
        row.blocker = details.blocker;
        let mut next = State::new(project)?;
        next.selected = Some(details.id);
        Ok(next)
    }

    fn edit(&mut self, next: State, group: Option<(Key, u64)>) -> Result<()> {
        if self.state.project != next.project {
            self.store(&next.project, false)?;
            let old = std::mem::replace(&mut self.state, next);
            if group.is_none() || self.edit_group != group {
                remember(&mut self.previous, old);
            }
            self.future.clear();
        } else {
            self.state.selected = next.selected;
        }
        self.edit_group = group;
        self.reveal();
        Ok(())
    }

    fn change(&mut self, change: Change) -> Result<()> {
        self.edit(self.state.changed(change)?, None)
    }

    fn replace(&mut self, next: State, confirmed: bool) -> Result<Option<PathBuf>> {
        ensure!(confirmed, "Confirm switching projects.");
        let backup = self.store(&next.project, true)?;
        *self = Book::new(next, self.path.take());
        Ok(backup)
    }

    fn travel(&mut self, redo: bool) -> Result<()> {
        let stack = if redo { &self.future } else { &self.previous };
        if let Some(next) = stack.back() {
            self.store(&next.project, false)?;
            let (from, to) = if redo {
                (&mut self.future, &mut self.previous)
            } else {
                (&mut self.previous, &mut self.future)
            };
            remember(
                to,
                std::mem::replace(&mut self.state, from.pop_back().unwrap()),
            );
            self.edit_group = None;
            self.reveal();
        }
        Ok(())
    }

    fn export(&self, format: &str) -> Result<(&'static str, String)> {
        let kind = match format {
            "outline" => Format::Outline,
            "tasks" => Format::Tasks,
            "map" => Format::Map,
            "copy" => {
                return Ok((
                    "outline",
                    String::from_utf8(storage::encode(&self.state.project)?)?,
                ));
            }
            _ => bail!("Select an export format."),
        };
        Ok((kind.extension(), kind.render(self.state.project.clone())?))
    }

    fn handle(&mut self, cmd: Request) -> Result<Value> {
        let mut backup = None;
        match cmd {
            Request::State => {}
            Request::Save => {
                self.store(&self.state.project, false)?;
            }
            Request::Prepare { paths: [path] } => {
                self.pending = None;
                local(&path)?;
                ensure!(
                    path.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("outline"))
                        && path.symlink_metadata()?.is_file(),
                    "Choose a regular .outline file, not a folder or link."
                );
                let pending = storage::open(&path)?;
                let result = json!({"name":pending.project.name,"items":pending.project.items.len(),
                    "tasks":pending.graph.tasks,"blocked":pending.graph.blocked_tasks});
                self.pending = Some(pending);
                return Ok(result);
            }
            Request::Cancel => {
                self.pending = None;
                return Ok(json!(true));
            }
            Request::Open { confirmed } => {
                let next = self.pending.take().context("Open a project first.")?;
                backup = self.replace(next, confirmed)?;
            }
            Request::New { name, confirmed } => {
                backup = self.replace(State::new(Project::named(name)?)?, confirmed)?;
            }
            Request::Rename { name } => self.change(Change::Name(name))?,
            Request::Add {
                place,
                id,
                title,
                stage,
            } => {
                let id = || id.context("Select a branch first.");
                let place = match place.as_str() {
                    "root" => Place::Root,
                    "child" => Place::Child(id()?),
                    "peer" => Place::Peer(id()?),
                    _ => bail!("Select a position."),
                };
                self.change(Change::Add(place, title, stage))?;
            }
            Request::Edit { details, group } => {
                let group = group.map(|number| (details.id, number));
                self.edit(self.edited(details)?, group)?;
            }
            Request::Move {
                id,
                direction,
                target,
            } => {
                let movement = match direction.as_str() {
                    "up" => Move::Up,
                    "down" => Move::Down,
                    "indent" => Move::Indent,
                    "outdent" => Move::Outdent,
                    "under" => Move::Under(target),
                    _ => bail!("Select a move."),
                };
                self.change(Change::Move(id, movement))?;
            }
            Request::Link { id, target } => self.change(Change::Link(id, target))?,
            Request::Unlink { id, target } => self.change(Change::Unlink(id, target))?,
            Request::Delete { id, confirmed } => {
                ensure!(confirmed, "Confirm branch deletion.");
                self.change(Change::Delete(id))?;
            }
            Request::Select { id } => {
                self.state.graph.index(id)?;
                self.edit_group = None;
                self.state.selected = Some(id);
                self.reveal();
            }
            Request::Fold { id } => {
                let i = self.state.graph.index(id)?;
                ensure!(
                    !self.state.graph.children[i].is_empty(),
                    "No children to fold."
                );
                if !self.folded.insert(id) {
                    self.folded.remove(&id);
                }
                self.state.selected = Some(id);
                self.reveal();
            }
            Request::ExpandAll => self.folded.clear(),
            Request::Toggle { id } => {
                let i = self.state.graph.index(id)?;
                let stage = match self.state.project.items[i].stage {
                    Stage::Idea | Stage::Done => Stage::Todo,
                    Stage::Todo | Stage::Doing => Stage::Done,
                };
                self.change(Change::Stage(id, stage))?;
            }
            Request::FocusLinks { focused } => self.focus_links = focused,
            Request::Undo => self.travel(false)?,
            Request::Redo => self.travel(true)?,
            Request::Preview { format } => {
                let (extension, text) = self.export(&format)?;
                return Ok(json!({
                    "extension":extension, "bytes":text.len(),
                    "text":(extension=="md").then_some(text),
                    "map":(format=="map").then(|| self.snapshot(true)),
                }));
            }
            Request::Export {
                format,
                folder,
                name,
                draft,
            } => {
                local(&folder)?;
                ensure!(
                    folder.symlink_metadata()?.is_dir(),
                    "Select a local folder."
                );
                export_name(&name)?;
                let (ext, text) = if let Some(details) = draft {
                    ensure!(format == "copy", "Save the draft as an editable copy.");
                    let next = self.edited(details)?;
                    (
                        "outline",
                        String::from_utf8(storage::encode(&next.project)?)?,
                    )
                } else {
                    self.export(&format)?
                };
                let path = folder.join(format!("{name}.{ext}"));
                local(&path)?;
                storage::write_new(&path, ext, text.as_bytes())?;
                return Ok(json!({"file":path}));
            }
        }
        let mut view = self.snapshot(false);
        view["backup"] = json!(backup);
        Ok(view)
    }

    fn snapshot(&self, expanded: bool) -> Value {
        let s = &self.state;
        let g = &s.graph;
        let empty = HashSet::new();
        let folded = if expanded { &empty } else { &self.folded };
        let diagram = Diagram::arrange(s, folded);
        let mut edges = vec![];
        let dense = s
            .project
            .items
            .iter()
            .map(|row| row.needs.len())
            .sum::<usize>()
            > 384;
        let focused = dense || (!expanded && self.focus_links);
        let points = |p: &[emath::Pos2]| p.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>();
        for &i in &diagram.rows {
            let item = &s.project.items[i];
            let Some(p) = diagram.centers[i] else {
                continue;
            };
            if let Some(parent) = item.parent.and_then(|id| diagram.centers[s.index(id)]) {
                edges.push(json!({"arrow":false,"related":false,"points":points(&diagram::branch(parent,p))}));
            }
            for &id in &item.needs {
                let related = [Some(item.id), Some(id)].contains(&s.selected);
                if focused && !related {
                    continue;
                }
                if let Some(q) = diagram.centers[s.index(id)] {
                    edges.push(json!({"arrow":true,"related":related,"points":points(&diagram::dependency(p,q))}));
                }
            }
        }
        let rows=s.project.items.iter().enumerate().map(|(i,item)|json!({
            "item":item,"depth":g.depth[i],"count":g.end[i]-i,"folded":folded.contains(&item.id),
            "description":s.describe(i),"blocked":g.blocked[i],"reasons":s.blockers(i),
            "position":diagram.centers[i].map(|p|[p.x-WIDTH/2.,p.y-HEIGHT/2.]),
            "dependents":g.dependents[i].iter().map(|&p|s.project.items[p].id).collect::<Vec<_>>(),
        })).collect::<Vec<_>>();
        json!({"name":s.project.name, "selected":s.selected, "rows":rows, "edges":edges, "path":self.path,
            "filename":storage::filename(&s.project.name,""),"focused":focused,"dense":dense,
            "undo":!self.previous.is_empty(),"redo":!self.future.is_empty(),
            "tasks":g.tasks,"done":g.done,"blocked":g.blocked_tasks, "width":diagram.size.x, "height":diagram.size.y,
            "cardWidth":WIDTH,"cardHeight":HEIGHT})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch() -> Result<Book> {
        let state = State::new(Project::default())?
            .changed(Change::Add(Place::Root, "Workshop".into(), Stage::Idea))?
            .changed(Change::Add(Place::Child(1), "Room".into(), Stage::Todo))?
            .changed(Change::Add(
                Place::Peer(2),
                "Invitations".into(),
                Stage::Todo,
            ))?;
        Ok(Book::new(state, None))
    }

    #[test]
    fn export_names_fit_unicode_suggestions_and_reject_devices_or_paths() {
        let suggestion = storage::filename(&"会".repeat(72), "-tasks");
        assert!(export_name(&suggestion).is_ok());
        for bad in [
            "",
            "aux",
            "NUL.report",
            "Com1",
            "LPT²",
            r"..\outside",
            "name:stream",
            ".",
        ] {
            assert!(export_name(bad).is_err());
        }
    }

    #[test]
    fn focus_is_a_view_filter_and_quick_completion_obeys_dependencies() -> Result<()> {
        let mut book = branch()?;
        book.handle(Request::Link { id: 3, target: 2 })?;
        book.handle(Request::Select { id: 1 })?;
        let snap = book.handle(Request::FocusLinks { focused: true })?;
        assert_eq!(snap["edges"].as_array().unwrap().len(), 2);
        assert_eq!(
            book.handle(Request::Select { id: 2 })?["edges"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(book.handle(Request::Toggle { id: 3 }).is_err());
        assert_eq!(book.handle(Request::Toggle { id: 2 })?["blocked"], 0);
        assert_eq!(book.handle(Request::Toggle { id: 3 })?["done"], 2);
        assert!(book.handle(Request::Toggle { id: 2 }).is_err());
        book.handle(Request::Undo)?;
        assert_eq!(book.handle(Request::Toggle { id: 2 })?["done"], 0);
        Ok(())
    }

    #[test]
    fn folding_hides_only_map_rows_and_not_export_or_search_data() -> Result<()> {
        let mut book = branch()?;
        book.handle(Request::Link { id: 3, target: 2 })?;
        book.handle(Request::FocusLinks { focused: true })?;
        let snap = book.handle(Request::Fold { id: 1 })?;
        assert_eq!(snap["rows"][2]["reasons"][0], "Room");
        assert!(snap["rows"][2]["position"].is_null());
        assert!(snap["edges"].as_array().unwrap().is_empty());
        assert!(book.export("tasks")?.1.contains("Depends on: #2 Room"));
        assert!(book.export("map")?.1.contains("class=\"dependency\""));
        let preview = book.handle(Request::Preview {
            format: "map".into(),
        })?;
        assert!(preview["map"]["rows"][2]["position"].is_array());
        assert_eq!(preview["map"]["edges"].as_array().unwrap().len(), 3);
        assert_eq!(snap, book.handle(Request::State)?);
        let reopened = book.handle(Request::ExpandAll)?;
        assert!(reopened["rows"][2]["position"].is_array());
        assert_eq!(reopened["edges"].as_array().unwrap().len(), 2);
        assert_eq!(book.handle(Request::Undo)?["blocked"], 0);
        Ok(())
    }

    #[test]
    fn typing_is_grouped_without_mutating_history_on_a_failed_validation() -> Result<()> {
        let mut book = branch()?;
        let update = |group: u64, owner: &str, note: &str| {
            serde_json::from_value::<Request>(json!({
                "op":"edit", "id":2, "title":"Room", "stage":"todo", "owner":owner,
                "blocker":"", "notes":note, "group":group
            }))
        };
        book.handle(update(10, "J", "")?)?;
        book.handle(update(10, "Jo", "")?)?;
        assert!(book.handle(update(10, &"X".repeat(81), "")?).is_err());
        book.handle(update(10, "Joy", "")?)?;
        book.handle(update(11, "Joy", "At 9am\nLevel 2")?)?;
        assert_eq!(book.previous.len(), 2);
        let before_notes = book.handle(Request::Undo)?;
        assert_eq!(before_notes["rows"][1]["item"]["owner"], "Joy");
        assert_eq!(before_notes["rows"][1]["item"]["notes"], "");
        assert_eq!(book.handle(Request::Undo)?["rows"][1]["item"]["owner"], "");
        book.handle(Request::Redo)?;
        let restored = book.handle(Request::Redo)?;
        assert_eq!(restored["rows"][1]["item"]["notes"], "At 9am\nLevel 2");
        Ok(())
    }

    #[test]
    fn rejected_or_cancelled_review_cannot_replace_the_project() -> Result<()> {
        let mut engine = Engine {
            active: Some(branch()?),
        };
        let original = engine.handle(&json!({"op":"state"}))?;
        for paths in [
            json!([]),
            json!(["one.outline", "two.outline"]),
            json!(["relative.outline"]),
            json!([r"C:\Folder\..\copy.outline"]),
            json!([r"\\server\copy.outline"]),
            json!([r"C:\copy.svg"]),
        ] {
            engine.active.as_mut().unwrap().pending = Some(State::new(Project::default())?);
            assert!(
                engine
                    .handle(&json!({"op":"prepare","paths":paths}))
                    .is_err()
            );
            assert!(
                engine
                    .handle(&json!({"op":"open","confirmed":true}))
                    .is_err()
            );
        }
        engine.active.as_mut().unwrap().pending = Some(State::new(Project::default())?);
        engine.handle(&json!({"op":"cancel"}))?;
        assert!(
            engine
                .handle(&json!({"op":"open","confirmed":true}))
                .is_err()
        );
        assert_eq!(original, engine.handle(&json!({"op":"state"}))?);
        Ok(())
    }

    #[test]
    fn failed_edits_and_cycles_do_not_corrupt_undo() -> Result<()> {
        let mut book = branch()?;
        let before = book.state.project.clone();
        book.handle(Request::Link { id: 3, target: 2 })?;
        assert!(book.handle(Request::Link { id: 2, target: 3 }).is_err());
        assert!(
            book.handle(Request::Move {
                id: 2,
                direction: "under".into(),
                target: Some(3)
            })
            .is_ok()
        );
        assert!(
            book.handle(Request::Move {
                id: 3,
                direction: "under".into(),
                target: Some(2)
            })
            .is_err()
        );
        book.handle(Request::Undo)?;
        assert!(
            book.handle(Request::Edit {
                group: None,
                details: Details {
                    id: 3,
                    title: "New".into(),
                    owner: "Speaker".into(),
                    notes: "".into(),
                    blocker: "".into(),
                    stage: Stage::Done
                }
            })
            .is_err()
        );
        assert_eq!(book.state.project.items[2].title, "Invitations");
        book.handle(Request::Undo)?;
        assert_eq!(book.state.project, before);
        assert_eq!(book.handle(Request::Redo)?["blocked"], 1);
        Ok(())
    }

    #[test]
    fn deletion_must_be_confirmed_and_respect_incoming_links() -> Result<()> {
        let mut book = branch()?;
        assert!(
            book.handle(Request::Delete {
                id: 1,
                confirmed: false
            })
            .is_err()
        );
        book.handle(Request::Link { id: 3, target: 2 })?;
        assert!(
            book.handle(Request::Delete {
                id: 2,
                confirmed: true
            })
            .is_err()
        );
        book.handle(Request::Delete {
            id: 1,
            confirmed: true,
        })?;
        assert!(book.state.project.items.is_empty());
        Ok(())
    }
}
