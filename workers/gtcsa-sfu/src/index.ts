import { DurableObject } from "cloudflare:workers";

export interface Env {
  LOBBY_ROOM: DurableObjectNamespace<LobbyRoom>;
  PLAYER_VAULT: DurableObjectNamespace<PlayerVault>;
}

/** Wire protocol version emitted by this Worker for /ws connections. */
const PROTOCOL_VERSION = 3;
/** Oldest client protocol still accepted (legacy state-sync lobby, no modes). */
const MIN_PROTOCOL_VERSION = 1;
/** Protocol that introduced the extraction raid room and the stash channel. */
const RAID_MIN_PROTOCOL = 3;
/** Protocol that introduced the GTA free-roam room and the `gta_state` channel. */
const GTA_MIN_PROTOCOL = 3;
/** Protocol that introduced appearance mirrors, vehicle snapshots and vehicle locks. */
const VEHICLE_MIN_PROTOCOL = 3;

const VALID_CHARS = new Set(["sul", "botty", "ninja", "swat", "scifi", "punk"]);

/** mode_state payloads are opaque to the Worker but bounded. */
const MAX_MODE_STATE_BYTES = 4096;
/** raid_state snapshots carry drops and extraction points; still bounded. */
const MAX_RAID_STATE_BYTES = 8192;
/** gta_state snapshots carry the city-wide GTA HUD state; still bounded. */
const MAX_GTA_STATE_BYTES = 8192;

const ROOM_KEY = "room";
const MODE_STATE_KEY = "mode_state";
const RAID_SESSION_KEY = "raid_session";
const RAID_STATE_KEY = "raid_state";
const GTA_STATE_KEY = "gta_state";

/** 25 minute raid clock, anchored to the Worker's clock. */
const RAID_DURATION_MS = 25 * 60 * 1000;

const MAX_CREDITS = 1_000_000_000;
const MAX_STASH_ITEMS = 128;
const MAX_EXTRACT_ITEMS = 32;
const MAX_EQUIPPED = 16;
const MAX_DROPS = 16;
const MAX_GTA_PLAYERS = 4;
const MAX_GTA_HEAT = 100;
const MAX_GTA_TEXT = 64;

/** v0.2.3 appearance mirror: 10 slots, mirrors `engine_core::APPEARANCE_SLOT_MAX`. */
const APPEARANCE_SLOTS = 10;
const APPEARANCE_SLOT_MAX = [1, 8, 6, 8, 16, 12, 8, 5, 3, 3];
/** v0.2.3 vehicle snapshot bounds. */
const MAX_VEHICLE_ID = 65_535;
const MAX_VEHICLE_KIND = 32;
const MAX_VEHICLE_HP = 1_000_000;
const VEHICLE_FLAG_KNOWN = 0x1f;
const MAX_VEHICLE_SEAT = 7;
/** Upper bound on concurrent driver-seat locks per room. */
const MAX_VEHICLE_LOCKS = 64;

export type ModeId = "DEATHMATCH" | "GUNRACE" | "COOP_SIEGE" | "RAID" | "GTA";

interface ModeDef {
  id: ModeId;
  label: string;
  team_mode: "ffa" | "coop";
  pve: boolean;
  min_players: number;
  max_players: number;
}

/**
 * Room mode registry. GUNRACE / COOP_SIEGE are v0.2 targets, RAID is the v0.2.1
 * 1-4 player extraction room and GTA is the v0.2.2 1-4 player city free-roam
 * room, both protocol 3 only. DEATHMATCH stays as the legacy default so
 * protocol-1 clients keep working. Gameplay rules live in the Rust client, not
 * here.
 */
const MODES: Record<ModeId, ModeDef> = {
  DEATHMATCH: {
    id: "DEATHMATCH",
    label: "DEATHMATCH",
    team_mode: "ffa",
    pve: false,
    min_players: 1,
    max_players: 8,
  },
  GUNRACE: {
    id: "GUNRACE",
    label: "GUN RACE",
    team_mode: "ffa",
    pve: false,
    min_players: 2,
    max_players: 8,
  },
  COOP_SIEGE: {
    id: "COOP_SIEGE",
    label: "COOP SIEGE",
    team_mode: "coop",
    pve: true,
    min_players: 2,
    max_players: 4,
  },
  RAID: {
    id: "RAID",
    label: "RAID",
    team_mode: "coop",
    pve: true,
    min_players: 1,
    max_players: 4,
  },
  GTA: {
    id: "GTA",
    label: "GTA",
    team_mode: "coop",
    pve: true,
    min_players: 1,
    max_players: 4,
  },
};

/** Canonical extraction points; ids must match `engine_core::RAID_EXTRACTIONS`. */
const RAID_EXTRACTIONS: { id: string; label: string }[] = [
  { id: "MID_LEVELS_HELIPAD", label: "MID-LEVELS HELIPAD" },
  { id: "STAR_FERRY_PIER_TUNNEL", label: "STAR FERRY PIER TUNNEL" },
  { id: "MTR_EMERGENCY_EXIT", label: "MTR EMERGENCY EXIT" },
];
const RAID_EXTRACTION_IDS = new Set(RAID_EXTRACTIONS.map((point) => point.id));
const EXTRACTION_STATES = new Set(["locked", "open", "closing", "closed"]);
const RAID_PHASES = new Set(["preparing", "live", "extracted", "failed"]);

/** GTA mission phases; unknown values are rejected so the HUD has one vocabulary. */
const GTA_MISSION_PHASES = new Set(["idle", "preparing", "active", "completed", "failed"]);

interface StoredRoom {
  mode: ModeId;
  created_at: number;
}

interface StoredModeState {
  seq: number;
  mode: ModeId;
  source: number;
  source_name: string;
  ts: number;
  data: Record<string, unknown>;
}

interface StoredRaidSession {
  raid_id: string;
  started_at: number;
  ends_at: number;
  duration_secs: number;
  created_at: number;
}

interface StoredRaidState {
  seq: number;
  source: number;
  source_name: string;
  ts: number;
  data: Record<string, unknown>;
}

/** Persisted GTA snapshot. `pid` and `sent_at` let late joiners order the room. */
interface StoredGtaState {
  seq: number;
  source: number;
  source_name: string;
  pid: string;
  sent_at: number;
  data: Record<string, unknown>;
}

interface PeerMeta {
  id: number;
  name: string;
  character: string;
  /** Negotiated wire protocol; attachments written by v1 Workers lack it. */
  protocol: number;
  /** Stable stash key (protocol 3+); empty for legacy peers. */
  pid: string;
  /** v0.2.3 appearance mirror (10 bytes) reported through `char_select`. */
  appearance?: number[];
  state?: Record<string, unknown>;
}

interface StashItem {
  id: string;
  name: string;
  qty: number;
  value: number;
}

interface StashRecord {
  player_id: string;
  credits: number;
  revision: number;
  items: StashItem[];
  equipped: string[];
  updated_at: number;
}

function parseMode(raw: string | null): ModeId | undefined {
  if (!raw) return undefined;
  const up = raw.trim().toUpperCase();
  if (up === "DEATHMATCH" || up === "GUNRACE" || up === "COOP_SIEGE" || up === "RAID" || up === "GTA") {
    return up;
  }
  return undefined;
}

