# GTCSA lobby protocol

Wire contract between the Rust client (`crates/GTCSA/src/net_client.rs`,
shared types in `crates/engine_core/src/net_protocol.rs`) and this Worker.

## Versions

| Version | Status | Adds |
| --- | --- | --- |
| 1 | supported (legacy) | 4-digit lobby, `state` / `fire` / `hit` / `respawn`, character select |
| 2 | supported | `protocol`, room `mode`, `mode_state` channel, per-mode capacity |
| 3 | current | `RAID` room (1-4 co-op), server-anchored 25 min raid clock, `raid_state` channel, extraction points / signal smoke / drops, durable stash vault, `GTA` room with the `gta_state` channel, v0.2.3 appearance mirror on `char_select` / `state`, `vehicle` snapshots on `state`, `vehicle_claim` / `vehicle_release` driver-seat locks |

The Worker speaks v1..v3. Clients send `v=3`; omitting `v` means v1.

Compatibility rules:

- v1 clients (no `v`) keep connecting to the legacy deathmatch lobby and never
  see mode or raid data.
- v2 clients keep the whole v2 surface: `welcome.mode`, `mode_state`, per-mode
  capacity. They never receive `raid_state`, `stash` or vault frames.
- `mode=RAID` requires `v=3`; a v2 client asking for it gets HTTP 400, and a
  v2 client joining an existing RAID room gets HTTP 409. Nothing changes for
  the v0.2 `GUNRACE` / `COOP_SIEGE` rooms.
- `mode=GTA` follows the same rule: v2 asking for it gets HTTP 400, v2 joining a
  live GTA room gets HTTP 409. RAID / GUNRACE / COOP_SIEGE / DEATHMATCH are
  untouched.
- v3 clients talking to a v2 Worker simply get no `raid_session`, `raid_state`,
  `stash` or `gta_state`; the client treats them as `None` and stays in v2 mode
  (degrade gracefully, do not fail the join).
- v0.2.3 appearance and vehicle fields are additive on v3 and never bump the
  version: `appearance` is only present when a client sends it, `vehicle` rides
  inside `state`, and `vehicle_claim` / `vehicle_release` are new message types
  that v1/v2 sockets never send and never receive. A v0.2.2 client keeps
  parsing every frame because both new keys are optional.

## Connection

```
GET /ws?lobby=1234&name=Player&char=sul&v=3&mode=RAID&pid=Player
```

- `lobby`: exactly 4 digits.
- `name`: 1..20 chars (client-side sanitised to `[A-Za-z0-9_-]`).
- `char`: `sul` | `botty` | `ninja` | `swat` | `scifi` | `punk`.
- `v`: `1`, `2` or `3`; anything else is HTTP 400.
- `mode`: `DEATHMATCH` | `GUNRACE` | `COOP_SIEGE` | `RAID` | `GTA`.
  The first member creates the room mode; it is immutable until the room is
  empty. `RAID` and `GTA` are protocol-3 only.
- `pid` (v3 only): 1..32 chars of `[A-Za-z0-9_-]`, defaults to `name`. It is
  the durable stash key, so rejoining with the same value loads the same
  credits, items and equipped loadout.

| Mode | Team shape | Players | Protocol | Notes |
| --- | --- | --- | --- | --- |
| `DEATHMATCH` | FFA | 1-8 | 1+ | legacy default, kept for v1 compatibility |
| `GUNRACE` | FFA | 2-8 | 2+ | v0.2, weapon tier / kill progress |
| `COOP_SIEGE` | PvE coop | 2-4 | 2+ | v0.2, shared core HP / waves / downed rescue |
| `RAID` | PvE coop | 1-4 | 3 | v0.2.1 extraction raid: 25 min clock, 3 extraction points, death drops, stash payout |
| `GTA` | coop free-roam | 1-4 | 3 | v0.2.2 city free-roam: shared heat / cash / reputation, mission and event sync via `gta_state` |

Rejections happen before the WebSocket upgrade: HTTP 400 for invalid
parameters, HTTP 409 for a mode conflict, a protocol mismatch or a full room.
The room mode and the raid session are released once the last socket leaves,
so a code can be reused for another mode. Stashes live in a separate vault and
are never cleared with the room.

## `welcome` (server -> client, protocol 3)

