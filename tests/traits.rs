mod support;

use sunrise_npcs::{
    ClickCommand, ClickKind, CommandTrait, LookClose, NpcError, NpcRegistry, Permissions,
    ViewEngine, ViewUpdate, Waypoints,
};
use support::{new_npc, perms, viewer};

#[test]
fn look_close_rotates_head_toward_viewer() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Guard", "world", 0.0, 64.0, 0.0))
        .unwrap();
    registry
        .set_look_close(id, Some(LookClose::new(32.0).unwrap()))
        .unwrap();
    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 5.0, 0.0));

    let spawn = engine.tick(&registry);
    let head = spawn.iter().find_map(|update| match update {
        ViewUpdate::Spawn { npc, head_yaw, .. } if *npc == id => Some(*head_yaw),
        _ => None,
    });
    let head = head.expect("spawn head yaw");
    assert!((head + 90.0).abs() < 0.5, "expected -90, got {head}");

    assert!(engine.tick(&registry).is_empty());

    engine.set_viewer(viewer(1, "world", 0.0, 5.0));
    let updates = engine.tick(&registry);
    let look = updates.iter().find_map(|update| match update {
        ViewUpdate::Look { yaw, .. } => Some(*yaw),
        _ => None,
    });
    let yaw = look.expect("look update");
    assert!(yaw.abs() < 0.5, "expected 0, got {yaw}");
}

#[test]
fn look_close_ignores_distant_and_other_world_players() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Guard", "world", 0.0, 64.0, 0.0))
        .unwrap();
    registry
        .set_look_close(id, Some(LookClose::new(3.0).unwrap()))
        .unwrap();
    let mut engine = ViewEngine::new();
    engine.add_viewer(viewer(1, "world", 10.0, 0.0));
    let spawn = engine.tick(&registry);
    let head = spawn.iter().find_map(|update| match update {
        ViewUpdate::Spawn { head_yaw, .. } => Some(*head_yaw),
        _ => None,
    });
    assert_eq!(head, Some(0.0));
}

#[test]
fn click_commands_apply_permission_and_cooldown() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shop", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let commands = CommandTrait {
        left_click: vec![
            ClickCommand::new("say %player%", Some("npc.use")).unwrap(),
            ClickCommand::new("npc id %npc% %npc_id%", None).unwrap(),
        ],
        right_click: vec![ClickCommand::new("spawn", None).unwrap()],
        cooldown_ms: 1000,
    };
    registry.set_commands(id, Some(commands)).unwrap();

    let limited = Permissions::new();
    let result = registry
        .handle_click(id, 1, ClickKind::Left, "Alice", &limited, 0)
        .unwrap();
    assert_eq!(result.commands, vec!["npc id Shop 0".to_string()]);

    let granted = perms(&["npc.use"]);
    let result = registry
        .handle_click(id, 2, ClickKind::Left, "Alice", &granted, 0)
        .unwrap();
    assert_eq!(result.commands.len(), 2);
    assert_eq!(
        result.commands.first().map(String::as_str),
        Some("say Alice")
    );
    assert_eq!(
        result.commands.get(1).map(String::as_str),
        Some("npc id Shop 0")
    );

    assert_eq!(
        registry
            .handle_click(id, 2, ClickKind::Left, "Alice", &granted, 400)
            .unwrap_err(),
        NpcError::Cooldown { remaining_ms: 600 }
    );
    let again = registry
        .handle_click(id, 2, ClickKind::Left, "Alice", &granted, 1000)
        .unwrap();
    assert_eq!(again.commands.len(), 2);

    let right = registry
        .handle_click(id, 1, ClickKind::Right, "Alice", &limited, 0)
        .unwrap();
    assert_eq!(right.commands, vec!["spawn".to_string()]);
}

#[test]
fn click_without_trait_and_unknown_npc() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Quiet", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let result = registry
        .handle_click(id, 1, ClickKind::Left, "Alice", &Permissions::new(), 0)
        .unwrap();
    assert!(result.commands.is_empty());
    assert!(matches!(
        registry.handle_click(999, 1, ClickKind::Left, "Alice", &Permissions::new(), 0),
        Err(NpcError::NotFound(_))
    ));
}

#[test]
fn waypoint_patrol_moves_and_loops() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Patrol", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let still = registry
        .create(new_npc("Still", "world", 50.0, 64.0, 50.0))
        .unwrap();
    let path = Waypoints::new(
        vec![
            sunrise_npcs::Location::new("world", 0.0, 64.0, 0.0),
            sunrise_npcs::Location::new("world", 10.0, 64.0, 0.0),
        ],
        5.0,
        0,
    )
    .unwrap();
    registry.set_waypoints(id, Some(path)).unwrap();

    assert!(registry.advance_patrols(1000).is_empty());
    let moved = registry.advance_patrols(2000);
    assert_eq!(moved, vec![id]);
    assert!((registry.location(id).unwrap().x - 5.0).abs() < 1e-6);

    let moved = registry.advance_patrols(3000);
    assert_eq!(moved, vec![id]);
    assert!((registry.location(id).unwrap().x - 10.0).abs() < 1e-6);

    let moved = registry.advance_patrols(4000);
    assert_eq!(moved, vec![id]);
    assert!((registry.location(id).unwrap().x - 5.0).abs() < 1e-6);

    let still_location = registry.location(still).unwrap().clone();
    assert_eq!(still_location.x, 50.0);
}

#[test]
fn invalid_waypoints_and_look_range_are_rejected() {
    assert!(
        Waypoints::new(
            vec![sunrise_npcs::Location::new("world", 0.0, 64.0, 0.0)],
            1.0,
            0
        )
        .is_err()
    );
    let across_worlds = vec![
        sunrise_npcs::Location::new("world", 0.0, 64.0, 0.0),
        sunrise_npcs::Location::new("nether", 0.0, 64.0, 0.0),
    ];
    assert!(Waypoints::new(across_worlds, 1.0, 0).is_err());
    assert!(sunrise_npcs::LookClose::new(0.0).is_err());
    assert!(sunrise_npcs::LookClose::new(65.0).is_err());
}
