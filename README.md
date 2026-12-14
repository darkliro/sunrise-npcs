# sunrise-npcs

A first-party NPC engine for [Sunrise](https://playsunrise.net/docs/modding) servers, with
[Citizens](https://github.com/CitizensDev/Citizens2) parity for the NPC model, command
surface and click behaviour.

The crate is deliberately server-agnostic: it owns the NPC registry, selection state,
click-command execution and the viewer visibility engine. The host supplies entity spawning,
player positions and permissions through the plugin SDK.

## What it does

- Persistent NPC records with stable numeric ids and UUIDs: name, entity type, location,
  skin, equipment, hologram lines, poses, owners, riding target and age.
- Traits modelled after Citizens: look-close range, left/right-click commands with
  per-command permission nodes and cooldowns, and waypoint paths with pauses.
- A view engine that tracks online viewers and recomputes which NPCs are within **48 blocks**.
- A `/npc` command surface for creating, editing and saving NPCs.
- `#![forbid(unsafe_code)]`.

Supported entity types include player, villager, zombie, skeleton, iron golem, horse,
armor stand, enderman, blaze, snow golem, wolf, cat, cow, pig, sheep and chicken; custom
namespaced types are preserved.

## Sunrise plugin SDK

| Item | Value |
| --- | --- |
| Plugin struct | `NpcsPlugin` |
| Manifest name | `sunrise-npcs` |
| API version | `ApiVersion::new(5, 0)` |
| Registered service | `NpcsService` |
| Soft dependencies | none |
| Host hooks | `/npc` command, 20-tick view task, `PlayerQuitEvent` listener |

The crate is built against [`sunrise-plugin-sdk`](https://github.com/darkliro/sunrise-plugin-sdk)
v5.0.0; `Cargo.lock` pins the SDK to `5.0.0`. A 5.0 host rejects 4.x declarations, so this build
loads only on an SDK 5.0 host.

```rust
use sunrise_npcs::{NpcRegistry, NpcService};

let registry = NpcRegistry::new();
let mut npcs = NpcService::new(registry, None);
```

`NpcsPlugin::new()` registers a shared `NpcsService` that other plugins can retrieve from
the service registry and call `load`, `save`, `tick` or `reset` on.

## Commands

Root command: `/npc` (no aliases).

| Invocation | Host permission | Notes |
| --- | --- | --- |
| `/npc create <name> [entity_type]` | `sunrise.npcs.create` | Defaults to a player NPC at the sender's position. |
| `/npc select <name\|id>` | `sunrise.npcs.select` | Sets the sender's current NPC. |
| `/npc remove [name\|id]` | `sunrise.npcs.remove` | Removes the selected NPC when no target is given. |
| `/npc rename <name>` | `sunrise.npcs.rename` | Renames the selected NPC. |
| `/npc skin <texture> [signature]` | `sunrise.npcs.skin` | Sets a signed player skin. |
| `/npc look <range\|off>` | `sunrise.npcs.look` | Look-close range in blocks; `off` or `0` disables it. |
| `/npc tphere` | `sunrise.npcs.tphere` | Moves the selected NPC to the sender. |
| `/npc moveto <x> <y> <z> [yaw] [pitch]` | `sunrise.npcs.moveto` | Absolute move with optional rotation. |
| `/npc cmd <add\|remove\|clear\|cooldown\|list>` | `sunrise.npcs.cmd` | Edit left/right-click commands. |
| `/npc equip <slot> <item\|clear>` | `sunrise.npcs.equip` | `equipment` is accepted as an alias. |
| `/npc list` | `sunrise.npcs.list` | Lists registered NPCs. |
| `/npc save` | `sunrise.npcs.save` | Writes `npcs.toml` immediately. |
| `/npc reload` | `sunrise.npcs.reload` | Reloads the registry from disk. |
| `/npc help` | `sunrise.npcs.admin` | Shows the command summary. |

The command is registered behind `sunrise.npcs.admin`. A console sender or an actor with
that node receives every engine permission; otherwise the host tree is bridged as
`sunrise.npcs.<subcommand>` (for example `sunrise.npcs.create`).

Click commands can carry their own permission node, so an NPC can run a command for one
player only. Cooldowns are enforced per NPC, click kind and player.

## Persistence and tick behaviour

- NPCs are stored in `<data_dir>/npcs.toml`, loaded on enable and written on disable and
  `/npc save`. A missing file is a clean first start.
- The plugin runs a Folia fixed-rate task with a 1-tick delay and a **20-tick period**
  (once per second) to sync online players and recompute viewer visibility.
- `PlayerQuitEvent` clears that player's selection so a later player with the same session
  does not inherit it.
- Visibility currently refreshes once per second; movement interpolation and per-tick entity
  updates are host responsibilities.

## Embedding

```rust
use sunrise_npcs::{CommandSender, Location, NpcRegistry, NpcService};

let mut npcs = NpcService::new(NpcRegistry::new(), None);
let sender = CommandSender::new(1, "Alice").at(Location::new(
    "minecraft:overworld",
    0.0,
    64.0,
    0.0,
));

npcs.execute(&sender, "/npc create Shop villager", 0)?;
let shop = npcs.registry().resolve("shop")?;
println!("created NPC {}", shop.0);
```

## Tests

```bash
cargo test --locked
```

Covers the command flow, persistence round-trips, registry metadata, click traits, the view
engine and the SDK enable/disable lifecycle.

## License

[PolyForm Shield License 1.0.0](https://polyformproject.org/licenses/shield/1.0.0/), as
declared in `Cargo.toml`.