```json
{
  "type": "welcome",
  "protocol": 3,
  "id": 3,
  "lobby": "1234",
  "name": "Player",
  "character": "sul",
  "pid": "Player",
  "server_time": 1767000000000,
  "mode": {
    "id": "RAID",
    "label": "RAID",
    "team_mode": "coop",
    "pve": true,
    "min_players": 1,
    "max_players": 4,
    "player_count": 2
  },
  "peers": [{ "id": 1, "name": "Alpha", "character": "sul", "state": null }],
  "raid_session": {
    "raid_id": "0b0f...",
    "started_at": 1766999100000,
    "ends_at": 1767000600000,
    "duration_secs": 1500,
    "created_at": 1766999100000,
    "server_time": 1767000000000,
    "time_left_secs": 600
  },
  "raid_state": {
    "seq": 9,
    "source": 1,
    "source_name": "Alpha",
    "ts": 1767000000000,
    "data": {
      "time_left": 600.0,
      "phase": "live",
      "extractions": [
        {
          "id": "MID_LEVELS_HELIPAD",
          "label": "MID-LEVELS HELIPAD",
          "state": "open",
          "countdown": 45.0,
          "signal_smoke": true,
          "smoke_color": "green"
        }
      ],
      "drops": [
        {
          "id": 4,
          "owner_id": 2,
          "owner_name": "Bravo",
          "pos": [1.0, 2.0, 3.0],
          "credits": 250,
          "items": [{ "id": "smg_mp5", "name": "MP5", "qty": 1, "value": 300 }],
          "claimed_by": null
        }
      ]
    }
  },
  "stash": {
    "player_id": "Player",
    "credits": 1200,
    "revision": 3,
    "items": [{ "id": "rifle_ak", "name": "AK", "qty": 1, "value": 900 }],
    "equipped": ["rifle_ak"],
    "updated_at": 1767000000000
  },
  "gta_state": {
    "seq": 4,
    "source": 1,
    "source_name": "Alpha",
    "pid": "Alpha",
    "sent_at": 1767000000000,
    "data": {
      "heat": 2.0,
      "cash": 14500,
      "reputation": 320,
      "mission_id": "KOWLOON_COURIER",
      "mission_phase": "active",
      "active_event": { "id": "POLICE_SWEEP", "kind": "heat" },
      "players": [{ "id": 1, "name": "Alpha", "pid": "Alpha", "pos": [12.5, 2.0, -8.0] }]
    }
  },
  "mode_state": {
    "seq": 7,
    "mode": "RAID",
    "source": 1,
    "source_name": "Alpha",
    "ts": 1767000000000,
    "data": {}
  }
}
```

- `mode`, `mode_state`: as in protocol 2 (absent for v1 welcomes).
- `raid_session` / `raid_state` / `stash`: v3 only, `null` when not applicable.
  `raid_state` is the latest persisted snapshot; late joiners use it plus
  `raid_session.ends_at - server_time` to line up the shared countdown.
- `gta_state`: v3 only, the latest persisted GTA snapshot or `null` when the
  room has none (always `null` outside a `GTA` room). Late joiners hydrate the
  GTA HUD from it and then follow `gta_state` broadcasts.
- `server_time` is unix milliseconds and may be used to correct client clock
  skew for the raid timer.

## Raid clock

When the first peer creates a `RAID` room the Worker starts a session:

- `duration_secs = 1500` (25 minutes), `started_at` / `ends_at` in unix ms.
- The session is persisted per room and cleared when the room empties.
- The Worker does not run the raid simulation. It only owns the wall clock;
  gameplay reads `RaidSessionNet::time_left_secs(server_time)` and publishes the
  authoritative `raid_state.time_left`.

## `mode_state` (v2, unchanged)

```json
{ "type": "mode_state", "mode": "GUNRACE", "data": { "gunrace": { "players": {} } } }
```

- `data` must be a JSON object of at most 4096 bytes.
- The Worker validates `mode` against the room mode, assigns a monotonic
  `seq`, stamps `source`/`source_name`/`ts`, persists the snapshot per room and
  broadcasts the same frame to every protocol-2+ peer, including the sender.
- Full-snapshot, last-writer-wins: the Worker never merges or simulates.
  Clients that see a lower `seq` must ignore it.
- There is no server authority. Gameplay (in `crates/GTCSA`) owns the rules.

