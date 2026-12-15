//! `sunrise-plugin-sdk` v8.0.0 host binding for the NPC engine.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use sunrise_plugin_sdk::actor::MessageSink;
use sunrise_plugin_sdk::brigadier::ArgumentType;
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::custom_entity::{
    CustomEntityHandle, CustomEntityHost, CustomEntityOwner,
};
use sunrise_plugin_sdk::error::{SdkError, SdkResult};
use sunrise_plugin_sdk::nbt::{NbtCompound, NbtValue};
use sunrise_plugin_sdk::event::EventPriority;
use sunrise_plugin_sdk::events::player::PlayerQuitEvent;
use sunrise_plugin_sdk::folia::FoliaTaskId;
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::plugin::{ApiVersion, CommandResult, PluginMeta};
use sunrise_plugin_sdk::server::ServerContext;
use sunrise_plugin_sdk::spatial::Location as SdkLocation;

use crate::command::{CommandOutcome, CommandSender, NpcService};
use crate::registry::NpcRegistry;
use crate::view::{ViewEngine, Viewer};
use crate::{Location, NpcError, NpcId, Permissions};

pub const PLUGIN_NAME: &str = "sunrise-npcs";
const ADMIN_NODE: &str = "sunrise.npcs.admin";
const TICK_DELAY_TICKS: u64 = 1;
const TICK_PERIOD_TICKS: u64 = 20;
const VIEW_DISTANCE: f64 = 48.0;

/// Engine nodes enforced by the `/npc` surface, bridged onto the host permission tree.
const COMMAND_NODES: &[&str] = &[
    "npc.create",
    "npc.select",
    "npc.remove",
    "npc.rename",
    "npc.skin",
    "npc.look",
    "npc.tphere",
    "npc.moveto",
    "npc.cmd",
    "npc.equip",
    "npc.list",
    "npc.save",
    "npc.reload",
];

#[derive(Debug, Clone)]
struct SpawnedEntity {
    handle: CustomEntityHandle,
    location: Location,
    name: String,
    entity_type: crate::EntityType,
}

#[derive(Debug, Default)]
struct EntityState {
    owner: Option<CustomEntityOwner>,
    handles: BTreeMap<NpcId, SpawnedEntity>,
    pending_despawns: Vec<CustomEntityHandle>,
}

/// Shared NPC engine handle exposed to other plugins through the service registry.
#[derive(Clone, Debug)]
pub struct NpcsService {
    inner: Arc<Mutex<NpcService>>,
    views: Arc<Mutex<ViewEngine>>,
    entities: Arc<Mutex<EntityState>>,
}

impl Default for NpcsService {
    fn default() -> Self {
        Self::new()
    }
}

