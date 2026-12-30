use crate::{
    EXPORT, MAP, Outline, PAGES, TASKS, TREE,
    canvas::{Action, stage_color},
    dialogs::{Dialog, Naming, Pick},
    export::Format,
    navigation::Filter,
    project::{Change, Field, Key as ItemId, Move, NOTES, OWNER, Place, REASON, Stage},
    storage::Job,
};
use pulse_ui::{
    Palette, badge, bold, card, egui::*, empty, glyph_button, header, primary, section, small,
};
use std::collections::HashSet;

struct Branch(ItemId);

impl Outline {
    pub fn workspace(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        if self.view.page == EXPORT {
            self.export_page(ui);
            return;
        }
        if self.state.project.items.is_empty() {
            header(ui, PAGES[self.view.page].1, |ui| {
                if self.history.available(false) && ui.button("Undo").clicked() {
                    self.undo(false);
                }
                if self.history.available(true) && ui.button("Redo").clicked() {
                    self.undo(true);
                }
                if ui.button("Open project…").clicked() {
                    self.choose();
                }
            });
            ScrollArea::vertical().show(ui, |ui| {
                empty(ui, t, "\u{e8f0}", "Start with an idea",
                    "Add your first topic and give it children. Outline and Map show the same project, so you can switch between them at any time.");
                ui.horizontal(|ui| {
                    if primary(ui, t, "+ First idea").clicked() {
                        self.view.page = TREE;
                        self.name(Naming::Add(Place::Root, Stage::Idea));
                    }
                    if ui.button("+ First task").clicked() { self.name(Naming::Add(Place::Root, Stage::Todo)); }
                    if ui.button("Quick guide").clicked() { self.show(Dialog::Guide); }
                });
                ui.columns(2, |cols| {
                    pulse_ui::panel(&mut cols[0], t, |ui| {
                        ui.label(section("Arrange the work"));
                        ui.label(small(t, "Insert creates a child. Enter adds a sibling. Move an entire branch with Ctrl and the arrow keys."));
                    });
                    pulse_ui::panel(&mut cols[1], t, |ui| {
                        ui.label(section("See what can start"));
                        ui.label(small(t, "Assign an owner, link prerequisites on the map and check Tasks for ready or blocked work."));
                    });
                });
            });
            return;
        }
        self.toolbar(ui);
        if !self.view.hide_inspector {
            let width = (ui.available_width() * 0.34).clamp(254., 348.);
            SidePanel::right("inspector")
                .exact_width(width)
                .resizable(false)
                .show_separator_line(false)
                .frame(card(t).inner_margin(Margin::same(12)))
                .show_inside(ui, |ui| self.inspector(ui));
        }
        let gap = if self.view.hide_inspector { 0 } else { 10 };
        CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin {
                right: gap,
                ..Default::default()
            }))
            .show_inside(ui, |ui| match self.view.page {
                MAP => self.map(ui),
                TASKS => self.tasks(ui),
                _ => self.tree(ui),
            });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        let queue = self.view.page == TASKS;
        ui.horizontal_wrapped(|ui| {
            ui.heading(PAGES[self.view.page].1);
            if queue {
                if primary(ui, t, "+ Task").clicked() {
                    self.name(Naming::Add(Place::Root, Stage::Todo));
                }
            } else {
                if primary(ui, t, "+ Top level")
                    .on_hover_text("Ctrl+Enter")
                    .clicked()
                {
                    self.name(Naming::Add(Place::Root, Stage::Idea));
                }
                if let Some(id) = self.state.selected {
                    if ui.button("+ Child").on_hover_text("Insert").clicked() {
                        self.name(Naming::Add(Place::Child(id), Stage::Idea));
                    }
                    if ui.button("+ Sibling").on_hover_text("Enter").clicked() {
                        self.name(Naming::Add(Place::Peer(id), Stage::Idea));
                    }
                }
            }
            for (redo, glyph, label) in [
                (false, "\u{e7a7}", "Undo  (Ctrl+Z)"),
                (true, "\u{e7a6}", "Redo  (Ctrl+Y)"),
            ] {
                if ui
                    .add_enabled_ui(self.history.available(redo), |ui| {
                        glyph_button(ui, glyph, label)
                    })
                    .inner
                    .clicked()
                {
                    self.undo(redo);
                }
            }
            if ui
                .selectable_label(!self.view.hide_inspector, "Details")
                .on_hover_text("Show or hide the inspector")
                .clicked()
            {
                self.view.hide_inspector = !self.view.hide_inspector;
                self.view.map.fit();
            }
        });
    }

    fn tree(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        let count = self.state.project.items.len();
        pulse_ui::filter_bar(
            ui,
            t,
            &mut self.view.search,
            "Find a title, owner or note",
            &format!("{count} items"),
        );
        if self.view.search.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if let Some(id) = self.state.selected {
                    for (symbol, hint, movement) in [
                        ("\u{e74a}", "Move before sibling  (Ctrl+Up)", Move::Up),
                        ("\u{e74b}", "Move after sibling  (Ctrl+Down)", Move::Down),
                        ("\u{e72b}", "Outdent  (Ctrl+Left)", Move::Outdent),
                        ("\u{e72a}", "Indent  (Ctrl+Right)", Move::Indent),
                    ] {
                        if glyph_button(ui, symbol, hint).clicked() {
                            self.commit(Change::Move(id, movement));
                        }
                    }
                    if ui
                        .button("Move…")
                        .on_hover_text("Choose a new parent  (Ctrl+M)")
                        .clicked()
                    {
                        self.pick(id, Pick::Move);
                    }
                }
                if ui.small_button("Expand all").clicked() {
                    self.view.folded.clear();
                }
            });
        } else {
            ui.label(small(
                t,
                "Matches include folded items. Clear search to reorder.",
            ));
        }
        let rows = self.view.rows(&self.state);
        let reveal = std::mem::take(&mut self.view.reveal);
        ScrollArea::vertical().id_salt("branches").show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            if rows.is_empty() {
                ui.label("No matching ideas or tasks.");
            }
            for i in rows {
                if self.tree_row(ui, i, reveal) {
                    break;
                }
            }
        });
    }

    fn tree_row(&mut self, ui: &mut Ui, i: usize, reveal: bool) -> bool {
        let t = self.shell.t;
        let node = &self.state.project.items[i];
        let id = node.id;
        let selected = self.state.selected == Some(id);
        let searching = !self.view.search.is_empty();
        let (auto, rect) = ui.allocate_space(vec2(ui.available_width(), 56.));
        if !ui.is_rect_visible(rect) {
            if selected && reveal {
                ui.scroll_to_rect(rect, None);
            }
            return false;
        }
        let response = ui.interact(
            rect,
            auto.with(id),
            if searching {
                Sense::click()
            } else {
                Sense::click_and_drag()
            },
        );
        let detail = self.state.describe(i);
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                format!("{}  {detail}", node.title),
            )
        });
        if reveal && selected {
            response.scroll_to_me(None);
        }
        let has_children = !self.state.graph.children[i].is_empty() && !searching;
        let folded = self.view.folded.contains(&id);
        let indent = (self.state.graph.depth[i] as f32 * 15.).min((rect.width() - 174.).max(0.));
        let card = Rect::from_min_max(rect.min + vec2(indent, 0.), rect.max);
        let draw = ui.painter();
        for k in 0..self.state.graph.depth[i] {
            let x = rect.left() + k as f32 * 15. + 8.;
            if x >= card.left() {
                break;
            }
            draw.vline(x, rect.y_range(), Stroke::new(1_f32, t.line));
        }
        let drop_target = response
            .dnd_hover_payload::<Branch>()
            .is_some_and(|source| source.0 != id);
        let fill = if selected || drop_target {
            t.hover
        } else if response.hovered() || response.has_focus() {
            t.surface
        } else {
            t.panel
        };
        draw.rect_filled(card, 8, fill);
        if drop_target || response.has_focus() {
            draw.rect_stroke(card, 8, Stroke::new(2_f32, t.accent), StrokeKind::Inside);
        }
        let at = pos2(card.left() + 18., card.center().y);
        let color = stage_color(t, &self.state, i);
        if has_children {
            draw.text(
                at,
                Align2::CENTER_CENTER,
                if folded { "\u{e76c}" } else { "\u{e70d}" },
                pulse_ui::symbol(13.),
                color,
            );
        } else {
            draw.circle_filled(at, 4., color);
        }
        let line = |top| {
            Rect::from_min_size(
                card.min + vec2(36., top),
                vec2((card.width() - 46.).max(1.), 22.),
            )
        };
        let label = if has_children && folded {
            format!("+{}   {}", self.state.graph.end[i] - i - 1, node.title)
        } else {
            node.title.clone()
        };
        pulse_ui::text(
            ui,
            line(5.),
            &label,
            bold(15.),
            if selected { t.accent } else { t.ink },
            Align::Min,
        );
        pulse_ui::text(
            ui,
            line(28.),
            if drop_target {
                "Drop here to move inside"
            } else {
                &detail
            },
            FontId::proportional(13.),
            color,
            Align::Min,
        );
        if !searching {
            response.dnd_set_drag_payload(Branch(id));
            if let Some(source) = response.dnd_release_payload::<Branch>()
                && source.0 != id
            {
                self.commit(Change::Move(source.0, Move::Under(Some(id))));
                return true;
            }
        }
        if response.clicked() {
            response.surrender_focus();
            if has_children
                && response
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x >= card.left() && p.x < card.left() + 36.)
            {
                self.fold(id);
            } else {
                self.select(id, searching);
                if response.double_clicked() {
                    self.name(Naming::Item(id));
                }
            }
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{label}\n{detail}\nDouble-click to rename. Drag onto a new parent."
            ));
        false
    }

    fn map(&mut self, ui: &mut Ui) {
        match self
            .view
            .map
            .show(ui, self.shell.t, &self.state, &self.view.folded, false)
        {
            Some(Action::Select(id)) => self.select(id, false),
            Some(Action::Fold(id)) => self.fold(id),
            Some(Action::Link(from, target)) => self.commit(Change::Link(from, target)),
            None => {}
        }
    }

    fn tasks(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        let g = &self.state.graph;
        if g.tasks == 0 {
            empty(
                ui,
                t,
                "\u{e9d5}",
                "Nothing assigned yet",
                "Choose an idea in Outline or Map, then use Make task in Details. You can also create a new task here.",
            );
            if ui.button("Choose an idea").clicked() {
                self.view.page = TREE;
                self.view.hide_inspector = false;
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            badge(ui, t, &format!("{} of {} done", g.done, g.tasks));
            ui.label(small(t, format!("{} blocked", g.blocked_tasks)));
        });
        pulse_ui::meter(ui, t, g.done as f32 / g.tasks as f32, t.series[0]);
        pulse_ui::filter_bar(
            ui,
            t,
            &mut self.view.search,
            "Find owner, task or blocker",
            "Tasks",
        );
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (Filter::All, "All"),
                (Filter::Ready, "Ready"),
                (Filter::Doing, "Doing"),
                (Filter::Blocked, "Blocked"),
                (Filter::Done, "Done"),
            ] {
                ui.selectable_value(&mut self.view.filter, filter, label);
            }
        });
        let rows = self.view.rows(&self.state);
        let reveal = std::mem::take(&mut self.view.reveal);
        ScrollArea::vertical().id_salt("queue").show(ui, |ui| {
            if rows.is_empty() {
                ui.label("No tasks match this filter.");
            }
            for i in rows {
                let node = &self.state.project.items[i];
                let id = node.id;
                let selected = self.state.selected == Some(id);
                let mut done = node.stage == Stage::Done;
                let mut detail = self.state.describe(i);
                if self.state.graph.blocked[i] {
                    detail.push_str("  ·  ");
                    detail.push_str(&self.state.blockers(i).join(", "));
                }
                let mut toggle = false;
                let mut select = None;
                ui.horizontal(|ui| {
                    toggle = ui
                        .add_enabled(
                            !self.state.graph.blocked[i],
                            Checkbox::without_text(&mut done),
                        )
                        .on_disabled_hover_text("Resolve blockers first")
                        .on_hover_text("Complete or reopen")
                        .changed();
                    let row = pulse_ui::item(ui, t, &node.title, &detail, selected);
                    if selected && reveal {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        row.surrender_focus();
                        select = Some(row.double_clicked());
                    }
                    row.on_hover_text(format!("{}\n{detail}", node.title));
                });
                if toggle {
                    self.toggle_stage(i);
                    break;
                }
                if let Some(open) = select {
                    if open {
                        self.visit(id, TREE);
                    } else {
                        self.select(id, true);
                    }
                }
            }
        });
    }

    fn inspector(&mut self, ui: &mut Ui) {
        let Some(i) = self.state.selected_index() else {
            ui.label("Select an item.");
            return;
        };
        let t = self.shell.t;
        let mut item = self.state.project.items[i].clone();
        let id = item.id;
        let blocked = self.state.graph.blocked[i];
        let mut edit = None;
        let mut jump = None;
        ScrollArea::vertical()
            .id_salt(("detail", id, self.generation))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                ui.horizontal(|ui| {
                    badge(ui, t, &format!("#{id}"));
                    if glyph_button(ui, "\u{e70f}", "Rename item  (F2)").clicked() {
                        self.name(Naming::Item(id));
                    }
                    if glyph_button(ui, "\u{e8de}", "Move branch  (Ctrl+M)").clicked() {
                        self.pick(id, Pick::Move);
                    }
                    if glyph_button(ui, "\u{e74d}", "Delete branch").clicked() {
                        self.show(Dialog::Delete(id));
                    }
                });
                ui.add(Label::new(section(&item.title)).wrap());
                ui.horizontal_wrapped(|ui| {
                    let mut stage = item.stage;
                    ComboBox::from_id_salt(("status", id))
                        .width(90.)
                        .selected_text(stage.label())
                        .show_ui(ui, |ui| {
                            for value in [Stage::Idea, Stage::Todo, Stage::Doing, Stage::Done] {
                                ui.selectable_value(&mut stage, value, value.label());
                            }
                        });
                    let (action, next) = match item.stage {
                        Stage::Idea => ("Make task", Stage::Todo),
                        Stage::Done => ("Reopen", Stage::Todo),
                        _ => ("Complete", Stage::Done),
                    };
                    if ui
                        .add_enabled(!blocked || next != Stage::Done, Button::new(action))
                        .on_disabled_hover_text("Resolve blockers first")
                        .clicked()
                    {
                        stage = next;
                    }
                    if stage != item.stage {
                        edit = Some(Change::Stage(id, stage));
                    }
                });
                if blocked {
                    let summary = self.state.blockers(i).join(" · ");
                    ui.add(
                        Label::new(RichText::new(format!("Blocked: {summary}")).color(t.warning))
                            .truncate(),
                    )
                    .on_hover_text(summary);
                }
                ui.label(small(t, "Owner"));
                if ui
                    .add(
                        TextEdit::singleline(&mut item.owner)
                            .id_salt(("owner", id, self.generation))
                            .char_limit(OWNER)
                            .hint_text("Unassigned")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    edit = Some(Change::Set(id, Field::Owner, item.owner));
                }
                ui.label(small(t, "External blocker"));
                if ui
                    .add_enabled(
                        item.stage != Stage::Done,
                        TextEdit::singleline(&mut item.blocker)
                            .id_salt(("blocker", id, self.generation))
                            .char_limit(REASON)
                            .hint_text("Clear when resolved")
                            .desired_width(f32::INFINITY),
                    )
                    .on_disabled_hover_text("Reopen before adding a blocker")
                    .changed()
                {
                    edit = Some(Change::Set(id, Field::Blocker, item.blocker));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Depends on").font(bold(15.)));
                    if ui.small_button("+ Link").on_hover_text("Ctrl+L").clicked() {
                        self.pick(id, Pick::Link);
                    }
                });
                if item.needs.is_empty() {
                    ui.label(small(t, "No prerequisites"));
                }
                for &need in &item.needs {
                    ui.horizontal(|ui| {
                        if glyph_button(ui, "\u{e711}", "Unlink prerequisite").clicked() {
                            edit = Some(Change::Unlink(id, need));
                        }
                        if linked_item(ui, t, &self.state, need) {
                            jump = Some(need);
                        }
                    });
                }
                let users = &self.state.graph.dependents[i];
                if !users.is_empty() {
                    ui.label(small(t, format!("Needed by  ·  {}", users.len())));
                    for &other in users {
                        let key = self.state.project.items[other].id;
                        if linked_item(ui, t, &self.state, key) {
                            jump = Some(key);
                        }
                    }
                }
                ui.separator();
                ui.label(small(t, "Notes"));
                if ui
                    .add(
                        TextEdit::multiline(&mut item.notes)
                            .id_salt(("notes", id, self.generation))
                            .desired_rows(4)
                            .char_limit(NOTES)
                            .hint_text("Context or next step")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    edit = Some(Change::Set(id, Field::Notes, item.notes));
                }
                ui.horizontal_wrapped(|ui| {
                    if self.view.page != TREE && ui.button("Outline").clicked() {
                        self.visit(id, TREE);
                    }
                    if self.view.page != MAP && ui.button("Show on map").clicked() {
                        self.visit(id, MAP);
                    }
                });
            });
        if let Some(edit) = edit {
            self.commit(edit);
        }
        if let Some(other) = jump {
            self.visit(other, if self.view.page == MAP { MAP } else { TREE });
        }
    }

    fn export_page(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        header(ui, "Export", |ui| {
            if ui.button("Save editable copy…").clicked() {
                self.copy_project();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (format, label) in [
                (Format::Outline, "Markdown outline"),
                (Format::Tasks, "Task checklist"),
                (Format::Map, "SVG map"),
            ] {
                ui.selectable_value(&mut self.view.format, format, label);
            }
        });
        let format = self.view.format;
        let Some((_, _, result)) = self
            .preview
            .ready
            .as_ref()
            .filter(|(r, f, _)| *r == self.revision && *f == format)
        else {
            if self.preview.active.is_none() {
                let project = self.state.project.clone();
                self.view.chunk = 0;
                self.view.preview.fit();
                self.preview.active = Some((
                    self.revision,
                    format,
                    Job::start("Preparing preview", move || {
                        format.render(project).map(Into::into)
                    }),
                ));
            }
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Preparing preview…");
            });
            return;
        };
        let content = match result {
            Err(e) => {
                empty(ui, t, "\u{e898}", "Nothing to export", e);
                return;
            }
            Ok(text) => text.clone(),
        };
        ui.horizontal_wrapped(|ui| {
            let label = format!("Save .{}…", format.extension());
            if primary(ui, t, &label).clicked() {
                self.export(content.clone());
            }
            if format != Format::Map && ui.button("Copy Markdown").clicked() {
                ui.ctx().copy_text(content.to_string());
                self.shell.notice("Markdown copied.");
            }
            ui.label(small(
                t,
                format!(
                    "{}  ·  Includes folded and filtered items",
                    pulse_ui::bytes(content.len() as u64)
                ),
            ));
        });
        if format == Format::Map {
            self.view
                .preview
                .show(ui, t, &self.state, &HashSet::new(), true);
        } else {
            const PAGE: usize = 16_384;
            let pages = content.len().div_ceil(PAGE);
            if pages > 1 {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.view.chunk > 0, Button::new("Previous"))
                        .clicked()
                    {
                        self.view.chunk -= 1;
                    }
                    ui.label(format!("{} / {pages}", self.view.chunk + 1));
                    if ui
                        .add_enabled(self.view.chunk + 1 < pages, Button::new("Next"))
                        .clicked()
                    {
                        self.view.chunk += 1;
                    }
                });
            }
            let start = content.floor_char_boundary(self.view.chunk * PAGE);
            let end =
                content.floor_char_boundary(((self.view.chunk + 1) * PAGE).min(content.len()));
            ScrollArea::vertical()
                .id_salt(("proof", self.view.chunk))
                .show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new(&content[start..end]).monospace())
                            .wrap()
                            .selectable(true),
                    );
                });
        }
    }
}

fn linked_item(ui: &mut Ui, t: Palette, state: &crate::project::State, id: ItemId) -> bool {
    let i = state.index(id);
    let item = &state.project.items[i];
    let text = format!("#{id}  {}", item.title);
    let label = Label::new(
        RichText::new(&text)
            .color(stage_color(t, state, i))
            .underline(),
    )
    .truncate()
    .sense(Sense::click());
    ui.add(label)
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{text}  ·  {}", item.stage.label()))
        .clicked()
}