## `raid_state` (client -> server -> all v3 peers)

```json
{
  "type": "raid_state",
  "data": {
    "time_left": 1487.5,
    "phase": "live",
    "extractions": [
      { "id": "STAR_FERRY_PIER_TUNNEL", "state": "closing", "countdown": 12.0, "signal_smoke": true }
    ],
    "drops": [
      {
        "id": 4,
        "owner_id": 2,
        "owner_name": "Bravo",
        "pos": [12.0, 0.0, -8.5],
        "credits": 250,
        "items": [{ "id": "smg_mp5", "qty": 1, "value": 300 }],
        "claimed_by": null
      }
    ]
  }
}
```

Validation performed by the Worker:

- Only accepted in a `RAID` room from a protocol-3 socket.
- `data` must be a JSON object of at most 8192 bytes.
- `time_left`: seconds, `0..86400`. `phase`: `preparing` | `live` |
  `extracted` | `failed` (lowercased).
- `extractions`: at most the three canonical points. `id` must be one of
  `MID_LEVELS_HELIPAD`, `STAR_FERRY_PIER_TUNNEL`, `MTR_EMERGENCY_EXIT`; the
  server overwrites `label` from its registry so clients cannot spoof names.
  `state` is `locked` | `open` | `closing` | `closed`; `countdown` is seconds
  `0..86400`; `signal_smoke` is a boolean; `smoke_color` is a short label.
- `drops`: at most 16 entries. Each needs `pos: [x, y, z]` numbers plus
  numeric `id` / `owner_id` / `credits` and sanitised `items`. `claimed_by` is
  `null` or a network id. A drop stays recoverable while `claimed_by` is null;
  a teammate recovers it by publishing the same snapshot with `claimed_by` set
  to their id.
- Unknown top-level keys and unknown fields on known objects are preserved, so
  gameplay can extend the payload without a protocol bump.

The Worker assigns a monotonic per-room `seq`, stamps `source`, `source_name`
and `ts`, persists the snapshot (so late joiners get it in `welcome`) and
broadcasts it to every protocol-3 peer including the sender. Clients keep the
newest `seq`. Snapshots are cleared when the room empties.

## `gta_state` (client -> server -> all v3 peers)

GTA rooms (1-4 players, protocol 3 only) sync the city HUD with one full
snapshot per update. The payload is opaque JSON to the Worker: it validates the
documented shape, stamps routing metadata and stores it - it never simulates
heat decay, payouts, missions or police response.

```json
{
  "type": "gta_state",
  "data": {
    "heat": 2.0,
    "cash": 14500,
    "reputation": 320,
    "mission_id": "KOWLOON_COURIER",
    "mission_phase": "active",
    "active_event": { "id": "POLICE_SWEEP", "kind": "heat", "timer": 42.0 },
    "players": [
      { "id": 1, "name": "Alpha", "pid": "Alpha", "pos": [12.5, 2.0, -8.0] },
      { "id": 2, "name": "Bravo", "pid": "Bravo", "pos": [-3.0, 1.5, 20.0] }
    ]
  }
}
```

Validation performed by the Worker:

- Only accepted in a `GTA` room from a protocol-3 socket.
- `data` must be a JSON object whose serialised size is at most 8192 bytes.
- `heat`: number `0..100` (`0..5` wanted-star scales pass through unchanged).
- `cash`, `reputation`: numbers `0..1e9`.
- `mission_id`: string, trimmed to 64 chars.
- `mission_phase`: `idle` | `preparing` | `active` | `completed` | `failed`
  (lowercased).
- `active_event`: `null`, a string of at most 64 chars, or an object. Object
  contents are preserved as-is so gameplay can shape events freely.
- `players`: at most 4 entries, each an object with a numeric network `id`.
  Optional `name` (20 chars) and `pid` (32 chars) strings are trimmed, an
  optional `pos: [x, y, z]` must be three finite numbers and is clamped to
  `-1e5..1e5`. Unknown per-player fields are preserved.
- Every field is optional, and unknown top-level keys are preserved, so
  gameplay can extend the snapshot without a protocol bump.
- An invalid field yields `gta_state_invalid`; a payload above the byte cap
  yields `gta_state_too_large`. Neither frame is broadcast or stored.

