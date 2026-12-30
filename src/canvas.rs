use crate::{
    diagram::{self, Diagram, HEIGHT, WIDTH},
    project::{Key, Stage, State},
};
use pulse_ui::{Palette, bold, egui::*, small};
use std::collections::HashSet;

pub enum Action {
    Select(Key),
    Fold(Key),
    Link(Key, Key),
}

pub struct Canvas {
    zoom: f32,
    pan: Vec2,
    fit: bool,
    center: bool,
    all_links: bool,
    pub linking: Option<Key>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: Vec2::ZERO,
            fit: true,
            center: false,
            all_links: true,
            linking: None,
        }
    }
}

pub fn stage_color(t: Palette, state: &State, i: usize) -> Color32 {
    if state.graph.blocked[i] {
        return t.warning;
    }
    match state.project.items[i].stage {
        Stage::Idea => t.accent,
        Stage::Todo => t.sub,
        Stage::Doing => t.series[2],
        Stage::Done => t.series[0],
    }
}

impl Canvas {
    pub fn center(&mut self) {
        self.center = true;
    }

    pub fn fit(&mut self) {
        self.fit = true;
        self.center = false;
    }

    fn zoom_at(&mut self, anchor: Vec2, factor: f32) {
        let next = (self.zoom * factor).clamp(0.0005, 2.5);
        self.pan = anchor - (anchor - self.pan) * (next / self.zoom);
        self.zoom = next;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        state: &State,
        folded: &HashSet<Key>,
        preview: bool,
    ) -> Option<Action> {
        let layout = Diagram::arrange(state, folded);
        let mut factor = 1.;
        let dense = state
            .project
            .items
            .iter()
            .map(|i| i.needs.len())
            .sum::<usize>()
            > 384;
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("−").on_hover_text("Zoom out").clicked() {
                factor = 0.8;
            }
            if ui
                .small_button(format!("{:.0}%", self.zoom * 100.))
                .on_hover_text("Actual size")
                .clicked()
            {
                factor = 1. / self.zoom;
            }
            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                factor = 1.25;
            }
            if ui.button("Fit").clicked() {
                self.fit();
            }
            if !preview {
                if ui.button("Center").clicked() {
                    self.center();
                }
                if ui
                    .selectable_label(
                        self.linking.is_some(),
                        if self.linking.is_some() {
                            "Cancel link"
                        } else {
                            "Link"
                        },
                    )
                    .on_hover_text("Select a prerequisite on the map")
                    .clicked()
                {
                    self.linking = if self.linking.is_none() {
                        state.selected
                    } else {
                        None
                    };
                }
                if !dense {
                    ui.checkbox(&mut self.all_links, "All links");
                }
            }
        });
        if let Some(id) = self.linking {
            ui.colored_label(t.accent, format!("Choose what #{id} needs. Esc cancels."));
        } else if dense {
            ui.label(small(
                t,
                "Large map: links touching selection only. SVG includes all.",
            ));
        } else {
            ui.label(small(
                t,
                "Drag to pan · Wheel to zoom · Arrows point to prerequisites",
            ));
        }
        let (bounds, area) =
            ui.allocate_exact_size(ui.available_size().max(vec2(1., 64.)), Sense::drag());
        if std::mem::take(&mut self.fit) {
            self.zoom = (bounds.width() / layout.size.x)
                .min(bounds.height() / layout.size.y)
                .min(1.);
            self.pan = (bounds.size() - layout.size * self.zoom) * 0.5;
        }
        if std::mem::take(&mut self.center)
            && let Some(at) = state.selected_index().and_then(|i| layout.centers[i])
        {
            self.zoom = self.zoom.max(0.8);
            self.pan = bounds.size() * 0.5 - at.to_vec2() * self.zoom;
        }
        if factor != 1. {
            self.zoom_at(bounds.size() * 0.5, factor);
        }
        if ui.rect_contains_pointer(bounds)
            && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
        {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0. {
                self.zoom_at(pointer - bounds.min, (wheel * 0.0035).exp());
            }
        }
        self.pan += area.drag_delta();
        area.on_hover_cursor(CursorIcon::Grab);
        let origin = bounds.min + self.pan;
        let z = self.zoom;
        let screen = |p: Pos2| origin + p.to_vec2() * z;
        let items = &state.project.items;
        let mut action = None;
        ui.scope_builder(UiBuilder::new().max_rect(bounds), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            let draw = ui.painter();
            draw.rect_filled(bounds, 10, t.surface);
            for &i in &layout.rows {
                let at = layout.centers[i].unwrap();
                if let Some(parent) = items[i].parent {
                    let parent = layout.centers[state.index(parent)].unwrap();
                    let path = diagram::branch(parent, at).map(screen);
                    draw.add(Shape::line(path.to_vec(), Stroke::new(1.8_f32, t.line)));
                }
            }
            for &i in &layout.rows {
                let source = &items[i];
                for &id in &source.needs {
                    let related = state.selected == Some(source.id) || state.selected == Some(id);
                    if !related && (dense || !self.all_links) {
                        continue;
                    }
                    let Some(target) = layout.centers[state.index(id)] else {
                        continue;
                    };
                    let points: Vec<_> = diagram::dependency(layout.centers[i].unwrap(), target)
                        .into_iter()
                        .map(screen)
                        .collect();
                    let tint = if related || preview {
                        t.warning
                    } else {
                        t.sub.gamma_multiply(0.65)
                    };
                    arrow(draw, &points, tint, related && !dense);
                }
            }
            for &i in &layout.rows {
                let item = &items[i];
                let center = screen(layout.centers[i].unwrap());
                let card = Rect::from_center_size(center, vec2(WIDTH, HEIGHT) * z);
                if !bounds.intersects(card) {
                    continue;
                }
                let selected = !preview && state.selected == Some(item.id);
                let hit = ui.interact(
                    card.intersect(bounds),
                    ui.id().with(("card", item.id)),
                    if preview {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                let color = stage_color(t, state, i);
                let detail = state.describe(i);
                let label = format!("{} · {detail}", item.title);
                hit.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        selected,
                        &label,
                    )
                });
                let hover = hit.hovered() || hit.has_focus();
                let stroke = if selected || hover {
                    Stroke::new(2_f32, t.accent)
                } else {
                    Stroke::new(1_f32, t.line)
                };
                let fill = if z < 0.35 {
                    color
                } else if selected {
                    t.hover
                } else {
                    t.panel
                };
                draw.rect_filled(card, 9, fill);
                draw.rect_stroke(card, 9, stroke, StrokeKind::Inside);
                if z >= 0.35 {
                    let accent = Rect::from_min_size(
                        card.min + vec2(6., 12.) * z,
                        vec2(4., HEIGHT - 24.) * z,
                    );
                    draw.rect_filled(accent, 4, color);
                    let line = |y| {
                        Rect::from_min_size(card.min + vec2(18., y) * z, vec2(WIDTH - 28., 24.) * z)
                    };
                    let title = if folded.contains(&item.id) {
                        format!("+{}  {}", state.graph.end[i] - i - 1, item.title)
                    } else {
                        item.title.clone()
                    };
                    pulse_ui::text(ui, line(12.), &title, bold(16. * z), t.ink, Align::Min);
                    pulse_ui::text(
                        ui,
                        line(39.),
                        &detail,
                        FontId::proportional(13. * z),
                        color,
                        Align::Min,
                    );
                }
                if !preview {
                    if hit.clicked() {
                        hit.surrender_focus();
                        action = if let Some(from) = self.linking.take() {
                            Some(Action::Link(from, item.id))
                        } else if hit.double_clicked() && !state.graph.children[i].is_empty() {
                            Some(Action::Fold(item.id))
                        } else {
                            if z < 0.5 {
                                self.center();
                            }
                            Some(Action::Select(item.id))
                        };
                    }
                    hit.on_hover_cursor(if self.linking.is_some() {
                        CursorIcon::Crosshair
                    } else {
                        CursorIcon::PointingHand
                    })
                    .on_hover_text(format!("{label}\nDouble-click a branch to fold or expand."));
                }
            }
        });
        action
    }
}

fn arrow(draw: &Painter, path: &[Pos2], color: Color32, highlight: bool) {
    let stroke = Stroke::new(if highlight { 2_f32 } else { 1.3_f32 }, color);
    if highlight {
        // Limit dash tessellation to the viewport even on a very tall, zoomed-in map.
        let clip = draw.clip_rect();
        for pair in path.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            if !Rect::from_two_pos(a, b).expand(1.).intersects(clip) {
                continue;
            }
            let segment = [clip.clamp(a), clip.clamp(b)];
            if segment[0] != segment[1] {
                draw.extend(Shape::dashed_line(&segment, stroke, 6., 4.));
            }
        }
    } else {
        draw.add(Shape::line(path.to_vec(), stroke));
    }
    let tip = path[path.len() - 1];
    let base = tip - (tip - path[path.len() - 2]).normalized() * 9.;
    draw.add(Shape::convex_polygon(
        vec![tip, base + vec2(0., 4.), base - vec2(0., 4.)],
        color,
        Stroke::NONE,
    ));
}
