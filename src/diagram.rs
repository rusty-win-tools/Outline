use crate::project::{Key, State};
use pulse_ui::egui::{Pos2, Vec2, pos2, vec2};
use std::collections::HashSet;

pub const WIDTH: f32 = 222.;
pub const HEIGHT: f32 = 76.;
const HORIZONTAL: f32 = WIDTH + 76.;
const VERTICAL: f32 = HEIGHT + 36.;
const MARGIN: f32 = 44.;

pub struct Diagram {
    pub rows: Vec<usize>,
    pub centers: Vec<Option<Pos2>>,
    pub size: Vec2,
}

impl Diagram {
    pub fn arrange(state: &State, folded: &HashSet<Key>) -> Self {
        let rows = state.branch_rows(folded);
        let graph = &state.graph;
        let items = &state.project.items;
        let mut centers = vec![None; items.len()];
        let mut next_y = MARGIN + HEIGHT / 2.;
        let mut width = WIDTH + MARGIN * 2.;
        for &i in &rows {
            if items[i].parent.is_none() && i > 0 {
                next_y += 16.;
            }
            let x = MARGIN + WIDTH / 2. + HORIZONTAL * graph.depth[i] as f32;
            width = width.max(x + WIDTH / 2. + MARGIN);
            centers[i] = Some(pos2(x, next_y));
            if graph.children[i].is_empty() || folded.contains(&items[i].id) {
                next_y += VERTICAL;
            }
        }
        // Leaves own non-overlapping rows. Center each branch between its outermost children.
        for &i in rows.iter().rev() {
            let children = &graph.children[i];
            if let (Some(&first), Some(&last)) = (children.first(), children.last())
                && let (Some(a), Some(b)) = (centers[first], centers[last])
            {
                centers[i].as_mut().unwrap().y = (a.y + b.y) / 2.;
            }
        }
        let height = (next_y - VERTICAL + HEIGHT / 2. + MARGIN).max(HEIGHT + 2. * MARGIN);
        Self {
            rows,
            centers,
            size: vec2(width, height),
        }
    }
}

pub fn branch(parent: Pos2, child: Pos2) -> [Pos2; 4] {
    let mid = (parent.x + child.x) / 2.;
    [
        parent + vec2(WIDTH / 2., 0.),
        pos2(mid, parent.y),
        pos2(mid, child.y),
        child - vec2(WIDTH / 2., 0.),
    ]
}

pub fn dependency(item: Pos2, need: Pos2) -> Vec<Pos2> {
    if item.x == need.x {
        let a = item + vec2(WIDTH / 2., 12.);
        let b = need + vec2(WIDTH / 2., -12.);
        return vec![a, a + vec2(24., 0.), b + vec2(24., 0.), b];
    }
    let dir = (need.x - item.x).signum();
    let a = item + vec2(dir * WIDTH / 2., 12.);
    let b = need - vec2(dir * WIDTH / 2., 12.);
    let start = a + vec2(dir * 18., 0.);
    let end = b - vec2(dir * 18., 0.);
    let lane = item.y + HEIGHT / 2. + 14.;
    vec![a, start, pos2(start.x, lane), pos2(end.x, lane), end, b]
}
