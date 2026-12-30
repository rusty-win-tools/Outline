use crate::{
    TASKS, View,
    diagram::{Diagram, HEIGHT},
    export::Format,
    navigation::Filter,
    project::*,
    storage,
};
use anyhow::Result;
use std::{collections::HashSet, fs, path::PathBuf};

fn start() -> Result<State> {
    State::new(Project::named("Workshop & supplies".into())?)
}

fn branch() -> Result<State> {
    start()?
        .changed(Change::Add(Place::Root, "Event".into(), Stage::Idea))?
        .changed(Change::Add(Place::Child(1), "Room".into(), Stage::Todo))?
        .changed(Change::Add(
            Place::Child(2),
            "Book tables".into(),
            Stage::Doing,
        ))?
        .changed(Change::Add(
            Place::Peer(2),
            "Send invitation".into(),
            Stage::Todo,
        ))?
        .changed(Change::Add(Place::Root, "Review".into(), Stage::Idea))
}

fn order(state: &State) -> Vec<Key> {
    state.project.items.iter().map(|n| n.id).collect()
}

#[test]
fn reorder_indent_and_reparent_keep_descendants_attached() -> Result<()> {
    let s = branch()?.changed(Change::Move(4, Move::Up))?;
    assert_eq!(order(&s), [1, 4, 2, 3, 5]);
    let s = s
        .changed(Change::Move(4, Move::Down))?
        .changed(Change::Move(4, Move::Indent))?;
    assert_eq!(s.project.items[s.index(4)].parent, Some(2));
    assert_eq!(s.ancestors(s.index(4)), [s.index(1), s.index(2)]);
    let s = s
        .changed(Change::Move(4, Move::Outdent))?
        .changed(Change::Move(2, Move::Under(Some(5))))?;
    assert_eq!(order(&s), [1, 4, 5, 2, 3]);
    assert_eq!(s.project.items[s.index(3)].parent, Some(2));
    assert_eq!(s.project.items[s.index(4)].parent, Some(1));
    assert!(s.changed(Change::Move(5, Move::Under(Some(3)))).is_err());
    assert!(s.changed(Change::Move(1, Move::Outdent)).is_err());
    let s = s.changed(Change::Move(2, Move::Under(None)))?;
    assert_eq!(s.project.items[s.index(2)].parent, None);
    assert_eq!(s.graph.depth[s.index(3)], 1);
    Ok(())
}

#[test]
fn hierarchy_and_prerequisite_cycles_are_rejected_on_links_and_moves() -> Result<()> {
    let s = branch()?;
    assert!(s.changed(Change::Link(3, 1)).is_err());
    let s = s.changed(Change::Link(4, 2))?.changed(Change::Link(2, 5))?;
    for invalid in [
        Change::Link(5, 4),
        Change::Link(4, 4),
        Change::Link(4, 2),
        Change::Link(4, 999),
        Change::Move(4, Move::Under(Some(5))),
    ] {
        assert!(s.changed(invalid).is_err());
    }
    assert_eq!(s.project.items[s.index(4)].needs, [2]);
    let s = s
        .changed(Change::Unlink(2, 5))?
        .changed(Change::Move(4, Move::Under(Some(5))))?;
    assert_eq!(s.project.items[s.index(4)].parent, Some(5));
    Ok(())
}

#[test]
fn task_completion_accounts_for_external_and_live_blockers() -> Result<()> {
    let s = branch()?
        .changed(Change::Stage(5, Stage::Todo))?
        .changed(Change::Set(5, Field::Owner, "Åsa".into()))?
        .changed(Change::Link(5, 2))?
        .changed(Change::Set(5, Field::Blocker, "Wait for manager".into()))?;
    assert_eq!(s.blockers(s.index(5)), ["Wait for manager", "Room"]);
    assert_eq!(s.graph.blocked_tasks, 1);
    assert!(s.changed(Change::Stage(5, Stage::Done)).is_err());
    let s = s.changed(Change::Stage(2, Stage::Done))?;
    assert_eq!(s.blockers(s.index(5)), ["Wait for manager"]);
    let s = s
        .changed(Change::Set(5, Field::Blocker, String::new()))?
        .changed(Change::Stage(5, Stage::Done))?;
    assert_eq!(
        (s.graph.tasks, s.graph.done, s.graph.blocked_tasks),
        (4, 2, 0)
    );
    assert!(s.changed(Change::Stage(2, Stage::Todo)).is_err());
    assert!(
        s.changed(Change::Set(5, Field::Blocker, "Conflict".into()))
            .is_err()
    );
    let s = s
        .changed(Change::Stage(5, Stage::Doing))?
        .changed(Change::Stage(2, Stage::Todo))?;
    assert_eq!(s.blockers(s.index(5)), ["Room"]);
    Ok(())
}

