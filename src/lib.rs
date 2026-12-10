//! `sunrise-npcs`: first-party Citizens-parity NPC engine for Sunrise servers.

pub mod command;
pub mod model;
pub mod registry;
pub mod sdk_plugin;
pub mod view;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use command::{CommandOutcome, CommandSender, NpcCommand, NpcService, parse_command};
pub use model::{
    ClickCommand, ClickKind, CommandTrait, EntityPose, EntityType, EquipSlot, Equipment, LookClose,
    NewNpc, Npc, NpcSnapshot, Skin, Traits, Waypoints,
};
pub use registry::{ClickResult, NpcRegistry};
pub use sdk_plugin::NpcsPlugin;
pub use view::{Transform, ViewEngine, ViewUpdate, Viewer};

/// Stable runtime identifier assigned by the registry.
pub type NpcId = u64;

/// Player identifier (128-bit UUID).
pub use sunrise_plugin_sdk as sdk;
pub use sunrise_plugin_sdk::identity::PlayerId as SdkPlayerId;
pub use sunrise_plugin_sdk::permission::PermissionProvider as SdkPermissionProvider;
pub use sunrise_plugin_sdk::spatial::Location as SdkLocation;

pub type PlayerId = u128;

/// World position with body orientation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

impl Location {
    pub fn new(world: impl Into<String>, x: f64, y: f64, z: f64) -> Self {
        Self {
            world: world.into(),
            x,
            y,
            z,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    pub fn with_rotation(mut self, yaw: f32, pitch: f32) -> Self {
        self.yaw = yaw;
        self.pitch = pitch;
        self
    }

    pub fn horizontal_distance_to(&self, other: &Self) -> f64 {
        let dx = other.x - self.x;
        let dz = other.z - self.z;
        (dx * dx + dz * dz).sqrt()
    }

    pub fn distance_to(&self, other: &Self) -> f64 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        let dz = other.z - self.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn validate(&self) -> Result<()> {
        validate_world(&self.world)?;
        for (field, value) in [("x", self.x), ("y", self.y), ("z", self.z)] {
            if !value.is_finite() {
                return Err(NpcError::InvalidArgument(format!(
                    "{field} must be a finite number"
                )));
            }
        }
        if !self.yaw.is_finite() {
            return Err(NpcError::InvalidArgument("yaw must be finite".into()));
        }
        if !self.pitch.is_finite() || !(-90.0..=90.0).contains(&self.pitch) {
            return Err(NpcError::InvalidArgument(
                "pitch must be between -90 and 90".into(),
            ));
        }
        Ok(())
    }
}

impl From<&sunrise_plugin_sdk::spatial::Location> for Location {
    fn from(loc: &sunrise_plugin_sdk::spatial::Location) -> Self {
        Self {
            world: loc.world.as_str().to_owned(),
            x: loc.x,
            y: loc.y,
            z: loc.z,
            yaw: loc.yaw,
            pitch: loc.pitch,
        }
    }
}

impl From<sunrise_plugin_sdk::spatial::Location> for Location {
    fn from(loc: sunrise_plugin_sdk::spatial::Location) -> Self {
        Self::from(&loc)
    }
}

impl TryFrom<&Location> for sunrise_plugin_sdk::spatial::Location {
    type Error = sunrise_plugin_sdk::error::SdkError;

    fn try_from(loc: &Location) -> std::result::Result<Self, Self::Error> {
        let world = sunrise_plugin_sdk::identity::WorldId::new(&loc.world)?;
        Ok(Self::new(world, loc.x, loc.y, loc.z, loc.yaw, loc.pitch))
    }
}

/// Core error type shared across every subsystem.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NpcError {
    #[error("npc not found: {0}")]
    NotFound(String),
    #[error("npc name already in use: {0}")]
    NameTaken(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("no npc selected")]
    NoSelection,
    #[error("cooldown active: {remaining_ms}ms remaining")]
    Cooldown { remaining_ms: u64 },
    #[error("storage error: {0}")]
    Storage(String),
}

pub type Result<T> = std::result::Result<T, NpcError>;

/// Permission node set with `*` and `prefix.*` wildcard support.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    nodes: BTreeSet<String>,
}

