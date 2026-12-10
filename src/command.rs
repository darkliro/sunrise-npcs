use std::path::{Path, PathBuf};

use crate::model::{
    ClickCommand, ClickKind, CommandTrait, EntityType, EquipSlot, LookClose, MAX_COOLDOWN_MS,
    NewNpc, Skin,
};
use crate::{Location, NpcError, NpcId, NpcRegistry, Permissions, PlayerId, Result, parse_number};

/// Who ran a command and from where.
#[derive(Debug, Clone)]
pub struct CommandSender {
    pub id: PlayerId,
    pub name: String,
    pub permissions: Permissions,
    pub location: Option<Location>,
}

impl CommandSender {
    pub fn new(id: PlayerId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            permissions: Permissions::new(),
            location: None,
        }
    }

    pub fn with_permissions(mut self, permissions: Permissions) -> Self {
        self.permissions = permissions;
        self
    }

    pub fn at(mut self, location: Location) -> Self {
        self.location = Some(location);
        self
    }
}

/// Parsed `/npc` subcommand.
#[derive(Debug, Clone, PartialEq)]
pub enum NpcCommand {
    Create {
        name: String,
        entity_type: String,
    },
    Select {
        target: String,
    },
    Remove {
        target: Option<String>,
    },
    Rename {
        name: String,
    },
    Skin {
        texture: String,
        signature: Option<String>,
    },
    Look {
        range: Option<f64>,
    },
    TpHere,
    MoveTo {
        x: f64,
        y: f64,
        z: f64,
        yaw: Option<f32>,
        pitch: Option<f32>,
    },
    Cmd(CommandEdit),
    Equip {
        slot: EquipSlot,
        item: Option<String>,
    },
    Equipment,
    List,
    Save,
    Reload,
    Help,
}

/// Mutations available through `/npc cmd`.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandEdit {
    Add {
        kind: ClickKind,
        command: String,
        permission: Option<String>,
    },
    Remove {
        kind: ClickKind,
        index: usize,
    },
    Clear {
        kind: ClickKind,
    },
    Cooldown {
        ms: u64,
    },
    List,
}

/// What a command printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutcome {
    pub messages: Vec<String>,
}

impl CommandOutcome {
    fn line(message: impl Into<String>) -> Self {
        Self {
            messages: vec![message.into()],
        }
    }

    fn lines(messages: impl IntoIterator<Item = String>) -> Self {
        Self {
            messages: messages.into_iter().collect(),
        }
    }
}

pub const HELP_LINES: &[&str] = &[
    "/npc create <name> [entity_type]",
    "/npc select <name|id>",
    "/npc remove [name|id]",
    "/npc rename <name>",
    "/npc skin <texture> [signature]",
    "/npc look <range|off>",
    "/npc tphere",
    "/npc moveto <x> <y> <z> [yaw] [pitch]",
    "/npc cmd add <left|right> [--perm <node>] <command>",
    "/npc cmd remove <left|right> <index>",
    "/npc cmd clear <left|right>",
    "/npc cmd cooldown <ms>",
    "/npc cmd list",
    "/npc equip <slot> <item|clear>",
    "/npc equipment",
    "/npc list",
    "/npc save",
    "/npc reload",
];

const EQUIP_SLOTS: [EquipSlot; 6] = [
    EquipSlot::MainHand,
    EquipSlot::OffHand,
    EquipSlot::Helmet,
    EquipSlot::Chestplate,
    EquipSlot::Leggings,
    EquipSlot::Boots,
];

/// Command surface bound to a registry and an optional persistence path.
#[derive(Debug, Clone)]
pub struct NpcService {
    registry: NpcRegistry,
    path: Option<PathBuf>,
    dirty: bool,
}

impl NpcService {
    pub fn new(registry: NpcRegistry, path: Option<PathBuf>) -> Self {
        Self {
            registry,
            path,
            dirty: false,
        }
    }

