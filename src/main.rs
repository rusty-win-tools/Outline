#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod diagram;
mod dialogs;
mod export;
mod navigation;
mod project;
mod storage;
#[cfg(test)]
mod tests;
mod views;

use canvas::Canvas;
use dialogs::{Dialog, Naming};
use export::Format;
use navigation::Filter;
use project::{Change, History, Project, State};
use pulse_ui::{
    Shell, eframe,
    egui::{self, *},
    glyph_button, small,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use storage::Job;

const TREE: usize = 0;
const MAP: usize = 1;
const TASKS: usize = 2;
const EXPORT: usize = 3;
const PAGES: &[(&str, &str)] = &[
    ("\u{e8fd}", "Outline"),
    ("\u{e8f0}", "Map"),
    ("\u{e9d5}", "Tasks"),
    ("\u{e898}", "Export"),
];

fn main() {
    pulse_ui::run("Outline", |_, shell| Outline::new(shell));
}

enum Outcome {
    Loaded(State),
    Inspected(State),
    Replaced(State, Option<PathBuf>),
    Written(PathBuf),
}

#[derive(Default)]
struct View {
    page: usize,
    folded: HashSet<project::Key>,
    hide_inspector: bool,
    reveal: bool,
    search: String,
    filter: Filter,
    map: Canvas,
    preview: Canvas,
    format: Format,
    chunk: usize,
}

#[derive(Default)]
struct Preview {
    active: Option<(u64, Format, Job<Arc<str>>)>,
    ready: Option<(u64, Format, Result<Arc<str>, String>)>,
}

struct Outline {
    shell: Shell,
    state: State,
    history: History,
    view: View,
    preview: Preview,
    generation: u64,
    revision: u64,
    saved: u64,
    edited: Instant,
    loading: bool,
    closing: bool,
    discard: bool,
    io: Option<Job<Outcome>>,
    saving: Option<Job<u64>>,
    error: Option<String>,
    save_error: Option<String>,
    dialog: Option<Dialog>,
    form_error: String,
}

impl Outline {
    fn new(shell: Shell) -> Self {
        let mut app = Self {
            shell,
            state: State::new(Project::default()).unwrap(),
            history: History::default(),
            view: View::default(),
            preview: Preview::default(),
            generation: 0,
            revision: 0,
            saved: 0,
            edited: Instant::now(),
            loading: true,
            closing: false,
            discard: false,
            io: None,
            saving: None,
            error: None,
            save_error: None,
            dialog: None,
            form_error: String::new(),
        };
        app.load();
        app
    }

    fn path(&self) -> PathBuf {
        self.shell.dir.join("project.json")
    }

    fn changed(&mut self) {
        self.revision += 1;
        self.edited = Instant::now();
        self.preview.ready = None;
    }

    fn apply(&mut self, change: Change) -> anyhow::Result<()> {
        let restructure = matches!(
            change,
            Change::Add(..) | Change::Move(..) | Change::Delete(_)
        );
        let added = matches!(change, Change::Add(..));
        self.history.apply(&mut self.state, change)?;
        if added {
            self.view.search.clear();
            self.view.filter = Filter::All;
        }
        if restructure {
            self.refresh_branches();
        }
        self.changed();
        Ok(())
    }

    fn commit(&mut self, change: Change) {
        if let Err(e) = self.apply(change) {
            self.error = Some(format!("{e:#}"));
        }
    }

    fn undo(&mut self, redo: bool) {
        if self.history.travel(&mut self.state, redo) {
            self.generation += 1;
            self.changed();
            self.refresh_branches();
        }
    }

    fn refresh_branches(&mut self) {
        let graph = &self.state.graph;
        self.view
            .folded
            .retain(|&id| graph.index(id).is_ok_and(|i| !graph.children[i].is_empty()));
        self.view.map.linking = None;
        self.reveal_selection();
    }

    fn show(&mut self, dialog: Dialog) {
        self.form_error.clear();
        self.dialog = Some(dialog);
    }

    fn load(&mut self) {
        let path = self.path();
        self.error = None;
        self.io = Some(Job::start("Opening local project", move || {
            Ok(Outcome::Loaded(storage::read_local(&path)?))
        }));
    }

    fn open(&mut self, path: PathBuf) {
        self.io = Some(Job::start("Checking project", move || {
            Ok(Outcome::Inspected(storage::open(&path)?))
        }));
    }

    fn choose(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open a copy of a project")
            .add_filter("Outline project", &["outline"])
            .pick_file()
        {
            self.open(path);
        }
    }

    fn replace(&mut self, next: State) {
        let path = self.path();
        let old = self.state.project.clone();
        self.io = Some(Job::start("Switching projects", move || {
            let backup = storage::replace(&path, &old, &next.project)?;
            Ok(Outcome::Replaced(next, backup))
        }));
    }

    fn save(&mut self) {
        if self.saving.is_some() || self.io.is_some() || self.loading {
            return;
        }
        let (path, project, revision) = (self.path(), self.state.project.clone(), self.revision);
        self.save_error = None;
        self.saving = Some(Job::start("Saving locally", move || {
            storage::save_local(&path, &project)?;
            Ok(revision)
        }));
    }

    fn copy_project(&mut self) {
        let name = storage::filename(&self.state.project.name, ".outline");
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Save a new editable project copy")
            .add_filter("Outline project", &["outline"])
            .set_file_name(name)
            .save_file()
        {
            let project = self.state.project.clone();
            self.io = Some(Job::start("Saving a copy", move || {
                storage::write_new(&path, "outline", &storage::encode(&project)?)?;
                Ok(Outcome::Written(path))
            }));
        }
    }

    fn export(&mut self, content: Arc<str>) {
        let format = self.view.format;
        let extension = format.extension();
        let name = storage::filename(&self.state.project.name, format.suffix());
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export to a new file")
            .add_filter(
                if format == Format::Map {
                    "SVG map"
                } else {
                    "Markdown"
                },
                &[extension],
            )
            .set_file_name(name)
            .save_file()
        {
            self.io = Some(Job::start("Writing export", move || {
                storage::write_new(&path, extension, content.as_bytes())?;
                Ok(Outcome::Written(path))
            }));
        }
    }

    fn poll(&mut self) {
        if let Some(result) = self.saving.as_ref().and_then(Job::poll) {
            self.saving = None;
            match result {
                Ok(revision) => self.saved = revision,
                Err(e) => self.save_error = Some(format!("{e:#}")),
            }
        }
        if let Some(result) = self.io.as_ref().and_then(Job::poll) {
            self.io = None;
            match result {
                Err(e) => {
                    self.closing = false;
                    self.error = Some(format!("{e:#}"));
                }
                Ok(Outcome::Loaded(state)) => {
                    self.state = state;
                    self.loading = false;
                }
                Ok(Outcome::Inspected(state)) => self.show(Dialog::Open(Some(Box::new(state)))),
                Ok(Outcome::Replaced(state, backup)) => {
                    self.state = state;
                    self.history = History::default();
                    self.generation += 1;
                    self.view = View::default();
                    self.changed();
                    self.saved = self.revision;
                    self.save_error = None;
                    self.shell.notice(backup.map_or_else(
                        || "Project opened.".into(),
                        |p| format!("Previous project saved in {}", p.display()),
                    ));
                }
                Ok(Outcome::Written(path)) => {
                    self.shell.notice(format!("Created {}", path.display()))
                }
            }
        }
        if let Some((revision, format, job)) = &self.preview.active
            && let Some(result) = job.poll()
        {
            self.preview.ready = Some((*revision, *format, result.map_err(|e| format!("{e:#}"))));
            self.preview.active = None;
        }
    }

    fn autosave(&mut self, ctx: &Context) {
        if self.discard {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let dirty = self.saved != self.revision;
        let busy = self.saving.is_some() || self.io.is_some();
        if ctx.input(|i| i.viewport().close_requested()) && (dirty || busy) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.closing = true;
        }
        if !busy {
            if self.closing && !dirty {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else if self.closing && self.save_error.is_some() {
                self.closing = false;
                self.show(Dialog::Unsaved);
                ctx.request_repaint();
            } else if dirty && self.save_error.is_none() {
                let delay = Duration::from_millis(700).saturating_sub(self.edited.elapsed());
                if self.closing || delay.is_zero() {
                    self.save();
                } else {
                    ctx.request_repaint_after(delay);
                }
            }
        }
        if self.preview.active.is_some() || self.io.is_some() || self.saving.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn footer(&mut self, ctx: &Context) {
        let t = self.shell.t;
        TopBottomPanel::bottom("project")
            .frame(
                Frame::NONE
                    .fill(t.panel)
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.add_enabled_ui(self.io.is_none() && !self.closing, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if glyph_button(ui, "\u{e897}", "Quick guide and shortcuts  (F1)")
                                .clicked()
                            {
                                self.show(Dialog::Guide);
                            }
                            if ui
                                .button("Save copy…")
                                .on_hover_text("New editable .outline file  (Ctrl+Shift+S)")
                                .clicked()
                            {
                                self.copy_project();
                            }
                            if ui
                                .button("Open…")
                                .on_hover_text("Open a copy  (Ctrl+O)")
                                .clicked()
                            {
                                self.choose();
                            }
                            if ui
                                .button("New…")
                                .on_hover_text("New project  (Ctrl+N)")
                                .clicked()
                            {
                                self.name(Naming::New);
                            }
                            if self.save_error.is_some() {
                                if ui
                                    .button(RichText::new("Not saved").color(t.danger))
                                    .clicked()
                                {
                                    self.error.clone_from(&self.save_error);
                                }
                            } else {
                                let status = if self.saving.is_some() {
                                    "Saving…"
                                } else if self.saved != self.revision {
                                    "Edited"
                                } else {
                                    "Local"
                                };
                                ui.label(small(t, status))
                                    .on_hover_text(self.path().display().to_string());
                            }
                            if glyph_button(ui, "\u{e74e}", "Save locally / retry  (Ctrl+S)")
                                .clicked()
                            {
                                self.save();
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                if glyph_button(ui, "\u{e70f}", "Rename project").clicked() {
                                    self.name(Naming::Project);
                                }
                                let title = &self.state.project.name;
                                ui.add(
                                    Label::new(RichText::new(title).font(pulse_ui::bold(15.)))
                                        .truncate(),
                                )
                                .on_hover_text(title);
                            });
                        });
                    });
                });
            });
    }
}

