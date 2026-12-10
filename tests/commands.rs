mod support;

use std::path::PathBuf;

use sunrise_npcs::{
    ClickKind, CommandSender, EntityType, EquipSlot, NpcError, NpcRegistry, NpcService,
};
use support::{admin, loc, perms};

fn service() -> NpcService {
    NpcService::new(NpcRegistry::new(), None)
}

fn sender() -> CommandSender {
    admin(1, "Alice", loc("world", 0.0, 64.0, 0.0))
}

#[test]
fn create_select_remove_and_rename_flow() {
    let mut service = service();
    let sender = sender();

    let created = service
        .execute(&sender, "/npc create Shop villager", 0)
        .unwrap();
    assert!(
        created
            .messages
            .first()
            .is_some_and(|line| line.contains("Created"))
    );
    assert_eq!(service.registry().len(), 1);
    let id = service.registry().ids().first().copied().unwrap();
    let npc = service.registry().get(id).unwrap();
    assert_eq!(npc.name, "Shop");
    assert_eq!(npc.entity_type, EntityType::Villager);
    assert_eq!(npc.location.world, "world");

    let selected = service.execute(&sender, "/npc select shop", 0).unwrap();
    assert!(
        selected
            .messages
            .first()
            .is_some_and(|line| line.contains("Selected"))
    );
    assert_eq!(service.registry().selection(sender.id), Some(id));

    service.execute(&sender, "/npc rename Market", 0).unwrap();
    assert_eq!(service.registry().resolve("market").unwrap(), id);
    assert!(service.registry().resolve("shop").is_err());

    let removed = service.execute(&sender, "/npc remove", 0).unwrap();
    assert!(
        removed
            .messages
            .first()
            .is_some_and(|line| line.contains("Removed"))
    );
    assert!(service.registry().is_empty());
    assert_eq!(service.registry().selection(sender.id), None);
}

#[test]
fn skin_look_tphere_moveto_and_list() {
    let mut service = service();
    let mut sender = sender();
    service.execute(&sender, "npc create Guide", 0).unwrap();

    service
        .execute(&sender, "npc skin http://textures.example/abc sig==", 0)
        .unwrap();
    let id = service.registry().selection(sender.id).unwrap();
    let skin = service.registry().get(id).unwrap().skin.clone().unwrap();
    assert_eq!(skin.texture, "http://textures.example/abc");
    assert_eq!(skin.signature, "sig==");

    service.execute(&sender, "npc look 24", 0).unwrap();
    assert_eq!(
        service
            .registry()
            .get(id)
            .unwrap()
            .traits
            .look_close
            .map(|look| look.range),
        Some(24.0)
    );
    service.execute(&sender, "npc look off", 0).unwrap();
    assert!(
        service
            .registry()
            .get(id)
            .unwrap()
            .traits
            .look_close
            .is_none()
    );

    sender.location = Some(loc("world", 3.0, 70.0, 4.0));
    service.execute(&sender, "npc tphere", 0).unwrap();
    assert_eq!(service.registry().location(id).unwrap().x, 3.0);

    service
        .execute(&sender, "npc moveto 1.5 2 3 45 10", 0)
        .unwrap();
    let location = service.registry().location(id).unwrap().clone();
    assert_eq!((location.x, location.y, location.z), (1.5, 2.0, 3.0));
    assert_eq!((location.yaw, location.pitch), (45.0, 10.0));
    assert_eq!(location.world, "world");

    service.execute(&sender, "npc create Second", 0).unwrap();
    let listed = service.execute(&sender, "npc list", 0).unwrap();
    assert_eq!(listed.messages.len(), 2);
    assert!(listed.messages.iter().any(|line| line.contains("Guide")));
    assert!(listed.messages.iter().any(|line| line.contains("Second")));
}

#[test]
fn cmd_edits_permissions_and_cooldown() {
    let mut service = service();
    let sender = sender();
    service.execute(&sender, "npc create Shop", 0).unwrap();

    service
        .execute(&sender, "npc cmd add left --perm npc.use say hello", 0)
        .unwrap();
    service
        .execute(&sender, "npc cmd add right spawn", 0)
        .unwrap();
    service.execute(&sender, "npc cmd cooldown 750", 0).unwrap();

    let id = service.registry().selection(sender.id).unwrap();
    let trait_ = service
        .registry()
        .get(id)
        .unwrap()
        .traits
        .command
        .clone()
        .unwrap();
    assert_eq!(trait_.left_click.len(), 1);
    assert_eq!(trait_.left_click.first().unwrap().command, "say hello");
    assert_eq!(
        trait_.left_click.first().unwrap().permission.as_deref(),
        Some("npc.use")
    );
    assert_eq!(trait_.right_click.len(), 1);
    assert_eq!(trait_.cooldown_ms, 750);

    let listed = service.execute(&sender, "npc cmd list", 0).unwrap();
    assert!(listed.messages.iter().any(|line| line.contains("left #1")));
    assert!(listed.messages.iter().any(|line| line.contains("right #1")));

    service
        .execute(&sender, "npc cmd remove left 1", 0)
        .unwrap();
    service.execute(&sender, "npc cmd clear right", 0).unwrap();
    let trait_ = service
        .registry()
        .get(id)
        .unwrap()
        .traits
        .command
        .clone()
        .unwrap();
    assert!(trait_.is_empty());

    let clicked = service
        .handle_click(&sender, id, ClickKind::Left, 0)
        .unwrap();
    assert!(clicked.is_empty());
}

