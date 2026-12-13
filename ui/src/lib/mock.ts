// A stand-in for the Rust side when the UI runs in a plain browser: made-up data, the same commands and the same
// rules and messages, so every screen can be built and looked at without Windows or FiveM.
// Pick a starting point with ?scene=signedout | idle | playing | enhanced | paused | rejoin (default: idle).

import type { Bridge } from "./backend";
import type {
  Applied,
  BrowsePage,
  BrowseQuery,
  CacheFolder,
  CacheId,
  CrashReport,
  Edition,
  Friend,
  FriendList,
  ModPolicy,
  OverlayView,
  ModItem,
  ModsState,
  Pack,
  PacksState,
  ReShadeConnected,
  ReShadeState,
  Preset,
  Profile,
  ProfileItem,
  ListedServer,
  ServerDoc,
  ServerStatus,
  Snapshot,
  SyncedSettings,
  Usage,
} from "./types";

const scene = new URLSearchParams(location.search).get("scene") ?? "idle";
const now = () => new Date();
const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();
const daysAgo = (d: number) => new Date(Date.now() - d * 86_400_000).toISOString();
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

let nextId = 100;
const uuid = () => `00000000-0000-4000-8000-${String(nextId++).padStart(12, "0")}`;

function server(name: string, address: string, extra: Partial<ServerDoc> = {}): ServerDoc {
  return { id: uuid(), name, address, isPinned: false, autoAdded: false, removed: false, addedAt: daysAgo(40), ...extra };
}

const servers: ServerDoc[] = [
  server("Nightshift RP", "cfx.re/join/n8shft", { isPinned: true }),
  server("Ironbay County", "cfx.re/join/k7p2qa", { isPinned: true }),
  server("Drift Society", "cfx.re/join/dr1ft9"),
  server("Paleto Pines", "cfx.re/join/pp42ex", { autoAdded: true, edition: "enhanced" }),
  server("Sunset Racing League", "cfx.re/join/srace7", { autoAdded: true }),
  server("Dev server", "127.0.0.1:30120"),
];
const [nightshift, ironbay, drift, paleto, sunset, dev] = servers as [ServerDoc, ServerDoc, ServerDoc, ServerDoc, ServerDoc, ServerDoc];

