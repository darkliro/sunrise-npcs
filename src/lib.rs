//! `sunrise-npcs`: first-party Citizens-parity NPC engine for Sunrise servers.

pub mod command;
pub mod model;
pub mod registry;
pub mod view;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use command::{CommandOutcome, CommandSender, NpcCommand, NpcService, parse_command};
pub use model::{
    ClickCommand, ClickKind, CommandTrait, EntityType, EquipSlot, Equipment, LookClose, NewNpc,
    Npc, NpcSnapshot, Skin, Traits, Waypoints,
};
pub use registry::{ClickResult, NpcRegistry};
pub use view::{Transform, ViewEngine, ViewUpdate, Viewer};

/// Stable runtime identifier assigned by the registry.
pub type NpcId = u64;

/// Player identifier (128-bit UUID).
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
