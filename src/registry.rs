use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{
    ClickKind, CommandTrait, EntityPose, EquipSlot, LookClose, NpcSnapshot, Skin, Waypoints,
    validate_permission_node,
};
use crate::{
    Location, NewNpc, Npc, NpcError, NpcId, Permissions, PlayerId, Result, name_key, validate_name,
    validate_world,
};

const DOCUMENT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct RegistryDocument {
    version: u32,
    next_id: NpcId,
    #[serde(default)]
    npcs: Vec<Npc>,
}

#[derive(Debug, Clone)]
struct PatrolProgress {
    target: usize,
    wait_until_ms: u64,
}

/// Result of dispatching an NPC click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickResult {
    pub commands: Vec<String>,
    pub cooldown_ms: u64,
}

/// In-memory NPC store with name/UUID indexes, per-player selection and runtime state.
#[derive(Debug, Clone, Default)]
pub struct NpcRegistry {
    next_id: NpcId,
    npcs: BTreeMap<NpcId, Npc>,
    name_index: HashMap<String, NpcId>,
    uuid_index: HashMap<Uuid, NpcId>,
    selected: HashMap<PlayerId, NpcId>,
    patrol: HashMap<NpcId, PatrolProgress>,
    last_tick_ms: Option<u64>,
    click_cooldowns: HashMap<(NpcId, PlayerId, ClickKind), u64>,
}