#[test]
fn command_permission_gating() {
    let mut service = service();
    let limited = CommandSender::new(2, "Bob")
        .with_permissions(perms(&["npc.list"]))
        .at(loc("world", 0.0, 64.0, 0.0));

    assert!(matches!(
        service.execute(&limited, "npc create Nope", 0),
        Err(NpcError::PermissionDenied(_))
    ));
    assert!(service.execute(&limited, "npc list", 0).is_ok());
    assert!(service.execute(&limited, "/npc", 0).is_ok());
    assert!(matches!(
        service.execute(&limited, "npc select x", 0),
        Err(NpcError::PermissionDenied(_))
    ));

    let wildcard = CommandSender::new(3, "Carol")
        .with_permissions(perms(&["npc.*"]))
        .at(loc("world", 1.0, 64.0, 1.0));
    assert!(service.execute(&wildcard, "npc create Wild", 0).is_ok());

    let path_service = NpcService::new(NpcRegistry::new(), Some(PathBuf::from("/tmp/x")));
    assert!(path_service.path().is_some());
}

#[test]
fn parse_errors_are_typed() {
    let mut service = service();
    let sender = sender();
    for input in [
        "",
        "notnpc create X",
        "npc create",
        "npc select",
        "npc moveto 1 2",
        "npc look abc",
        "npc cmd add sideways run",
        "npc cmd remove left 0",
        "npc frobnicate",
    ] {
        assert!(
            service.execute(&sender, input, 0).is_err(),
            "input should fail: {input}"
        );
    }
    assert!(
        service
            .handle_click(&sender, 1, ClickKind::Left, 0)
            .is_err()
    );
}

#[test]
fn equip_command_sets_clears_and_lists() {
    let mut service = service();
    let sender = sender();
    service.execute(&sender, "npc create Guard", 0).unwrap();
    let id = service.registry().selection(sender.id).unwrap();

    let set = service
        .execute(&sender, "npc equip helmet minecraft:diamond_helmet", 0)
        .unwrap();
    assert!(set.messages[0].contains("helmet"));
    assert_eq!(
        service
            .registry()
            .get(id)
            .unwrap()
            .equipment
            .get(EquipSlot::Helmet),
        Some("minecraft:diamond_helmet")
    );

    service
        .execute(
            &sender,
            "npc equipment chest minecraft:netherite_chestplate",
            0,
        )
        .unwrap();
    assert_eq!(
        service
            .registry()
            .get(id)
            .unwrap()
            .equipment
            .get(EquipSlot::Chestplate),
        Some("minecraft:netherite_chestplate")
    );

    let listed = service.execute(&sender, "npc equipment", 0).unwrap();
    assert_eq!(listed.messages.len(), 6);
    assert!(
        listed
            .messages
            .iter()
            .any(|line| line == "helmet: minecraft:diamond_helmet")
    );
    assert!(
        listed
            .messages
            .iter()
            .any(|line| line == "main_hand: empty")
    );

    service
        .execute(&sender, "npc equip helmet clear", 0)
        .unwrap();
    assert_eq!(
        service
            .registry()
            .get(id)
            .unwrap()
            .equipment
            .get(EquipSlot::Helmet),
        None
    );

    assert!(matches!(
        service.execute(&sender, "npc equip sideways sword", 0),
        Err(NpcError::InvalidArgument(_))
    ));
    assert!(matches!(
        service.execute(&sender, "npc equip helmet", 0),
        Err(NpcError::InvalidArgument(_))
    ));

    let other = CommandSender::new(2, "Bob")
        .with_permissions(perms(&["*"]))
        .at(loc("world", 0.0, 64.0, 0.0));
    assert!(matches!(
        service.execute(&other, "npc equip boots minecraft:iron_boots", 0),
        Err(NpcError::NoSelection)
    ));
    let limited = CommandSender::new(3, "Carol")
        .with_permissions(perms(&["npc.list"]))
        .at(loc("world", 0.0, 64.0, 0.0));
    assert!(matches!(
        service.execute(&limited, "npc equipment", 0),
        Err(NpcError::PermissionDenied(_))
    ));
}