The broadcast frame is the persisted snapshot plus a `type` discriminator:

```json
{
  "type": "gta_state",
  "seq": 4,
  "source": 1,
  "source_name": "Alpha",
  "pid": "Alpha",
  "sent_at": 1767000000123,
  "data": { "heat": 2.0, "cash": 14500 }
}
```

- `seq` is a monotonic per-room counter; clients drop snapshots with a lower
  `seq`. `source` / `source_name` are the sender's network id and name, `pid`
  is the sender's profile id (the stable key of the player entry it owns), and
  `sent_at` is the Worker receive time in unix ms.
- The Worker persists only the latest snapshot per room and replays it as
  `welcome.gta_state` for late joiners. Snapshots are cleared when the room
  empties, so a reused 4-digit code starts with `gta_state: null`.
- The frame goes to every protocol-3 peer in the room, including the sender.
  `raid_state`, `mode_state` and the stash frames are unaffected inside a GTA
  room.

## Character appearance (v0.2.3, additive on v3)

`CharacterAppearance` is a gameplay type that lives in `crates/GTCSA`. The wire
only carries a fixed **10 byte mirror**, `engine_core::CharacterAppearanceNet`,
so `engine_core` never depends on `GTCSA`. On the wire it is a JSON array of ten
integers:

```json
[1, 4, 3, 6, 9, 2, 1, 3, 2, 1]
```

| Slot | Field | Range | Meaning |
| --- | --- | --- | --- |
| 0 | `version` | `0..1` | layout version, `1` = v0.2.3; `0` is a legacy all-zero array |
| 1 | `base_rig` | `0..8` | `0=Sul, 1=Botty, 2=Ninja, 3=Punk, 4=Swat, 5=Scifi, 6=Runner, 7=TriadGuard, 8=Police` |
| 2 | `skin` | `0..6` | skin tone index |
| 3 | `hair` | `0..8` | hair colour index |
| 4 | `top` | `0..16` | top palette / fabric colourway |
| 5 | `bottom` | `0..12` | bottom palette |
| 6 | `accent` | `0..8` | neon trim / badge / tie |
| 7 | `headwear` | `0..5` | `0=None, 1=BaseballCap, 2=MotorcycleHelmet, 3=RiotHelmet, 4=CyberVisor, 5=Beanie` |
| 8 | `back_gear` | `0..3` | `0=None, 1=CourierBackpack, 2=TacticalSling, 3=ShoulderHolster` |
| 9 | `build` | `0..3` | `0=Lean, 1=Standard, 2=Stocky, 3=Tall` |

The table is `engine_core::APPEARANCE_SLOT_MAX`; the Worker checks the exact
same bounds and rejects anything else, so every relayed array is guaranteed to
deserialize on the Rust side. Appearance travels on two frames:

- `char_select` (client -> server -> all peers), set once per outfit change and
  on join:

```json
{ "type": "char_select", "character": "swat", "appearance": [1, 4, 3, 6, 9, 2, 1, 3, 2, 1] }
```

  The Worker stores it on the peer, so `welcome.peers[]` and `GET /lobby/:code`
  show the current look of every peer (`appearance: null` for peers that never
  sent one). The broadcast frame gains `appearance` only when the sender
  supplied it, so v1/v2 peers keep receiving the old 4 key frame.
- `state` (optional, ignored if absent): a client may repeat its appearance on
  the per-frame state message; the Worker validates and forwards it untouched.

## Vehicle snapshots (v0.2.3, additive on v3)

A player driving a vehicle adds an optional `vehicle` object to the existing
`state` frame. The Worker validates it, then relays the frame to the other
peers exactly as before. `engine_core::NetVehicleState` defaults every field, so
a peer that predates v0.2.3 keeps sending bare `state` frames and a v0.2.2
client ignores the extra key.

```json
{
  "type": "state",
  "pos": [12.5, 0.6, -8.0],
  "vel": [3.0, 0.0, 4.0],
  "yaw": 1.25,
  "hp": 100.0,
  "vehicle": {
    "id": 12,
    "kind": "hk_taxi",
    "position": [12.5, 0.6, -8.0],
    "yaw": 1.25,
    "velocity": [3.0, 0.0, 4.0],
    "hp": 880.0,
    "flags": 5
  }
}
```