function parseProtocol(raw: string | null): number | null {
  if (raw === null || raw === "") return MIN_PROTOCOL_VERSION;
  const n = Number(raw);
  if (!Number.isInteger(n) || n < MIN_PROTOCOL_VERSION || n > PROTOCOL_VERSION) {
    return null;
  }
  return n;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function clampInt(value: unknown, min: number, max: number, fallback: number): number {
  if (!isFiniteNumber(value)) return fallback;
  return Math.min(max, Math.max(min, Math.trunc(value)));
}

function clampNumber(value: unknown, min: number, max: number, fallback: number): number {
  if (!isFiniteNumber(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}

function isProfileId(raw: string): boolean {
  return /^[A-Za-z0-9_-]{1,32}$/.test(raw);
}

function sanitizeItem(raw: unknown): StashItem | null {
  if (!isPlainObject(raw)) return null;
  const id = typeof raw.id === "string" ? raw.id.trim().slice(0, 64) : "";
  if (!id) return null;
  const name = typeof raw.name === "string" ? raw.name.trim().slice(0, 64) : "";
  return {
    id,
    name,
    qty: clampInt(raw.qty, 1, 1_000_000, 1),
    value: clampInt(raw.value, 0, MAX_CREDITS, 0),
  };
}

function sanitizeItems(raw: unknown, max: number): StashItem[] {
  if (!Array.isArray(raw)) return [];
  const out: StashItem[] = [];
  for (const entry of raw) {
    const item = sanitizeItem(entry);
    if (item) out.push(item);
    if (out.length >= max) break;
  }
  return out;
}

function sanitizeEquipped(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const out: string[] = [];
  for (const entry of raw) {
    if (typeof entry !== "string") continue;
    const id = entry.trim().slice(0, 64);
    if (id) out.push(id);
    if (out.length >= MAX_EQUIPPED) break;
  }
  return out;
}

function parseStoredItems(raw: unknown): StashItem[] {
  if (typeof raw !== "string") return [];
  try {
    return sanitizeItems(JSON.parse(raw), MAX_STASH_ITEMS);
  } catch {
    return [];
  }
}

function parseStoredEquipped(raw: unknown): string[] {
  if (typeof raw !== "string") return [];
  try {
    return sanitizeEquipped(JSON.parse(raw));
  } catch {
    return [];
  }
}

/**
 * Validates and normalises a `raid_state` payload. Unknown top-level keys are
 * preserved so gameplay can evolve the payload; extraction ids and states are
 * pinned to the canonical registry so clients cannot invent extraction points.
 */
function normalizeRaidData(raw: Record<string, unknown>): { data: Record<string, unknown> } | { error: string } {
  const data: Record<string, unknown> = { ...raw };

  if (data.time_left !== undefined) {
    if (!isFiniteNumber(data.time_left) || data.time_left < 0 || data.time_left > 86_400) {
      return { error: "time_left must be a number of seconds" };
    }
  }
  if (data.phase !== undefined) {
    if (typeof data.phase !== "string" || !RAID_PHASES.has(data.phase.toLowerCase())) {
      return { error: "phase must be preparing, live, extracted or failed" };
    }
    data.phase = data.phase.toLowerCase();
  }
  if (data.extractions !== undefined) {
    if (!Array.isArray(data.extractions) || data.extractions.length > RAID_EXTRACTIONS.length) {
      return { error: "extractions must be an array of at most three points" };
    }
    const points: Record<string, unknown>[] = [];
    for (const entry of data.extractions) {
      if (!isPlainObject(entry) || typeof entry.id !== "string") {
        return { error: "each extraction needs a string id" };
      }
      const canonical = RAID_EXTRACTIONS.find((point) => point.id === entry.id);
      if (!canonical) {
        return { error: `unknown extraction point ${entry.id}` };
      }
      const state = typeof entry.state === "string" ? entry.state.toLowerCase() : "locked";
      if (!EXTRACTION_STATES.has(state)) {
        return { error: `unknown extraction state ${state}` };
      }
      points.push({
        ...entry,
        id: canonical.id,
        label: canonical.label,
        state,
        countdown: clampNumber(entry.countdown, 0, 86_400, 0),
        signal_smoke: entry.signal_smoke === true,
        smoke_color:
          typeof entry.smoke_color === "string" ? entry.smoke_color.trim().slice(0, 16) : "",
      });
    }
    data.extractions = points;
  }
  if (data.drops !== undefined) {
    if (!Array.isArray(data.drops) || data.drops.length > MAX_DROPS) {
      return { error: `drops must be an array of at most ${MAX_DROPS} entries` };
    }
    const drops: Record<string, unknown>[] = [];
    for (const entry of data.drops) {
      if (!isPlainObject(entry)) {
        return { error: "each drop must be an object" };
      }
      const pos = Array.isArray(entry.pos) ? entry.pos : [];
      if (pos.length !== 3 || !pos.every(isFiniteNumber)) {
        return { error: "drop pos must be three numbers" };
      }
      drops.push({
        ...entry,
        id: clampInt(entry.id, 0, 1_000_000, 0),
        owner_id: clampInt(entry.owner_id, 0, 4_294_967_295, 0),
        owner_name: typeof entry.owner_name === "string" ? entry.owner_name.slice(0, 20) : "",
        pos: pos.map((value) => clampNumber(value, -100_000, 100_000, 0)),
        credits: clampInt(entry.credits, 0, MAX_CREDITS, 0),
        items: sanitizeItems(entry.items, MAX_EXTRACT_ITEMS),
        claimed_by:
          entry.claimed_by === null || entry.claimed_by === undefined
            ? null
            : clampInt(entry.claimed_by, 0, 4_294_967_295, 0),
      });
    }
    data.drops = drops;
  }
  return { data };
}

function jsonBytes(value: unknown): number {
  return new TextEncoder().encode(JSON.stringify(value)).length;
}

/**
 * Validates and normalises a `gta_state` payload. The payload stays opaque to
 * the Worker: it only pins the documented HUD fields (heat, cash, reputation,
 * mission_id, mission_phase, active_event, players) and fully preserves
 * unknown keys so gameplay can extend the snapshot without a protocol bump.
 */
function normalizeGtaData(
  raw: Record<string, unknown>
): { data: Record<string, unknown> } | { error: string } {
  const data: Record<string, unknown> = { ...raw };

  if (data.heat !== undefined) {
    if (!isFiniteNumber(data.heat) || data.heat < 0 || data.heat > MAX_GTA_HEAT) {
      return { error: `heat must be a number between 0 and ${MAX_GTA_HEAT}` };
    }
  }
  for (const field of ["cash", "reputation"] as const) {
    const value = data[field];
    if (value === undefined) continue;
    if (!isFiniteNumber(value) || value < 0 || value > MAX_CREDITS) {
      return { error: `${field} must be a number between 0 and ${MAX_CREDITS}` };
    }
  }
  if (data.mission_id !== undefined) {
    if (typeof data.mission_id !== "string") {
      return { error: "mission_id must be a string" };
    }
    data.mission_id = data.mission_id.trim().slice(0, MAX_GTA_TEXT);
  }
  if (data.mission_phase !== undefined) {
    if (typeof data.mission_phase !== "string") {
      return { error: "mission_phase must be a string" };
    }
    const phase = data.mission_phase.trim().toLowerCase();
    if (!GTA_MISSION_PHASES.has(phase)) {
      return { error: "mission_phase must be idle, preparing, active, completed or failed" };
    }
    data.mission_phase = phase;
  }
  if (data.active_event !== undefined && data.active_event !== null) {
    if (typeof data.active_event === "string") {
      data.active_event = data.active_event.trim().slice(0, MAX_GTA_TEXT);
    } else if (!isPlainObject(data.active_event)) {
      return { error: "active_event must be null, a string or an object" };
    }
  }
  if (data.players !== undefined) {
    if (!Array.isArray(data.players) || data.players.length > MAX_GTA_PLAYERS) {
      return { error: `players must be an array of at most ${MAX_GTA_PLAYERS} entries` };
    }
    const players: Record<string, unknown>[] = [];
    for (const entry of data.players) {
      if (!isPlainObject(entry) || !isFiniteNumber(entry.id)) {
        return { error: "each player needs a numeric network id" };
      }
      const player: Record<string, unknown> = {
        ...entry,
        id: clampInt(entry.id, 0, 4_294_967_295, 0),
      };
      if (entry.name !== undefined) {
        player.name = typeof entry.name === "string" ? entry.name.slice(0, 20) : "";
      }
      if (entry.pid !== undefined) {
        player.pid = typeof entry.pid === "string" ? entry.pid.slice(0, 32) : "";
      }
      if (entry.pos !== undefined) {
        const pos = Array.isArray(entry.pos) ? entry.pos : [];
        if (pos.length !== 3 || !pos.every(isFiniteNumber)) {
          return { error: "player pos must be three numbers" };
        }
        player.pos = pos.map((value) => clampNumber(value, -100_000, 100_000, 0));
      }
      players.push(player);
    }
    data.players = players;
  }
  return { data };
}

/**
 * Validates the v0.2.3 appearance mirror. Slot 0 is the layout version, slots
 * 1..9 are the character selectors; the table mirrors
 * `engine_core::APPEARANCE_SLOT_MAX`, so anything relayed here is guaranteed to
 * deserialize on the Rust side. Returns the normalised 10 byte array or `null`.
 */
function sanitizeAppearance(raw: unknown): number[] | null {
  if (!Array.isArray(raw) || raw.length !== APPEARANCE_SLOTS) return null;
  const slots: number[] = [];
  for (let i = 0; i < APPEARANCE_SLOTS; i += 1) {
    const value = raw[i];
    if (!isFiniteNumber(value) || !Number.isInteger(value)) return null;
    if (value < 0 || value > APPEARANCE_SLOT_MAX[i]) return null;
    slots.push(value);
  }
  return slots;
}

/**
 * Validates a `vehicle` payload (`engine_core::NetVehicleState`). Every field
 * is optional, so a peer that predates v0.2.3 keeps sending bare `state`
 * frames; unknown keys are preserved so gameplay can extend the snapshot
 * without a protocol bump.
 */
function normalizeVehicleState(
  raw: unknown
): { vehicle: Record<string, unknown> } | { error: string } {
  if (!isPlainObject(raw)) return { error: "vehicle must be an object" };
  const vehicle: Record<string, unknown> = { ...raw };

  if (raw.id !== undefined) {
    if (!isFiniteNumber(raw.id) || !Number.isInteger(raw.id) || raw.id < 0 || raw.id > MAX_VEHICLE_ID) {
      return { error: `vehicle id must be an integer between 0 and ${MAX_VEHICLE_ID}` };
    }
    vehicle.id = raw.id;
  }
  if (raw.kind !== undefined) {
    if (typeof raw.kind !== "string") return { error: "vehicle kind must be a string" };
    vehicle.kind = raw.kind.trim().slice(0, MAX_VEHICLE_KIND);
  }
  for (const field of ["position", "velocity"] as const) {
    if (raw[field] === undefined) continue;
    const value = Array.isArray(raw[field]) ? raw[field] : [];
    if (value.length !== 3 || !value.every(isFiniteNumber)) {
      return { error: `vehicle ${field} must be three numbers` };
    }
    vehicle[field] = value.map((entry) => clampNumber(entry, -100_000, 100_000, 0));
  }
  if (raw.yaw !== undefined) {
    if (!isFiniteNumber(raw.yaw)) return { error: "vehicle yaw must be a number" };
    vehicle.yaw = clampNumber(raw.yaw, -100_000, 100_000, 0);
  }
  if (raw.hp !== undefined) {
    if (!isFiniteNumber(raw.hp)) return { error: "vehicle hp must be a number" };
    vehicle.hp = clampNumber(raw.hp, 0, MAX_VEHICLE_HP, 0);
  }
  if (raw.flags !== undefined) {
    if (!isFiniteNumber(raw.flags)) return { error: "vehicle flags must be a number" };
    const flags = Math.trunc(raw.flags);
    if (flags < 0 || flags > 255 || (flags & ~VEHICLE_FLAG_KNOWN) !== 0) {
      return { error: "vehicle flags must be a bit field inside 0x1f" };
    }
    vehicle.flags = flags;
  }
  return { vehicle };
}

/**
 * Validates the additive parts of a player `state` frame. Everything else is
 * forwarded untouched, so protocol v1/v2 frames stay byte-compatible.
 */
function normalizeStateFrame(
  raw: Record<string, unknown>
): { frame: Record<string, unknown> } | { error: string } {
  const frame: Record<string, unknown> = { ...raw };

  if (raw.vehicle !== undefined && raw.vehicle !== null) {
    const normalized = normalizeVehicleState(raw.vehicle);
    if ("error" in normalized) return { error: normalized.error };
    frame.vehicle = normalized.vehicle;
  }
  if (raw.appearance !== undefined && raw.appearance !== null) {
    const appearance = sanitizeAppearance(raw.appearance);
    if (!appearance) {
      return { error: "appearance must be a 10 byte array inside the slot table" };
    }
    frame.appearance = appearance;
  }
  return { frame };
}

export class LobbyRoom extends DurableObject<Env> {
  private nextId = 1;
  private peers = new Map<WebSocket, PeerMeta>();
  private roomMode: ModeId | null = null;
  private modeState: StoredModeState | null = null;
  private modeStateSeq = 0;
  private raidSession: StoredRaidSession | null = null;
  private raidState: StoredRaidState | null = null;
  private raidStateSeq = 0;
  private gtaState: StoredGtaState | null = null;
  private gtaStateSeq = 0;
  /** v0.2.3 driver-seat ownership: vehicle id -> peer id. Session scoped. */
  private vehicleLocks = new Map<number, number>();

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // Restore durable room mode, mode_state and raid snapshots before serving.
    this.ctx.blockConcurrencyWhile(async () => {
      const room = await this.ctx.storage.get<StoredRoom>(ROOM_KEY);
      if (room) {
        this.roomMode = room.mode;
      }
      const modeSnapshot = await this.ctx.storage.get<StoredModeState>(MODE_STATE_KEY);
      if (modeSnapshot) {
        this.modeState = modeSnapshot;
        this.modeStateSeq = modeSnapshot.seq;
      }
      const raidSession = await this.ctx.storage.get<StoredRaidSession>(RAID_SESSION_KEY);
      if (raidSession) {
        this.raidSession = raidSession;
      }
      const raidSnapshot = await this.ctx.storage.get<StoredRaidState>(RAID_STATE_KEY);
      if (raidSnapshot) {
        this.raidState = raidSnapshot;
        this.raidStateSeq = raidSnapshot.seq;
      }
      const gtaSnapshot = await this.ctx.storage.get<StoredGtaState>(GTA_STATE_KEY);
      if (gtaSnapshot) {
        this.gtaState = gtaSnapshot;
        this.gtaStateSeq = gtaSnapshot.seq;
      }
    });
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/info") {
      return this.infoResponse(url);
    }

    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const name = (url.searchParams.get("name") || "").trim().slice(0, 20);
    const charRaw = (url.searchParams.get("char") || "").trim().toLowerCase();
    const lobby = url.searchParams.get("lobby") || "0000";

    if (!name) {
      return new Response("Username is required", { status: 400 });
    }
    if (!VALID_CHARS.has(charRaw)) {
      return new Response("Character must be sul, botty, ninja, swat, scifi, or punk", { status: 400 });
    }

    const protocol = parseProtocol(url.searchParams.get("v"));
    if (protocol === null) {
      return new Response(
        `Unsupported protocol version (this Worker speaks v${MIN_PROTOCOL_VERSION}..v${PROTOCOL_VERSION})`,
        { status: 400, headers: { "X-GTCSA-Protocol": String(PROTOCOL_VERSION) } }
      );
    }

    const requestedMode = protocol >= 2 ? parseMode(url.searchParams.get("mode")) : undefined;
    if (protocol >= 2 && url.searchParams.get("mode") && !requestedMode) {
      return new Response("Mode must be DEATHMATCH, GUNRACE, COOP_SIEGE, RAID, or GTA", {
        status: 400,
        headers: { "X-GTCSA-Protocol": String(PROTOCOL_VERSION) },
      });
    }
    if (requestedMode === "RAID" && protocol < RAID_MIN_PROTOCOL) {
      return new Response(`RAID rooms require protocol ${RAID_MIN_PROTOCOL}`, {
        status: 400,
        headers: { "X-GTCSA-Protocol": String(PROTOCOL_VERSION) },
      });
    }
    if (requestedMode === "GTA" && protocol < GTA_MIN_PROTOCOL) {
      return new Response(`GTA rooms require protocol ${GTA_MIN_PROTOCOL}`, {
        status: 400,
        headers: { "X-GTCSA-Protocol": String(PROTOCOL_VERSION) },
      });
    }

    // Stable stash key: explicit `pid` (v3) or the sanitised lobby username.
    let pid = "";
    if (protocol >= RAID_MIN_PROTOCOL) {
      const rawPid = (url.searchParams.get("pid") || name).trim();
      if (!isProfileId(rawPid)) {
        return new Response("Profile id must be 1-32 chars of [A-Za-z0-9_-]", { status: 400 });
      }
      pid = rawPid;
    }

    this.syncPeersFromRuntime();

    let mode: ModeId;
    if (this.roomMode) {
      if (this.roomMode === "RAID" && protocol < RAID_MIN_PROTOCOL) {
        return new Response(`Room ${lobby} is a RAID room; protocol ${RAID_MIN_PROTOCOL} required`, {
          status: 409,
        });
      }
      if (this.roomMode === "GTA" && protocol < GTA_MIN_PROTOCOL) {
        return new Response(`Room ${lobby} is a GTA room; protocol ${GTA_MIN_PROTOCOL} required`, {
          status: 409,
        });
      }
      if (requestedMode && requestedMode !== this.roomMode) {
        return new Response(`Room is already in ${this.roomMode} mode`, { status: 409 });
      }
      mode = this.roomMode;
    } else {
      mode = requestedMode ?? "DEATHMATCH";
      this.roomMode = mode;
      this.modeState = null;
      this.modeStateSeq = 0;
      this.raidState = null;
      this.raidStateSeq = 0;
      this.raidSession = null;
      this.gtaState = null;
      this.gtaStateSeq = 0;
      this.vehicleLocks.clear();
      const stored: StoredRoom = { mode, created_at: Date.now() };
      await this.ctx.storage.put(ROOM_KEY, stored);
    }

    const def = MODES[mode];
    if (this.peers.size >= def.max_players) {
      return new Response(`Lobby full (${def.max_players} players max for ${mode})`, {
        status: 409,
      });
    }

    if (mode === "RAID") {
      await this.ensureRaidSession();
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);

    const id = this.nextId++;
    const meta: PeerMeta = { id, name, character: charRaw, protocol, pid };
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(meta);
    this.peers.set(server, meta);

    const existingPeers = Array.from(this.peers.entries())
      .filter(([ws]) => ws !== server)
      .map(([, p]) => ({
        id: p.id,
        name: p.name,
        character: p.character,
        appearance: p.appearance ?? null,
        state: p.state ?? null,
      }));

    const welcome: Record<string, unknown> = {
      type: "welcome",
      protocol,
      id,
      lobby,
      name,
      character: charRaw,
      peers: existingPeers,
    };
    if (protocol >= 2) {
      welcome.mode = this.modeDescriptor(mode);
      welcome.mode_state = this.modeState;
    }
    if (protocol >= RAID_MIN_PROTOCOL) {
      welcome.pid = pid;
      welcome.server_time = Date.now();
      welcome.raid_session = this.raidSession ? this.raidSessionView() : null;
      welcome.raid_state = this.raidState;
      welcome.gta_state = this.gtaState;
      welcome.stash = pid ? await this.loadStash(pid) : null;
    }
    if (protocol >= VEHICLE_MIN_PROTOCOL) {
      welcome.vehicle_locks = this.vehicleLockView();
    }

    server.send(JSON.stringify(welcome));

    this.broadcast(
      {
        type: "peer_join",
        id,
        name,
        character: charRaw,
      },
      server
    );

    return new Response(null, { status: 101, webSocket: client });
  }

  private infoResponse(url: URL): Response {
    const roster = Array.from(this.peers.values()).map((p) => ({
      id: p.id,
      name: p.name,
      character: p.character,
      protocol: p.protocol,
      appearance: p.appearance ?? null,
    }));
    return Response.json({
      service: "gtcsa-sfu",
      protocol: PROTOCOL_VERSION,
      lobby: url.searchParams.get("lobby"),
      mode: this.roomMode ? this.modeDescriptor(this.roomMode) : null,
      mode_state: this.modeState,
      raid_session: this.raidSession ? this.raidSessionView() : null,
      raid_state: this.raidState,
      gta_state: this.gtaState,
      vehicle_locks: this.vehicleLockView(),
      count: roster.length,
      peers: roster,
    });
  }

  /** Current driver-seat locks, readable by `/info` and late joiners. */
  private vehicleLockView(): { vehicle_id: number; id: number; name: string }[] {
    const byId = new Map<number, string>();
    for (const peer of this.peers.values()) {
      byId.set(peer.id, peer.name);
    }
    return Array.from(this.vehicleLocks.entries())
      .map(([vehicleId, peerId]) => ({
        vehicle_id: vehicleId,
        id: peerId,
        name: byId.get(peerId) ?? "",
      }))
      .sort((a, b) => a.vehicle_id - b.vehicle_id);
  }

  private modeDescriptor(mode: ModeId): ModeDef & { player_count: number } {
    return { ...MODES[mode], player_count: this.peers.size };
  }

  private raidSessionView(): Record<string, unknown> | null {
    if (!this.raidSession) return null;
    const now = Date.now();
    return {
      ...this.raidSession,
      server_time: now,
      time_left_secs: Math.max(0, (this.raidSession.ends_at - now) / 1000),
    };
  }

  private async ensureRaidSession(): Promise<StoredRaidSession> {
    if (this.raidSession) return this.raidSession;
    const now = Date.now();
    const session: StoredRaidSession = {
      raid_id: crypto.randomUUID(),
      started_at: now,
      ends_at: now + RAID_DURATION_MS,
      duration_secs: Math.floor(RAID_DURATION_MS / 1000),
      created_at: now,
    };
    this.raidSession = session;
    await this.ctx.storage.put(RAID_SESSION_KEY, session);
    return session;
  }

  private syncPeersFromRuntime() {
    for (const ws of this.ctx.getWebSockets()) {
      if (!this.peers.has(ws)) {
        const att = ws.deserializeAttachment() as PeerMeta | null;
        if (att) {
          const meta: PeerMeta = { ...att, pid: att.pid ?? "" };
          this.peers.set(ws, meta);
          if (att.id >= this.nextId) {
            this.nextId = att.id + 1;
          }
        }
      }
    }
  }

  private broadcast(msg: Record<string, unknown>, exclude?: WebSocket) {
    const raw = JSON.stringify(msg);
    for (const ws of this.ctx.getWebSockets()) {
      if (ws === exclude) continue;
      try {
        ws.send(raw);
      } catch {
        // Socket closing
      }
    }
  }

  private sendTo(ws: WebSocket, msg: Record<string, unknown>) {
    try {
      ws.send(JSON.stringify(msg));
    } catch {
      // Socket closing
    }
  }

  /** mode_state is protocol-2 only: v1 clients cannot interpret it. */
  private broadcastModeState(snapshot: StoredModeState) {
    const raw = JSON.stringify({ type: "mode_state", ...snapshot });
    for (const ws of this.ctx.getWebSockets()) {
      const meta = this.peers.get(ws);
      if (!meta || (meta.protocol ?? 1) < 2) continue;
      try {
        ws.send(raw);
      } catch {
        // Socket closing
      }
    }
  }

  /** raid_state is protocol-3 only. */
  private broadcastRaidState(snapshot: StoredRaidState) {
    const raw = JSON.stringify({ type: "raid_state", ...snapshot });
    for (const ws of this.ctx.getWebSockets()) {
      const meta = this.peers.get(ws);
      if (!meta || (meta.protocol ?? 1) < RAID_MIN_PROTOCOL) continue;
      try {
        ws.send(raw);
      } catch {
        // Socket closing
      }
    }
  }

  /** gta_state is protocol-3 only. */
  private broadcastGtaState(snapshot: StoredGtaState) {
    const raw = JSON.stringify({ type: "gta_state", ...snapshot });
    for (const ws of this.ctx.getWebSockets()) {
      const meta = this.peers.get(ws);
      if (!meta || (meta.protocol ?? 1) < GTA_MIN_PROTOCOL) continue;
      try {
        ws.send(raw);
      } catch {
        // Socket closing
      }
    }
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
    this.syncPeersFromRuntime();
    const meta = this.peers.get(ws);
    if (!meta || typeof message !== "string") return;

    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(message);
    } catch {
      return;
    }

    const msgType = parsed.type;
    if (msgType === "mode_state") {
      await this.handleModeState(ws, meta, parsed);
    } else if (msgType === "raid_state") {
      await this.handleRaidState(ws, meta, parsed);
    } else if (msgType === "gta_state") {
      await this.handleGtaState(ws, meta, parsed);
    } else if (msgType === "stash_load") {
      await this.handleStashLoad(ws, meta);
    } else if (msgType === "stash_save") {
      await this.handleStashSave(ws, meta, parsed);
    } else if (msgType === "raid_extract") {
      await this.handleRaidExtract(ws, meta, parsed);
    } else if (msgType === "state") {
      const normalized = normalizeStateFrame(parsed);
      if ("error" in normalized) {
        this.sendTo(ws, {
          type: "error",
          code: "state_invalid",
          message: normalized.error,
        });
        return;
      }
      meta.state = normalized.frame;
      this.broadcast(
        {
          ...normalized.frame,
          type: "state",
          id: meta.id,
          name: meta.name,
          character: meta.character,
        },
        ws
      );
    } else if (msgType === "char_select") {
      const ch = String(parsed.character || "").toLowerCase();
      if (VALID_CHARS.has(ch)) {
        const frame: Record<string, unknown> = {
          type: "char_select",
          id: meta.id,
          name: meta.name,
          character: ch,
        };
        if (parsed.appearance !== undefined && parsed.appearance !== null) {
          const appearance = sanitizeAppearance(parsed.appearance);
          if (!appearance) {
            this.sendTo(ws, {
              type: "error",
              code: "char_select_invalid",
              message: "appearance must be a 10 byte array inside the slot table",
            });
            return;
          }
          meta.appearance = appearance;
          frame.appearance = appearance;
        }
        meta.character = ch;
        ws.serializeAttachment(meta);
        this.broadcast(frame);
      }
    } else if (msgType === "vehicle_claim") {
      this.handleVehicleClaim(ws, meta, parsed);
    } else if (msgType === "vehicle_release") {
      this.handleVehicleRelease(ws, meta, parsed);
    } else if (msgType === "fire" || msgType === "hit" || msgType === "respawn") {
      this.broadcast(
        {
          ...parsed,
          id: meta.id,
          name: meta.name,
        },
        ws
      );
    }
  }

  private async handleModeState(
    ws: WebSocket,
    meta: PeerMeta,
    parsed: Record<string, unknown>
  ) {
    if ((meta.protocol ?? 1) < 2) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: "mode_state requires protocol 2",
      });
      return;
    }
    if (!this.roomMode) {
      this.sendTo(ws, {
        type: "error",
        code: "mode_unset",
        message: "Room has no active mode",
      });
      return;
    }
    const msgMode = parseMode(typeof parsed.mode === "string" ? parsed.mode : null);
    if (msgMode !== this.roomMode) {
      this.sendTo(ws, {
        type: "error",
        code: "mode_mismatch",
        message: `Room mode is ${this.roomMode}`,
      });
      return;
    }
    if (!isPlainObject(parsed.data)) {
      this.sendTo(ws, {
        type: "error",
        code: "mode_state_invalid",
        message: "data must be a JSON object",
      });
      return;
    }
    const encoded = JSON.stringify(parsed.data);
    if (new TextEncoder().encode(encoded).length > MAX_MODE_STATE_BYTES) {
      this.sendTo(ws, {
        type: "error",
        code: "mode_state_too_large",
        message: `data exceeds ${MAX_MODE_STATE_BYTES} bytes`,
      });
      return;
    }

    this.modeStateSeq += 1;
    const snapshot: StoredModeState = {
      seq: this.modeStateSeq,
      mode: this.roomMode,
      source: meta.id,
      source_name: meta.name,
      ts: Date.now(),
      data: parsed.data,
    };
    this.modeState = snapshot;
    await this.ctx.storage.put(MODE_STATE_KEY, snapshot);
    this.broadcastModeState(snapshot);
  }

  /** Raid snapshot relay: 25 min clock, extraction points, signal smoke, drops. */
  private async handleRaidState(
    ws: WebSocket,
    meta: PeerMeta,
    parsed: Record<string, unknown>
  ) {
    if ((meta.protocol ?? 1) < RAID_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `raid_state requires protocol ${RAID_MIN_PROTOCOL}`,
      });
      return;
    }
    if (this.roomMode !== "RAID") {
      this.sendTo(ws, {
        type: "error",
        code: "mode_mismatch",
        message: "raid_state requires a RAID room",
      });
      return;
    }
    if (!isPlainObject(parsed.data)) {
      this.sendTo(ws, {
        type: "error",
        code: "raid_state_invalid",
        message: "data must be a JSON object",
      });
      return;
    }
    const normalized = normalizeRaidData(parsed.data);
    if ("error" in normalized) {
      this.sendTo(ws, {
        type: "error",
        code: "raid_state_invalid",
        message: normalized.error,
      });
      return;
    }
    if (jsonBytes(normalized.data) > MAX_RAID_STATE_BYTES) {
      this.sendTo(ws, {
        type: "error",
        code: "raid_state_too_large",
        message: `data exceeds ${MAX_RAID_STATE_BYTES} bytes`,
      });
      return;
    }

    this.raidStateSeq += 1;
    const snapshot: StoredRaidState = {
      seq: this.raidStateSeq,
      source: meta.id,
      source_name: meta.name,
      ts: Date.now(),
      data: normalized.data,
    };
    this.raidState = snapshot;
    await this.ctx.storage.put(RAID_STATE_KEY, snapshot);
    this.broadcastRaidState(snapshot);
  }

  /** GTA snapshot relay: heat, cash, reputation, mission and per-player state. */
  private async handleGtaState(
    ws: WebSocket,
    meta: PeerMeta,
    parsed: Record<string, unknown>
  ) {
    if ((meta.protocol ?? 1) < GTA_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `gta_state requires protocol ${GTA_MIN_PROTOCOL}`,
      });
      return;
    }
    if (this.roomMode !== "GTA") {
      this.sendTo(ws, {
        type: "error",
        code: "mode_mismatch",
        message: "gta_state requires a GTA room",
      });
      return;
    }
    if (!isPlainObject(parsed.data)) {
      this.sendTo(ws, {
        type: "error",
        code: "gta_state_invalid",
        message: "data must be a JSON object",
      });
      return;
    }
    const normalized = normalizeGtaData(parsed.data);
    if ("error" in normalized) {
      this.sendTo(ws, {
        type: "error",
        code: "gta_state_invalid",
        message: normalized.error,
      });
      return;
    }
    if (jsonBytes(normalized.data) > MAX_GTA_STATE_BYTES) {
      this.sendTo(ws, {
        type: "error",
        code: "gta_state_too_large",
        message: `data exceeds ${MAX_GTA_STATE_BYTES} bytes`,
      });
      return;
    }

    this.gtaStateSeq += 1;
    const snapshot: StoredGtaState = {
      seq: this.gtaStateSeq,
      source: meta.id,
      source_name: meta.name,
      pid: meta.pid,
      sent_at: Date.now(),
      data: normalized.data,
    };
    this.gtaState = snapshot;
    await this.ctx.storage.put(GTA_STATE_KEY, snapshot);
    this.broadcastGtaState(snapshot);
  }

  /**
   * Driver-seat claim. The first protocol-3 peer to claim a vehicle owns its
   * driver seat until it releases the seat or disconnects. Passenger seats
   * (`seat >= 1`) are not locked: the driver lock already owns the car.
   */
  private handleVehicleClaim(ws: WebSocket, meta: PeerMeta, parsed: Record<string, unknown>) {
    if ((meta.protocol ?? 1) < VEHICLE_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `vehicle_claim requires protocol ${VEHICLE_MIN_PROTOCOL}`,
      });
      return;
    }
    const vehicleId = parsed.vehicle_id;
    if (
      !isFiniteNumber(vehicleId) ||
      !Number.isInteger(vehicleId) ||
      vehicleId < 0 ||
      vehicleId > MAX_VEHICLE_ID
    ) {
      this.sendTo(ws, {
        type: "error",
        code: "vehicle_invalid",
        message: `vehicle_id must be an integer between 0 and ${MAX_VEHICLE_ID}`,
      });
      return;
    }
    const seat = parsed.seat === undefined ? 0 : parsed.seat;
    if (!isFiniteNumber(seat) || !Number.isInteger(seat) || seat < 0 || seat > MAX_VEHICLE_SEAT) {
      this.sendTo(ws, {
        type: "error",
        code: "vehicle_invalid",
        message: `seat must be an integer between 0 and ${MAX_VEHICLE_SEAT}`,
      });
      return;
    }

    if (seat !== 0) {
      this.sendTo(ws, {
        type: "vehicle_claim",
        vehicle_id: vehicleId,
        seat,
        ok: true,
        id: meta.id,
      });
      return;
    }

    const holder = this.vehicleLocks.get(vehicleId);
    if (holder !== undefined && holder !== meta.id) {
      const holderName =
        Array.from(this.peers.values()).find((peer) => peer.id === holder)?.name ?? "";
      this.sendTo(ws, {
        type: "vehicle_claim",
        vehicle_id: vehicleId,
        seat: 0,
        ok: false,
        id: meta.id,
        holder,
        holder_name: holderName,
        code: "vehicle_locked",
      });
      return;
    }
    if (holder === undefined) {
      if (this.vehicleLocks.size >= MAX_VEHICLE_LOCKS) {
        this.sendTo(ws, {
          type: "error",
          code: "vehicle_locks_full",
          message: `at most ${MAX_VEHICLE_LOCKS} vehicles can be claimed at once`,
        });
        return;
      }
      this.vehicleLocks.set(vehicleId, meta.id);
      this.broadcast({ type: "vehicle_lock", vehicle_id: vehicleId, id: meta.id, name: meta.name }, ws);
    }
    this.sendTo(ws, {
      type: "vehicle_claim",
      vehicle_id: vehicleId,
      seat: 0,
      ok: true,
      id: meta.id,
    });
  }

  /** Releases a driver-seat lock owned by the sender. */
  private handleVehicleRelease(ws: WebSocket, meta: PeerMeta, parsed: Record<string, unknown>) {
    if ((meta.protocol ?? 1) < VEHICLE_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `vehicle_release requires protocol ${VEHICLE_MIN_PROTOCOL}`,
      });
      return;
    }
    const vehicleId = parsed.vehicle_id;
    if (
      !isFiniteNumber(vehicleId) ||
      !Number.isInteger(vehicleId) ||
      vehicleId < 0 ||
      vehicleId > MAX_VEHICLE_ID
    ) {
      this.sendTo(ws, {
        type: "error",
        code: "vehicle_invalid",
        message: `vehicle_id must be an integer between 0 and ${MAX_VEHICLE_ID}`,
      });
      return;
    }
    if (this.vehicleLocks.get(vehicleId) !== meta.id) {
      this.sendTo(ws, {
        type: "error",
        code: "vehicle_not_holder",
        message: "You do not hold that driver seat",
      });
      return;
    }
    this.vehicleLocks.delete(vehicleId);
    this.broadcast({ type: "vehicle_unlock", vehicle_id: vehicleId, id: meta.id, name: meta.name });
  }

  /** Drops every lock held by a leaving peer so the seat becomes claimable. */
  private releaseVehicleLocks(peerId: number, exclude?: WebSocket) {
    for (const [vehicleId, holder] of Array.from(this.vehicleLocks.entries())) {
      if (holder !== peerId) continue;
      this.vehicleLocks.delete(vehicleId);
      this.broadcast({ type: "vehicle_unlock", vehicle_id: vehicleId, id: peerId }, exclude);
    }
  }

  private vault(pid: string) {
    return this.env.PLAYER_VAULT.get(this.env.PLAYER_VAULT.idFromName(pid));
  }

  private async vaultRequest(pid: string, path: string, body?: unknown): Promise<unknown | null> {
    try {
      const res = await this.vault(pid).fetch(
        new Request(`https://vault.internal${path}?pid=${encodeURIComponent(pid)}`, {
          method: body === undefined ? "GET" : "POST",
          headers: body === undefined ? undefined : { "content-type": "application/json" },
          body: body === undefined ? undefined : JSON.stringify(body),
        })
      );
      if (!res.ok) return null;
      return await res.json();
    } catch {
      return null;
    }
  }

  private async loadStash(pid: string): Promise<StashRecord | null> {
    const record = await this.vaultRequest(pid, "/load");
    return record ? (record as StashRecord) : null;
  }

  private async handleStashLoad(ws: WebSocket, meta: PeerMeta) {
    if ((meta.protocol ?? 1) < RAID_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `stash requires protocol ${RAID_MIN_PROTOCOL}`,
      });
      return;
    }
    if (!meta.pid) {
      this.sendTo(ws, { type: "error", code: "no_profile", message: "No stash profile bound" });
      return;
    }
    const stash = await this.loadStash(meta.pid);
    if (!stash) {
      this.sendTo(ws, {
        type: "error",
        code: "vault_unavailable",
        message: "Stash storage is unavailable",
      });
      return;
    }
    this.sendTo(ws, { type: "stash", ...stash });
  }

  private async handleStashSave(
    ws: WebSocket,
    meta: PeerMeta,
    parsed: Record<string, unknown>
  ) {
    if ((meta.protocol ?? 1) < RAID_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `stash requires protocol ${RAID_MIN_PROTOCOL}`,
      });
      return;
    }
    if (!meta.pid) {
      this.sendTo(ws, { type: "error", code: "no_profile", message: "No stash profile bound" });
      return;
    }
    if (!isFiniteNumber(parsed.revision) || parsed.revision < 0) {
      this.sendTo(ws, {
        type: "error",
        code: "stash_invalid",
        message: "revision must be a non-negative integer",
      });
      return;
    }
    if (
      !isFiniteNumber(parsed.credits) ||
      parsed.credits < 0 ||
      !Array.isArray(parsed.items) ||
      !Array.isArray(parsed.equipped)
    ) {
      this.sendTo(ws, {
        type: "error",
        code: "stash_invalid",
        message: "credits, items and equipped are required",
      });
      return;
    }

    const result = await this.vaultRequest(meta.pid, "/save", {
      revision: Math.trunc(parsed.revision),
      credits: clampInt(parsed.credits, 0, MAX_CREDITS, 0),
      items: sanitizeItems(parsed.items, MAX_STASH_ITEMS),
      equipped: sanitizeEquipped(parsed.equipped),
    });
    if (!result || !isPlainObject(result) || !isPlainObject(result.stash)) {
      this.sendTo(ws, {
        type: "error",
        code: "vault_unavailable",
        message: "Stash storage is unavailable",
      });
      return;
    }
    const stash = result.stash as unknown as StashRecord;
    if (result.conflict === true) {
      this.sendTo(ws, { type: "stash_conflict", ...stash });
      return;
    }
    this.sendTo(ws, { type: "stash", ...stash });
  }

  /** Extraction payout: atomically credits the stash, then tells the squad. */
  private async handleRaidExtract(
    ws: WebSocket,
    meta: PeerMeta,
    parsed: Record<string, unknown>
  ) {
    if ((meta.protocol ?? 1) < RAID_MIN_PROTOCOL) {
      this.sendTo(ws, {
        type: "error",
        code: "protocol_too_old",
        message: `raid_extract requires protocol ${RAID_MIN_PROTOCOL}`,
      });
      return;
    }
    if (this.roomMode !== "RAID") {
      this.sendTo(ws, {
        type: "error",
        code: "mode_mismatch",
        message: "raid_extract requires a RAID room",
      });
      return;
    }
    if (!meta.pid) {
      this.sendTo(ws, { type: "error", code: "no_profile", message: "No stash profile bound" });
      return;
    }
    const extraction = typeof parsed.extraction === "string" ? parsed.extraction : "";
    if (!RAID_EXTRACTION_IDS.has(extraction)) {
      this.sendTo(ws, {
        type: "error",
        code: "extract_invalid",
        message: "Unknown extraction point",
      });
      return;
    }

    const result = await this.vaultRequest(meta.pid, "/deposit", {
      request_id: typeof parsed.request_id === "string" ? parsed.request_id.slice(0, 64) : "",
      credits: clampInt(parsed.credits, 0, MAX_CREDITS, 0),
      items: sanitizeItems(parsed.items, MAX_EXTRACT_ITEMS),
    });
    if (!result || !isPlainObject(result) || !isPlainObject(result.stash)) {
      this.sendTo(ws, {
        type: "error",
        code: "vault_unavailable",
        message: "Stash storage is unavailable",
      });
      return;
    }
    const stash = result.stash as unknown as StashRecord;
    this.sendTo(ws, { type: "stash", ...stash, extraction });
    this.broadcast(
      {
        type: "peer_extracted",
        id: meta.id,
        name: meta.name,
        extraction,
        credits: stash.credits,
        duplicate: result.duplicate === true,
      },
      ws
    );
  }

  async webSocketClose(ws: WebSocket) {
    this.syncPeersFromRuntime();
    const meta = this.peers.get(ws);
    this.peers.delete(ws);
    if (meta) {
      this.releaseVehicleLocks(meta.id, ws);
      this.broadcast({
        type: "peer_leave",
        id: meta.id,
        name: meta.name,
      });
    }
    if (this.peers.size === 0) {
      // Empty rooms release their mode so a 4-digit code can host another mode.
      // Delete is issued without awaiting so a reconnecting peer's storage write
      // is ordered after it instead of racing the cleanup.
      this.roomMode = null;
      this.modeState = null;
      this.modeStateSeq = 0;
      this.raidSession = null;
      this.raidState = null;
      this.raidStateSeq = 0;
      this.gtaState = null;
      this.gtaStateSeq = 0;
      this.vehicleLocks.clear();
      this.nextId = 1;
      this.ctx.storage
        .delete([ROOM_KEY, MODE_STATE_KEY, RAID_SESSION_KEY, RAID_STATE_KEY, GTA_STATE_KEY])
        .catch(() => {});
    }
  }

  async webSocketError(ws: WebSocket) {
    await this.webSocketClose(ws);
  }
}

