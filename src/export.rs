use crate::{
    diagram::{self, Diagram, HEIGHT, WIDTH},
    project::{Project, Stage, State},
};
use anyhow::{Result, ensure};
use pulse_ui::egui::Pos2;
use std::{collections::HashSet, fmt::Write};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Format {
    #[default]
    Outline,
    Tasks,
    Map,
}

impl Format {
    pub fn extension(self) -> &'static str {
        if self == Self::Map { "svg" } else { "md" }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Outline => ".md",
            Self::Tasks => "-tasks.md",
            Self::Map => ".svg",
        }
    }

    pub fn render(self, project: Project) -> Result<String> {
        let state = State::new(project)?;
        ensure!(
            !state.project.items.is_empty(),
            "Add an idea before exporting."
        );
        match self {
            Self::Map => Ok(svg(&state)),
            Self::Outline => Ok(markdown(&state, false)),
            Self::Tasks => {
                ensure!(state.graph.tasks > 0, "Turn an idea into a task first.");
                Ok(markdown(&state, true))
            }
        }
    }
}

fn md(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '*' | '_' | '[' | ']' | '`' | '|' | '~' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn markdown(state: &State, tasks_only: bool) -> String {
    let project = &state.project;
    let graph = &state.graph;
    let suffix = if tasks_only { " — Tasks" } else { "" };
    let mut out = format!(
        "# {}{suffix}\n\n{} of {} tasks done · {} blocked\n\n",
        md(&project.name),
        graph.done,
        graph.tasks,
        graph.blocked_tasks
    );
    for (i, item) in project.items.iter().enumerate() {
        if tasks_only && item.stage == Stage::Idea {
            continue;
        }
        let indent = if tasks_only {
            String::new()
        } else {
            "  ".repeat(graph.depth[i])
        };
        let check = match item.stage {
            Stage::Idea => "",
            Stage::Done => "[x] ",
            _ => "[ ] ",
        };
        let _ = write!(
            out,
            "{indent}- {check}**{}** · #{} · {}",
            md(&item.title),
            item.id,
            item.stage.label()
        );
        if graph.blocked[i] {
            out.push_str(" · **Blocked**");
        }
        if !item.owner.trim().is_empty() {
            let _ = write!(out, " · Owner: {}", md(&item.owner));
        }
        out.push('\n');
        if tasks_only && item.parent.is_some() {
            let path: Vec<_> = state
                .ancestors(i)
                .into_iter()
                .map(|p| md(&project.items[p].title))
                .collect();
            let _ = writeln!(out, "{indent}  > Branch: {}", path.join(" → "));
        }
        if !item.needs.is_empty() {
            let needs: Vec<_> = item
                .needs
                .iter()
                .map(|&id| {
                    let target = &project.items[state.index(id)];
                    format!("#{id} {} ({})", md(&target.title), target.stage.label())
                })
                .collect();
            let _ = writeln!(out, "{indent}  > Depends on: {}", needs.join("; "));
        }
        if !item.blocker.trim().is_empty() {
            let _ = writeln!(out, "{indent}  > Blocker: {}", md(&item.blocker));
        }
        for line in item.notes.replace('\r', "").lines() {
            let _ = writeln!(out, "{indent}  > {}", md(line));
        }
    }
    out
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn shorten(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut label: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    xml(&label)
}

fn points(path: &[Pos2]) -> String {
    path.iter()
        .map(|p| format!("{},{}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ")
}

fn svg(state: &State) -> String {
    let diagram = Diagram::arrange(state, &HashSet::new());
    let (w, h) = (diagram.size.x, diagram.size.y);
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="Segoe UI, sans-serif">
<title>{}</title>
<desc>Solid lines show child ideas. Dashed arrows point to prerequisites.</desc>
<defs><marker id="arrow" orient="auto" markerWidth="7" markerHeight="7" refX="7" refY="3"><path d="M0 0 L7 3 L0 6Z" fill="#9c510a"/></marker>
<clipPath id="card"><rect width="{WIDTH}" height="{HEIGHT}" rx="10"/></clipPath></defs>
<rect width="100%" height="100%" fill="#f3f5fa"/>
"##,
        xml(&state.project.name)
    );
    for (i, item) in state.project.items.iter().enumerate() {
        let at = diagram.centers[i].unwrap();
        if let Some(parent) = item.parent {
            let path = diagram::branch(diagram.centers[state.index(parent)].unwrap(), at);
            let _ = writeln!(
                svg,
                r##"<polyline class="branch" fill="none" stroke="#96a3b9" stroke-width="2" points="{}"/>"##,
                points(&path)
            );
        }
        for &id in &item.needs {
            let path = diagram::dependency(at, diagram.centers[state.index(id)].unwrap());
            let _ = writeln!(
                svg,
                r##"<polyline class="dependency" fill="none" stroke="#9c510a" stroke-width="2" stroke-dasharray="5 4" marker-end="url(#arrow)" points="{}"/>"##,
                points(&path)
            );
        }
    }
    for (i, item) in state.project.items.iter().enumerate() {
        let p = diagram.centers[i].unwrap();
        let x = p.x - WIDTH / 2.;
        let y = p.y - HEIGHT / 2.;
        let color = if state.graph.blocked[i] {
            "#a4421d"
        } else {
            match item.stage {
                Stage::Idea => "#7041ac",
                Stage::Todo => "#355278",
                Stage::Doing => "#146698",
                Stage::Done => "#057354",
            }
        };
        let detail = state.describe(i);
        let _ = writeln!(
            svg,
            r##"<g id="item-{}" transform="translate({x} {y})">
<title>{} — {}</title>
<rect width="{WIDTH}" height="{HEIGHT}" rx="10" fill="white" stroke="#c7d0e0"/>
<g clip-path="url(#card)"><rect width="5" height="{HEIGHT}" fill="{color}"/>
<text x="15" y="31" font-size="15" font-weight="600" fill="#172740">{}</text>
<text x="15" y="55" font-size="12" fill="{color}">{}</text></g></g>"##,
            item.id,
            xml(&item.title),
            xml(&detail),
            shorten(&item.title, 23),
            shorten(&detail, 31)
        );
    }
    svg.push_str("</svg>\n");
    svg
}
