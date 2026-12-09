mod support;

use sunrise_npcs::{
    ClickCommand, ClickKind, CommandTrait, EquipSlot, LookClose, NpcError, NpcRegistry, NpcService,
    Skin, Waypoints,
};
use support::{admin, loc, new_npc};

#[test]
fn toml_roundtrip_preserves_npcs() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shop", "world", 12.5, 70.0, -3.0))
        .unwrap();
    registry
        .set_skin(
            id,
            Some(Skin::new("http://textures.example/abc", "sig==").unwrap()),
        )
        .unwrap();
    registry
        .set_equipment(id, EquipSlot::MainHand, Some("minecraft:emerald"))
        .unwrap();
    registry
        .set_hologram(id, vec!["&6Shop".to_string(), "&7Right click".to_string()])
        .unwrap();
    registry
        .set_look_close(id, Some(LookClose::new(16.0).unwrap()))
        .unwrap();
    registry
        .set_commands(
            id,
            Some(CommandTrait {
                left_click: vec![ClickCommand::new("say %player%", Some("npc.use")).unwrap()],
                right_click: vec![ClickCommand::new("shop open", None).unwrap()],
                cooldown_ms: 500,
            }),
        )
        .unwrap();
    registry
        .set_waypoints(
            id,
            Some(
                Waypoints::new(
                    vec![
                        loc("world", 12.5, 70.0, -3.0),
                        loc("world", 20.0, 70.0, -3.0),
                    ],
                    2.5,
                    1000,
                )
                .unwrap(),
            ),
        )
        .unwrap();

    let text = registry.to_toml().unwrap();
    let restored = NpcRegistry::from_toml(&text).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored.get(id).unwrap(), registry.get(id).unwrap());
    assert_eq!(restored.location(id).unwrap().x, 12.5);

    let mut restored = restored;
    let next = restored
        .create(new_npc("Next", "world", 0.0, 64.0, 0.0))
        .unwrap();
    assert!(next > id);
}

#[test]
fn save_and_reload_service() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("npcs.toml");
    let mut service = NpcService::new(NpcRegistry::new(), Some(path.clone()));
    let sender = admin(1, "Alice", loc("world", 0.0, 64.0, 0.0));

    service.execute(&sender, "npc create Shop", 0).unwrap();
    service
        .execute(&sender, "npc create Guide villager", 0)
        .unwrap();
    assert!(service.is_dirty());
    service.execute(&sender, "npc save", 0).unwrap();
    assert!(!service.is_dirty());
    assert!(path.exists());

    let id = service.registry().resolve("shop").unwrap();
    service.execute(&sender, "npc remove Shop", 0).unwrap();
    assert_eq!(service.registry().len(), 1);

    service.execute(&sender, "npc reload", 0).unwrap();
    assert_eq!(service.registry().len(), 2);
    assert_eq!(service.registry().resolve("shop").unwrap(), id);
}

#[test]
fn save_without_path_is_an_error() {
    let mut service = NpcService::new(NpcRegistry::new(), None);
    let sender = admin(1, "Alice", loc("world", 0.0, 64.0, 0.0));
    assert!(matches!(
        service.execute(&sender, "npc save", 0),
        Err(NpcError::Storage(_))
    ));
    assert!(matches!(
        service.execute(&sender, "npc reload", 0),
        Err(NpcError::Storage(_))
    ));
}

#[test]
fn load_rejects_duplicate_names_and_bad_version() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shop", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let uuid = registry.get(id).unwrap().uuid;
    let text = registry.to_toml().unwrap();
    let start = text.find("[[npcs]]").unwrap();
    let block = &text[start..];
    let duplicate = block
        .replacen(&format!("id = {id}"), "id = 99", 1)
        .replacen(
            &format!("uuid = \"{uuid}\""),
            "uuid = \"00000000-0000-4000-8000-000000000000\"",
            1,
        );
    let duplicated = format!("{text}{duplicate}");
    assert!(matches!(
        NpcRegistry::from_toml(&duplicated),
        Err(NpcError::NameTaken(_))
    ));

    let bad_version = text.replacen("version = 1", "version = 2", 1);
    assert!(matches!(
        NpcRegistry::from_toml(&bad_version),
        Err(NpcError::Storage(_))
    ));

    let bad_type = text.replacen(
        "entity_type = \"player\"",
        "entity_type = \"not a type\"",
        1,
    );
    assert!(matches!(
        NpcRegistry::from_toml(&bad_type),
        Err(NpcError::Storage(_))
    ));

    assert!(NpcRegistry::from_toml("not toml at all").is_err());
}

#[test]
fn load_rejects_duplicate_ids() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shop", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let uuid = registry.get(id).unwrap().uuid;
    let text = registry.to_toml().unwrap();
    let start = text.find("[[npcs]]").unwrap();
    let block = &text[start..];
    let duplicate = block
        .replacen("name = \"Shop\"", "name = \"Other\"", 1)
        .replacen(
            &format!("uuid = \"{uuid}\""),
            "uuid = \"00000000-0000-4000-8000-000000000000\"",
            1,
        );
    let duplicated = format!("{text}{duplicate}");
    assert!(matches!(
        NpcRegistry::from_toml(&duplicated),
        Err(NpcError::InvalidArgument(_))
    ));
}

#[test]
fn click_kind_roundtrips_through_commands() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shop", "world", 0.0, 64.0, 0.0))
        .unwrap();
    registry
        .set_commands(
            id,
            Some(CommandTrait {
                left_click: vec![ClickCommand::new("left", None).unwrap()],
                right_click: vec![ClickCommand::new("right", None).unwrap()],
                cooldown_ms: 0,
            }),
        )
        .unwrap();
    let text = registry.to_toml().unwrap();
    let restored = NpcRegistry::from_toml(&text).unwrap();
    let trait_ = restored.get(id).unwrap().traits.command.clone().unwrap();
    assert_eq!(trait_.left_click.len(), 1);
    assert_eq!(trait_.right_click.len(), 1);
    assert_eq!(ClickKind::Left.as_str(), "left");
}
