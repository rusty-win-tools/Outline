use crate::{
    EXPORT, MAP, Outline, TASKS, TREE, View,
    dialogs::{Dialog, Naming, Pick},
    project::{Change, Key as ItemId, Move, Place, Stage, State},
};
use pulse_ui::{TextFilter, egui::*};

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Ready,
    Doing,
    Blocked,
    Done,
}

impl View {
    pub fn rows(&self, state: &State) -> Vec<usize> {
        if self.page == MAP || (self.page == TREE && self.search.is_empty()) {
            return state.branch_rows(&self.folded);
        }
        let mut query = TextFilter::new(self.search.trim());
        state
            .project
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let blocked = state.graph.blocked[i];
                if self.page == TASKS {
                    let include = match self.filter {
                        Filter::All => true,
                        Filter::Ready => item.stage == Stage::Todo && !blocked,
                        Filter::Doing => item.stage == Stage::Doing,
                        Filter::Blocked => blocked,
                        Filter::Done => item.stage == Stage::Done,
                    };
                    if item.stage == Stage::Idea || !include {
                        return None;
                    }
                }
                (query.matches(&item.title)
                    || query.matches(&item.owner)
                    || query.matches(&item.notes)
                    || query.matches(&item.blocker)
                    || (blocked && state.blockers(i).iter().any(|s| query.matches(s)))
                    || query.matches(&format!("#{}", item.id)))
                .then_some(i)
            })
            .collect()
    }
}

impl Outline {
    pub fn reveal_selection(&mut self) {
        if let Some(i) = self.state.selected_index() {
            for ancestor in self.state.ancestors(i) {
                self.view
                    .folded
                    .remove(&self.state.project.items[ancestor].id);
            }
            self.view.reveal = true;
            self.view.map.center();
        }
    }

    pub fn select(&mut self, id: ItemId, reveal: bool) {
        if self.state.graph.index(id).is_ok() {
            self.state.selected = Some(id);
            if reveal {
                self.reveal_selection();
            }
        }
    }

    pub fn visit(&mut self, id: ItemId, page: usize) {
        self.view.search.clear();
        self.view.page = page;
        self.view.map.linking = None;
        self.select(id, true);
    }

    pub fn fold(&mut self, id: ItemId) {
        let i = self.state.index(id);
        if self.state.graph.children[i].is_empty() {
            return;
        }
        self.state.selected = Some(id);
        if !self.view.folded.insert(id) {
            self.view.folded.remove(&id);
        }
        self.view.map.center();
    }

    pub fn toggle_stage(&mut self, i: usize) {
        let item = &self.state.project.items[i];
        let next = match item.stage {
            Stage::Idea | Stage::Done => Stage::Todo,
            Stage::Todo | Stage::Doing => Stage::Done,
        };
        self.commit(Change::Stage(item.id, next));
    }

    fn navigate(&mut self, rows: &[usize], key: Key) {
        let index = self.state.selected_index();
        let at = index.and_then(|i| rows.iter().position(|&row| row == i));
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let next = match key {
            Key::Home => 0,
            Key::End => last,
            Key::ArrowDown => at.map_or(0, |a| (a + 1).min(last)),
            Key::ArrowUp => at.map_or(last, |a| a.saturating_sub(1)),
            _ => return,
        };
        self.select(self.state.project.items[rows[next]].id, true);
    }

    fn horizontal(&mut self, i: usize, right: bool) {
        let item = &self.state.project.items[i];
        let children = &self.state.graph.children[i];
        if right {
            if self.view.folded.contains(&item.id) {
                self.fold(item.id);
            } else if let Some(&child) = children.first() {
                self.select(self.state.project.items[child].id, true);
            }
        } else if !children.is_empty() && !self.view.folded.contains(&item.id) {
            self.fold(item.id);
        } else if let Some(parent) = item.parent {
            self.select(parent, true);
        }
    }

    pub fn keyboard(&mut self, ctx: &Context) {
        if Popup::is_any_open(ctx) {
            return;
        }
        let ctrl = |key| ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key));
        let plain = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let paths = pulse_ui::dropped(ctx);
        if !paths.is_empty() {
            if paths.len() == 1 {
                self.open(paths[0].clone());
            } else {
                self.error = Some("Drop one .outline project at a time.".into());
            }
            return;
        }
        if !ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Key { pressed: true, .. }))
        }) {
            return;
        }
        for (page, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
            .into_iter()
            .enumerate()
        {
            if ctrl(key) {
                self.view.page = page;
                return;
            }
        }
        if plain(Key::F1) {
            self.show(Dialog::Guide);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::S)) {
            self.copy_project();
            return;
        }
        if ctrl(Key::S) {
            self.save();
            return;
        }
        if ctrl(Key::O) {
            self.choose();
            return;
        }
        if ctrl(Key::N) {
            self.name(Naming::New);
            return;
        }
        if ctrl(Key::E) {
            self.view.page = EXPORT;
            return;
        }
        if self.view.map.linking.is_some() && plain(Key::Escape) {
            self.view.map.linking = None;
            return;
        }
        if ctx.wants_keyboard_input() || self.view.page == EXPORT {
            return;
        }
        if ctrl(Key::Z) {
            self.undo(false);
            return;
        }
        if ctrl(Key::Y) {
            self.undo(true);
            return;
        }
        if self.view.page == MAP {
            if ctrl(Key::Num0) {
                self.view.map.fit();
                return;
            }
            if plain(Key::F6) {
                self.view.map.center();
                return;
            }
        }
        let stage = if self.view.page == TASKS {
            Stage::Todo
        } else {
            Stage::Idea
        };
        if ctrl(Key::Enter) {
            self.name(Naming::Add(Place::Root, stage));
            return;
        }
        let rows = self.view.rows(&self.state);
        let current = self.state.selected_index().filter(|i| rows.contains(i));
        if let Some(i) = current {
            let id = self.state.project.items[i].id;
            if self.view.page != TASKS && self.view.search.is_empty() {
                for (key, movement) in [
                    (Key::ArrowUp, Move::Up),
                    (Key::ArrowDown, Move::Down),
                    (Key::ArrowLeft, Move::Outdent),
                    (Key::ArrowRight, Move::Indent),
                ] {
                    if ctrl(key) {
                        self.commit(Change::Move(id, movement));
                        return;
                    }
                }
                if plain(Key::ArrowLeft) {
                    self.horizontal(i, false);
                    return;
                }
                if plain(Key::ArrowRight) {
                    self.horizontal(i, true);
                    return;
                }
            }
            if plain(Key::F2) {
                self.name(Naming::Item(id));
                return;
            }
            if plain(Key::Delete) {
                self.show(Dialog::Delete(id));
                return;
            }
            if plain(Key::Space) {
                self.toggle_stage(i);
                return;
            }
            if ctrl(Key::L) {
                self.pick(id, Pick::Link);
                return;
            }
            if ctrl(Key::M) {
                self.pick(id, Pick::Move);
                return;
            }
        }
        let child = plain(Key::Insert);
        if child || plain(Key::Enter) {
            let place = current.map_or(Place::Root, |i| {
                let id = self.state.project.items[i].id;
                if child {
                    Place::Child(id)
                } else {
                    Place::Peer(id)
                }
            });
            self.name(Naming::Add(place, stage));
            return;
        }
        for key in [Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End] {
            if plain(key) {
                self.navigate(&rows, key);
                return;
            }
        }
    }
}