    pub fn registry(&self) -> &NpcRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut NpcRegistry {
        &mut self.registry
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn save(&mut self) -> Result<PathBuf> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| NpcError::Storage("no npc storage path configured".into()))?;
        self.registry.save(&path)?;
        self.dirty = false;
        Ok(path)
    }

    pub fn reload(&mut self) -> Result<usize> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| NpcError::Storage("no npc storage path configured".into()))?;
        self.registry = NpcRegistry::load(&path)?;
        self.dirty = false;
        Ok(self.registry.len())
    }

    pub fn execute(
        &mut self,
        sender: &CommandSender,
        input: &str,
        _now_ms: u64,
    ) -> Result<CommandOutcome> {
        self.execute_parsed(sender, parse_command(input)?)
    }

    fn execute_parsed(
        &mut self,
        sender: &CommandSender,
        command: NpcCommand,
    ) -> Result<CommandOutcome> {
        match command {
            NpcCommand::Help => Ok(CommandOutcome::lines(
                HELP_LINES.iter().map(|line| (*line).to_string()),
            )),
            NpcCommand::Create { name, entity_type } => {
                require(sender, "npc.create")?;
                let entity_type = EntityType::parse(&entity_type)?;
                let location = sender
                    .location
                    .clone()
                    .ok_or_else(|| NpcError::InvalidArgument("sender has no location".into()))?;
                let id = self
                    .registry
                    .create(NewNpc::new(&name, entity_type, location))?;
                self.registry.set_selection(sender.id, id)?;
                self.dirty = true;
                let npc = self.registry.get(id)?;
                Ok(CommandOutcome::line(format!(
                    "Created NPC #{id} '{}' ({})",
                    npc.name, npc.entity_type
                )))
            }
            NpcCommand::Select { target } => {
                require(sender, "npc.select")?;
                let id = self.registry.select(sender.id, &target)?;
                let npc = self.registry.get(id)?;
                Ok(CommandOutcome::line(format!(
                    "Selected NPC #{id} '{}'",
                    npc.name
                )))
            }
            NpcCommand::Remove { target } => {
                require(sender, "npc.remove")?;
                let id = match target {
                    Some(target) => self.registry.resolve(&target)?,
                    None => self.registry.require_selection(sender.id)?,
                };
                let npc = self.registry.remove(id)?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Removed NPC #{id} '{}'",
                    npc.name
                )))
            }
            NpcCommand::Rename { name } => {
                require(sender, "npc.rename")?;
                let id = self.registry.require_selection(sender.id)?;
                self.registry.rename(id, &name)?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Renamed NPC #{id} to '{}'",
                    self.registry.get(id)?.name
                )))
            }
            NpcCommand::Skin { texture, signature } => {
                require(sender, "npc.skin")?;
                let id = self.registry.require_selection(sender.id)?;
                let skin = Skin::new(&texture, signature.as_deref().unwrap_or(""))?;
                self.registry.set_skin(id, Some(skin))?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!("Updated skin for NPC #{id}")))
            }
            NpcCommand::Look { range } => {
                require(sender, "npc.look")?;
                let id = self.registry.require_selection(sender.id)?;
                match range {
                    Some(range) => {
                        self.registry
                            .set_look_close(id, Some(LookClose::new(range)?))?;
                        self.dirty = true;
                        Ok(CommandOutcome::line(format!(
                            "NPC #{id} now looks at players within {range}"
                        )))
                    }
                    None => {
                        self.registry.set_look_close(id, None)?;
                        self.dirty = true;
                        Ok(CommandOutcome::line(format!(
                            "NPC #{id} no longer tracks nearby players"
                        )))
                    }
                }
            }
            NpcCommand::TpHere => {
                require(sender, "npc.tphere")?;
                let id = self.registry.require_selection(sender.id)?;
                let location = sender
                    .location
                    .clone()
                    .ok_or_else(|| NpcError::InvalidArgument("sender has no location".into()))?;
                self.registry.teleport(id, location)?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Moved NPC #{id} to your location"
                )))
            }
            NpcCommand::MoveTo {
                x,
                y,
                z,
                yaw,
                pitch,
            } => {
                require(sender, "npc.moveto")?;
                let id = self.registry.require_selection(sender.id)?;
                let current = self.registry.location(id)?.clone();
                let location = Location {
                    world: current.world,
                    x,
                    y,
                    z,
                    yaw: yaw.unwrap_or(current.yaw),
                    pitch: pitch.unwrap_or(current.pitch),
                };
                self.registry.teleport(id, location)?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Moved NPC #{id} to {x} {y} {z}"
                )))
            }
            NpcCommand::Cmd(edit) => {
                require(sender, "npc.cmd")?;
                self.execute_edit(sender, edit)
            }
            NpcCommand::Equip { slot, item } => {
                require(sender, "npc.equip")?;
                let id = self.registry.require_selection(sender.id)?;
                self.registry.set_equipment(id, slot, item.as_deref())?;
                self.dirty = true;
                let summary = match item {
                    Some(item) => format!("{slot} -> {item}"),
                    None => format!("cleared {slot}"),
                };
                Ok(CommandOutcome::line(format!(
                    "Updated equipment for NPC #{id}: {summary}"
                )))
            }
            NpcCommand::Equipment => {
                require(sender, "npc.equip")?;
                let id = self.registry.require_selection(sender.id)?;
                let equipment = &self.registry.get(id)?.equipment;
                let lines = EQUIP_SLOTS
                    .iter()
                    .map(|slot| format!("{slot}: {}", equipment.get(*slot).unwrap_or("empty")))
                    .collect::<Vec<_>>();
                Ok(CommandOutcome::lines(lines))
            }
            NpcCommand::List => {
                require(sender, "npc.list")?;
                let selected = self.registry.selection(sender.id);
                if self.registry.is_empty() {
                    return Ok(CommandOutcome::line("No NPCs defined"));
                }
                let lines = self
                    .registry
                    .iter()
                    .map(|npc| {
                        let marker = if selected == Some(npc.id) { "*" } else { " " };
                        format!(
                            "{marker} #{} {} ({}) @{} {:.1} {:.1} {:.1}",
                            npc.id,
                            npc.name,
                            npc.entity_type,
                            npc.location.world,
                            npc.location.x,
                            npc.location.y,
                            npc.location.z
                        )
                    })
                    .collect::<Vec<_>>();
                Ok(CommandOutcome::lines(lines))
            }
            NpcCommand::Save => {
                require(sender, "npc.save")?;
                let path = self.save()?;
                Ok(CommandOutcome::line(format!(
                    "Saved {} NPCs to {}",
                    self.registry.len(),
                    path.display()
                )))
            }
            NpcCommand::Reload => {
                require(sender, "npc.reload")?;
                let count = self.reload()?;
                Ok(CommandOutcome::line(format!("Reloaded {count} NPCs")))
            }
        }
    }

    fn execute_edit(
        &mut self,
        sender: &CommandSender,
        edit: CommandEdit,
    ) -> Result<CommandOutcome> {
        let id = self.registry.require_selection(sender.id)?;
        match edit {
            CommandEdit::Add {
                kind,
                command,
                permission,
            } => {
                let mut trait_ = self
                    .registry
                    .get(id)?
                    .traits
                    .command
                    .clone()
                    .unwrap_or_default();
                let entry = ClickCommand::new(&command, permission.as_deref())?;
                let count = trait_.push(kind, entry)?;
                self.registry.set_commands(id, Some(trait_))?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Added {kind}-click command #{count} to NPC #{id}"
                )))
            }
            CommandEdit::Remove { kind, index } => {
                let mut trait_ = self.command_trait(id)?;
                let removed = trait_.remove(kind, index)?;
                self.registry.set_commands(id, Some(trait_))?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Removed {kind}-click command '{removed}' from NPC #{id}",
                    removed = removed.command
                )))
            }
            CommandEdit::Clear { kind } => {
                let mut trait_ = self.command_trait(id)?;
                trait_.clear(kind);
                self.registry.set_commands(id, Some(trait_))?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Cleared {kind}-click commands on NPC #{id}"
                )))
            }
            CommandEdit::Cooldown { ms } => {
                if ms > MAX_COOLDOWN_MS {
                    return Err(NpcError::InvalidArgument(format!(
                        "cooldown exceeds {MAX_COOLDOWN_MS}ms"
                    )));
                }
                let mut trait_ = self
                    .registry
                    .get(id)?
                    .traits
                    .command
                    .clone()
                    .unwrap_or_default();
                trait_.cooldown_ms = ms;
                self.registry.set_commands(id, Some(trait_))?;
                self.dirty = true;
                Ok(CommandOutcome::line(format!(
                    "Set NPC #{id} click cooldown to {ms}ms"
                )))
            }
            CommandEdit::List => {
                let Some(trait_) = self.registry.get(id)?.traits.command.clone() else {
                    return Ok(CommandOutcome::line(format!(
                        "NPC #{id} has no click commands"
                    )));
                };
                let mut lines = vec![format!(
                    "NPC #{id} click commands (cooldown {}ms)",
                    trait_.cooldown_ms
                )];
                for kind in [ClickKind::Left, ClickKind::Right] {
                    for (index, entry) in trait_.commands(kind).iter().enumerate() {
                        let permission = entry.permission.as_deref().unwrap_or("-");
                        lines.push(format!(
                            "{} #{} [{}] {}",
                            kind,
                            index + 1,
                            permission,
                            entry.command
                        ));
                    }
                }
                Ok(CommandOutcome::lines(lines))
            }
        }
    }

    fn command_trait(&self, id: NpcId) -> Result<CommandTrait> {
        self.registry
            .get(id)?
            .traits
            .command
            .clone()
            .ok_or_else(|| NpcError::InvalidArgument(format!("NPC #{id} has no click commands")))
    }

    pub fn handle_click(
        &mut self,
        sender: &CommandSender,
        npc: NpcId,
        kind: ClickKind,
        now_ms: u64,
    ) -> Result<Vec<String>> {
        Ok(self
            .registry
            .handle_click(
                npc,
                sender.id,
                kind,
                &sender.name,
                &sender.permissions,
                now_ms,
            )?
            .commands)
    }
}

