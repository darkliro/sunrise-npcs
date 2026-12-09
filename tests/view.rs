mod support;

use sunrise_npcs::{NpcRegistry, ViewEngine, ViewUpdate};
use support::{loc, new_npc, viewer};

fn spawned(updates: &[ViewUpdate]) -> Vec<(u64, f32)> {
    updates
        .iter()
        .filter_map(|update| match update {
            ViewUpdate::Spawn { npc, head_yaw, .. } => Some((*npc, *head_yaw)),
            _ => None,
        })
        .collect()
}

#[test]
fn spawn_despawn_by_world_and_view_distance() {
    let mut registry = NpcRegistry::new();
    let near = registry
        .create(new_npc("Near", "world", 0.0, 64.0, 0.0))
        .unwrap();
    registry
        .create(new_npc("Far", "world", 80.0, 64.0, 0.0))
        .unwrap();
    registry
        .create(new_npc("Nether", "nether", 0.0, 64.0, 0.0))
        .unwrap();

    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 5.0, 0.0));
    let updates = engine.tick(&registry);
    assert_eq!(spawned(&updates), vec![(near, 0.0)]);
    assert!(engine.is_visible(1, near));

    engine.set_viewer(viewer(1, "world", 500.0, 0.0));
    let updates = engine.tick(&registry);
    assert_eq!(
        updates,
        vec![ViewUpdate::Despawn {
            viewer: 1,
            npc: near
        }]
    );
    assert!(!engine.is_visible(1, near));
    assert_eq!(engine.visible_count(1), 0);
}

#[test]
fn move_and_look_diffs_only_on_change() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Guide", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 0.0, 10.0));

    assert_eq!(spawned(&engine.tick(&registry)).len(), 1);
    assert!(engine.tick(&registry).is_empty());

    let moved = loc("world", 2.0, 64.0, 0.0);
    registry.teleport(id, moved).unwrap();
    let updates = engine.tick(&registry);
    assert_eq!(updates.len(), 1);
    assert!(matches!(
        updates.first(),
        Some(ViewUpdate::Move { npc, .. }) if *npc == id
    ));
    assert!(engine.tick(&registry).is_empty());

    registry
        .set_look_close(id, Some(sunrise_npcs::LookClose::new(32.0).unwrap()))
        .unwrap();
    engine.set_viewer(viewer(1, "world", 10.0, 20.0));
    let updates = engine.tick(&registry);
    assert_eq!(updates.len(), 1);
    assert!(matches!(
        updates.first(),
        Some(ViewUpdate::Look { npc, yaw, .. }) if *npc == id && *yaw < -1.0
    ));
}

#[test]
fn remove_viewer_despawns_visible_npcs() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Guide", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 0.0, 2.0));
    assert_eq!(spawned(&engine.tick(&registry)), vec![(id, 0.0)]);

    assert_eq!(
        engine.remove_viewer(1),
        vec![ViewUpdate::Despawn { viewer: 1, npc: id }]
    );
    assert_eq!(engine.viewer_count(), 0);
    assert!(engine.remove_viewer(1).is_empty());
}

#[test]
fn multiple_viewers_get_independent_updates() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Guide", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 0.0, 5.0));
    engine.add_viewer(viewer(2, "world", 0.0, -5.0));

    let updates = engine.tick(&registry);
    let ids: Vec<u128> = updates
        .iter()
        .filter_map(|update| match update {
            ViewUpdate::Spawn { viewer, npc, .. } => {
                assert_eq!(*npc, id);
                Some(*viewer)
            }
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec![1, 2]);
}