impl NpcRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.npcs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.npcs.is_empty()
    }

    pub fn create(&mut self, new: NewNpc) -> Result<NpcId> {
        new.validate()?;
        let name = validate_name(&new.name)?;
        self.ensure_name_free(&name, None)?;
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| NpcError::Storage("npc id space exhausted".into()))?;
        let uuid = Uuid::new_v4();
        let npc = Npc {
            id,
            uuid,
            name: name.clone(),
            entity_type: new.entity_type,
            location: new.location,
            skin: None,
            equipment: Default::default(),
            hologram: vec![name.clone()],
            riding: None,
            age: None,
            poses: BTreeSet::new(),
            owners: Vec::new(),
            traits: Default::default(),
        };
        npc.validate()?;
        self.name_index.insert(name_key(&name), id);
        self.uuid_index.insert(uuid, id);
        self.npcs.insert(id, npc);
        Ok(id)
    }

    pub fn get(&self, id: NpcId) -> Result<&Npc> {
        self.npcs
            .get(&id)
            .ok_or_else(|| NpcError::NotFound(id.to_string()))
    }

    pub fn get_mut(&mut self, id: NpcId) -> Result<&mut Npc> {
        self.npcs
            .get_mut(&id)
            .ok_or_else(|| NpcError::NotFound(id.to_string()))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Npc> {
        self.npcs.values()
    }

    pub fn ids(&self) -> Vec<NpcId> {
        self.npcs.keys().copied().collect()
    }

    pub fn resolve(&self, target: &str) -> Result<NpcId> {
        let target = target.trim();
        if target.is_empty() {
            return Err(NpcError::InvalidArgument(
                "npc target must not be empty".into(),
            ));
        }
        if let Ok(id) = target.parse::<NpcId>()
            && self.npcs.contains_key(&id)
        {
            return Ok(id);
        }
        self.name_index
            .get(&name_key(target))
            .copied()
            .ok_or_else(|| NpcError::NotFound(target.to_string()))
    }

    pub fn rename(&mut self, id: NpcId, name: &str) -> Result<()> {
        let name = validate_name(name)?;
        self.ensure_name_free(&name, Some(id))?;
        let old = self.get(id)?.name.clone();
        self.name_index.remove(&name_key(&old));
        self.name_index.insert(name_key(&name), id);
        let npc = self.get_mut(id)?;
        if npc.hologram.len() == 1 && npc.hologram.first() == Some(&old) {
            npc.hologram = vec![name.clone()];
        }
        npc.name = name;
        Ok(())
    }

    fn ensure_name_free(&self, name: &str, except: Option<NpcId>) -> Result<()> {
        if let Some(existing) = self.name_index.get(&name_key(name))
            && Some(*existing) != except
        {
            return Err(NpcError::NameTaken(name.to_string()));
        }
        Ok(())
    }

    pub fn remove(&mut self, id: NpcId) -> Result<Npc> {
        let npc = self
            .npcs
            .remove(&id)
            .ok_or_else(|| NpcError::NotFound(id.to_string()))?;
        for rider in self.npcs.values_mut() {
            if rider.riding == Some(id) {
                rider.riding = None;
            }
        }
        self.name_index.remove(&name_key(&npc.name));
        self.uuid_index.remove(&npc.uuid);
        self.patrol.remove(&id);
        self.click_cooldowns
            .retain(|(npc_id, _, _), _| *npc_id != id);
        self.selected.retain(|_, selected| *selected != id);
        Ok(npc)
    }

    pub fn set_skin(&mut self, id: NpcId, skin: Option<Skin>) -> Result<()> {
        if let Some(skin) = &skin {
            Skin::new(&skin.texture, &skin.signature)?;
        }
        self.get_mut(id)?.skin = skin;
        Ok(())
    }

    pub fn set_equipment(&mut self, id: NpcId, slot: EquipSlot, item: Option<&str>) -> Result<()> {
        self.get_mut(id)?.equipment.set(slot, item)
    }

    pub fn set_hologram(&mut self, id: NpcId, lines: Vec<String>) -> Result<()> {
        let npc = self.get_mut(id)?;
        npc.hologram = lines;
        npc.validate()
    }

    /// Sets the vehicle an NPC rides, rejecting self and cyclic links.
    pub fn set_riding(&mut self, id: NpcId, vehicle: Option<NpcId>) -> Result<()> {
        if let Some(vehicle) = vehicle {
            let mut cursor = Some(vehicle);
            let mut seen = BTreeSet::new();
            while let Some(current) = cursor {
                if current == id {
                    return Err(NpcError::InvalidArgument(format!(
                        "riding cycle on npc #{id}"
                    )));
                }
                if !seen.insert(current) {
                    return Err(NpcError::InvalidArgument("riding cycle".into()));
                }
                cursor = self.get(current)?.riding;
            }
        }
        self.get_mut(id)?.riding = vehicle;
        Ok(())
    }

    pub fn set_age(&mut self, id: NpcId, age: Option<i32>) -> Result<()> {
        if let Some(age) = age {
            crate::model::validate_age(age)?;
        }
        self.get_mut(id)?.age = age;
        Ok(())
    }

    pub fn set_poses<I>(&mut self, id: NpcId, poses: I) -> Result<()>
    where
        I: IntoIterator<Item = EntityPose>,
    {
        let mut set = BTreeSet::new();
        for pose in poses {
            pose.validate()?;
            set.insert(pose);
        }
        self.get_mut(id)?.poses = set;
        Ok(())
    }

    pub fn set_owners<I>(&mut self, id: NpcId, owners: I) -> Result<()>
    where
        I: IntoIterator<Item = Uuid>,
    {
        let mut list: Vec<Uuid> = Vec::new();
        for owner in owners {
            if !list.contains(&owner) {
                list.push(owner);
            }
        }
        crate::model::validate_owners(&list)?;
        self.get_mut(id)?.owners = list;
        Ok(())
    }

    fn validate_riding_links(&self) -> Result<()> {
        for npc in self.npcs.values() {
            let mut cursor = npc.riding;
            let mut seen = BTreeSet::new();
            while let Some(current) = cursor {
                if current == npc.id || !seen.insert(current) {
                    return Err(NpcError::InvalidArgument(format!(
                        "riding cycle on npc #{}",
                        npc.id
                    )));
                }
                let target = self
                    .npcs
                    .get(&current)
                    .ok_or_else(|| NpcError::NotFound(current.to_string()))?;
                cursor = target.riding;
            }
        }
        Ok(())
    }

    pub fn set_look_close(&mut self, id: NpcId, look_close: Option<LookClose>) -> Result<()> {
        if let Some(look_close) = look_close {
            LookClose::new(look_close.range)?;
        }
        self.get_mut(id)?.traits.look_close = look_close;
        Ok(())
    }

    pub fn set_commands(&mut self, id: NpcId, commands: Option<CommandTrait>) -> Result<()> {
        if let Some(commands) = &commands {
            commands.validate()?;
        }
        self.get_mut(id)?.traits.command = commands;
        Ok(())
    }

    pub fn set_waypoints(&mut self, id: NpcId, waypoints: Option<Waypoints>) -> Result<()> {
        if let Some(waypoints) = &waypoints {
            waypoints.validate()?;
        }
        self.get_mut(id)?.traits.waypoints = waypoints;
        self.patrol.remove(&id);
        Ok(())
    }

    pub fn teleport(&mut self, id: NpcId, location: Location) -> Result<()> {
        location.validate()?;
        self.get_mut(id)?.location = location;
        self.patrol.remove(&id);
        Ok(())
    }

    pub fn set_selection(&mut self, player: PlayerId, id: NpcId) -> Result<()> {
        if !self.npcs.contains_key(&id) {
            return Err(NpcError::NotFound(id.to_string()));
        }
        self.selected.insert(player, id);
        Ok(())
    }

    pub fn select(&mut self, player: PlayerId, target: &str) -> Result<NpcId> {
        let id = self.resolve(target)?;
        self.selected.insert(player, id);
        Ok(id)
    }

    pub fn selection(&self, player: PlayerId) -> Option<NpcId> {
        self.selected.get(&player).copied()
    }

    pub fn clear_selection(&mut self, player: PlayerId) {
        self.selected.remove(&player);
    }

    pub fn require_selection(&self, player: PlayerId) -> Result<NpcId> {
        self.selection(player).ok_or(NpcError::NoSelection)
    }

    /// Advance every patrol by the elapsed time and return moved NPCs.
    pub fn advance_patrols(&mut self, now_ms: u64) -> Vec<NpcId> {
        let dt = match self.last_tick_ms {
            Some(previous) if now_ms > previous => (((now_ms - previous) as f64) / 1000.0).min(5.0),
            _ => 0.0,
        };
        self.last_tick_ms = Some(now_ms);
        if dt <= 0.0 {
            return Vec::new();
        }
        let patrolling: Vec<NpcId> = self
            .npcs
            .values()
            .filter(|npc| npc.traits.waypoints.is_some())
            .map(|npc| npc.id)
            .collect();
        patrolling
            .into_iter()
            .filter(|id| self.advance_one(*id, now_ms, dt))
            .collect()
    }

    fn advance_one(&mut self, id: NpcId, now_ms: u64, dt_secs: f64) -> bool {
        let (waypoints, start) = {
            let Some(npc) = self.npcs.get(&id) else {
                return false;
            };
            let Some(waypoints) = npc.traits.waypoints.clone() else {
                return false;
            };
            (waypoints, npc.location.clone())
        };
        let count = waypoints.points.len();
        if count < 2 {
            return false;
        }
        let progress = self.patrol.entry(id).or_insert(PatrolProgress {
            target: 1 % count,
            wait_until_ms: 0,
        });
        if now_ms < progress.wait_until_ms {
            return false;
        }
        let index = progress.target % count;
        let Some(target) = waypoints.points.get(index).cloned() else {
            return false;
        };
        let dx = target.x - start.x;
        let dy = target.y - start.y;
        let dz = target.z - start.z;
        let horizontal = (dx * dx + dz * dz).sqrt();
        let step = waypoints.speed * dt_secs;
        let arrived = horizontal <= step;
        let yaw = crate::view::yaw_towards(dx, dz);
        let pitch = crate::view::pitch_towards(dy, horizontal);
        if let Some(npc) = self.npcs.get_mut(&id) {
            if arrived {
                npc.location.x = target.x;
                npc.location.y = target.y;
                npc.location.z = target.z;
            } else if horizontal > f64::EPSILON {
                let ratio = step / horizontal;
                npc.location.x += dx * ratio;
                npc.location.y += dy * ratio;
                npc.location.z += dz * ratio;
            }
            npc.location.yaw = yaw;
            npc.location.pitch = pitch;
        }
        if arrived {
            progress.target = (index + 1) % count;
            progress.wait_until_ms = now_ms.saturating_add(waypoints.pause_ms);
        }
        true
    }

    /// Run the `Commands` trait for a click and return the commands to dispatch.
    pub fn handle_click(
        &mut self,
        id: NpcId,
        viewer: PlayerId,
        kind: ClickKind,
        player_name: &str,
        permissions: &Permissions,
        now_ms: u64,
    ) -> Result<ClickResult> {
        let npc = self.get(id)?;
        let Some(trait_) = npc.traits.command.clone() else {
            return Ok(ClickResult {
                commands: Vec::new(),
                cooldown_ms: 0,
            });
        };
        let key = (id, viewer, kind);
        if let Some(until) = self.click_cooldowns.get(&key)
            && now_ms < *until
        {
            return Err(NpcError::Cooldown {
                remaining_ms: until - now_ms,
            });
        }
        let npc_name = npc.name.clone();
        let npc_uuid = npc.uuid;
        let mut commands = Vec::new();
        for entry in trait_.commands(kind) {
            if let Some(permission) = &entry.permission
                && !permissions.allows(permission)
            {
                continue;
            }
            commands.push(expand_command(
                &entry.command,
                player_name,
                &npc_name,
                id,
                npc_uuid,
            ));
        }
        let cooldown_ms = if commands.is_empty() {
            0
        } else {
            trait_.cooldown_ms
        };
        if cooldown_ms > 0 {
            self.click_cooldowns
                .insert(key, now_ms.saturating_add(cooldown_ms));
        } else {
            self.click_cooldowns.remove(&key);
        }
        Ok(ClickResult {
            commands,
            cooldown_ms,
        })
    }

    pub fn to_toml(&self) -> Result<String> {
        let document = RegistryDocument {
            version: DOCUMENT_VERSION,
            next_id: self.next_id,
            npcs: self.npcs.values().cloned().collect(),
        };
        toml::to_string_pretty(&document)
            .map_err(|error| NpcError::Storage(format!("serialize npcs: {error}")))
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        let document: RegistryDocument = toml::from_str(text)
            .map_err(|error| NpcError::Storage(format!("parse npcs: {error}")))?;
        if document.version != DOCUMENT_VERSION {
            return Err(NpcError::Storage(format!(
                "unsupported npc document version: {}",
                document.version
            )));
        }
        let mut registry = Self {
            next_id: document.next_id,
            ..Self::default()
        };
        for npc in document.npcs {
            npc.validate()?;
            let key = name_key(&npc.name);
            if registry.name_index.contains_key(&key) {
                return Err(NpcError::NameTaken(npc.name.clone()));
            }
            if registry.uuid_index.contains_key(&npc.uuid) {
                return Err(NpcError::InvalidArgument(format!(
                    "duplicate npc uuid: {}",
                    npc.uuid
                )));
            }
            if registry.npcs.contains_key(&npc.id) {
                return Err(NpcError::InvalidArgument(format!(
                    "duplicate npc id: {}",
                    npc.id
                )));
            }
            registry.name_index.insert(key, npc.id);
            registry.uuid_index.insert(npc.uuid, npc.id);
            registry.npcs.insert(npc.id, npc);
        }
        registry.validate_riding_links()?;
        if let Some(highest) = registry.npcs.keys().next_back().copied() {
            registry.next_id = registry.next_id.max(highest.saturating_add(1));
        }
        Ok(registry)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = self.to_toml()?;
        std::fs::write(path, text)
            .map_err(|error| NpcError::Storage(format!("write {}: {error}", path.display())))
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| NpcError::Storage(format!("read {}: {error}", path.display())))?;
        Self::from_toml(&text)
    }

    pub fn snapshot(&self, id: NpcId) -> Result<NpcSnapshot> {
        Ok(self.get(id)?.snapshot())
    }

    pub fn validate_permission(permission: &str) -> Result<()> {
        validate_permission_node(permission).map(|_| ())
    }

    pub fn location(&self, id: NpcId) -> Result<&Location> {
        Ok(&self.get(id)?.location)
    }

    pub fn ensure_same_world(&self, id: NpcId, world: &str) -> Result<()> {
        validate_world(world)?;
        let location = self.location(id)?;
        if location.world != world {
            return Err(NpcError::InvalidArgument(format!(
                "npc is in world {} not {world}",
                location.world
            )));
        }
        Ok(())
    }
}

fn expand_command(
    template: &str,
    player_name: &str,
    npc_name: &str,
    id: NpcId,
    uuid: Uuid,
) -> String {
    template
        .replace("%player%", player_name)
        .replace("%npc%", npc_name)
        .replace("%npc_id%", &id.to_string())
        .replace("%uuid%", &uuid.to_string())
}
