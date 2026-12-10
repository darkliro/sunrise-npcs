//! End-to-end lifecycle test for `sunrise-npcs` as an SDK v3.3.0 plugin.

use sunrise_npcs::sdk_plugin::{NpcsPlugin, NpcsService, PLUGIN_NAME};
use sunrise_plugin_sdk::actor::{CommandActor, VecMessageSink};
use sunrise_plugin_sdk::error::SdkResult;
use sunrise_plugin_sdk::identity::{PlayerId, PlayerRef, WorldId};
use sunrise_plugin_sdk::live_host::LiveServerHost;
use sunrise_plugin_sdk::manager::{PluginManager, PluginState};
use sunrise_plugin_sdk::player::MockPlayer;
use sunrise_plugin_sdk::plugin::CommandResult;
use sunrise_plugin_sdk::spatial::Location;

fn dispatch(
    host: &mut LiveServerHost,
    actor: &CommandActor,
    line: &str,
) -> (SdkResult<CommandResult>, Vec<String>) {
    let dispatcher = std::mem::take(host.commands_mut());
    let mut sink = VecMessageSink::new();
    let result = dispatcher.dispatch(actor, host, line, &mut sink);
    *host.commands_mut() = dispatcher;
    (result, sink.messages().to_vec())
}

#[test]
fn npcs_plugin_boots_serves_commands_and_tears_down() -> SdkResult<()> {
    let world = WorldId::new("overworld")?;
    let player = PlayerId::new(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
    let spawn = Location::at(world, 0.0, 64.0, 0.0);
    let dir = tempfile::tempdir()
        .map_err(|error| sunrise_plugin_sdk::error::SdkError::PluginError(error.to_string()))?;

    let plugin = NpcsPlugin::new();
    let service = plugin.service();

    let mut host = LiveServerHost::new();
    host.server_mut().set_data_dir(dir.path());
    host.server_mut()
        .add_player(MockPlayer::new(player, "Steve", spawn.clone()));

    let mut manager = PluginManager::new();
    manager.register(Box::new(plugin))?;
    assert_eq!(manager.enable_all(&mut host)?, vec![PLUGIN_NAME]);
    assert_eq!(manager.state(PLUGIN_NAME), Some(&PluginState::Enabled));
    assert_eq!(host.commands().command_count(), 1);
    assert_eq!(host.event_bus().listener_count(), 1);

    let registered = host.services().require::<NpcsService>()?;
    assert_eq!(registered.len(), 0);

    let actor = CommandActor::player(PlayerRef::new(player, "Steve"), Some(spawn));

    let (result, messages) = dispatch(&mut host, &actor, "/npc create SteveNPC villager");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert_eq!(
        messages,
        vec!["Created NPC #0 'SteveNPC' (villager)".to_owned()]
    );
    assert_eq!(service.len(), 1);
    assert_eq!(registered.len(), 1);

    let (result, messages) = dispatch(
        &mut host,
        &actor,
        "/npc equip main_hand minecraft:diamond_sword",
    );
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert_eq!(
        messages,
        vec!["Updated equipment for NPC #0: main_hand -> minecraft:diamond_sword".to_owned()]
    );

    host.tick_folia();
    assert_eq!(service.viewer_count(), 1);
    assert_eq!(service.visible_count(player.as_u128()), 1);

    let (result, messages) = dispatch(&mut host, &actor, "/npc list");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains("SteveNPC"), "{messages:?}");

    manager.disable_all(&mut host)?;
    assert_eq!(manager.state(PLUGIN_NAME), Some(&PluginState::Disabled));
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert!(!host.services().contains::<NpcsService>());
    assert!(host.folia().folia_handle().is_empty());
    assert_eq!(service.len(), 0);
    assert_eq!(service.viewer_count(), 0);

    let saved = dir.path().join(PLUGIN_NAME).join("npcs.toml");
    assert!(saved.exists(), "npcs should be persisted on disable");

    assert_eq!(manager.enable_all(&mut host)?, vec![PLUGIN_NAME]);
    assert_eq!(service.len(), 1, "NPCs should survive disable -> enable");
    let (result, messages) = dispatch(&mut host, &actor, "/npc list");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert!(messages[0].contains("SteveNPC"), "{messages:?}");

    let (result, _) = dispatch(&mut host, &actor, "/npc select SteveNPC");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    let (result, messages) = dispatch(&mut host, &actor, "/npc equipment");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert!(
        messages
            .iter()
            .any(|line| line == "main_hand: minecraft:diamond_sword"),
        "{messages:?}"
    );

    host.tick_folia();
    assert_eq!(service.viewer_count(), 1);

    let (result, messages) = dispatch(&mut host, &actor, "/npc remove SteveNPC");
    assert!(matches!(result, Ok(CommandResult::Ok(_))));
    assert_eq!(messages, vec!["Removed NPC #0 'SteveNPC'".to_owned()]);
    assert_eq!(service.len(), 0);

    manager.disable_all(&mut host)?;
    assert_eq!(host.commands().command_count(), 0);
    assert_eq!(host.event_bus().listener_count(), 0);
    assert!(!host.services().contains::<NpcsService>());
    assert!(host.folia().folia_handle().is_empty());
    assert_eq!(service.len(), 0);
    assert_eq!(service.viewer_count(), 0);
    Ok(())
}
