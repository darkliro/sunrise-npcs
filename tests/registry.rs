mod support;

use sunrise_npcs::{EntityType, EquipSlot, NpcError, NpcRegistry, Skin};
use support::new_npc;

#[test]
fn create_lookup_and_duplicate_names() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Bob", "world", 1.0, 64.0, 2.0))
        .unwrap();
    assert_eq!(registry.len(), 1);
    let npc = registry.get(id).unwrap();
    assert_eq!(npc.id, id);
    assert_eq!(npc.name, "Bob");
    assert_eq!(npc.entity_type, EntityType::Player);
    assert_eq!(npc.hologram, vec!["Bob".to_string()]);
    assert_eq!(registry.resolve("bob").unwrap(), id);
    assert_eq!(registry.resolve("BOB").unwrap(), id);
    assert_eq!(registry.resolve(&id.to_string()).unwrap(), id);

    assert!(matches!(
        registry.create(new_npc("bob", "world", 0.0, 64.0, 0.0)),
        Err(NpcError::NameTaken(_))
    ));
    assert!(matches!(
        registry.create(new_npc("   ", "world", 0.0, 64.0, 0.0)),
        Err(NpcError::InvalidArgument(_))
    ));
    assert!(matches!(
        registry.resolve("missing"),
        Err(NpcError::NotFound(_))
    ));
}

#[test]
fn rename_updates_indexes() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Bob", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let other = registry
        .create(new_npc("Alice", "world", 0.0, 64.0, 0.0))
        .unwrap();

    registry.rename(id, "Bobby").unwrap();
    assert_eq!(registry.resolve("bobby").unwrap(), id);
    assert!(matches!(
        registry.resolve("bob"),
        Err(NpcError::NotFound(_))
    ));
    assert_eq!(
        registry.get(id).unwrap().hologram,
        vec!["Bobby".to_string()]
    );
    assert!(matches!(
        registry.rename(other, "BOBBY"),
        Err(NpcError::NameTaken(_))
    ));
    registry.rename(other, "alice").unwrap();
    assert_eq!(registry.get(other).unwrap().name, "alice");
}

#[test]
fn remove_clears_indexes_and_selection() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Bob", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let player = 42;
    registry.set_selection(player, id).unwrap();
    assert_eq!(registry.selection(player), Some(id));

    let removed = registry.remove(id).unwrap();
    assert_eq!(removed.name, "Bob");
    assert_eq!(registry.selection(player), None);
    assert!(registry.is_empty());
    assert!(matches!(
        registry.resolve("bob"),
        Err(NpcError::NotFound(_))
    ));
    assert!(matches!(
        registry.require_selection(player),
        Err(NpcError::NoSelection)
    ));
}

#[test]
fn skin_equipment_and_hologram_mutation() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Bob", "world", 0.0, 64.0, 0.0))
        .unwrap();

    let skin = Skin::new("http://textures.example/abc", "signature==").unwrap();
    registry.set_skin(id, Some(skin.clone())).unwrap();
    assert_eq!(registry.get(id).unwrap().skin, Some(skin));
    registry
        .set_equipment(id, EquipSlot::Helmet, Some("minecraft:diamond_helmet"))
        .unwrap();
    assert_eq!(
        registry.get(id).unwrap().equipment.get(EquipSlot::Helmet),
        Some("minecraft:diamond_helmet")
    );
    registry.set_equipment(id, EquipSlot::Helmet, None).unwrap();
    assert_eq!(
        registry.get(id).unwrap().equipment.get(EquipSlot::Helmet),
        None
    );

    registry
        .set_hologram(id, vec!["&6Bob".to_string(), "&7Shop".to_string()])
        .unwrap();
    assert_eq!(registry.get(id).unwrap().hologram.len(), 2);

    assert!(matches!(
        registry.set_hologram(id, vec!["".to_string()]),
        Err(NpcError::InvalidArgument(_))
    ));
    let too_many = (0..17).map(|index| index.to_string()).collect();
    assert!(matches!(
        registry.set_hologram(id, too_many),
        Err(NpcError::InvalidArgument(_))
    ));
    assert!(matches!(
        Skin::new("", ""),
        Err(NpcError::InvalidArgument(_))
    ));
}

#[test]
fn selection_resolution_by_id_and_name() {
    let mut registry = NpcRegistry::new();
    let id = registry
        .create(new_npc("Shopkeeper", "world", 0.0, 64.0, 0.0))
        .unwrap();
    let player = 7;

    assert_eq!(registry.select(player, "shopkeeper").unwrap(), id);
    assert_eq!(registry.selection(player), Some(id));
    assert_eq!(registry.select(player, &id.to_string()).unwrap(), id);
    registry.clear_selection(player);
    assert_eq!(registry.selection(player), None);
    assert!(matches!(
        registry.set_selection(player, 999),
        Err(NpcError::NotFound(_))
    ));
}
