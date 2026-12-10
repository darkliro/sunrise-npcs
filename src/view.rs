use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Location, Npc, NpcError, NpcId, NpcRegistry, NpcSnapshot, PlayerId, Result};

const PLAYER_EYE_HEIGHT: f64 = 1.62;
const LOOK_EPSILON_DEGREES: f32 = 0.05;

/// Body transform sent to a viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

impl From<&Location> for Transform {
    fn from(location: &Location) -> Self {
        Self {
            world: location.world.clone(),
            x: location.x,
            y: location.y,
            z: location.z,
            yaw: location.yaw,
            pitch: location.pitch,
        }
    }
}

/// One connected player and what they should see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Viewer {
    pub id: PlayerId,
    pub location: Location,
    pub view_distance: f64,
}

impl Viewer {
    pub fn new(id: PlayerId, location: Location, view_distance: f64) -> Result<Self> {
        location.validate()?;
        if !view_distance.is_finite() || !(1.0..=512.0).contains(&view_distance) {
            return Err(NpcError::InvalidArgument(
                "view distance must be between 1 and 512".into(),
            ));
        }
        Ok(Self {
            id,
            location,
            view_distance,
        })
    }
}

/// Per-viewer diff emitted by the tick engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ViewUpdate {
    Spawn {
        viewer: PlayerId,
        npc: NpcId,
        snapshot: Box<NpcSnapshot>,
        transform: Transform,
        head_yaw: f32,
        head_pitch: f32,
    },
    Despawn {
        viewer: PlayerId,
        npc: NpcId,
    },
    Move {
        viewer: PlayerId,
        npc: NpcId,
        transform: Transform,
    },
    Look {
        viewer: PlayerId,
        npc: NpcId,
        yaw: f32,
        pitch: f32,
    },
}

#[derive(Debug, Clone)]
struct Sent {
    transform: Transform,
    head_yaw: f32,
    head_pitch: f32,
}

#[derive(Debug, Clone)]
struct Session {
    viewer: Viewer,
    visible: BTreeMap<NpcId, Sent>,
}

/// Diffing engine that turns registry state into per-viewer spawn/despawn/look/move updates.
#[derive(Debug, Clone, Default)]
pub struct ViewEngine {
    sessions: BTreeMap<PlayerId, Session>,
}

impl ViewEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_viewer(&mut self, viewer: Viewer) {
        self.sessions.insert(
            viewer.id,
            Session {
                viewer,
                visible: BTreeMap::new(),
            },
        );
    }

    pub fn set_viewer(&mut self, viewer: Viewer) {
        match self.sessions.get_mut(&viewer.id) {
            Some(session) => session.viewer = viewer,
            None => self.add_viewer(viewer),
        }
    }

    pub fn remove_viewer(&mut self, viewer: PlayerId) -> Vec<ViewUpdate> {
        let Some(session) = self.sessions.remove(&viewer) else {
            return Vec::new();
        };
        session
            .visible
            .into_keys()
            .map(|npc| ViewUpdate::Despawn { viewer, npc })
            .collect()
    }

    pub fn viewer(&self, viewer: PlayerId) -> Option<&Viewer> {
        self.sessions.get(&viewer).map(|session| &session.viewer)
    }

    pub fn viewer_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn viewer_ids(&self) -> Vec<PlayerId> {
        self.sessions.keys().copied().collect()
    }

    pub fn is_visible(&self, viewer: PlayerId, npc: NpcId) -> bool {
        self.sessions
            .get(&viewer)
            .is_some_and(|session| session.visible.contains_key(&npc))
    }

    pub fn visible_count(&self, viewer: PlayerId) -> usize {
        self.sessions
            .get(&viewer)
            .map_or(0, |session| session.visible.len())
    }

    pub fn tick(&mut self, npcs: &NpcRegistry) -> Vec<ViewUpdate> {
        let mut updates = Vec::new();
        for session in self.sessions.values_mut() {
            let mut desired: BTreeMap<NpcId, (Transform, f32, f32)> = BTreeMap::new();
            for npc in npcs.iter() {
                if npc.location.world != session.viewer.location.world {
                    continue;
                }
                let distance = session
                    .viewer
                    .location
                    .horizontal_distance_to(&npc.location);
                if distance > session.viewer.view_distance {
                    continue;
                }
                let transform = Transform::from(&npc.location);
                let (head_yaw, head_pitch) = head_rotation(npc, &session.viewer.location);
                desired.insert(npc.id, (transform, head_yaw, head_pitch));
            }

            let gone: Vec<NpcId> = session
                .visible
                .keys()
                .filter(|npc| !desired.contains_key(npc))
                .copied()
                .collect();
            for npc in gone {
                session.visible.remove(&npc);
                updates.push(ViewUpdate::Despawn {
                    viewer: session.viewer.id,
                    npc,
                });
            }

            for (npc, (transform, head_yaw, head_pitch)) in desired {
                match session.visible.get(&npc).cloned() {
                    None => {
                        let Ok(snapshot) = npcs.snapshot(npc) else {
                            continue;
                        };
                        updates.push(ViewUpdate::Spawn {
                            viewer: session.viewer.id,
                            npc,
                            snapshot: Box::new(snapshot),
                            transform: transform.clone(),
                            head_yaw,
                            head_pitch,
                        });
                    }
                    Some(previous) => {
                        if previous.transform != transform {
                            updates.push(ViewUpdate::Move {
                                viewer: session.viewer.id,
                                npc,
                                transform: transform.clone(),
                            });
                        }
                        if (previous.head_yaw - head_yaw).abs() > LOOK_EPSILON_DEGREES
                            || (previous.head_pitch - head_pitch).abs() > LOOK_EPSILON_DEGREES
                        {
                            updates.push(ViewUpdate::Look {
                                viewer: session.viewer.id,
                                npc,
                                yaw: head_yaw,
                                pitch: head_pitch,
                            });
                        }
                    }
                }
                session.visible.insert(
                    npc,
                    Sent {
                        transform,
                        head_yaw,
                        head_pitch,
                    },
                );
            }
        }
        updates
    }
}

fn head_rotation(npc: &Npc, viewer: &Location) -> (f32, f32) {
    if let Some(look) = &npc.traits.look_close
        && npc.location.world == viewer.world
        && npc.location.horizontal_distance_to(viewer) <= look.range
    {
        let dx = viewer.x - npc.location.x;
        let dz = viewer.z - npc.location.z;
        let dy = (viewer.y + PLAYER_EYE_HEIGHT) - (npc.location.y + PLAYER_EYE_HEIGHT);
        let horizontal = (dx * dx + dz * dz).sqrt();
        return (yaw_towards(dx, dz), pitch_towards(dy, horizontal));
    }
    (npc.location.yaw, npc.location.pitch)
}

pub(crate) fn yaw_towards(dx: f64, dz: f64) -> f32 {
    if dx.abs() < f64::EPSILON && dz.abs() < f64::EPSILON {
        return 0.0;
    }
    normalize_yaw((-dx).atan2(dz).to_degrees() as f32)
}

pub(crate) fn pitch_towards(dy: f64, horizontal: f64) -> f32 {
    if horizontal.abs() < f64::EPSILON && dy.abs() < f64::EPSILON {
        return 0.0;
    }
    (-dy.atan2(horizontal).to_degrees() as f32).clamp(-90.0, 90.0)
}

pub(crate) fn normalize_yaw(yaw: f32) -> f32 {
    let mut yaw = yaw % 360.0;
    if yaw > 180.0 {
        yaw -= 360.0;
    } else if yaw < -180.0 {
        yaw += 360.0;
    }
    yaw
}