| Field | Type | Bounds | Notes |
| --- | --- | --- | --- |
| `id` | integer | `0..65535` | room-stable vehicle id |
| `kind` | string | 32 chars | archetype id owned by gameplay (`hk_taxi`, `minibus_red`, `cyber_coupe`, `delivery_van`, `police_car`, ...); not pinned by the Worker |
| `position` | `[x, y, z]` | `-1e5..1e5` each | chassis position in metres |
| `yaw` | number | `-1e5..1e5` | chassis heading, radians |
| `velocity` | `[x, y, z]` | `-1e5..1e5` each | linear velocity in m/s |
| `hp` | number | `0..1e6` | chassis hit points |
| `flags` | integer | `0..0x1f` | bit field, see below |

`flags` bits (`engine_core::vehicle_flags`): `0x01` engine on, `0x02` siren on,
`0x04` occupied, `0x08` wrecked, `0x10` braking. Bits outside `0x1f` are
reserved and rejected, so the vocabulary can grow without ambiguity.

Validation failures produce `state_invalid` and the frame is **not** broadcast;
the rest of the frame is never altered.

## Vehicle locks (v0.2.3, v3 only)

`LobbyRoom` keeps `vehicle_locks: Map<number, number>` (vehicle id -> peer id) so
two co-op players cannot claim the driver seat of the same car. Locks live in
Durable Object memory: they are session scoped, are **not** persisted, and are
rebuilt by the clients re-claiming after a Durable Object restart or a room
reset. `MAX_VEHICLE_LOCKS` caps the map at 64 vehicles per room.

`vehicle_claim` (client -> server):

```json
{ "type": "vehicle_claim", "vehicle_id": 12, "seat": 0 }
```

- `vehicle_id` integer `0..65535`, `seat` integer `0..7`, default `0` (driver).
- `seat = 0` is a **lock**: granted when the vehicle is free or already held by
  the sender. The sender receives its result frame and the other peers receive
  `vehicle_lock`:

```json
{ "type": "vehicle_claim", "vehicle_id": 12, "seat": 0, "ok": true, "id": 1 }
{ "type": "vehicle_lock", "vehicle_id": 12, "id": 1, "name": "Alpha" }
```

- A second player claiming the same driver seat is refused, and only that
  player sees the denial:

```json
{ "type": "vehicle_claim", "vehicle_id": 12, "seat": 0, "ok": false, "id": 2,
  "holder": 1, "holder_name": "Alpha", "code": "vehicle_locked" }
```

- `seat >= 1` (passenger) is answered with `ok: true` and does **not** touch the
  map: the driver lock already owns the car, so a second player can ride along
  as a passenger and shoot out of the window.

`vehicle_release` (client -> server):

```json
{ "type": "vehicle_release", "vehicle_id": 12 }
```

Releases the caller's own driver seat and broadcasts
`{ "type": "vehicle_unlock", "vehicle_id": 12, "id": 1, "name": "Alpha" }` to the
room. Releasing a seat held by someone else yields the `vehicle_not_holder`
error and changes nothing.

Contract notes:

- Disconnecting releases every seat held by that peer and broadcasts one
  `vehicle_unlock` per released vehicle, so a crashed driver never leaves a car
  permanently claimed.
- Emptied rooms clear the map together with the mode and snapshots, so a reused
  4-digit code starts with no claims.
- `welcome.vehicle_locks` (v3 only) and `GET /lobby/:code` expose the current
  claims as `[{ "vehicle_id": 12, "id": 1, "name": "Alpha" }]`, so a late joiner
  never needs to probe a taken car.
- The Worker does not move vehicles, own physics or arbitrate damage: locks are
  a fairness hint, and gameplay remains authoritative on the owning client.

## Stash vault (v3)

Stash and equipment persistence lives in a second Durable Object,
`PlayerVault`, one instance per `pid`, backed by the SQLite storage engine
(`wrangler.toml` migration `v2`). The lobby Worker proxies reads and writes;
the Rust client never talks to the vault directly.

### `stash` frames (server -> client)

Emitted on join (`welcome.stash`), after `stash_load`, after a successful
`stash_save`, after an extraction payout, and on conflicts:

```json
{ "type": "stash", "player_id": "Player", "credits": 1200, "revision": 3,
  "items": [], "equipped": ["rifle_ak"], "updated_at": 1767000000000 }
```

