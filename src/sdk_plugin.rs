//! `sunrise-plugin-sdk` v7.0.0 host binding for the NPC engine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use sunrise_plugin_sdk::actor::MessageSink;
use sunrise_plugin_sdk::brigadier::ArgumentType;
use sunrise_plugin_sdk::command::{ArgSpec, CommandContext, CommandSpec};
use sunrise_plugin_sdk::error::{SdkError, SdkResult};
use sunrise_plugin_sdk::event::EventPriority;
use sunrise_plugin_sdk::events::player::PlayerQuitEvent;
use sunrise_plugin_sdk::folia::FoliaTaskId;
use sunrise_plugin_sdk::manager::{Plugin, PluginContext};
use sunrise_plugin_sdk::plugin::{ApiVersion, CommandResult, PluginMeta};
use sunrise_plugin_sdk::server::ServerContext;

use crate::command::{CommandOutcome, CommandSender, NpcService};
use crate::registry::NpcRegistry;
use crate::view::{ViewEngine, Viewer};
use crate::{Location, NpcError, Permissions};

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

/// Shared NPC engine handle exposed to other plugins through the service registry.
#[derive(Clone, Debug)]
pub struct NpcsService {
    inner: Arc<Mutex<NpcService>>,
    views: Arc<Mutex<ViewEngine>>,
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
        let service = self.lock();
        let _updates = views.tick(service.registry());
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
        self.service.set_path(path.clone());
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
    match service.execute(&sender, &input, now_ms()) {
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