/**
 * Per-player durable stash. One Durable Object per profile id, backed by the
 * SQLite storage engine, so credits, items and the equipped loadout survive
 * deployments and room resets.
 */
export class PlayerVault extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(
        `CREATE TABLE IF NOT EXISTS stash (
          player_id TEXT PRIMARY KEY,
          credits INTEGER NOT NULL DEFAULT 0,
          revision INTEGER NOT NULL DEFAULT 0,
          items TEXT NOT NULL DEFAULT '[]',
          equipped TEXT NOT NULL DEFAULT '[]',
          updated_at INTEGER NOT NULL DEFAULT 0
        )`
      );
      this.ctx.storage.sql.exec(
        `CREATE TABLE IF NOT EXISTS extract_log (
          player_id TEXT NOT NULL,
          request_id TEXT NOT NULL,
          credits INTEGER NOT NULL,
          items INTEGER NOT NULL,
          ts INTEGER NOT NULL,
          PRIMARY KEY (player_id, request_id)
        )`
      );
    });
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const pid = (url.searchParams.get("pid") || "").trim();
    if (!isProfileId(pid)) {
      return new Response("invalid player id", { status: 400 });
    }
    if (url.pathname === "/load") {
      return Response.json(this.load(pid));
    }
    if (url.pathname === "/save" && request.method === "POST") {
      const body = (await request.json()) as Record<string, unknown>;
      return Response.json(this.save(pid, body));
    }
    if (url.pathname === "/deposit" && request.method === "POST") {
      const body = (await request.json()) as Record<string, unknown>;
      return Response.json(this.deposit(pid, body));
    }
    return new Response("not found", { status: 404 });
  }

  private load(pid: string): StashRecord {
    const rows = this.ctx.storage.sql
      .exec(
        "SELECT player_id, credits, revision, items, equipped, updated_at FROM stash WHERE player_id = ?",
        pid
      )
      .toArray();
    if (rows.length === 0) {
      return {
        player_id: pid,
        credits: 0,
        revision: 0,
        items: [],
        equipped: [],
        updated_at: 0,
      };
    }
    const row = rows[0];
    return {
      player_id: String(row.player_id ?? pid),
      credits: Number(row.credits ?? 0),
      revision: Number(row.revision ?? 0),
      items: parseStoredItems(row.items),
      equipped: parseStoredEquipped(row.equipped),
      updated_at: Number(row.updated_at ?? 0),
    };
  }

  private write(record: StashRecord) {
    this.ctx.storage.sql.exec(
      `INSERT INTO stash (player_id, credits, revision, items, equipped, updated_at)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(player_id) DO UPDATE SET
         credits = excluded.credits,
         revision = excluded.revision,
         items = excluded.items,
         equipped = excluded.equipped,
         updated_at = excluded.updated_at`,
      record.player_id,
      record.credits,
      record.revision,
      JSON.stringify(record.items),
      JSON.stringify(record.equipped),
      record.updated_at
    );
  }

  private save(
    pid: string,
    body: Record<string, unknown>
  ): { ok: boolean; conflict: boolean; stash: StashRecord } {
    return this.ctx.storage.transactionSync(() => {
      const current = this.load(pid);
      const expected = clampInt(body.revision, -1, Number.MAX_SAFE_INTEGER, -1);
      if (expected !== current.revision) {
        return { ok: false, conflict: true, stash: current };
      }
      const next: StashRecord = {
        player_id: pid,
        credits: clampInt(body.credits, 0, MAX_CREDITS, current.credits),
        revision: current.revision + 1,
        items: sanitizeItems(body.items, MAX_STASH_ITEMS),
        equipped: sanitizeEquipped(body.equipped),
        updated_at: Date.now(),
      };
      this.write(next);
      return { ok: true, conflict: false, stash: next };
    });
  }

  private deposit(
    pid: string,
    body: Record<string, unknown>
  ): { ok: boolean; duplicate: boolean; stash: StashRecord } {
    return this.ctx.storage.transactionSync(() => {
      const current = this.load(pid);
      const requestId = typeof body.request_id === "string" ? body.request_id.slice(0, 64) : "";
      if (requestId) {
        const seen = this.ctx.storage.sql
          .exec(
            "SELECT request_id FROM extract_log WHERE player_id = ? AND request_id = ?",
            pid,
            requestId
          )
          .toArray();
        if (seen.length > 0) {
          return { ok: true, duplicate: true, stash: current };
        }
      }

      const credits = clampInt(body.credits, 0, MAX_CREDITS, 0);
      const loot = sanitizeItems(body.items, MAX_EXTRACT_ITEMS);
      const merged = new Map<string, StashItem>();
      for (const item of current.items) {
        merged.set(item.id, { ...item });
      }
      for (const item of loot) {
        const existing = merged.get(item.id);
        if (existing) {
          existing.qty = clampInt(existing.qty + item.qty, 1, 1_000_000, existing.qty);
          if (item.value > 0) existing.value = item.value;
          if (item.name) existing.name = item.name;
        } else {
          merged.set(item.id, item);
        }
      }

      const next: StashRecord = {
        player_id: pid,
        credits: Math.min(current.credits + credits, MAX_CREDITS),
        revision: current.revision + 1,
        items: Array.from(merged.values()).slice(0, MAX_STASH_ITEMS),
        equipped: current.equipped,
        updated_at: Date.now(),
      };
      this.write(next);
      if (requestId) {
        this.ctx.storage.sql.exec(
          "INSERT OR REPLACE INTO extract_log (player_id, request_id, credits, items, ts) VALUES (?, ?, ?, ?, ?)",
          pid,
          requestId,
          credits,
          loot.length,
          Date.now()
        );
      }
      return { ok: true, duplicate: false, stash: next };
    });
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);

    if (url.pathname === "/health") {
      return Response.json({
        ok: true,
        service: "gtcsa-sfu",
        protocol: PROTOCOL_VERSION,
      });
    }

    const lobbyMatch = url.pathname.match(/^\/lobby\/(\d{4})$/);
    if (lobbyMatch) {
      const stub = env.LOBBY_ROOM.get(env.LOBBY_ROOM.idFromName(lobbyMatch[1]));
      return stub.fetch(new Request(new URL(`/info?lobby=${lobbyMatch[1]}`, url.origin)));
    }

    const vaultMatch = url.pathname.match(/^\/vault\/([A-Za-z0-9_-]{1,32})$/);
    if (vaultMatch) {
      const pid = vaultMatch[1];
      const stub = env.PLAYER_VAULT.get(env.PLAYER_VAULT.idFromName(pid));
      return stub.fetch(
        new Request(new URL(`/load?pid=${encodeURIComponent(pid)}`, url.origin))
      );
    }

    if (url.pathname === "/ws") {
      const lobby = (url.searchParams.get("lobby") || "").trim();
      if (!/^\d{4}$/.test(lobby)) {
        return new Response("Invalid 4-digit lobby ID", { status: 400 });
      }
      const stub = env.LOBBY_ROOM.get(env.LOBBY_ROOM.idFromName(lobby));
      return stub.fetch(request);
    }

    return new Response(
      "GTCSA SFU Worker. Connect via /ws?lobby=1234&name=Player&char=sul&v=3&mode=RAID&pid=Player",
      { status: 200 }
    );
  },
};
