//! Tabs and groups. The property that matters is that a session survives a restart intact,
//! including a repository that has gone missing in the meantime.

use coral_app_lib::session::{GroupColour, Session, TabIcon};
use coral_core::testutil::TestRepo;

fn saved(session: &Session, dir: &tempfile::TempDir) -> Session {
    let path = dir.path().join("session.json");
    session.save(&path).unwrap();
    Session::load(&path)
}

#[test]
fn opening_the_same_repository_twice_focuses_the_existing_tab() {
    let mut s = Session::default();
    let first = s.open("/repos/a".into());
    let second = s.open("/repos/b".into());
    let again = s.open("/repos/a".into());

    assert_eq!(again, first, "the same path is the same tab");
    assert_eq!(s.tabs.len(), 2);
    assert_eq!(s.active, Some(first));
    assert_ne!(first, second);
}

#[test]
fn closing_a_tab_focuses_a_neighbour_rather_than_nothing() {
    let mut s = Session::default();
    let a = s.open("/repos/a".into());
    let b = s.open("/repos/b".into());
    let c = s.open("/repos/c".into());

    s.activate(b);
    s.close(b);
    assert_eq!(
        s.active,
        Some(c),
        "focus moves to the tab that took its place"
    );

    s.close(c);
    assert_eq!(s.active, Some(a));
    s.close(a);
    assert_eq!(s.active, None, "nothing left to focus");
}

#[test]
fn a_group_takes_a_colour_and_holds_its_tabs() {
    let mut s = Session::default();
    let a = s.open("/repos/a".into());
    let b = s.open("/repos/b".into());
    s.open("/repos/c".into());

    let g = s.group("kernel".into(), &[a, b]);
    let group = s.groups.iter().find(|x| x.id == g).unwrap();

    assert_eq!(group.name, "kernel");
    assert_eq!(group.colour, GroupColour::Lane1);
    assert!(!group.collapsed);
    assert_eq!(s.tabs.iter().filter(|t| t.group == Some(g)).count(), 2);
}

/// A group is drawn as one band around a run of tabs, so its members have to stay adjacent.
#[test]
fn grouped_tabs_are_kept_contiguous() {
    let mut s = Session::default();
    let a = s.open("/repos/a".into());
    s.open("/repos/middle".into());
    let c = s.open("/repos/c".into());

    let g = s.group("ends".into(), &[a, c]);
    let groups: Vec<Option<u32>> = s.tabs.iter().map(|t| t.group).collect();

    assert_eq!(
        groups,
        vec![Some(g), Some(g), None],
        "the odd one out moved aside"
    );
}

#[test]
fn a_loose_tab_after_a_group_stays_after_it() {
    // Keeping a group together gathered every loose tab as though "no group" were one too,
    // so a tab opened after a group jumped in front of it the next time the window started.
    let mut s = Session::default();
    s.open("/repos/first".into());
    let b = s.open("/repos/b".into());
    let c = s.open("/repos/c".into());
    s.group("team".into(), &[b, c]);
    s.open("/repos/last".into());
    let before = order(&s);
    assert_eq!(before.last().map(|(p, _)| p.as_str()), Some("/repos/last"));

    let dir = tempfile::tempdir().unwrap();
    assert_eq!(order(&saved(&s, &dir)), before, "a restart keeps the order");

    let d = s.open("/repos/d".into());
    s.move_tab(d, None, None);
    assert_eq!(
        order(&s)[..before.len()],
        before[..],
        "rearranging one tab leaves the others where they were"
    );
}

#[test]
fn consecutive_groups_take_different_colours() {
    let mut s = Session::default();
    let a = s.open("/a".into());
    let b = s.open("/b".into());
    let g1 = s.group("one".into(), &[a]);
    let g2 = s.group("two".into(), &[b]);

    let colour = |id: u32| s.groups.iter().find(|g| g.id == id).unwrap().colour;
    assert_ne!(colour(g1), colour(g2));
}

#[test]
fn a_group_disappears_once_its_last_tab_leaves() {
    let mut s = Session::default();
    let a = s.open("/a".into());
    let g = s.group("solo".into(), &[a]);
    assert_eq!(s.groups.len(), 1);

    s.ungroup(a);
    assert!(s.groups.is_empty(), "an empty group is not worth keeping");
    assert_eq!(s.tabs.len(), 1, "but the tab stays open");
    let _ = g;
}

