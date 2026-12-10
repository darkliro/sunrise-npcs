use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use uuid::Uuid;

use crate::{Location, NpcError, NpcId, Result, validate_name, validate_text, validate_world};

pub const MAX_HOLOGRAM_LINES: usize = 16;
pub const MAX_CLICK_COMMANDS: usize = 32;
pub const MAX_COOLDOWN_MS: u64 = 3_600_000;
pub const MAX_WAYPOINTS: usize = 64;
pub const MAX_PAUSE_MS: u64 = 3_600_000;
pub const MAX_AGE: i32 = 24_000;
pub const MIN_AGE: i32 = -24_000;

/// Entity type used to spawn the NPC body.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityType {
    Player,
    Villager,
    Zombie,
    Skeleton,
    IronGolem,
    Horse,
    ArmorStand,
    Enderman,
    Blaze,
    SnowGolem,
    Wolf,
    Cat,
    Cow,
    Pig,
    Sheep,
    Chicken,
    Other(String),
}

impl EntityType {
    pub fn parse(raw: &str) -> Result<Self> {
        let value = raw.trim().to_ascii_lowercase();
        if value.is_empty() || value.chars().count() > 64 {
            return Err(NpcError::InvalidArgument(format!(
                "invalid entity type: {raw}"
            )));
        }
        if !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        {
            return Err(NpcError::InvalidArgument(format!(
                "invalid entity type: {raw}"
            )));
        }
        Ok(match value.as_str() {
            "player" => Self::Player,
            "villager" => Self::Villager,
            "zombie" => Self::Zombie,
            "skeleton" => Self::Skeleton,
            "iron_golem" => Self::IronGolem,
            "horse" => Self::Horse,
            "armor_stand" => Self::ArmorStand,
            "enderman" => Self::Enderman,
            "blaze" => Self::Blaze,
            "snow_golem" => Self::SnowGolem,
            "wolf" => Self::Wolf,
            "cat" => Self::Cat,
            "cow" => Self::Cow,
            "pig" => Self::Pig,
            "sheep" => Self::Sheep,
            "chicken" => Self::Chicken,
            other => Self::Other(other.to_string()),
        })
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Player => "player",
            Self::Villager => "villager",
            Self::Zombie => "zombie",
            Self::Skeleton => "skeleton",
            Self::IronGolem => "iron_golem",
            Self::Horse => "horse",
            Self::ArmorStand => "armor_stand",
            Self::Enderman => "enderman",
            Self::Blaze => "blaze",
            Self::SnowGolem => "snow_golem",
            Self::Wolf => "wolf",
            Self::Cat => "cat",
            Self::Cow => "cow",
            Self::Pig => "pig",
            Self::Sheep => "sheep",
            Self::Chicken => "chicken",
            Self::Other(value) => value.as_str(),
        }
    }
}

impl fmt::Display for EntityType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EntityType {
    type Err = NpcError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl Serialize for EntityType {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EntityType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(de::Error::custom)
    }
}

/// Body pose applied to the NPC entity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityPose {
    Standing,
    Sneaking,
    Swimming,
    FallFlying,
    Sleeping,
    Dying,
    LongJumping,
    Croaking,
    UsingTongue,
    Sitting,
    Roaring,
    Sniffing,
    Digging,
    Emerging,
    Other(String),
}