impl eframe::App for Outline {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        let page = self.view.page;
        if !self.loading
            && self.io.is_none()
            && self.dialog.is_none()
            && self.error.is_none()
            && !self.closing
        {
            self.keyboard(ctx);
        }
        self.shell.nav(
            ctx,
            &mut self.view.page,
            PAGES,
            "Insert   Child\nEnter   Sibling\nF2   Rename   ·   F1   Help",
        );
        if self.view.page != page {
            self.view.map.linking = None;
            self.view.search.clear();
            self.reveal_selection();
            if self.view.page == MAP {
                self.view.map.fit();
            }
        }
        if !self.loading {
            self.footer(ctx);
        }
        let t = self.shell.t;
        pulse_ui::body(t).show(ctx, |ui| {
            if self.loading {
                if let Some(error) = self.error.clone() {
                    ScrollArea::vertical().show(ui, |ui| {
                        pulse_ui::empty(ui, t, "\u{e7ba}", "Project could not be opened", &error);
                        ui.label(format!(
                            "Your data was not replaced. Fix or move {} and try again.",
                            self.path().display()
                        ));
                        if ui.button("Try again").clicked() {
                            self.load();
                        }
                    });
                }
            } else {
                ui.add_enabled_ui(self.io.is_none() && !self.closing, |ui| self.workspace(ui));
            }
        });
        if let Some(work) = &self.io {
            Modal::new("working".into()).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(work.label);
                });
            });
        } else if !self.loading {
            self.dialogs(ctx);
        }
        self.autosave(ctx);
        self.shell.finish(ctx);
    }
}
