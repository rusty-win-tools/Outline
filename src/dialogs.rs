use crate::{
    Outline,
    project::{Change, Field, Key as ItemId, Move, Place, Project, Stage, State, TITLE},
};
use anyhow::{Result, ensure};
use pulse_ui::{egui::*, primary, small};

#[derive(Clone, Copy)]
pub enum Naming {
    Project,
    New,
    Item(ItemId),
    Add(Place, Stage),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Move,
    Link,
}

pub enum Dialog {
    Name {
        action: Naming,
        value: String,
        focus: bool,
    },
    Pick {
        action: Pick,
        source: ItemId,
        filter: String,
    },
    Open(Option<Box<State>>),
    Delete(ItemId),
    Unsaved,
    Guide,
}

impl Outline {
    pub fn name(&mut self, action: Naming) {
        let value = match action {
            Naming::Project => self.state.project.name.clone(),
            Naming::Item(id) => self.state.project.items[self.state.index(id)].title.clone(),
            _ => String::new(),
        };
        self.show(Dialog::Name {
            action,
            value,
            focus: true,
        });
    }

    pub fn pick(&mut self, source: ItemId, action: Pick) {
        self.show(Dialog::Pick {
            action,
            source,
            filter: String::new(),
        });
    }

    fn apply_name(&mut self, action: Naming, value: &str) -> Result<()> {
        let title = value.trim().to_owned();
        match action {
            Naming::New => {
                ensure!(
                    self.saving.is_none(),
                    "A local save is finishing. Try again in a moment."
                );
                self.replace(State::new(Project::named(title)?)?);
                Ok(())
            }
            Naming::Project => self.apply(Change::Name(title)),
            Naming::Item(id) => self.apply(Change::Set(id, Field::Title, title)),
            Naming::Add(place, stage) => self.apply(Change::Add(place, title, stage)),
        }
    }

    fn pick_item(
        &self,
        ui: &mut Ui,
        source: ItemId,
        action: Pick,
        filter: &mut String,
    ) -> Option<Change> {
        let t = self.shell.t;
        let start = self.state.index(source);
        let item = &self.state.project.items[start];
        ui.add(Label::new(format!("#{source}  {}", item.title)).truncate());
        pulse_ui::search(ui, filter, "Find a title, owner or #ID", 410.);
        let mut query = pulse_ui::TextFilter::new(filter.trim());
        let mut selected = None;
        ScrollArea::vertical().max_height(176.).show(ui, |ui| {
            let mut any = false;
            if action == Pick::Move && ui.button("Move to top level").clicked() {
                selected = Some(Change::Move(source, Move::Under(None)));
            }
            for (i, target) in self.state.project.items.iter().enumerate() {
                if i == start
                    || (action == Pick::Move && (start..self.state.graph.end[start]).contains(&i))
                    || (action == Pick::Link && item.needs.contains(&target.id))
                    || !(query.matches(&target.title)
                        || query.matches(&target.owner)
                        || query.matches(&format!("#{}", target.id)))
                {
                    continue;
                }
                any = true;
                if pulse_ui::item(ui, t, &target.title, &self.state.describe(i), false).clicked() {
                    selected = Some(match action {
                        Pick::Move => Change::Move(source, Move::Under(Some(target.id))),
                        Pick::Link => Change::Link(source, target.id),
                    });
                }
            }
            if !any {
                ui.label(small(t, "No other matching items."));
            }
        });
        selected
    }