#[test]
fn task_filters_show_ready_work_and_search_across_folded_branches() -> Result<()> {
    let s = branch()?.changed(Change::Link(4, 2))?.changed(Change::Set(
        4,
        Field::Owner,
        "Ana".into(),
    ))?;
    let mut view = View {
        folded: HashSet::from([1]),
        ..View::default()
    };
    assert_eq!(view.rows(&s), [s.index(1), s.index(5)]);
    view.search = "ANA".into();
    assert_eq!(view.rows(&s), [s.index(4)]);
    view.page = TASKS;
    view.filter = Filter::Blocked;
    view.search = "Room".into();
    assert_eq!(view.rows(&s), [s.index(4)]);
    view.search.clear();
    view.filter = Filter::Ready;
    assert_eq!(view.rows(&s), [s.index(2)]);
    let s = s.changed(Change::Stage(2, Stage::Done))?;
    assert_eq!(view.rows(&s), [s.index(4)]);
    view.filter = Filter::Doing;
    assert_eq!(view.rows(&s), [s.index(3)]);
    Ok(())
}

#[test]
fn branch_delete_honors_reverse_links_and_does_not_reuse_ids() -> Result<()> {
    let s = branch()?
        .changed(Change::Link(4, 3))?
        .changed(Change::Link(2, 3))?;
    assert!(s.changed(Change::Delete(2)).is_err());
    let s = s
        .changed(Change::Unlink(4, 3))?
        .changed(Change::Delete(2))?;
    assert_eq!(order(&s), [1, 4, 5]);
    assert_eq!(s.selected, Some(4));
    let s = s.changed(Change::Delete(5))?.changed(Change::Add(
        Place::Root,
        "After".into(),
        Stage::Idea,
    ))?;
    assert_eq!(order(&s), [1, 4, 6]);
    Ok(())
}

#[test]
fn undo_and_redo_restore_valid_graph_and_group_note_typing() -> Result<()> {
    let mut state = branch()?;
    let mut history = History::default();
    history.apply(&mut state, Change::Set(2, Field::Notes, "B".into()))?;
    history.apply(
        &mut state,
        Change::Set(2, Field::Notes, "Book before Thursday".into()),
    )?;
    history.apply(&mut state, Change::Link(4, 2))?;
    assert!(history.travel(&mut state, false));
    assert_eq!(state.graph.blocked_tasks, 0);
    assert_eq!(
        state.project.items[state.index(2)].notes,
        "Book before Thursday"
    );
    assert!(history.travel(&mut state, false));
    assert!(state.project.items[state.index(2)].notes.is_empty());
    assert!(history.travel(&mut state, true));
    assert!(history.apply(&mut state, Change::Link(2, 1)).is_err());
    assert!(history.travel(&mut state, true));
    assert_eq!(state.graph.blocked_tasks, 1);
    Ok(())
}

#[test]
fn folded_map_uses_consistent_visible_rows_and_distinct_coordinates() -> Result<()> {
    let s = branch()?;
    let full = Diagram::arrange(&s, &HashSet::new());
    for i in 0..full.rows.len() {
        let p = full.centers[i].unwrap();
        for other in full.centers[..i].iter().flatten() {
            assert!(other.x != p.x || (other.y - p.y).abs() >= HEIGHT);
        }
        if let Some(parent) = s.project.items[i].parent {
            assert!(p.x > full.centers[s.index(parent)].unwrap().x);
        }
    }
    let collapsed = Diagram::arrange(&s, &HashSet::from([1]));
    assert_eq!(collapsed.rows, [s.index(1), s.index(5)]);
    assert_eq!(collapsed.centers[s.index(3)], None);
    assert!(collapsed.size.x < full.size.x && collapsed.size.y < full.size.y);
    Ok(())
}