A stale save produces:

```json
{ "type": "stash_conflict", "player_id": "Player", "credits": 1200,
  "revision": 4, "items": [], "equipped": [] }
```

### `stash_load` / `stash_save` (client -> server)

```json
{ "type": "stash_load" }
```

```json
{ "type": "stash_save", "revision": 3, "credits": 1200,
  "items": [{ "id": "rifle_ak", "name": "AK", "qty": 1, "value": 900 }],
  "equipped": ["rifle_ak"] }
```

- `revision` is optimistic concurrency: it must equal the revision last
  received from the Worker. On success the Worker bumps it and replies with the
  new `stash`; on mismatch it replies `stash_conflict` with the newer server
  copy and changes nothing.
- Limits: credits `0..1e9`, at most 128 stash items (id 64 chars, qty 1..1e6,
  value 0..1e9), at most 16 equipped ids.

### `raid_extract` (client -> server)

```json
{ "type": "raid_extract", "extraction": "MID_LEVELS_HELIPAD",
  "request_id": "3-MID_LEVELS_HELIPAD-12", "credits": 1200,
  "items": [{ "id": "smg_mp5", "name": "MP5", "qty": 1, "value": 300 }] }
```

- Only in a `RAID` room from a protocol-3 socket with a bound `pid`.
- `extraction` must be one of the three canonical ids.
- The vault atomically adds `credits` (clamped to `1e9`) and merges `items`
  by id into the stash, bumps `revision`, and appends to `extract_log`.
- `request_id` makes payout idempotent: replaying the same id returns the
  current stash with `duplicate: true` instead of paying out twice.
- The sender receives a `stash` frame (with `extraction`); teammates receive
  `peer_extracted`:

```json
{ "type": "peer_extracted", "id": 2, "name": "Bravo",
  "extraction": "MID_LEVELS_HELIPAD", "credits": 2400, "duplicate": false }
```

`credits` in `peer_extracted` is the teammate's total stash balance after the
deposit, not the payout amount.

## Errors

HTTP before upgrade: `400` invalid query, `409` mode conflict / room full /
protocol mismatch.

WebSocket `error` frames are non-fatal and only sent to the offending socket:

| `code` | Cause |
| --- | --- |
| `protocol_too_old` | v1 socket sent `mode_state`, or a v<3 socket sent a raid/stash/vehicle frame |
| `mode_unset` | `mode_state` before the room has a mode |
| `mode_mismatch` | `mode_state` payload `mode` differs from the room mode, or a raid/gta frame outside its room |
| `mode_state_invalid` | `data` is not a JSON object |
| `mode_state_too_large` | serialised `data` exceeds 4096 bytes |
| `raid_state_invalid` | raid payload failed validation (unknown extraction id/state, malformed drop, ...) |
| `raid_state_too_large` | serialised raid `data` exceeds 8192 bytes |
| `gta_state_invalid` | GTA payload failed validation (bad heat/cash/reputation, unknown mission phase, malformed player list, ...) |
| `gta_state_too_large` | serialised GTA `data` exceeds 8192 bytes |
| `no_profile` | stash/raid frame from a socket without a bound `pid` |
| `stash_invalid` | `stash_save.revision` is not a non-negative integer |
| `extract_invalid` | unknown `raid_extract.extraction` |
| `vault_unavailable` | the `PlayerVault` Durable Object could not be reached |
| `state_invalid` | a `state` frame carried a malformed `vehicle` snapshot or appearance mirror |
| `char_select_invalid` | `char_select.appearance` is not a 10 byte array inside the slot table |
| `vehicle_invalid` | `vehicle_claim` / `vehicle_release` has an out of range `vehicle_id` or `seat` |
| `vehicle_locked` | not an error frame: the `vehicle_claim` reply with `ok: false` for a taken driver seat |
| `vehicle_not_holder` | `vehicle_release` for a seat the sender does not hold |
| `vehicle_locks_full` | the room already holds `MAX_VEHICLE_LOCKS` (64) driver seats |

## Endpoints

- `GET /health` -> `{ ok, service, protocol: 3 }`
- `GET /lobby/:code` -> mode descriptor, `mode_state`, `raid_session`,
  `raid_state`, `gta_state`, `vehicle_locks`, roster size