/** A made-up wide banner: a dark scene in the server's colours with its name, like the art servers upload. */
function banner(seed: string, title: string): string {
  let h = 0;
  for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const hue = h % 360;
  const hue2 = (hue + 150 + (h % 60)) % 360;
  const word = title.split(/[|—[(]/)[0]!.trim().toUpperCase().replace(/[<&>]/g, "");
  const skyline = Array.from({ length: 24 }, (_, i) => {
    const w = 30 + ((h >> (i % 13)) % 40);
    const tall = 40 + ((h * (i + 3)) % 110);
    return `<rect x="${i * 52}" y="${300 - tall}" width="${w}" height="${tall}" fill="hsl(${hue2} 40% 8%)" opacity=".85"/>`;
  }).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="300"><defs><linearGradient id="s" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 65% 22%)"/><stop offset=".55" stop-color="hsl(${(hue + 30) % 360} 70% 40%)"/><stop offset="1" stop-color="hsl(${hue2} 70% 55%)"/></linearGradient><radialGradient id="sun" cx=".78" cy=".55" r=".35"><stop offset="0" stop-color="hsl(${(hue + 40) % 360} 95% 72%)" stop-opacity=".9"/><stop offset="1" stop-color="hsl(${(hue + 40) % 360} 95% 72%)" stop-opacity="0"/></radialGradient></defs><rect width="1200" height="300" fill="url(#s)"/><rect width="1200" height="300" fill="url(#sun)"/>${skyline}<text x="1150" y="190" text-anchor="end" font-family="Arial Black, Arial, sans-serif" font-weight="900" font-size="92" fill="#fff" opacity=".9" letter-spacing="-2">${word}</text></svg>`;
  return `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(svg)))}`;
}

/** A made-up server icon: a gradient tile with a mark, coloured from the name. */
function icon(seed: string): string {
  let h = 0;
  for (const c of seed) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const hue = h % 360;
  const hue2 = (hue + 40 + (h % 80)) % 360;
  const shape = h % 3 === 0 ? '<circle cx="48" cy="48" r="20" fill="#fff" opacity=".9"/>' : h % 3 === 1 ? '<path d="M28 66 48 26 68 66Z" fill="#fff" opacity=".9"/>' : '<rect x="30" y="30" width="36" height="36" rx="8" fill="#fff" opacity=".9"/>';
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 70% 52%)"/><stop offset="1" stop-color="hsl(${hue2} 75% 30%)"/></linearGradient></defs><rect width="96" height="96" fill="url(#g)"/>${shape}</svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

const statusFor: Record<string, Omit<ServerStatus, "modPolicy">> = {
  [nightshift.address]: live("Nightshift RP | Serious RP | Custom cars", 184, 200, 1),
  [ironbay.address]: live("Ironbay County — whitelisted", 61, 128, 2),
  [drift.address]: live("Drift Society", 23, 64, null),
  [paleto.address]: live("Paleto Pines [Enhanced]", 97, 150, null),
  [sunset.address]: live("Sunset Racing League", 12, 48, 1),
  [dev.address]: { online: false, name: null, players: 0, maxPlayers: 0, iconUrl: null, bannerUrl: null, edition: null, endpoints: [], pureLevel: null, locale: null },
};

function live(name: string, players: number, maxPlayers: number, pureLevel: number | null): Omit<ServerStatus, "modPolicy"> {
  return {
    online: true,
    name,
    players,
    maxPlayers,
    iconUrl: icon(name),
    bannerUrl: name.startsWith("Sunset") ? null : banner(name, name),
    edition: null,
    endpoints: [],
    pureLevel,
    locale: "en-US",
  };
}

function totalsFor(): Snapshot["playtime"] {
  const hours = (h: number) => Math.round(h * 3600);
  const days = Array.from({ length: 14 }, (_, i) => {
    const d = new Date(Date.now() - (13 - i) * 86_400_000);
    const pattern = [1.5, 0, 2.2, 3.1, 0.6, 0, 4.4, 2.0, 1.1, 0, 3.6, 2.8, 0.4, 1.7];
    return { day: d.toISOString().slice(0, 10), seconds: hours(pattern[i] ?? 0) };
  });
  return {
    totals: [
      { serverId: nightshift.id, seconds: hours(212.4), sessions: 138, lastPlayedAt: minutesAgo(60 * 20) },
      { serverId: ironbay.id, seconds: hours(96.2), sessions: 71, lastPlayedAt: daysAgo(3) },
      { serverId: paleto.id, seconds: hours(31.5), sessions: 19, lastPlayedAt: daysAgo(1) },
      { serverId: drift.id, seconds: hours(18.1), sessions: 22, lastPlayedAt: daysAgo(9) },
      { serverId: sunset.id, seconds: hours(4.6), sessions: 6, lastPlayedAt: daysAgo(16) },
      { serverId: null, seconds: hours(2.3), sessions: 4, lastPlayedAt: daysAgo(30) },
    ],
    days,
  };
}

function friend(username: string, state: Friend["presence"]["state"], where?: ServerDoc | string, sinceMinutes = 0): Friend {
  const named = typeof where === "string" ? { serverName: where, serverAddress: null } : where ? { serverName: where.name, serverAddress: where.address } : { serverName: null, serverAddress: null };
  return {
    userId: uuid(),
    username,
    avatarVersion: null,
    discord: null,
    friendsSince: daysAgo(120),
    presence: { state, ...named, since: state === "offline" ? null : minutesAgo(sinceMinutes), lastSeen: state === "offline" ? minutesAgo(sinceMinutes) : null },
  };
}

const friends: FriendList = {
  friends: [
    friend("Jessie Ray", "playing", nightshift, 34),
    friend("dutchdriver", "playing", "Grand Coast Freeroam", 112),
    friend("Noor", "online", undefined, 8),
    friend("Milo", "idle", undefined, 25),
    friend("frosty", "offline", undefined, 60 * 26),
    friend("LunaRP", "offline", undefined, 60 * 24 * 6),
  ],
  incoming: [{ id: "req-1", userId: uuid(), username: "Kai", avatarVersion: null, createdAt: minutesAgo(90) }],
  outgoing: [{ id: "req-2", userId: uuid(), username: "T. Vega", avatarVersion: null, createdAt: daysAgo(2) }],
};

const settings: SyncedSettings = {
  theme: "system",
  language: "en",
  trackPlaytime: true,
  autoAddServers: true,
  shareActivity: true,
  notifyFriendPlaying: true,
  notifyFriendOnMyServers: true,
  notifyFriendSameServer: true,
  appearOffline: false,
  friendRequests: "everyone",
};

const state: Snapshot = {
  version: "2.0.0",
  apiUrl: "https://fclient.snepcnep.nl",
  signedIn: scene !== "signedout" && scene !== "offline",
  offline: scene === "offline",
  offlineData: null,
  me: scene === "signedout" || scene === "offline" ? null : { id: "u-1", username: "SnepCnep", role: "owner", friendKey: "DXBD-M739", avatarVersion: null },
  sync:
    scene === "offline"
      ? { state: "local", message: null, pending: 0 }
      : scene === "paused"
      ? { state: "paused", message: "FClient's server doesn't support this version yet. Your playtime is kept on this PC and sent as soon as it does.", pending: 3 }
      : { state: "synced", message: null, pending: 0 },
  notice: null,
  fivem: {
    installed: true,
    legacy: "C:\\Users\\you\\AppData\\Local\\FiveM",
    enhanced: "C:\\Users\\you\\AppData\\Local\\FiveM Enhanced",
    running: scene === "playing" || scene === "enhanced",
    game: scene === "playing" || scene === "enhanced",
    edition: scene === "playing" ? "legacy" : scene === "enhanced" ? "enhanced" : null,
    games: {
      legacy: { path: "D:\\Games\\Epic Games\\GTAV", source: "fivem" },
      enhanced: { path: "D:\\Games\\Epic Games\\GTAVEnhanced", source: "epic" },
    },
  },
  playing:
    scene === "playing"
      ? { serverId: nightshift.id, serverName: nightshift.name, startedAt: minutesAgo(47) }
      : scene === "enhanced"
        ? { serverId: paleto.id, serverName: paleto.name, startedAt: minutesAgo(12) }
        : null,
  servers,
  playtime: totalsFor(),
  friends,
  announcement: { id: "a-1", text: "FClient 2.0 is here: a new look, FiveM Enhanced support and graphics packs.", link: "https://fclient.snepcnep.nl/changelog", linkText: "What's new", tone: "release" },
  settings,
  local: { closeToTray: true, startWithWindows: false, fivemFolder: null, enhancedFolder: null, restartOnJoin: true, serverPacks: { [nightshift.id]: "pack-natural", [drift.id]: "none" }, serverProfiles: {}, gtaFolder: null, gtaEnhancedFolder: null, reconnect: "crash", notifyDisconnect: true, discordStatus: true, overlay: { enabled: true, hotkey: "Ctrl+Shift+F", panelServer: true, panelFriends: true, panelRequests: true, panelPosition: null, widget: true, widgetFriends: "online", widgetServer: true, widgetSession: true, widgetClock: false, widgetOnlyInGame: true, widgetPosition: null, opacity: 0.9, scale: 1, toasts: true, toastCorner: "top-right", toastSeconds: 6 } },
  update: scene === "update" ? { version: "2.0.0-beta.2", url: "https://github.com/SnepCnep/FClient/releases/tag/v2.0.0-beta.2" } : null,
  reconnect: scene === "rejoin" ? { serverId: nightshift.id, serverName: nightshift.name, at: new Date(now().getTime() + 10_000).toISOString(), kind: "crash", detail: "GTA5.exe stopped working" } : null,
  queue: [],
  overlay: { hotkeyOk: scene !== "hotkey" },
};

// The overlay's windows in a browser: index.html?scene=playing#overlay=panel (or widget, toast).
const overlayView: OverlayView = {
  inGame: true,
  moving: false,
  toast: { id: 1, title: "Mila joined your server", body: "Nightshift RP", seconds: 30 },
  panelSeq: 1,
};
const overlayListeners = new Set<(v: OverlayView) => void>();
const emitOverlay = () => overlayListeners.forEach((l) => l(clone(overlayView)));

function preview(from: string, to: string, accent: string): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${from}"/><stop offset="1" stop-color="${to}"/></linearGradient></defs><rect width="640" height="360" fill="url(#g)"/><circle cx="470" cy="110" r="54" fill="${accent}" opacity=".85"/><path d="M0 290 L160 200 L300 260 L430 170 L640 280 V360 H0Z" fill="#000" opacity=".35"/></svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

const packs: Pack[] = [
  pack("pack-natural", "Clean Natural", "1.4", "Vexa", "Softer light, real-world colours and sharper roads. Light on FPS.", 412, 1_380_000_000, {}),
  pack("pack-night", "Night Glow", "2.0", "Rook Visuals", "Neon nights, wet streets and a ReShade preset for that cinematic look.", 96, 640_000_000, { hasReshade: true, hasPrograms: true }),
  pack("pack-vivid", "Vivid Roads", "0.9", "you", "Your own mods, saved as a pack.", 38, 92_000_000, {}),
];
const previews: Record<string, string> = {
  "pack-natural": preview("#3E6B5A", "#C9B37E", "#FFE7A8"),
  "pack-night": preview("#1A1240", "#7C2E8F", "#FF6AD5"),
  "pack-vivid": preview("#20466E", "#E07A3B", "#FFD166"),
};
let applied: Applied | null = { id: "pack-natural", name: "Clean Natural", appliedAt: daysAgo(4), written: [], backedUp: [], backupDir: "" };
let modsEnabled = true;

// Mods (FiveM Legacy only). Turned-off mods and removed ones are just flags here.
const mod = (root: "mods" | "plugins", name: string, folder: boolean, files: number, size: number, extra: Partial<ModItem> = {}): ModItem => ({
  id: `${root}/${name}`, root, name, enabled: true, folder, files, bytes: size, nve: false, pack: null, ...extra,
});
let modItems: ModItem[] = [
  mod("mods", "clean-natural", true, 38, 184_000_000, { pack: "Clean Natural" }),
  mod("mods", "handling-fix.rpf", false, 1, 2_150_000),
  mod("mods", "NaturalVision Evolved", true, 412, 9_840_000_000, { nve: true }),
  mod("mods", "old-sirens.rpf", false, 1, 41_000_000, { enabled: false }),
  mod("plugins", "fps-counter.asi", false, 1, 96_000),
  mod("plugins", "NVE", true, 64, 31_000_000, { nve: true }),
];
const reshadeMock: ReShadeState = {
  installed: true, enabled: true, version: "6.4.1.2011", presets: ["Cinematic.ini", "NVE/NVE ReShade Preset.ini"], activePreset: null, effects: 46, connected: false, missing: [], fullAddons: false,
};

function modsState(): ModsState {
  const parts = modItems.filter((i) => i.nve);
  const on = parts.filter((i) => i.enabled).length;
  return {
    appFolder: state.fivem.legacy ? `${state.fivem.legacy}\\FiveM.app` : null,
    enhancedOnly: !state.fivem.legacy && !!state.fivem.enhanced,
    fivemRunning: state.fivem.running,
    modsOn: modsEnabled,
    items: clone(modItems),
    nve: { installed: parts.length > 0, enabled: on > 0, partly: on > 0 && on < parts.length, files: parts.reduce((n, i) => n + i.files, 0), bytes: parts.reduce((n, i) => n + i.bytes, 0) },
    reshade: clone(reshadeMock),
    reshadePack: null,
  };
}

function requireModsChangeable() {
  if (state.fivem.running) throw new Error("Close FiveM first: mods can only change while it's closed.");
  if (!modsEnabled) throw new Error("All mods are switched off. Switch them on on the Graphics packs page first.");
}

function connectMock(preset: string | null): ReShadeConnected {
  if (preset && !reshadeMock.presets.includes(preset)) throw new Error("That preset isn't in the plugins folder anymore.");
  const chosen = preset ?? reshadeMock.activePreset ?? reshadeMock.presets.find((p) => /nve/i.test(p)) ?? reshadeMock.presets[0] ?? null;
  Object.assign(reshadeMock, { activePreset: chosen, connected: true, missing: chosen === "Cinematic.ini" ? ["qUINT_lightroom.fx"] : [] });
  return { preset: chosen, shaderFolders: 2, textureFolders: 2, effects: reshadeMock.effects, missing: reshadeMock.missing, backup: "C:\\Users\\you\\AppData\\Roaming\\FClient\\backups\\mods-reshade-ini" };
}

function pack(id: string, name: string, version: string, author: string, description: string, files: number, bytes: number, flags: Partial<Pack>): Pack {
  return {
    id,
    manifest: { format: 1, name, version, author, description, preview: "preview.jpg" },
    files,
    bytes,
    hasPrograms: false,
    hasReshade: false,
    hasGameFiles: true,
    touchesCitizen: false,
    previewPath: "preview.jpg",
    ...flags,
  };
}

// ---------- the public server list ----------

const LIST: ListedServer[] = (() => {
  const first = ["Nightshift", "Ironbay", "Paleto", "Sunset", "Vinewood", "Grove Street", "Coastline", "Blaine", "Mirror Park", "Del Perro", "Sandy Shores", "Harbor", "Eclipse", "Redline", "Northside", "Atlas", "Nova", "Echo", "Apex", "Lowlands", "Polder", "Vespucci", "Alta", "Chumash"];
  const second = ["RP", "Roleplay", "Life", "County", "City", "Racing", "Freeroam", "Drift", "Police RP", "Serious RP", "Community", "Network"];
  const locales = ["en-US", "en-US", "en-US", "nl-NL", "nl-NL", "de-DE", "fr-FR", "pt-BR", "es-ES", "pl-PL", "en-GB", "sv-SE", "tr-TR", null];
  const tagSets = [["roleplay", "serious", "economy", "police", "ems"], ["drift", "racing", "cars"], ["freeroam", "pvp", "gangs"], ["roleplay", "qbcore", "custom cars", "jobs"], ["roleplay", "esx", "whitelist"], ["racing", "events", "tuning"]];
  const pitch = ["Custom cars, 300+ jobs and an active staff team.", "Serious roleplay with a real economy. Whitelisted gangs.", "Drift nights every Friday. Bring your own tune.", "New city, fresh start. Join our Discord to apply.", "Chill freeroam with friends, no rules but respect.", "Police, EMS and mechanics hiring now!"];
  let seed = 7;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  const out: ListedServer[] = [];
  const saved = [
    { address: "cfx.re/join/n8shft", name: "Nightshift RP | Serious RP | Custom cars", players: 184, max: 200, locale: "en-US", tags: ["roleplay", "serious", "custom cars"] },
    { address: "cfx.re/join/k7p2qa", name: "Ironbay County — whitelisted", players: 61, max: 128, locale: "en-US", tags: ["roleplay", "whitelist"] },
    { address: "cfx.re/join/dr1ft9", name: "Drift Society", players: 23, max: 64, locale: "nl-NL", tags: ["drift", "racing"] },
    // A full one, for the "tell me when there's room" button.
    { address: "cfx.re/join/gr0ve5", name: "Grove Street Life | Full every evening", players: 2048, max: 2048, locale: "en-US", tags: ["roleplay", "economy"] },
  ];
  for (const s of saved) {
    const code = s.address.split("/").pop()!;
    out.push({ code, address: s.address, name: s.name, description: pitch[out.length % pitch.length]!, players: s.players, maxPlayers: s.max, locale: s.locale, tags: s.tags, iconUrl: icon(s.name), bannerUrl: banner(s.name, s.name), edition: "legacy" });
  }
  for (let i = 0; i < 640; i++) {
    const name = `${first[Math.floor(rnd() * first.length)]} ${second[Math.floor(rnd() * second.length)]}${rnd() < 0.3 ? ` | ${pitch[Math.floor(rnd() * pitch.length)]!.split(".")[0]}` : ""}`;
    const max = [32, 48, 64, 128, 200, 256, 512, 1024][Math.floor(rnd() * 8)]!;
    const players = rnd() < 0.25 ? 0 : Math.min(max, Math.floor(max * Math.pow(rnd(), 2.4)));
    const code = Math.floor(rnd() * 36 ** 6).toString(36).padStart(6, "a");
    out.push({ code, address: `cfx.re/join/${code}`, name, description: pitch[Math.floor(rnd() * pitch.length)]!, players, maxPlayers: max, locale: locales[Math.floor(rnd() * locales.length)] ?? null, tags: tagSets[Math.floor(rnd() * tagSets.length)]!, iconUrl: rnd() < 0.85 ? icon(name + code) : null, bannerUrl: rnd() < 0.7 ? banner(name + code, name) : null, edition: i % 9 === 4 ? "enhanced" : "legacy" });
  }
  return out;
})();
let listFetchedAt = now().toISOString();

function facets(values: (string | null)[], limit: number) {
  const counts = new Map<string, number>();
  for (const v of values) if (v) counts.set(v, (counts.get(v) ?? 0) + 1);
  return [...counts].map(([value, count]) => ({ value, count })).sort((a, b) => b.count - a.count || a.value.localeCompare(b.value)).slice(0, limit);
}

function browse(q: BrowseQuery): BrowsePage {
  const words = q.text.toLowerCase().split(/\s+/).filter(Boolean);
  const matches = LIST.filter((s) =>
    words.every((w) => s.name.toLowerCase().includes(w) || s.description.toLowerCase().includes(w) || s.code === w || s.tags.some((t) => t.includes(w))) &&
    (!q.locale || s.locale === q.locale) &&
    (!q.tag || s.tags.includes(q.tag)) &&
    (!q.edition || s.edition === q.edition) &&
    (!q.hideEmpty || s.players > 0) &&
    (!q.hideFull || !(s.maxPlayers > 0 && s.players >= s.maxPlayers)),
  );
  matches.sort((a, b) => (q.sort === "name" ? a.name.localeCompare(b.name) || b.players - a.players : b.players - a.players || a.name.localeCompare(b.name)));
  const limit = Math.min(q.limit || 50, 200);
  return {
    total: matches.length,
    all: LIST.length,
    servers: matches.slice(q.offset, q.offset + limit),
    locales: facets(LIST.map((s) => s.locale), 30),
    tags: facets(LIST.flatMap((s) => s.tags), 40),
    fetchedAt: listFetchedAt,
  };
}

// ---------- tools ----------

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const cacheFolders: CacheFolder[] = [
  { id: "cache", path: "C:\\Users\\you\\AppData\\Local\\FiveM\\FiveM.app\\data\\cache", exists: true, bytes: 2.4 * GB, files: 1820, recommended: true },
  { id: "serverCache", path: "…\\data\\server-cache", exists: true, bytes: 6.1 * GB, files: 14210, recommended: true },
  { id: "serverCachePriv", path: "…\\data\\server-cache-priv", exists: true, bytes: 3.3 * GB, files: 8020, recommended: true },
  { id: "nuiStorage", path: "…\\data\\nui-storage", exists: true, bytes: 180 * MB, files: 412, recommended: false },
  { id: "logs", path: "…\\logs", exists: true, bytes: 96 * MB, files: 61, recommended: false },
  { id: "crashes", path: "…\\crashes", exists: true, bytes: 412 * MB, files: 9, recommended: false },
  { id: "gameStorage", path: "…\\data\\game-storage", exists: true, bytes: 9.8 * GB, files: 220, recommended: false },
];
const crashes: CrashReport = {
  last7Days: 2,
  folder: "C:\\Users\\you\\AppData\\Local\\FiveM\\FiveM.app\\crashes",
  recent: [
    { at: minutesAgo(60 * 26), file: "CfxCrashDump_2026_12_12_01_14_51.dmp", message: ["GTA5_b3095.exe!sub_14123A9C4 (0x1d)", "An error at GTA5_b3095.exe+123A9C4 caused FiveM to stop working.", "A crash report is being uploaded."] },
    { at: daysAgo(4), file: "CfxCrashDump_2026_12_09_22_40_03.dmp", message: [] },
  ],
};

// ---------- game settings ----------

const profiles: Profile[] = [
  { id: "p-1", name: "Competitive (low)", notes: "Max FPS for races.", createdAt: daysAgo(12), items: ["fivemCfg", "graphics"] },
  { id: "p-2", name: "Cinematic", notes: "", createdAt: daysAgo(3), items: ["fivemCfg", "graphics", "kvs"] },
];
let preset: Preset | null = "medium";
let channel: string | null = "production";

function requireGameClosed() {
  if (state.fivem.running) throw new Error("Close FiveM first: it reads these files when it starts.");
}

// ---------- the event and the commands ----------

const listeners = new Set<(s: Snapshot) => void>();
const clone = <T,>(v: T): T => structuredClone(v);
function emit() {
  const copy = clone(state);
  listeners.forEach((l) => l(copy));
}

function policy(pure: number | null, edition: Edition): ModPolicy {
  if (edition === "enhanced") return "noMods";
  if (!pure) return "allMods";
  return pure === 1 ? "graphicsAndAudio" : "noMods";
}

function needSignIn() {
  if (!state.signedIn && !state.offline) throw new Error("Sign in first.");
}

function findServer(id: string): ServerDoc {
  const found = state.servers.find((s) => s.id === id);
  if (!found) throw new Error("That server isn't in your list.");
  return found;
}

function normalizeAddress(raw: string): string | null {
  const text = raw.trim().replace(/^https?:\/\//i, "");
  const code = text.match(/^(?:cfx\.re\/join\/)?([a-z0-9]{6})$/i);
  if (code) return `cfx.re/join/${code[1]!.toLowerCase()}`;
  if (/^[\w.-]+:\d{2,5}$/.test(text)) return text;
  return null;
}

function packsState(): PacksState {
  return { packs: clone(packs), applied: clone(applied), modsEnabled, fivemFound: !!state.fivem.legacy, enhancedFound: !!state.fivem.enhanced, fivemRunning: state.fivem.running };
}

function requireClosed() {
  if (state.fivem.running) throw new Error("Close FiveM first: packs can only change while it's closed.");
}

const commands: Record<string, (args: Record<string, any>) => unknown> = {
  get_state: () => clone(state),
  set_window_visible: () => undefined,

  async login({ username, password }) {
    await wait(500);
    if (!username || password.length < 8) throw new Error("Wrong username or password.");
    state.signedIn = true;
    state.offline = false;
    state.offlineData = null;
    state.sync = { state: "synced", message: null, pending: 0 };
    state.me = { id: "u-1", username, role: "user", friendKey: "DXBD-M739", avatarVersion: null };
    emit();
    return clone(state);
  },
  async register(args) {
    return commands.login!(args);
  },
  async login_discord() {
    await wait(900);
    return commands.login!({ username: "SnepCnep", password: "discord-ok" });
  },
  use_offline() {
    state.offline = true;
    state.offlineData = null;
    state.sync = { state: "local", message: null, pending: 0 };
    emit();
    return clone(state);
  },
  leave_offline() {
    state.offline = false;
    state.offlineData = { servers: state.servers.length, sessions: 12 };
    emit();
    return clone(state);
  },
  async logout() {
    await wait(300);
    state.signedIn = false;
    state.me = null;
    emit();
  },
  dismiss_notice() {
    state.notice = null;
    emit();
  },

  launch_fivem({ edition }) {
    const wanted = (edition as Edition | null) ?? (state.fivem.legacy ? "legacy" : "enhanced");
    if (!state.fivem[wanted]) throw new Error(`${wanted === "enhanced" ? "FiveM Enhanced" : "FiveM Legacy"} wasn't found. Choose its folder in Settings.`);
    state.fivem.running = true;
    emit();
  },
  async join({ serverId }) {
    const target = findServer(serverId);
    if (target.edition === "enhanced" && !state.fivem.enhanced) throw new Error("This server runs on FiveM Enhanced, which wasn't found on this PC. Install it, or choose its folder in Settings.");
    await wait(1200);
    state.fivem = { ...state.fivem, running: true, game: true, edition: target.edition ?? "legacy" };
    state.playing = { serverId: target.id, serverName: target.name, startedAt: now().toISOString() };
    emit();
  },
  async server_status({ addresses }) {
    await wait(350);
    const out: Record<string, ServerStatus> = {};
    for (const address of addresses as string[]) {
      const listed = LIST.find((s) => s.address === address);
      const known = statusFor[address] ?? (listed ? { ...live(listed.name, listed.players, listed.maxPlayers, null), iconUrl: listed.iconUrl, bannerUrl: listed.bannerUrl } : live(address, 0, 32, null));
      const edition = state.servers.find((s) => s.address === address)?.edition ?? "legacy";
      out[address] = { ...known, modPolicy: policy(known.pureLevel, edition) };
    }
    return out;
  },

  add_server({ address, name, edition }) {
    needSignIn();
    const normalized = normalizeAddress(address);
    if (!normalized) throw new Error("That isn't a server address. Use a cfx.re/join link, a join code or ip:port.");
    const existing = state.servers.find((s) => s.address === normalized);
    if (existing) {
      existing.removed = false;
      emit();
      return existing.id;
    }
    const added = server(name?.trim() || normalized, normalized, { addedAt: now().toISOString(), ...(edition ? { edition } : {}) });
    state.servers.push(added);
    emit();
    return added.id;
  },
  create_shortcut({ serverId, name }) {
    if (serverId) findServer(serverId);
    return name;
  },
  update_server({ id, patch }) {
    needSignIn();
    const target = findServer(id);
    if (patch.name?.trim()) target.name = patch.name.trim().slice(0, 120);
    if (patch.isPinned !== undefined) target.isPinned = patch.isPinned;
    if (patch.removed !== undefined) target.removed = patch.removed;
    emit();
  },
  set_server_edition({ id, edition }) {
    needSignIn();
    findServer(id).edition = edition;
    emit();
  },
  set_settings({ settings: next, local }) {
    state.settings = next;
    state.local = local;
    emit();
  },
  async search_folders() {
    await wait(700);
    return clone(state);
  },
  queue_watch({ address, name }) {
    const normalized = normalizeAddress(address);
    if (!normalized) throw new Error("That isn't a server address.");
    if (!state.queue.some((q) => q.address === normalized)) state.queue.push({ address: normalized, name, since: now().toISOString() });
    emit();
  },
  queue_unwatch({ address }) {
    const normalized = normalizeAddress(address) ?? address;
    state.queue = state.queue.filter((q) => q.address !== normalized);
    emit();
  },
  cancel_reconnect() {
    state.reconnect = null;
    emit();
  },

  overlay_view: () => clone(overlayView),
  overlay_fit() {
    return undefined;
  },
  overlay_close_panel() {
    return undefined;
  },
  overlay_open_app() {
    return undefined;
  },
  overlay_move_widget() {
    overlayView.moving = true;
    emitOverlay();
  },
  overlay_move_done() {
    overlayView.moving = false;
    emitOverlay();
  },
  overlay_reset_positions() {
    return undefined;
  },
  overlay_test_toast({ title, body }) {
    overlayView.toast = { id: (overlayView.toast?.id ?? 0) + 1, title: String(title), body: String(body), seconds: state.local.overlay.toastSeconds };
    emitOverlay();
  },
  overlay_dismiss_toast() {
    overlayView.toast = null;
    emitOverlay();
  },

  async friend_request({ query }) {
    await wait(400);
    const name = String(query).trim();
    if (!name) throw new Error("Type a username or friend key.");
    if (name.toLowerCase() === "nobody") throw new Error("No one goes by that name or key.");
    state.friends.outgoing.push({ id: `req-${nextId++}`, userId: uuid(), username: name, avatarVersion: null, createdAt: now().toISOString() });
    emit();
    return { status: "pending", username: name };
  },
  async accept_request({ id }) {
    await wait(300);
    const request = state.friends.incoming.find((r) => r.id === id);
    state.friends.incoming = state.friends.incoming.filter((r) => r.id !== id);
    if (request) state.friends.friends.push(friend(request.username, "online", undefined, 1));
    emit();
  },
  async dismiss_request({ id }) {
    await wait(300);
    state.friends.incoming = state.friends.incoming.filter((r) => r.id !== id);
    state.friends.outgoing = state.friends.outgoing.filter((r) => r.id !== id);
    emit();
  },
  async remove_friend({ userId }) {
    await wait(300);
    state.friends.friends = state.friends.friends.filter((f) => f.userId !== userId);
    emit();
  },

  packs_state: () => packsState(),
  async mods_state() {
    await wait(250);
    return modsState();
  },
  async mod_set_enabled({ id, enabled }) {
    requireModsChangeable();
    await wait(300);
    const item = modItems.find((i) => i.id === id);
    if (!item) throw new Error("That mod wasn't found. It may have been moved or removed.");
    item.enabled = enabled;
  },
  async mod_remove({ id }) {
    requireModsChangeable();
    await wait(400);
    modItems = modItems.filter((i) => i.id !== id);
    return "C:\\Users\\you\\AppData\\Roaming\\FClient\\backups\\mods-removed";
  },
  async mod_install({ path }) {
    requireModsChangeable();
    await wait(1200);
    const name = String(path).split(/[\\/]/).pop() || "mod.rpf";
    const isNve = /nve|naturalvision/i.test(name);
    const single = /\.rpf$/i.test(name);
    const target = single ? name : name.replace(/\.zip$/i, "");
    modItems = [...modItems.filter((i) => i.id !== `mods/${target}`), mod("mods", target, !single, single ? 1 : 24, single ? 8_000_000 : 420_000_000, { nve: isNve })].sort((a, b) =>
      a.root === b.root ? a.name.localeCompare(b.name) : a.root.localeCompare(b.root),
    );
    return { files: single ? 1 : 24, backup: null, nve: isNve, reshade: false };
  },
  async nve_set_enabled({ enabled }) {
    requireModsChangeable();
    await wait(500);
    let moved = 0;
    for (const item of modItems.filter((i) => i.nve && !i.pack && i.enabled !== enabled)) {
      item.enabled = enabled;
      moved++;
    }
    return moved;
  },
  async reshade_install({ path }) {
    requireModsChangeable();
    await wait(1400);
    const dll = /\.(exe|dll)$/i.test(String(path)) || /reshade_setup/i.test(String(path));
    Object.assign(reshadeMock, { installed: true, enabled: true, version: reshadeMock.version ?? null });
    if (!dll) reshadeMock.effects += 12;
    return [{ dll, shaderFiles: dll ? 0 : 31, presets: 0, backup: null }, connectMock(null)];
  },
  async reshade_set_enabled({ enabled }) {
    requireModsChangeable();
    await wait(250);
    reshadeMock.enabled = enabled;
  },
  async reshade_connect({ preset }) {
    requireModsChangeable();
    await wait(500);
    return connectMock(preset ?? null);
  },
  async reshade_remove() {
    requireModsChangeable();
    await wait(500);
    Object.assign(reshadeMock, { installed: false, enabled: false, version: null, effects: 0, connected: false, activePreset: null, missing: [] });
    return "C:\\Users\\you\\AppData\\Roaming\\FClient\\backups\\mods-reshade-removed";
  },
  async pack_import({ path }) {
    await wait(1500);
    const name = String(path).split(/[\\/]/).pop()?.replace(/\.zip$/i, "") || "Imported pack";
    const added = pack(`pack-${nextId++}`, name, "1.0", "", "", 120, 310_000_000, {});
    packs.push(added);
    previews[added.id] = preview("#2B2F3A", "#596273", "#9AA4B5");
    return clone(added);
  },
  async pack_apply({ id }) {
    requireClosed();
    await wait(1100);
    const chosen = packs.find((p) => p.id === id);
    if (!chosen) throw new Error("That pack isn't in your library.");
    applied = { id, name: chosen.manifest.name, appliedAt: now().toISOString(), written: [], backedUp: [], backupDir: "" };
  },
  async pack_restore() {
    requireClosed();
    await wait(700);
    applied = null;
  },
  pack_remove({ id }) {
    if (applied?.id === id) throw new Error("This pack is on. Take it off first.");
    const at = packs.findIndex((p) => p.id === id);
    if (at >= 0) packs.splice(at, 1);
  },
  async pack_export() {
    await wait(900);
  },
  async pack_capture({ name, author, description }) {
    await wait(1200);
    const added = pack(`pack-${nextId++}`, name, "1.0", author, description, 52, 120_000_000, {});
    packs.push(added);
    previews[added.id] = preview("#33261A", "#7A5A3A", "#F0C27A");
    return clone(added);
  },
  set_mods_enabled({ enabled }) {
    requireClosed();
    modsEnabled = enabled;
  },
  set_server_pack({ serverId, packId }) {
    if (packId) state.local.serverPacks[serverId] = packId;
    else delete state.local.serverPacks[serverId];
    emit();
  },
  set_server_profile({ serverId, profileId }) {
    if (profileId) state.local.serverProfiles[serverId] = profileId;
    else delete state.local.serverProfiles[serverId];
    emit();
  },
  pack_preview: ({ id }) => previews[id] ?? null,

  async browse_servers({ query, refresh }) {
    await wait(refresh ? 1400 : 250);
    if (refresh) listFetchedAt = now().toISOString();
    return browse(query as BrowseQuery);
  },

  async tools_cache() {
    await wait(400);
    return clone(cacheFolders);
  },
  async tools_clean({ ids }) {
    if (state.fivem.running) throw new Error("Close FiveM first: it's using these files.");
    await wait(1200);
    let freed = 0;
    for (const folder of cacheFolders) {
      if ((ids as CacheId[]).includes(folder.id)) {
        freed += folder.bytes;
        folder.bytes = 0;
        folder.files = 0;
      }
    }
    return { freed, skipped: 0 };
  },
  async tools_crashes() {
    await wait(300);
    return clone(crashes);
  },
  async tools_disk(): Promise<Usage[]> {
    await wait(500);
    const extra: Usage[] = [
      { id: "mods", path: "…\\mods", bytes: 1.3 * GB },
      { id: "plugins", path: "…\\plugins", bytes: 210 * MB },
      { id: "fclientBackups", path: "%APPDATA%\\FClient\\backups", bytes: 640 * MB },
      { id: "fclientPacks", path: "%APPDATA%\\FClient\\packs", bytes: 2.1 * GB },
    ];
    return [...cacheFolders.map((f) => ({ id: f.id, path: f.path, bytes: f.bytes })), ...extra].filter((u) => u.bytes > 0).sort((a, b) => b.bytes - a.bytes);
  },
  open_folder() {
    return undefined;
  },

  profiles_state: () => ({ profiles: clone(profiles), available: ["fivemCfg", "graphics", "kvs", "citizenIni"] as ProfileItem[], preset, channel, fivemFound: true, fivemRunning: state.fivem.running }),
  async profile_save({ name, notes, items }) {
    await wait(500);
    const trimmed = String(name).trim();
    if (!trimmed) throw new Error("Give the profile a name.");
    const taken = new Set(profiles.map((p) => p.name));
    let unique = trimmed;
    for (let n = 2; taken.has(unique); n++) unique = `${trimmed} (${n})`;
    const made: Profile = { id: uuid(), name: unique, notes: String(notes ?? ""), createdAt: now().toISOString(), items: items as ProfileItem[] };
    profiles.push(made);
    return clone(made);
  },
  async profile_apply({ id }) {
    requireGameClosed();
    await wait(700);
    if (!profiles.some((p) => p.id === id)) throw new Error("That profile is gone.");
    preset = null;
    return "C:\\Users\\you\\AppData\\Roaming\\FClient\\backups\\settings-2026-12-13_04-12-00";
  },
  profile_delete({ id }) {
    const at = profiles.findIndex((p) => p.id === id);
    if (at >= 0) profiles.splice(at, 1);
  },
  async profile_export() {
    await wait(400);
  },
  async profile_import({ path }) {
    await wait(500);
    const made: Profile = { id: uuid(), name: String(path).split(/[\\/]/).pop()?.replace(/\.zip$/i, "") || "Imported", notes: "", createdAt: now().toISOString(), items: ["fivemCfg", "graphics"] };
    profiles.push(made);
    return clone(made);
  },
  async graphics_preset({ preset: next }) {
    requireGameClosed();
    await wait(600);
    preset = next as Preset;
    return "backup";
  },
  async set_update_channel({ channel: next }) {
    requireGameClosed();
    await wait(400);
    channel = String(next);
    return "backup";
  },

  quit() {
    window.close();
  },
};

export const bridge: Bridge = {
  async invoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
    const handler = commands[command];
    if (!handler) throw new Error(`The mock has no command "${command}".`);
    return (await handler(args)) as T;
  },
  async onState(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  async onOverlay(listener) {
    overlayListeners.add(listener);
    return () => overlayListeners.delete(listener);
  },
  window: { minimize: async () => undefined, toggleMaximize: async () => undefined, close: async () => undefined, startDragging: async () => undefined },
  async pickPath({ directory }) {
    return window.prompt(directory ? "Folder (mock)" : "File (mock)", directory ? "C:\\Games\\FiveM" : "C:\\Downloads\\Sunny Streets.zip");
  },
  async pickSavePath({ defaultName }) {
    return window.prompt("Save as (mock)", `C:\\Downloads\\${defaultName}`);
  },
  async openUrl(url) {
    window.open(url, "_blank", "noopener");
  },
};