impl NpcsService {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(NpcService::new(NpcRegistry::new(), None))),
            views: Arc::new(Mutex::new(ViewEngine::new())),
            entities: Arc::new(Mutex::new(EntityState::default())),
        }
    }

    fn lock(&self) -> MutexGuard<'_, NpcService> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn view_lock(&self) -> MutexGuard<'_, ViewEngine> {
        self.views
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn entity_lock(&self) -> MutexGuard<'_, EntityState> {
        self.entities
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_custom_entity_owner(&self, owner: CustomEntityOwner) {
        self.entity_lock().owner = Some(owner);
    }

    pub fn spawned_entity_count(&self) -> usize {
        self.entity_lock().handles.len()
    }

    /// Spawns missing NPC entities and despawns removed ones through the host capability.
    pub fn sync_custom_entities(&self, host: &mut dyn CustomEntityHost) {
        let service = self.lock();
        let mut state = self.entity_lock();
        let Some(owner) = state.owner.clone() else {
            return;
        };
        for handle in std::mem::take(&mut state.pending_despawns) {
            let _ = host.remove_nbt_entity(&owner, handle);
        }
        let ids: BTreeSet<NpcId> = service.registry().ids().into_iter().collect();
        let stale: Vec<NpcId> = state
            .handles
            .keys()
            .filter(|id| !ids.contains(id))
            .copied()
            .collect();
        for id in stale {
            let Some(spawned) = state.handles.remove(&id) else {
                continue;
            };
            let _ = host.remove_nbt_entity(&owner, spawned.handle);
        }
        for id in ids {
            let Ok(npc) = service.registry().get(id) else {
                continue;
            };
            let Ok(location) = SdkLocation::try_from(&npc.location) else {
                continue;
            };
            if let Some(spawned) = state.handles.get(&id) {
                if spawned.location == npc.location
                    && spawned.name == npc.name
                    && spawned.entity_type == npc.entity_type
                {
                    continue;
                }
                let old = state.handles.remove(&id).expect("handle present");
                let _ = host.remove_nbt_entity(&owner, old.handle);
            }
            let world = location.world.clone();
            if let Ok(handle) = host.spawn_nbt_entity(&owner, &world, &location, &npc_nbt(npc)) {
                state.handles.insert(
                    id,
                    SpawnedEntity {
                        handle,
                        location: npc.location.clone(),
                        name: npc.name.clone(),
                        entity_type: npc.entity_type.clone(),
                    },
                );
            }
        }
    }

    /// Removes every entity this plugin spawned from the host.
    pub fn cleanup_custom_entities(&self, host: &mut dyn CustomEntityHost) {
        let mut state = self.entity_lock();
        let Some(owner) = state.owner.clone() else {
            return;
        };
        for handle in std::mem::take(&mut state.pending_despawns) {
            let _ = host.remove_nbt_entity(&owner, handle);
        }
        let handles: Vec<CustomEntityHandle> = std::mem::take(&mut state.handles)
            .into_values()
            .map(|spawned| spawned.handle)
            .collect();
        for handle in handles {
            let _ = host.remove_nbt_entity(&owner, handle);
        }
    }

    pub fn len(&self) -> usize {
        self.lock().registry().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn set_path(&self, path: PathBuf) {
        self.lock().set_path(Some(path));
    }

    /// Loads the registry from the configured path, replacing in-memory NPCs.
    pub fn load(&self) -> crate::Result<usize> {
        self.lock().reload()
    }

    /// Writes the current registry to the configured path.
    pub fn save(&self) -> crate::Result<()> {
        self.lock().save().map(|_| ())
    }

    pub fn viewer_count(&self) -> usize {
        self.view_lock().viewer_count()
    }

    pub fn visible_count(&self, player: crate::PlayerId) -> usize {
        self.view_lock().visible_count(player)
    }

    pub fn clear_selection(&self, player: crate::PlayerId) {
        self.lock().registry_mut().clear_selection(player);
    }

    /// Drops every in-memory NPC while keeping the configured storage path.
    pub fn reset(&self) {
        let mut service = self.lock();
        let path = service.path().map(Path::to_path_buf);
        *service = NpcService::new(NpcRegistry::new(), path);
        drop(service);
        *self.view_lock() = ViewEngine::new();
        let mut state = self.entity_lock();
        let handles = std::mem::take(&mut state.handles);
        state
            .pending_despawns
            .extend(handles.into_values().map(|spawned| spawned.handle));
    }

    /// Syncs online players into the view engine and recomputes per-viewer NPC visibility.
    pub fn tick(&self, server: &mut dyn ServerContext) {
        let mut present = BTreeSet::new();
        let mut viewers = Vec::new();
        for player in server.online_players() {
            let id = player.id;
            let mut location = None;
            server.with_player(id, &mut |view| {
                location = Some(view.location());
            });
            let Some(location) = location else {
                continue;
            };
            present.insert(id.as_u128());
            match Viewer::new(id.as_u128(), Location::from(&location), VIEW_DISTANCE) {
                Ok(viewer) => viewers.push(viewer),
                Err(_) => continue,
            }
        }

        let mut views = self.view_lock();
        for viewer in viewers {
            views.set_viewer(viewer);
        }
        for stale in views.viewer_ids() {
            if !present.contains(&stale) {
                views.remove_viewer(stale);
            }
        }
        {
            let service = self.lock();
            let _updates = views.tick(service.registry());
        }
        drop(views);
        if let Some(host) = server.custom_entity_host() {
            self.sync_custom_entities(host);
        }
    }

    fn execute(
        &self,
        sender: &CommandSender,
        input: &str,
        now_ms: u64,
    ) -> crate::Result<CommandOutcome> {
        self.lock().execute(sender, input, now_ms)
    }
}

/// First-party NPC engine descriptor; owns its registry and registers the `/npc` command.
pub struct NpcsPlugin {
    meta: PluginMeta,
    service: NpcsService,
    tick_task: Option<FoliaTaskId>,
}

impl Default for NpcsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl NpcsPlugin {
    pub fn new() -> Self {
        Self {
            meta: PluginMeta::new(PLUGIN_NAME, env!("CARGO_PKG_VERSION"))
                .with_api_version(ApiVersion::new(8, 0)),
            service: NpcsService::new(),
            tick_task: None,
        }
    }

    pub fn service(&self) -> NpcsService {
        self.service.clone()
    }
}

impl Plugin for NpcsPlugin {
    fn meta(&self) -> &PluginMeta {
        &self.meta
    }

    fn on_enable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        let data_dir = ctx.data_dir();
        std::fs::create_dir_all(&data_dir).map_err(|error| {
            SdkError::PluginError(format!("create {}: {error}", data_dir.display()))
        })?;
        let path = data_dir.join("npcs.toml");
        let owner = ctx.custom_entity_owner();
        self.service.set_path(path.clone());
        self.service.set_custom_entity_owner(owner);
        if path.exists() {
            self.service
                .load()
                .map_err(|error| SdkError::PluginError(error.to_string()))?;
        }

        ctx.register_service(Arc::new(self.service.clone()))?;

        let quit_service = self.service.clone();
        ctx.subscribe::<PlayerQuitEvent>(EventPriority::Normal, move |event, _server| {
            quit_service.clear_selection(event.player.as_u128());
        });

        let tick_service = self.service.clone();
        let owner = ctx.folia_owner();
        let task = ctx.server().global_scheduler_mut().run_at_fixed_rate(
            &owner,
            TICK_DELAY_TICKS,
            TICK_PERIOD_TICKS,
            Box::new(move |server, _handle| tick_service.tick(server)),
        )?;
        self.tick_task = Some(task);

        let command_service = self.service.clone();
        ctx.register_command(
            CommandSpec::new("npc")
                .permission(ADMIN_NODE)
                .description("Manage server NPCs")
                .usage("/npc <create|select|remove|equip|list|save|reload|help>")
                .arg(ArgSpec::optional("arguments").with_type(ArgumentType::GreedyString)),
            Box::new(move |context, server, sink| {
                run_command(&command_service, context, server, sink)
            }),
        )
    }

    fn on_disable(&mut self, ctx: &mut PluginContext<'_>) -> SdkResult<()> {
        if let Some(task) = self.tick_task.take() {
            let owner = ctx.folia_owner();
            let _ = ctx.server().global_scheduler_mut().cancel(&owner, task);
        }
        if let Some(host) = ctx.server().custom_entity_host() {
            self.service.cleanup_custom_entities(host);
        }
        if let Err(error) = self.service.save() {
            ctx.logger()
                .warn(PLUGIN_NAME, &format!("failed to save NPCs: {error}"));
        }
        self.service.reset();
        Ok(())
    }
}