    pub fn dialogs(&mut self, ctx: &Context) {
        let t = self.shell.t;
        if let Some(error) = &self.error {
            if pulse_ui::dialog(ctx, t, "Couldn't complete the action", |ui| {
                ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                    ui.label(error);
                });
                ui.button("Close").clicked()
            }) {
                self.error = None;
            }
            return;
        }
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let title = match &dialog {
            Dialog::Name { action, .. } => match action {
                Naming::Project => "Rename project",
                Naming::New => "Start a new project",
                Naming::Item(_) => "Rename item",
                Naming::Add(_, Stage::Todo) => "Add task",
                Naming::Add(Place::Root, _) => "New top-level idea",
                Naming::Add(Place::Child(_), _) => "Add child idea",
                Naming::Add(Place::Peer(_), _) => "Add sibling idea",
            },
            Dialog::Pick { action, .. } => match action {
                Pick::Link => "Choose a prerequisite",
                Pick::Move => "Move branch under…",
            },
            Dialog::Open(_) => "Switch projects?",
            Dialog::Delete(_) => "Delete branch?",
            Dialog::Unsaved => "Unsaved changes",
            Dialog::Guide => "Outline quick guide",
        };
        let closed = pulse_ui::dialog(ctx, t, title, |ui| {
            let mut result = None;
            let mut cancel = "Cancel";
            match &mut dialog {
                Dialog::Name {
                    action,
                    value,
                    focus,
                } => {
                    let input = TextEdit::singleline(value)
                        .hint_text("Name")
                        .char_limit(TITLE)
                        .desired_width(f32::INFINITY)
                        .show(ui);
                    if std::mem::take(focus) {
                        input.response.request_focus();
                        let mut state = input.state;
                        state.cursor.set_char_range(Some(text::CCursorRange::two(
                            text::CCursor::new(0),
                            text::CCursor::new(value.chars().count()),
                        )));
                        state.clear_undoer();
                        state.store(ctx, input.response.id);
                    }
                    let label = match action {
                        Naming::New => {
                            ui.label("This replaces the active project. Outline saves a local backup of your current work first.");
                            "Back up and create"
                        }
                        Naming::Add(place, _) => {
                            let location = match place {
                                Place::Root => "At the end of the project".into(),
                                Place::Child(id) => format!(
                                    "Under #{} · {}",
                                    id,
                                    self.state.project.items[self.state.index(*id)].title
                                ),
                                Place::Peer(id) => format!("After #{} and its children", id),
                            };
                            ui.add(Label::new(small(t, location)).truncate());
                            "Add"
                        }
                        _ => "Rename",
                    };
                    if primary(ui, t, label).clicked()
                        || input.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        result = Some(self.apply_name(*action, value));
                    }
                }
                Dialog::Pick {
                    action,
                    source,
                    filter,
                } => {
                    if let Some(edit) = self.pick_item(ui, *source, *action, filter) {
                        result = Some(self.apply(edit));
                    }
                }
                Dialog::Open(next) => {
                    if let Some(state) = next.as_ref() {
                        ui.label(&state.project.name);
                        ui.label(small(
                            t,
                            format!(
                                "{} items  ·  {} tasks  ·  {} blocked",
                                state.project.items.len(),
                                state.graph.tasks,
                                state.graph.blocked_tasks
                            ),
                        ));
                    }
                    ui.label("This opens a local copy. Your current work is backed up first. The chosen file is never edited.");
                    if ui
                        .add_enabled(self.saving.is_none(), Button::new("Back up and open"))
                        .clicked()
                        && let Some(state) = next.take()
                    {
                        self.replace(*state);
                        result = Some(Ok(()));
                    }
                }
                Dialog::Delete(id) => {
                    let i = self.state.index(*id);
                    let count = self.state.graph.end[i] - i;
                    ui.label(format!("Remove “{}” and all its descendants? This affects {count} item(s), including any folded branches.", self.state.project.items[i].title));
                    ui.label(small(t, "Other items must not depend on this branch. You can undo before switching projects or exiting."));
                    if ui
                        .button(RichText::new("Delete branch").color(t.danger))
                        .clicked()
                    {
                        result = Some(self.apply(Change::Delete(*id)));
                    }
                }
                Dialog::Unsaved => {
                    ui.label("The local save failed. Cancel to retry or save a new project copy. Exit without saving your changes?");
                    if ui
                        .button(RichText::new("Exit without saving").color(t.danger))
                        .clicked()
                    {
                        self.discard = true;
                        return true;
                    }
                }
                Dialog::Guide => {
                    cancel = "Close";
                    ScrollArea::vertical().max_height(294.).show(ui, |ui| {
                        ui.label("Create a top-level idea, then add children and siblings. Drag a branch onto another row to move it inside. Double-click an outline row to rename.");
                        ui.label("In Map, drag the background to pan, use the wheel to zoom, or double-click a branch to fold it. Link, then select a prerequisite. Arrows point to what an item needs.");
                        ui.label("Make a task in Details. Only explicit links and the blocker field prevent completion. An idea counts as open until it's marked Done.");
                        ui.label(small(t, "Ctrl+1–4  Pages  ·  Ctrl+B  Sidebar  ·  Ctrl+F  Find\nArrows  Navigate/fold  ·  Ctrl+arrows  Move branch\nInsert  Child  ·  Enter  Sibling  ·  Ctrl+Enter  Top level\nF2  Rename  ·  Delete  Remove branch  ·  Space  Task/done\nCtrl+L  Link  ·  Ctrl+M  Move  ·  Ctrl+Z / Y  Undo / redo\nCtrl+N / O  New / open  ·  Ctrl+S  Save locally\nCtrl+Shift+S  Save copy  ·  Ctrl+E  Export"));
                        ui.label(small(t, format!("Local autosave: {}", self.path().display())));
                    });
                }
            }
            match result {
                Some(Ok(())) => return true,
                Some(Err(e)) => self.form_error = format!("{e:#}"),
                None => {}
            }
            if !self.form_error.is_empty() {
                ScrollArea::vertical()
                    .id_salt("form-error")
                    .max_height(70.)
                    .show(ui, |ui| {
                        ui.colored_label(t.danger, &self.form_error);
                    });
            }
            ui.button(cancel).clicked()
        });
        if !closed {
            self.dialog = Some(dialog);
        } else {
            ctx.request_repaint();
        }
    }
}