- `GET /vault/:pid` -> durable stash record for that profile (debug helper)
- `GET /ws?...` -> WebSocket upgrade

## Integration points

- `engine_core::{RoomMode, RaidSessionNet, RaidStateSnapshot, RaidNetState,
  ExtractionPointNet, ExtractionState, RaidDropNet, StashNet, StashItemNet,
  RAID_MODE_ID, RAID_DURATION_SECS, RAID_EXTRACTIONS}`
- v0.2.3 wire types:
  `engine_core::{CharacterAppearanceNet, APPEARANCE_SLOT_MAX,
  APPEARANCE_SCHEMA_VERSION, APPEARANCE_WIRE_LEN, NetVehicleState,
  vehicle_flags, PeerPresenceNet}`
- `NetClient::connect_raid(...)` / `NetClient::connect_room(..., RoomMode::Raid)`
- `NetClient::send_raid_state(&RaidNetState)`
- `NetClient::send_extract(extraction, credits, &items) -> request_id`
- `NetClient::send_stash_load()` / `NetClient::send_stash_save(&StashNet)`
- `NetInbound::{RaidState, Stash, StashConflict, PeerExtracted}` and the raid
  fields on `NetInbound::Connected`
- Lobby UI: `F7` selects `RAID`; `F4`/`F5`/`F6` keep `GUNRACE` /
  `COOP_SIEGE` / `DEATHMATCH`.

Gameplay rules (which point opens when, smoke color, drop contents, raid
success/failure) are implemented in `crates/GTCSA`, not in this Worker.

The v0.2.3 client wiring (`CharacterAppearance` <-> `CharacterAppearanceNet`,
`vehicle` on `PlayerNetState`, `vehicle_claim` / `vehicle_release` senders) and
the `character_custom` / `vehicles` gameplay modules are separate workstreams.
This Worker and `engine_core::net_protocol` define and enforce the contract
above; a room can be driven with any protocol-3 WebSocket client until the
client wiring lands.

GTA client wiring (`RoomMode::Gta`, a `gta_state` serializer / inbound variant)
is the separate client-side Phase 2a task; this Worker only defines and
enforces the wire contract above. Until that lands, a GTA room can be driven
with any protocol-3 WebSocket client.

## Local verification

```bash
cd workers/gtcsa-sfu
npm install
npm run check        # tsc --noEmit
npm run dev          # http://127.0.0.1:8787
curl http://127.0.0.1:8787/health
curl http://127.0.0.1:8787/lobby/1234
curl http://127.0.0.1:8787/vault/Player
npx wrangler deploy --dry-run
```

`npm run deploy` publishes to the `gtcsa-sfu` Worker. v0.2.1 adds the
`PlayerVault` SQLite Durable Object with migration tag `v2`; the existing `v1`
`LobbyRoom` migration is unchanged and both are additive. GTA needs no new
binding or migration: `gta_state` reuses the `LobbyRoom` Durable Object storage.

Manual GTA smoke against `wrangler dev` (Node 22+ has a global `WebSocket`):

```js
const ws = new WebSocket("ws://127.0.0.1:8787/ws?lobby=4321&name=Alpha&char=sul&v=3&mode=GTA&pid=Alpha");
ws.onmessage = (e) => console.log(e.data);
ws.onopen = () => ws.send(JSON.stringify({ type: "gta_state", data: { heat: 2, cash: 500, mission_phase: "active" } }));
```

Manual v0.2.3 appearance / vehicle smoke (open the car in two tabs to watch the
second claim being refused):

```js
const ws = new WebSocket("ws://127.0.0.1:8787/ws?lobby=4321&name=Alpha&char=swat&v=3&mode=GTA&pid=Alpha");
ws.onmessage = (e) => console.log(e.data);
ws.onopen = () => {
  ws.send(JSON.stringify({ type: "char_select", character: "swat", appearance: [1, 4, 3, 6, 9, 2, 1, 3, 2, 1] }));
  ws.send(JSON.stringify({ type: "state", pos: [0, 0, 0], hp: 100, vehicle: { id: 12, kind: "hk_taxi", position: [0, 0, 0], yaw: 0, velocity: [0, 0, 0], hp: 880, flags: 5 } }));
  ws.send(JSON.stringify({ type: "vehicle_claim", vehicle_id: 12 }));
};
```