impl EntityPose {
    pub fn parse(raw: &str) -> Result<Self> {
        let value = validate_pose(raw)?;
        Ok(match value.as_str() {
            "standing" => Self::Standing,
            "sneaking" => Self::Sneaking,
            "swimming" => Self::Swimming,
            "fall_flying" => Self::FallFlying,
            "sleeping" => Self::Sleeping,
            "dying" => Self::Dying,
            "long_jumping" => Self::LongJumping,
            "croaking" => Self::Croaking,
            "using_tongue" => Self::UsingTongue,
            "sitting" => Self::Sitting,
            "roaring" => Self::Roaring,
            "sniffing" => Self::Sniffing,
            "digging" => Self::Digging,
            "emerging" => Self::Emerging,
            _ => Self::Other(value),
        })
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Standing => "standing",
            Self::Sneaking => "sneaking",
            Self::Swimming => "swimming",
            Self::FallFlying => "fall_flying",
            Self::Sleeping => "sleeping",
            Self::Dying => "dying",
            Self::LongJumping => "long_jumping",
            Self::Croaking => "croaking",
            Self::UsingTongue => "using_tongue",
            Self::Sitting => "sitting",
            Self::Roaring => "roaring",
            Self::Sniffing => "sniffing",
            Self::Digging => "digging",
            Self::Emerging => "emerging",
            Self::Other(value) => value.as_str(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_pose(self.as_str()).map(|_| ())
    }
}

fn validate_pose(raw: &str) -> Result<String> {
    let value = raw.trim().to_ascii_lowercase();
    if value.is_empty() || value.chars().count() > 64 {
        return Err(NpcError::InvalidArgument(format!("invalid pose: {raw}")));
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        return Err(NpcError::InvalidArgument(format!("invalid pose: {raw}")));
    }
    Ok(value)
}

impl fmt::Display for EntityPose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EntityPose {
    type Err = NpcError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl Serialize for EntityPose {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EntityPose {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(de::Error::custom)
    }
}

/// Skin texture and signature as accepted by the Citizens skin trait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skin {
    pub texture: String,
    pub signature: String,
}

impl Skin {
    pub fn new(texture: &str, signature: &str) -> Result<Self> {
        let texture = validate_skin_field(texture, "skin texture")?;
        let signature = if signature.trim().is_empty() {
            String::new()
        } else {
            validate_skin_field(signature, "skin signature")?
        };
        Ok(Self { texture, signature })
    }
}

fn validate_skin_field(raw: &str, field: &str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(NpcError::InvalidArgument(format!(
            "{field} must not be empty"
        )));
    }
    if value.chars().count() > 8192 || !value.chars().all(|c| c.is_ascii_graphic()) {
        return Err(NpcError::InvalidArgument(format!(
            "{field} contains invalid characters"
        )));
    }
    Ok(value.to_string())
}

/// Equipment slots mirrored from the Citizens equipment trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EquipSlot {
    MainHand,
    OffHand,
    Helmet,
    Chestplate,
    Leggings,
    Boots,
}

impl EquipSlot {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' '], "_")
            .as_str()
        {
            "main_hand" | "mainhand" | "hand" => Ok(Self::MainHand),
            "off_hand" | "offhand" => Ok(Self::OffHand),
            "helmet" | "head" => Ok(Self::Helmet),
            "chestplate" | "chest" => Ok(Self::Chestplate),
            "leggings" | "legs" => Ok(Self::Leggings),
            "boots" | "feet" => Ok(Self::Boots),
            other => Err(NpcError::InvalidArgument(format!(
                "invalid equipment slot: {other}"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MainHand => "main_hand",
            Self::OffHand => "off_hand",
            Self::Helmet => "helmet",
            Self::Chestplate => "chestplate",
            Self::Leggings => "leggings",
            Self::Boots => "boots",
        }
    }
}

impl fmt::Display for EquipSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Item stacks worn by an NPC, keyed by slot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equipment {
    pub main_hand: Option<String>,
    pub off_hand: Option<String>,
    pub helmet: Option<String>,
    pub chestplate: Option<String>,
    pub leggings: Option<String>,
    pub boots: Option<String>,
}

impl Equipment {
    pub fn set(&mut self, slot: EquipSlot, item: Option<&str>) -> Result<()> {
        let item = match item {
            Some(raw) => Some(validate_item(raw)?),
            None => None,
        };
        match slot {
            EquipSlot::MainHand => self.main_hand = item,
            EquipSlot::OffHand => self.off_hand = item,
            EquipSlot::Helmet => self.helmet = item,
            EquipSlot::Chestplate => self.chestplate = item,
            EquipSlot::Leggings => self.leggings = item,
            EquipSlot::Boots => self.boots = item,
        }
        Ok(())
    }

    pub fn get(&self, slot: EquipSlot) -> Option<&str> {
        match slot {
            EquipSlot::MainHand => self.main_hand.as_deref(),
            EquipSlot::OffHand => self.off_hand.as_deref(),
            EquipSlot::Helmet => self.helmet.as_deref(),
            EquipSlot::Chestplate => self.chestplate.as_deref(),
            EquipSlot::Leggings => self.leggings.as_deref(),
            EquipSlot::Boots => self.boots.as_deref(),
        }
    }

    fn validate(&self) -> Result<()> {
        for slot in [
            EquipSlot::MainHand,
            EquipSlot::OffHand,
            EquipSlot::Helmet,
            EquipSlot::Chestplate,
            EquipSlot::Leggings,
            EquipSlot::Boots,
        ] {
            if let Some(item) = self.get(slot) {
                validate_item(item)?;
            }
        }
        Ok(())
    }
}

fn validate_item(raw: &str) -> Result<String> {
    let item = validate_text(raw, "equipment item", 256)?;
    if !item.chars().all(|c| c.is_ascii_graphic()) {
        return Err(NpcError::InvalidArgument(format!(
            "invalid equipment item: {item}"
        )));
    }
    Ok(item)
}

/// Mouse button that triggered an NPC command list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClickKind {
    Left,
    Right,
}