#[test]
fn exports_keep_order_ownership_status_dependencies_and_safe_markup() -> Result<()> {
    let s = branch()?
        .changed(Change::Stage(2, Stage::Done))?
        .changed(Change::Set(
            3,
            Field::Title,
            "Book <tables> & chairs".into(),
        ))?
        .changed(Change::Set(4, Field::Owner, "Rui & Sam".into()))?
        .changed(Change::Set(4, Field::Blocker, "Await address".into()))?
        .changed(Change::Set(
            4,
            Field::Notes,
            "Confirm\n<script>not markup</script>".into(),
        ))?
        .changed(Change::Link(4, 3))?;
    let plan = Format::Outline.render(s.project.clone())?;
    assert!(
        plan.contains("\n- **Event**")
            && plan.contains("\n    - [ ] **Book &lt;tables&gt; &amp; chairs**")
    );
    let tasks = Format::Tasks.render(s.project.clone())?;
    assert!(tasks.contains("Branch: Event → Room") && !tasks.contains("- **Event**"));
    assert!(tasks.contains("- [x] **Room**") && tasks.contains("Owner: Rui &amp; Sam"));
    assert!(tasks.contains("Blocker: Await address") && tasks.contains("Depends on: #3"));
    assert!(!tasks.contains("<script>"));
    let svg = Format::Map.render(s.project.clone())?;
    let doc = roxmltree::Document::parse(&svg)?;
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("dependency"))
            .count(),
        1
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("class") == Some("branch"))
            .count(),
        3
    );
    assert!(doc.descendants().any(|n| {
        n.has_tag_name("title")
            && n.text()
                .is_some_and(|s| s.starts_with("Book <tables> & chairs"))
    }));
    assert!(!svg.contains("Await address"));
    Ok(())
}

#[test]
fn invalid_projects_fail_without_reinterpreting_a_broken_tree() -> Result<()> {
    let p = branch()?.project;
    let mut duplicate = p.clone();
    duplicate.items[1].id = 1;
    let mut missing = p.clone();
    missing.items[0].needs = vec![555];
    let mut malformed = p.clone();
    malformed.items.swap(3, 4);
    let mut cycle = p.clone();
    cycle.items[1].needs = vec![4];
    cycle.items[3].needs = vec![2];
    for bad in [duplicate, missing, malformed, cycle] {
        assert!(bad.validate().is_err());
    }
    let mut s = start()?;
    for i in 0..DEPTH {
        let parent = s.selected.map_or(Place::Root, Place::Child);
        s = s.changed(Change::Add(parent, format!("Level {i}"), Stage::Idea))?;
    }
    assert!(
        s.changed(Change::Add(
            Place::Child(s.selected.unwrap()),
            "Too deep".into(),
            Stage::Idea
        ))
        .is_err()
    );
    Ok(())
}

struct Files(PathBuf);
impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn portable_project_local_backup_and_new_file_only_roundtrip() -> Result<()> {
    let path = PathBuf::from(format!(".outline-check-{}", std::process::id()));
    fs::create_dir(&path)?;
    let root = Files(path);
    let local = root.0.join("project.json");
    let portable = root.0.join("Project.outline");
    let mut s = branch()?
        .changed(Change::Set(5, Field::Notes, "🗓 明日\nCheck".into()))?
        .changed(Change::Link(4, 3))?;
    storage::save_local(&local, &s.project)?;
    storage::write_new(&portable, "outline", &storage::encode(&s.project)?)?;
    assert!(storage::write_new(&portable, "outline", b"oops").is_err());
    assert!(storage::write_new(&root.0.join("bad.txt"), "svg", b"bad").is_err());
    assert_eq!(storage::open(&portable)?.project, s.project);
    let original = s.project.clone();
    s = s.changed(Change::Move(1, Move::Down))?;
    let backup = storage::replace(&local, &original, &s.project)?.unwrap();
    assert_eq!(storage::open(&backup)?.project, original);
    assert_eq!(storage::read_local(&local)?.project, s.project);
    let invalid = br#"{"version": 99, "name":"future","next_id":1,"items":[]}"#;
    fs::write(&local, invalid)?;
    assert!(storage::read_local(&local).is_err());
    assert_eq!(fs::read(&local)?, invalid);
    assert_eq!(storage::open(&portable)?.project, original);
    Ok(())
}