#[test]
fn activating_a_tab_expands_the_group_it_is_hidden_in() {
    let mut s = Session::default();
    let a = s.open("/a".into());
    let g = s.group("collapsed".into(), &[a]);
    s.set_collapsed(g, true);

    s.activate(a);
    assert!(!s.groups.iter().find(|x| x.id == g).unwrap().collapsed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");

    let mut s = Session::default();
    let tab = s.open(repo.path().to_path_buf());
    let g = s.group("work".into(), &[tab]);
    s.set_collapsed(g, true);

    let restored = saved(&s, &dir);
    assert_eq!(restored.tabs.len(), 1);
    assert_eq!(restored.active, Some(tab));
    assert_eq!(restored.groups.len(), 1);
    assert_eq!(restored.groups[0].name, "work");
    assert!(
        restored.groups[0].collapsed,
        "a collapsed group comes back collapsed"
    );
    assert!(!restored.tabs[0].missing);
}

/// A disconnected drive must not silently lose someone's workspace.
#[test]
fn a_repository_that_has_gone_misses_rather_than_vanishing() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::default();
    s.open("/definitely/not/here".into());

    let restored = saved(&s, &dir);
    assert_eq!(restored.tabs.len(), 1, "the tab is kept");
    assert!(restored.tabs[0].missing, "and marked");
}

/// A repository can go while its tab is open, and the tab has to say so.
#[test]
fn a_repository_that_goes_while_it_is_open_is_marked_without_reloading() {
    let gone = tempfile::tempdir().unwrap();
    std::fs::create_dir(gone.path().join(".git")).unwrap();

    let mut s = Session::default();
    s.open(gone.path().to_path_buf());
    s.mark_missing();
    assert!(!s.tabs[0].missing, "it is there to begin with");

    // Moved or deleted underneath the window, which is what a drive going or a folder being
    // renamed looks like from here.
    std::fs::remove_dir_all(gone.path().join(".git")).unwrap();
    s.mark_missing();
    assert!(
        s.tabs[0].missing,
        "and marked without the session being loaded again"
    );
}

/// A corrupt session must never stop the application from opening.
#[test]
fn a_corrupt_session_loads_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.json");
    std::fs::write(&path, b"{ this is not json").unwrap();

    let s = Session::load(&path);
    assert!(s.tabs.is_empty(), "{:?}", s.tabs);
    assert_eq!(s.active, None);
}

/// A hand-edited file can name a group that is not there, or focus a tab that is not open.
#[test]
fn a_session_with_dangling_references_is_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.json");
    std::fs::write(
        &path,
        br#"{"tabs":[{"id":7,"path":"/a","group":99}],"groups":[],"active":42,"nextId":0}"#,
    )
    .unwrap();

    let s = Session::load(&path);
    assert_eq!(
        s.tabs[0].group, None,
        "a group that does not exist is dropped"
    );
    assert_eq!(
        s.active,
        Some(7),
        "focus falls back to a tab that is actually open"
    );
}

/// Ids must never be reused, or a stale reference silently addresses a different repository.
#[test]
fn ids_are_not_reused_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::default();
    let a = s.open("/a".into());
    s.close(a);

    let mut restored = saved(&s, &dir);
    let b = restored.open("/b".into());
    assert_ne!(b, a, "the new tab must not inherit the closed one's id");
}

/// Three loose tabs, with the first two grouped as "work".
fn grouped() -> (Session, u32) {
    let mut s = Session::default();
    for path in ["/a", "/b", "/c"] {
        s.open(std::path::PathBuf::from(path));
    }
    let ids: Vec<u32> = s.tabs.iter().map(|t| t.id).collect();
    let group = s.group("work".to_owned(), &[ids[0], ids[1]]);
    (s, group)
}

fn order(s: &Session) -> Vec<(String, Option<u32>)> {
    s.tabs
        .iter()
        .map(|t| (t.path.to_string_lossy().into_owned(), t.group))
        .collect()
}