impl ClickKind {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" | "l" | "main" => Ok(Self::Left),
            "right" | "r" | "off" => Ok(Self::Right),
            other => Err(NpcError::InvalidArgument(format!(
                "invalid click kind: {other}"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

impl fmt::Display for ClickKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One command executed by the `Commands` trait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClickCommand {
    pub command: String,
    pub permission: Option<String>,
}

impl ClickCommand {
    pub fn new(command: &str, permission: Option<&str>) -> Result<Self> {
        let command = validate_command(command)?;
        let permission = match permission {
            Some(raw) => Some(validate_permission_node(raw)?),
            None => None,
        };
        Ok(Self {
            command,
            permission,
        })
    }
}

pub(crate) fn validate_command(raw: &str) -> Result<String> {
    let command = validate_text(raw, "command", 256)?;
    if command.chars().any(char::is_control) {
        return Err(NpcError::InvalidArgument(
            "command must not contain control characters".into(),
        ));
    }
    Ok(command)
}

pub(crate) fn validate_permission_node(raw: &str) -> Result<String> {
    let node = raw.trim().to_ascii_lowercase();
    if node.is_empty() || node.chars().count() > 128 {
        return Err(NpcError::InvalidArgument(format!(
            "invalid permission node: {raw}"
        )));
    }
    if !node
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '*'))
    {
        return Err(NpcError::InvalidArgument(format!(
            "invalid permission node: {raw}"
        )));
    }
    Ok(node)
}

/// Citizens `Commands` trait: click hooks, permission gates and a shared cooldown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandTrait {
    #[serde(default)]
    pub left_click: Vec<ClickCommand>,
    #[serde(default)]
    pub right_click: Vec<ClickCommand>,
    #[serde(default)]
    pub cooldown_ms: u64,
}

impl CommandTrait {
    pub fn validate(&self) -> Result<()> {
        if self.cooldown_ms > MAX_COOLDOWN_MS {
            return Err(NpcError::InvalidArgument(format!(
                "cooldown exceeds {MAX_COOLDOWN_MS}ms"
            )));
        }
        for list in [&self.left_click, &self.right_click] {
            if list.len() > MAX_CLICK_COMMANDS {
                return Err(NpcError::InvalidArgument(format!(
                    "at most {MAX_CLICK_COMMANDS} commands per click"
                )));
            }
            for entry in list {
                validate_command(&entry.command)?;
                if let Some(permission) = &entry.permission {
                    validate_permission_node(permission)?;
                }
            }
        }
        Ok(())
    }