fn require(sender: &CommandSender, node: &str) -> Result<()> {
    if sender.permissions.allows(node) || sender.permissions.allows("npc.admin") {
        Ok(())
    } else {
        Err(NpcError::PermissionDenied(node.to_string()))
    }
}

fn usage() -> NpcError {
    NpcError::InvalidArgument("usage: /npc <subcommand> [args]".into())
}

fn invalid(message: impl Into<String>) -> NpcError {
    NpcError::InvalidArgument(message.into())
}

pub fn parse_command(input: &str) -> Result<NpcCommand> {
    let trimmed = input.trim();
    let body = trimmed.strip_prefix('/').unwrap_or(trimmed);
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let Some(root) = tokens.first() else {
        return Err(usage());
    };
    if !root.eq_ignore_ascii_case("npc") {
        return Err(invalid(format!("expected /npc, got {root}")));
    }
    let Some(sub) = tokens.get(1) else {
        return Ok(NpcCommand::Help);
    };
    let args = tokens.get(2..).unwrap_or(&[]);
    match sub.to_ascii_lowercase().as_str() {
        "create" => {
            let name = args
                .first()
                .ok_or_else(|| invalid("usage: /npc create <name> [entity_type]"))?;
            if args.len() > 2 {
                return Err(invalid("usage: /npc create <name> [entity_type]"));
            }
            Ok(NpcCommand::Create {
                name: (*name).to_string(),
                entity_type: args.get(1).copied().unwrap_or("player").to_string(),
            })
        }
        "select" => Ok(NpcCommand::Select {
            target: exactly_one(args, "select")?.to_string(),
        }),
        "remove" => {
            if args.len() > 1 {
                return Err(invalid("usage: /npc remove [name|id]"));
            }
            Ok(NpcCommand::Remove {
                target: args.first().map(|target| (*target).to_string()),
            })
        }
        "rename" => {
            if args.is_empty() {
                return Err(invalid("usage: /npc rename <name>"));
            }
            Ok(NpcCommand::Rename {
                name: args.join(" "),
            })
        }
        "skin" => {
            let texture = args
                .first()
                .ok_or_else(|| invalid("usage: /npc skin <texture> [signature]"))?;
            if args.len() > 2 {
                return Err(invalid("usage: /npc skin <texture> [signature]"));
            }
            Ok(NpcCommand::Skin {
                texture: (*texture).to_string(),
                signature: args.get(1).map(|signature| (*signature).to_string()),
            })
        }
        "look" => {
            let raw = exactly_one(args, "look")?;
            if raw.eq_ignore_ascii_case("off") || raw == "0" {
                Ok(NpcCommand::Look { range: None })
            } else {
                Ok(NpcCommand::Look {
                    range: Some(parse_f64(raw, "look range")?),
                })
            }
        }
        "tphere" => {
            if !args.is_empty() {
                return Err(invalid("usage: /npc tphere"));
            }
            Ok(NpcCommand::TpHere)
        }
        "moveto" => {
            if !(3..=5).contains(&args.len()) {
                return Err(invalid("usage: /npc moveto <x> <y> <z> [yaw] [pitch]"));
            }
            let x = parse_f64(args.first().copied().unwrap_or("x"), "x")?;
            let y = parse_f64(args.get(1).copied().unwrap_or("y"), "y")?;
            let z = parse_f64(args.get(2).copied().unwrap_or("z"), "z")?;
            let yaw = args.get(3).map(|raw| parse_f32(raw, "yaw")).transpose()?;
            let pitch = args.get(4).map(|raw| parse_f32(raw, "pitch")).transpose()?;
            Ok(NpcCommand::MoveTo {
                x,
                y,
                z,
                yaw,
                pitch,
            })
        }
        "cmd" => Ok(NpcCommand::Cmd(parse_edit(args)?)),
        "equip" => parse_equip(args),
        "equipment" => {
            if args.is_empty() {
                Ok(NpcCommand::Equipment)
            } else {
                parse_equip(args)
            }
        }
        "list" => {
            no_args(args, "list")?;
            Ok(NpcCommand::List)
        }
        "save" => {
            no_args(args, "save")?;
            Ok(NpcCommand::Save)
        }
        "reload" => {
            no_args(args, "reload")?;
            Ok(NpcCommand::Reload)
        }
        "help" => {
            no_args(args, "help")?;
            Ok(NpcCommand::Help)
        }
        other => Err(invalid(format!("unknown /npc subcommand: {other}"))),
    }
}