#[test]
fn a_tab_can_be_dragged_into_an_existing_group() {
    // There was no way to do this at all: a group could be created and a tab removed from one,
    // but nothing put a tab into a group that already existed.
    let (mut s, group) = grouped();
    let c = s.tabs.iter().find(|t| t.path.ends_with("c")).unwrap().id;

    s.move_tab(c, Some(group), None);

    assert_eq!(
        order(&s),
        vec![
            ("/a".to_owned(), Some(group)),
            ("/b".to_owned(), Some(group)),
            ("/c".to_owned(), Some(group)),
        ]
    );
}

#[test]
fn a_tab_dropped_on_a_group_lands_beside_its_new_neighbours() {
    // Not at the end of the whole bar, which is where it would go if the group were ignored.
    let mut s = Session::default();
    for path in ["/a", "/b", "/c", "/d"] {
        s.open(std::path::PathBuf::from(path));
    }
    let ids: Vec<u32> = s.tabs.iter().map(|t| t.id).collect();
    let group = s.group("work".to_owned(), &[ids[0], ids[1]]);

    s.move_tab(ids[3], Some(group), None);

    let paths: Vec<String> = s
        .tabs
        .iter()
        .map(|t| t.path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(paths, ["/a", "/b", "/d", "/c"]);
}

#[test]
fn a_tab_dragged_out_of_a_group_becomes_loose() {
    let (mut s, group) = grouped();
    let b = s.tabs.iter().find(|t| t.path.ends_with("b")).unwrap().id;

    s.move_tab(b, None, None);

    let moved = s.tabs.iter().find(|t| t.id == b).unwrap();
    assert_eq!(moved.group, None);
    // The group survives, because one tab is still in it.
    assert!(s.groups.iter().any(|g| g.id == group));
}

#[test]
fn emptying_a_group_by_dragging_removes_it() {
    let (mut s, group) = grouped();
    let ids: Vec<u32> = s
        .tabs
        .iter()
        .filter(|t| t.group == Some(group))
        .map(|t| t.id)
        .collect();
    for id in ids {
        s.move_tab(id, None, None);
    }
    assert!(
        s.groups.is_empty(),
        "a band with nothing in it is not drawn"
    );
}

#[test]
fn a_tab_can_be_dropped_in_front_of_another() {
    // Reordering, which is the other half of what dragging a tab is expected to do.
    let (mut s, _) = grouped();
    let ids: Vec<u32> = s.tabs.iter().map(|t| t.id).collect();
    let (a, c) = (ids[0], ids[2]);

    s.move_tab(c, None, Some(a));

    let paths: Vec<String> = s
        .tabs
        .iter()
        .map(|t| t.path.to_string_lossy().into_owned())
        .collect();
    // /c is loose and /a is grouped, so contiguity puts the loose one first.
    assert_eq!(paths[0], "/c");
}

#[test]
fn dropping_a_tab_on_itself_changes_nothing() {
    let (mut s, group) = grouped();
    let a = s.tabs.iter().find(|t| t.path.ends_with("a")).unwrap().id;
    let before = order(&s);

    s.move_tab(a, Some(group), Some(a));

    assert_eq!(order(&s), before, "and above all it is still there");
}

#[test]
fn a_group_that_no_longer_exists_leaves_the_tab_loose() {
    // Rather than stranded in a band nothing draws.
    let (mut s, group) = grouped();
    let c = s.tabs.iter().find(|t| t.path.ends_with("c")).unwrap().id;
    s.groups.clear();

    s.move_tab(c, Some(group), None);

    assert_eq!(s.tabs.iter().find(|t| t.id == c).unwrap().group, None);
}

#[test]
fn moving_a_tab_that_is_not_there_does_nothing() {
    let (mut s, group) = grouped();
    let before = order(&s);
    s.move_tab(9999, Some(group), None);
    assert_eq!(order(&s), before);
}

#[test]
fn a_submodule_is_shown_inside_the_tab_that_declares_it() {
    // Not in a tab of its own: a submodule belongs to its parent, and a second tab loses the
    // fact that it was reached from one.
    let mut s = Session::default();
    let tab = s.open(std::path::PathBuf::from("/repo"));
    s.enter_submodule(tab, std::path::PathBuf::from("external/dev-scripts"));

    assert_eq!(s.tabs.len(), 1, "no second tab is opened");
    assert_eq!(
        Session::working_path(&s.tabs[0]),
        std::path::PathBuf::from("/repo/external/dev-scripts")
    );
    assert_eq!(s.active, Some(tab));
}

#[test]
fn leaving_a_submodule_returns_to_the_repository_that_declared_it() {
    let mut s = Session::default();
    let tab = s.open(std::path::PathBuf::from("/repo"));
    s.enter_submodule(tab, std::path::PathBuf::from("lib/thing"));
    s.leave_submodule(tab);

    assert_eq!(s.tabs[0].submodule, None);
    assert_eq!(
        Session::working_path(&s.tabs[0]),
        std::path::PathBuf::from("/repo")
    );
}

#[test]
fn opening_the_parent_again_steps_back_out_of_the_submodule() {
    // Otherwise the request appears to do nothing at all: the tab is focused already.
    let mut s = Session::default();
    let tab = s.open(std::path::PathBuf::from("/repo"));
    s.enter_submodule(tab, std::path::PathBuf::from("lib/thing"));

    let again = s.open(std::path::PathBuf::from("/repo"));
    assert_eq!(again, tab, "the same tab is focused");
    assert_eq!(s.tabs[0].submodule, None);
}

#[test]
fn the_open_submodule_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::default();
    let tab = s.open(std::path::PathBuf::from("/repo"));
    s.enter_submodule(tab, std::path::PathBuf::from("lib/thing"));

    let back = saved(&s, &dir);
    assert_eq!(
        back.tabs[0].submodule,
        Some(std::path::PathBuf::from("lib/thing"))
    );
}