    pub fn commands(&self, kind: ClickKind) -> &[ClickCommand] {
        match kind {
            ClickKind::Left => &self.left_click,
            ClickKind::Right => &self.right_click,
        }
    }

    pub fn commands_mut(&mut self, kind: ClickKind) -> &mut Vec<ClickCommand> {
        match kind {
            ClickKind::Left => &mut self.left_click,
            ClickKind::Right => &mut self.right_click,
        }
    }

    pub fn push(&mut self, kind: ClickKind, entry: ClickCommand) -> Result<usize> {
        let list = self.commands_mut(kind);
        if list.len() >= MAX_CLICK_COMMANDS {
            return Err(NpcError::InvalidArgument(format!(
                "at most {MAX_CLICK_COMMANDS} commands per click"
            )));
        }
        list.push(entry);
        Ok(list.len())
    }

    pub fn remove(&mut self, kind: ClickKind, index: usize) -> Result<ClickCommand> {
        let list = self.commands_mut(kind);
        if index == 0 || index > list.len() {
            return Err(NpcError::InvalidArgument(format!(
                "command index {index} out of range"
            )));
        }
        Ok(list.remove(index - 1))
    }

    pub fn clear(&mut self, kind: ClickKind) {
        self.commands_mut(kind).clear();
    }

    pub fn is_empty(&self) -> bool {
        self.left_click.is_empty() && self.right_click.is_empty()
    }
}

/// Citizens `LookClose` trait: nearby players attract the NPC's head.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LookClose {
    pub range: f64,
}

impl LookClose {
    pub const MIN_RANGE: f64 = 1.0;
    pub const MAX_RANGE: f64 = 64.0;

    pub fn new(range: f64) -> Result<Self> {
        if !range.is_finite() || !(Self::MIN_RANGE..=Self::MAX_RANGE).contains(&range) {
            return Err(NpcError::InvalidArgument(format!(
                "look-close range must be between {} and {}",
                Self::MIN_RANGE,
                Self::MAX_RANGE
            )));
        }
        Ok(Self { range })
    }
}

/// Citizens `Waypoints` trait: a looping patrol path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waypoints {
    pub points: Vec<Location>,
    pub speed: f64,
    #[serde(default)]
    pub pause_ms: u64,
}

impl Waypoints {
    pub const MIN_SPEED: f64 = 0.1;
    pub const MAX_SPEED: f64 = 20.0;

    pub fn new(points: Vec<Location>, speed: f64, pause_ms: u64) -> Result<Self> {
        let waypoints = Self {
            points,
            speed,
            pause_ms,
        };
        waypoints.validate()?;
        Ok(waypoints)
    }

    pub fn validate(&self) -> Result<()> {
        if self.points.len() < 2 {
            return Err(NpcError::InvalidArgument(
                "waypoint path needs at least two points".into(),
            ));
        }
        if self.points.len() > MAX_WAYPOINTS {
            return Err(NpcError::InvalidArgument(format!(
                "waypoint path exceeds {MAX_WAYPOINTS} points"
            )));
        }
        let Some(first) = self.points.first() else {
            return Err(NpcError::InvalidArgument(
                "waypoint path needs at least two points".into(),
            ));
        };
        first.validate()?;
        for point in &self.points[1..] {
            point.validate()?;
            if point.world != first.world {
                return Err(NpcError::InvalidArgument(
                    "waypoint path must stay in one world".into(),
                ));
            }
        }
        if !self.speed.is_finite() || !(Self::MIN_SPEED..=Self::MAX_SPEED).contains(&self.speed) {
            return Err(NpcError::InvalidArgument(format!(
                "waypoint speed must be between {} and {}",
                Self::MIN_SPEED,
                Self::MAX_SPEED
            )));
        }
        if self.pause_ms > MAX_PAUSE_MS {
            return Err(NpcError::InvalidArgument(format!(
                "waypoint pause exceeds {MAX_PAUSE_MS}ms"
            )));
        }
        Ok(())
    }
}