fn run_command(
    service: &NpcsService,
    context: &CommandContext<'_>,
    server: &mut dyn ServerContext,
    sink: &mut dyn MessageSink,
) -> CommandResult {
    let sender = sender_for(context, server);
    let input = if context.args.is_empty() {
        format!("/{}", context.label)
    } else {
        format!("/{} {}", context.label, context.args.join(" "))
    };
    let outcome = service.execute(&sender, &input, now_ms());
    if let Some(host) = server.custom_entity_host() {
        service.sync_custom_entities(host);
    }
    match outcome {
        Ok(outcome) => emit(outcome, sink),
        Err(error) => error_result(error),
    }
}

fn sender_for(context: &CommandContext<'_>, server: &mut dyn ServerContext) -> CommandSender {
    let actor = context.actor;
    let permissions = server.permissions();
    let mut granted = Permissions::new();
    if actor.is_console() || actor.has_permission(permissions, ADMIN_NODE) {
        granted.grant("*");
    } else {
        for node in COMMAND_NODES {
            let host_node = format!("sunrise.npcs.{}", &node[4..]);
            if actor.has_permission(permissions, &host_node) {
                granted.grant(*node);
            }
        }
    }

    let mut sender =
        CommandSender::new(actor.player_id().map_or(0, |id| id.as_u128()), actor.name())
            .with_permissions(granted);
    if let Some(location) = actor.location() {
        sender = sender.at(Location::from(location));
    }
    sender
}

fn emit(outcome: CommandOutcome, sink: &mut dyn MessageSink) -> CommandResult {
    for message in outcome.messages {
        sink.send_message(&message);
    }
    CommandResult::Ok(None)
}

fn error_result(error: NpcError) -> CommandResult {
    match error {
        NpcError::InvalidArgument(message) => CommandResult::Usage(message),
        NpcError::PermissionDenied(message) => CommandResult::Denied(message),
        other => CommandResult::Error(other.to_string()),
    }
}