#[test]
fn a_group_can_be_renamed_and_recoloured() {
    let (mut s, group) = grouped();
    s.rename_group(group, "release".to_owned());
    s.recolour_group(group, GroupColour::Lane5);

    let g = &s.groups[0];
    assert_eq!(g.name, "release");
    assert_eq!(g.colour, GroupColour::Lane5);
}

#[test]
fn dissolving_a_group_keeps_its_tabs_open() {
    let (mut s, group) = grouped();
    s.dissolve_group(group);

    assert_eq!(s.tabs.len(), 3, "no tab is closed");
    assert!(s.tabs.iter().all(|t| t.group.is_none()));
    assert!(s.groups.is_empty(), "the group itself is gone");
}

#[test]
fn closing_a_group_closes_the_tabs_in_it_and_nothing_else() {
    let (mut s, group) = grouped();
    s.close_group(group);

    assert_eq!(order(&s), vec![("/c".to_owned(), None)]);
    assert!(s.groups.is_empty(), "{:?}", s.groups);
    assert_eq!(s.active, Some(s.tabs[0].id), "focus lands on what is left");
}

#[test]
fn renaming_a_group_that_is_not_there_changes_nothing() {
    let (mut s, group) = grouped();
    s.rename_group(group + 999, "nowhere".to_owned());
    assert_eq!(s.groups[0].name, "work");
}

/// A tab nobody has had an opinion about carries no icon, which is not the same as carrying
/// the default: changing what the default is has to reach those tabs.
#[test]
fn a_new_tab_has_no_icon_of_its_own() {
    let mut s = Session::default();
    s.open(std::path::PathBuf::from("/repo"));
    assert_eq!(s.tabs[0].icon, None);
}

#[test]
fn a_chosen_icon_survives_a_restart_and_can_be_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::default();
    let tab = s.open(std::path::PathBuf::from("/repo"));
    s.set_icon(tab, Some(TabIcon::Rocket));

    let mut back = saved(&s, &dir);
    assert_eq!(back.tabs[0].icon, Some(TabIcon::Rocket));

    back.set_icon(tab, None);
    assert_eq!(saved(&back, &dir).tabs[0].icon, None);
}

/// A session written before tabs had icons must still load, with every tab on the default.
#[test]
fn a_session_from_before_icons_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.json");
    std::fs::write(
        &path,
        r#"{"tabs":[{"id":1,"path":"/repo","group":null}],"groups":[],"active":1,"nextId":2}"#,
    )
    .unwrap();
    let s = Session::load(&path);
    assert_eq!(s.tabs.len(), 1);
    assert_eq!(s.tabs[0].icon, None);
}
