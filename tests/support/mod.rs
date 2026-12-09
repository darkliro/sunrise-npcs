#![allow(dead_code)]

use sunrise_npcs::{CommandSender, EntityType, Location, NewNpc, Permissions, PlayerId, Viewer};

pub fn loc(world: &str, x: f64, y: f64, z: f64) -> Location {
    Location::new(world, x, y, z)
}

pub fn new_npc(name: &str, world: &str, x: f64, y: f64, z: f64) -> NewNpc {
    NewNpc::new(name, EntityType::Player, loc(world, x, y, z))
}

pub fn viewer(id: PlayerId, world: &str, x: f64, z: f64) -> Viewer {
    Viewer::new(id, loc(world, x, 64.0, z), 64.0).expect("viewer")
}

pub fn perms(nodes: &[&str]) -> Permissions {
    let mut permissions = Permissions::new();
    for node in nodes {
        permissions.grant(*node);
    }
    permissions
}

pub fn admin(id: PlayerId, name: &str, location: Location) -> CommandSender {
    CommandSender::new(id, name)
        .with_permissions(perms(&["*"]))
        .at(location)
}