impl Permissions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(&mut self, node: impl Into<String>) {
        let node = node.into().trim().to_ascii_lowercase();
        if !node.is_empty() {
            self.nodes.insert(node);
        }
    }

    pub fn revoke(&mut self, node: &str) -> bool {
        self.nodes.remove(&node.trim().to_ascii_lowercase())
    }

    pub fn allows(&self, node: &str) -> bool {
        let node = node.trim().to_ascii_lowercase();
        self.nodes
            .iter()
            .any(|granted| permission_matches(granted, &node))
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl sunrise_plugin_sdk::permission::PermissionProvider for Permissions {
    fn check_permission(
        &self,
        _player: sunrise_plugin_sdk::identity::PlayerId,
        node: &str,
    ) -> sunrise_plugin_sdk::permission::Tristate {
        if self.allows(node) {
            sunrise_plugin_sdk::permission::Tristate::True
        } else {
            sunrise_plugin_sdk::permission::Tristate::Undefined
        }
    }
}

pub(crate) fn permission_matches(granted: &str, node: &str) -> bool {
    if granted == "*" || granted == node {
        return true;
    }
    let Some(prefix) = granted.strip_suffix(".*") else {
        return false;
    };
    node.len() > prefix.len()
        && node.starts_with(prefix)
        && node.as_bytes().get(prefix.len()) == Some(&b'.')
}

/// Maximum NPC name length, matching the Citizens display-name allowance.
pub const MAX_NAME_LENGTH: usize = 64;

pub(crate) fn validate_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(NpcError::InvalidArgument(
            "npc name must not be empty".into(),
        ));
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(NpcError::InvalidArgument(format!(
            "npc name exceeds {MAX_NAME_LENGTH} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(NpcError::InvalidArgument(
            "npc name must not contain control characters".into(),
        ));
    }
    Ok(name.to_string())
}

pub(crate) fn name_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

pub(crate) fn validate_world(world: &str) -> Result<()> {
    let trimmed = world.trim();
    if trimmed.is_empty() {
        return Err(NpcError::InvalidArgument("world must not be empty".into()));
    }
    if trimmed.chars().count() > 256
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        return Err(NpcError::InvalidArgument(format!(
            "invalid world name: {trimmed}"
        )));
    }
    Ok(())
}

pub(crate) fn validate_text(raw: &str, field: &str, max: usize) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NpcError::InvalidArgument(format!(
            "{field} must not be empty"
        )));
    }
    if trimmed.chars().count() > max {
        return Err(NpcError::InvalidArgument(format!(
            "{field} exceeds {max} characters"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(NpcError::InvalidArgument(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn parse_number<T: std::str::FromStr>(raw: &str, field: &str) -> Result<T> {
    raw.parse::<T>()
        .map_err(|_| NpcError::InvalidArgument(format!("invalid {field}: {raw}")))
}

#[cfg(test)]
mod sdk_bridge_tests {
    use super::*;
    use sunrise_plugin_sdk::identity::WorldId;
    use sunrise_plugin_sdk::permission::Tristate;

    #[test]
    fn location_and_sdk_location_round_trip() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let loc = Location {
            world: "overworld".to_owned(),
            x: 10.5,
            y: 64.0,
            z: -2.0,
            yaw: 90.0,
            pitch: -15.0,
        };
        let sdk_loc = SdkLocation::try_from(&loc)?;
        assert_eq!(sdk_loc.world, WorldId::new("overworld")?);
        assert_eq!(Location::from(&sdk_loc), loc);
        assert_eq!(Location::from(sdk_loc), loc);
        Ok(())
    }

    #[test]
    fn permissions_implements_sdk_permission_provider() {
        let mut perms = Permissions::new();
        perms.grant("citizens.npc.*");

        let player = SdkPlayerId::new(1);
        assert_eq!(
            perms.check_permission(player, "citizens.npc.create"),
            Tristate::True
        );
        assert!(perms.has_permission(player, "citizens.npc.create"));
        assert_eq!(
            perms.check_permission(player, "citizens.admin"),
            Tristate::Undefined
        );
        assert!(!perms.has_permission(player, "citizens.admin"));
    }
}