fn npc_nbt(npc: &crate::Npc) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    let entity_type = npc.entity_type.to_string();
    let id = if entity_type.contains(':') {
        entity_type
    } else {
        format!("minecraft:{entity_type}")
    };
    nbt.insert("id", NbtValue::String(id));
    nbt.insert("CustomName", NbtValue::String(npc.name.clone()));
    nbt
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}


#[cfg(test)]
mod tests {
    use super::*;
    use sunrise_plugin_sdk::custom_entity::CustomEntityEngine;
    use sunrise_plugin_sdk::live_host::LiveServerHost;

    fn owner() -> CustomEntityOwner {
        let mut host = LiveServerHost::new();
        host.plugin_context(PLUGIN_NAME).custom_entity_owner()
    }

    fn admin() -> CommandSender {
        let mut permissions = Permissions::new();
        permissions.grant("*");
        CommandSender::new(1, "Admin")
            .with_permissions(permissions)
            .at(Location::new("overworld", 0.0, 64.0, 0.0))
    }

    #[test]
    fn custom_entity_host_spawns_and_despawns_npcs() {
        let owner = owner();
        let mut engine = CustomEntityEngine::new();
        let service = NpcsService::new();
        service.set_custom_entity_owner(owner.clone());
        let sender = admin();

        service
            .execute(&sender, "/npc create Alpha villager", 0)
            .expect("create npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 1);
        assert_eq!(service.spawned_entity_count(), 1);

        service
            .execute(&sender, "/npc remove Alpha", 0)
            .expect("remove npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 0);
        assert_eq!(service.spawned_entity_count(), 0);
    }

    #[test]
    fn cleanup_on_disable_removes_spawned_entities() {
        let owner = owner();
        let mut engine = CustomEntityEngine::new();
        let service = NpcsService::new();
        service.set_custom_entity_owner(owner.clone());
        let sender = admin();

        service
            .execute(&sender, "/npc create Alpha villager", 0)
            .expect("create first npc");
        service
            .execute(&sender, "/npc create Beta zombie", 0)
            .expect("create second npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 2);

        service.cleanup_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 0);
        assert_eq!(service.spawned_entity_count(), 0);
        service.reset();
    }

    #[test]
    fn missing_custom_entity_host_falls_back_gracefully() {
        let mut host = LiveServerHost::new();
        let service = NpcsService::new();
        service.set_custom_entity_owner(owner());
        let sender = admin();
        service
            .execute(&sender, "/npc create Alpha villager", 0)
            .expect("create npc");

        service.tick(&mut host);
        assert_eq!(service.spawned_entity_count(), 0);
    }

    #[test]
    fn reset_despawns_old_entities_on_next_sync() {
        let owner = owner();
        let mut engine = CustomEntityEngine::new();
        let service = NpcsService::new();
        service.set_custom_entity_owner(owner.clone());
        let sender = admin();

        service
            .execute(&sender, "/npc create Alpha villager", 0)
            .expect("create npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 1);

        service.reset();
        assert_eq!(service.spawned_entity_count(), 0);
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 0);
        assert!(service.entity_lock().pending_despawns.is_empty());
    }

    #[test]
    fn editing_npc_params_respawns_custom_entity() {
        let owner = owner();
        let mut engine = CustomEntityEngine::new();
        let service = NpcsService::new();
        service.set_custom_entity_owner(owner.clone());
        let sender = admin();

        service
            .execute(&sender, "/npc create Alpha villager", 0)
            .expect("create npc");
        service.sync_custom_entities(&mut engine);
        let id = service
            .entity_lock()
            .handles
            .keys()
            .next()
            .copied()
            .expect("spawned id");
        let first = service.entity_lock().handles.get(&id).unwrap().handle;

        let moved = Location::new("overworld", 12.0, 70.0, -4.0);
        service
            .lock()
            .registry_mut()
            .teleport(id, moved.clone())
            .expect("teleport npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 1);
        assert!(engine.entity_nbt(first).is_none());
        let second = service.entity_lock().handles.get(&id).unwrap().handle;
        assert_ne!(first, second);

        service
            .lock()
            .registry_mut()
            .rename(id, "Beta")
            .expect("rename npc");
        service.sync_custom_entities(&mut engine);
        assert_eq!(engine.custom_entity_count(&owner), 1);
        assert!(engine.entity_nbt(second).is_none());
        let third = service.entity_lock().handles.get(&id).unwrap().handle;
        assert_ne!(second, third);
        assert_eq!(
            service.entity_lock().handles.get(&id).unwrap().location,
            moved
        );
    }
}