/// Trait set attached to an NPC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Traits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_close: Option<LookClose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandTrait>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waypoints: Option<Waypoints>,
}

impl Traits {
    pub fn validate(&self) -> Result<()> {
        if let Some(look_close) = &self.look_close {
            LookClose::new(look_close.range)?;
        }
        if let Some(command) = &self.command {
            command.validate()?;
        }
        if let Some(waypoints) = &self.waypoints {
            waypoints.validate()?;
        }
        Ok(())
    }
}

/// A persisted NPC, matching the Citizens record fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Npc {
    pub id: NpcId,
    pub uuid: Uuid,
    pub name: String,
    pub entity_type: EntityType,
    pub location: Location,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<Skin>,
    #[serde(default)]
    pub equipment: Equipment,
    #[serde(default)]
    pub hologram: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riding: Option<NpcId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub poses: BTreeSet<EntityPose>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owners: Vec<Uuid>,
    #[serde(default)]
    pub traits: Traits,
}

impl Npc {
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        self.location.validate()?;
        if let Some(skin) = &self.skin {
            Skin::new(&skin.texture, &skin.signature)?;
        }
        self.equipment.validate()?;
        if self.hologram.len() > MAX_HOLOGRAM_LINES {
            return Err(NpcError::InvalidArgument(format!(
                "at most {MAX_HOLOGRAM_LINES} hologram lines"
            )));
        }
        for line in &self.hologram {
            validate_text(line, "hologram line", 256)?;
        }
        if self.riding == Some(self.id) {
            return Err(NpcError::InvalidArgument("npc cannot ride itself".into()));
        }
        if let Some(age) = self.age {
            validate_age(age)?;
        }
        for pose in &self.poses {
            pose.validate()?;
        }
        validate_owners(&self.owners)?;
        self.traits.validate()
    }

    pub fn snapshot(&self) -> NpcSnapshot {
        NpcSnapshot {
            id: self.id,
            uuid: self.uuid,
            name: self.name.clone(),
            entity_type: self.entity_type.clone(),
            skin: self.skin.clone(),
            equipment: self.equipment.clone(),
            hologram: self.hologram.clone(),
            riding: self.riding,
            age: self.age,
            poses: self.poses.clone(),
            owners: self.owners.clone(),
        }
    }
}

pub(crate) fn validate_age(age: i32) -> Result<i32> {
    if !(MIN_AGE..=MAX_AGE).contains(&age) {
        return Err(NpcError::InvalidArgument(format!(
            "age must be between {MIN_AGE} and {MAX_AGE}"
        )));
    }
    Ok(age)
}

pub(crate) fn validate_owners(owners: &[Uuid]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for owner in owners {
        if owner.is_nil() {
            return Err(NpcError::InvalidArgument(
                "owner uuid must not be nil".into(),
            ));
        }
        if !seen.insert(*owner) {
            return Err(NpcError::InvalidArgument(format!(
                "duplicate owner uuid: {owner}"
            )));
        }
    }
    Ok(())
}

/// Spawn payload sent to a viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NpcSnapshot {
    pub id: NpcId,
    pub uuid: Uuid,
    pub name: String,
    pub entity_type: EntityType,
    pub skin: Option<Skin>,
    pub equipment: Equipment,
    pub hologram: Vec<String>,
    pub riding: Option<NpcId>,
    pub age: Option<i32>,
    pub poses: BTreeSet<EntityPose>,
    pub owners: Vec<Uuid>,
}

/// Input for [`crate::NpcRegistry::create`].
#[derive(Debug, Clone, PartialEq)]
pub struct NewNpc {
    pub name: String,
    pub entity_type: EntityType,
    pub location: Location,
}

impl NewNpc {
    pub fn new(name: &str, entity_type: EntityType, location: Location) -> Self {
        Self {
            name: name.to_string(),
            entity_type,
            location,
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        self.location.validate()?;
        validate_world(&self.location.world)
    }
}