fn parse_equip(args: &[&str]) -> Result<NpcCommand> {
    let slot = EquipSlot::parse(
        args.first()
            .ok_or_else(|| invalid("usage: /npc equip <slot> <item|clear>"))?,
    )?;
    let rest = args.get(1..).unwrap_or(&[]);
    if rest.is_empty() {
        return Err(invalid("usage: /npc equip <slot> <item|clear>"));
    }
    let raw = rest.join(" ");
    Ok(NpcCommand::Equip {
        slot,
        item: parse_equipment_item(&raw),
    })
}

fn parse_equipment_item(raw: &str) -> Option<String> {
    if matches!(
        raw.to_ascii_lowercase().as_str(),
        "clear" | "none" | "off" | "empty"
    ) {
        None
    } else {
        Some(raw.to_string())
    }
}

fn parse_edit(args: &[&str]) -> Result<CommandEdit> {
    let action = args
        .first()
        .ok_or_else(|| invalid("usage: /npc cmd <add|remove|clear|cooldown|list>"))?;
    match action.to_ascii_lowercase().as_str() {
        "add" => {
            let kind = ClickKind::parse(args.get(1).ok_or_else(|| {
                invalid("usage: /npc cmd add <left|right> [--perm <node>] <command>")
            })?)?;
            let mut rest: Vec<&str> = args.get(2..).unwrap_or(&[]).to_vec();
            let mut permission = None;
            if let Some(position) = rest
                .iter()
                .position(|token| *token == "--perm" || *token == "--permission")
            {
                let node = rest
                    .get(position + 1)
                    .ok_or_else(|| invalid("--perm requires a permission node"))?;
                permission = Some((*node).to_string());
                rest.remove(position + 1);
                rest.remove(position);
            }
            if rest.is_empty() {
                return Err(invalid(
                    "usage: /npc cmd add <left|right> [--perm <node>] <command>",
                ));
            }
            Ok(CommandEdit::Add {
                kind,
                command: rest.join(" "),
                permission,
            })
        }
        "remove" => {
            let kind = ClickKind::parse(
                args.get(1)
                    .ok_or_else(|| invalid("usage: /npc cmd remove <left|right> <index>"))?,
            )?;
            let index = parse_usize(
                args.get(2)
                    .ok_or_else(|| invalid("usage: /npc cmd remove <left|right> <index>"))?,
                "index",
            )?;
            Ok(CommandEdit::Remove { kind, index })
        }
        "clear" => Ok(CommandEdit::Clear {
            kind: ClickKind::parse(
                args.get(1)
                    .ok_or_else(|| invalid("usage: /npc cmd clear <left|right>"))?,
            )?,
        }),
        "cooldown" => Ok(CommandEdit::Cooldown {
            ms: parse_u64(
                args.get(1)
                    .ok_or_else(|| invalid("usage: /npc cmd cooldown <ms>"))?,
                "cooldown",
            )?,
        }),
        "list" => {
            no_args(&args[1..], "cmd list")?;
            Ok(CommandEdit::List)
        }
        other => Err(invalid(format!("unknown /npc cmd action: {other}"))),
    }
}

fn exactly_one<'a>(args: &'a [&'a str], subcommand: &str) -> Result<&'a str> {
    if args.len() != 1 {
        return Err(invalid(format!("usage: /npc {subcommand} <argument>")));
    }
    args.first()
        .copied()
        .ok_or_else(|| invalid(format!("usage: /npc {subcommand} <argument>")))
}

fn no_args(args: &[&str], subcommand: &str) -> Result<()> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(invalid(format!("usage: /npc {subcommand}")))
    }
}

fn parse_f64(raw: &str, field: &str) -> Result<f64> {
    let value = parse_number::<f64>(raw, field)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid(format!("{field} must be finite")))
    }
}

fn parse_f32(raw: &str, field: &str) -> Result<f32> {
    let value = parse_number::<f32>(raw, field)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid(format!("{field} must be finite")))
    }
}

fn parse_u64(raw: &str, field: &str) -> Result<u64> {
    parse_number::<u64>(raw, field)
}

fn parse_usize(raw: &str, field: &str) -> Result<usize> {
    parse_number::<usize>(raw, field)
}
