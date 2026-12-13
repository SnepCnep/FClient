// What the Rust side sends, field for field (serde camelCase). Keep in step with src-tauri/src/state.rs,
// src-tauri/src/commands.rs and crates/core/src/{protocol,account,settings,packs,cfx}.rs.

export type Edition = "legacy" | "enhanced";
export type PresenceState = "online" | "idle" | "playing" | "offline";
export type ModPolicy = "allMods" | "graphicsAndAudio" | "noMods";

export interface Me {
  id: string;
  username: string;
  role: string;
  friendKey: string;
  avatarVersion: string | null;
}

export interface ServerDoc {
  id: string;
  name: string;
  address: string;
  isPinned: boolean;
  autoAdded: boolean;
  removed: boolean;
  addedAt: string;
  endpoints?: string;
  /** Unknown = played on Legacy. */
  edition?: Edition;
}

export interface Total {
  serverId: string | null;
  seconds: number;
  sessions: number;
  lastPlayedAt: string | null;
}

export interface DayTotal {
  /** YYYY-MM-DD, local day. */
  day: string;
  seconds: number;
}

export interface PlaytimeView {
  /** Most played first. */
  totals: Total[];
  /** The last 14 days, oldest first. */
  days: DayTotal[];
}

export interface FriendPresence {
  state: PresenceState;
  serverName: string | null;
  serverAddress: string | null;
  since: string | null;
  lastSeen: string | null;
}

export interface Friend {
  userId: string;
  username: string;
  avatarVersion: string | null;
  discord: string | null;
  friendsSince: string | null;
  presence: FriendPresence;
}

export interface FriendRequest {
  id: string;
  userId: string;
  username: string;
  avatarVersion: string | null;
  createdAt: string;
}

export interface FriendList {
  friends: Friend[];
  incoming: FriendRequest[];
  outgoing: FriendRequest[];
}

export interface Announcement {
  id: string;
  text: string;
  link: string | null;
  linkText: string | null;
  /** "info", "release" or "warning". */
  tone: string;
}

export interface SyncedSettings {
  theme: "system" | "dark" | "light";
  language: "en" | "nl";
  trackPlaytime: boolean;
  autoAddServers: boolean;
  shareActivity: boolean;
  notifyFriendPlaying: boolean;
  notifyFriendOnMyServers: boolean;
  notifyFriendSameServer: boolean;
  appearOffline: boolean;
  friendRequests: "everyone" | "key" | "nobody";
  /** Keys from other versions ride along untouched. */
  [other: string]: unknown;
}

export interface LocalSettings {
  closeToTray: boolean;
  startWithWindows: boolean;
  fivemFolder: string | null;
  enhancedFolder: string | null;
  restartOnJoin: boolean;
  /** Server id → pack id, or "none". */
  serverPacks: Record<string, string>;
  /** Server id → settings profile id. */
  serverProfiles: Record<string, string>;
  gtaFolder: string | null;
  gtaEnhancedFolder: string | null;
  reconnect: ReconnectMode;
  notifyDisconnect: boolean;
  discordStatus: boolean;
  overlay: OverlaySettings;
}

/** Where a window was dragged to (screen pixels). */
export interface ScreenPosition {
  x: number;
  y: number;
}

export type ToastCorner = "top-right" | "top-left" | "bottom-right" | "bottom-left";

/** The in-game overlay (this PC only). */
export interface OverlaySettings {
  enabled: boolean;
  /** Opens the panel over the game, e.g. "Ctrl+Shift+F". */
  hotkey: string;
  panelServer: boolean;
  panelFriends: boolean;
  panelRequests: boolean;
  panelPosition: ScreenPosition | null;
  widget: boolean;
  /** "server": friends on your server; "online": every friend online. */
  widgetFriends: "server" | "online";
  widgetServer: boolean;
  widgetSession: boolean;
  widgetClock: boolean;
  widgetOnlyInGame: boolean;
  widgetPosition: ScreenPosition | null;
  /** 0.4–1. */
  opacity: number;
  /** 0.8–1.4. */
  scale: number;
  toasts: boolean;
  toastCorner: ToastCorner;
  toastSeconds: number;
}

/** A notification over the game. */
export interface OverlayToast {
  id: number;
  title: string;
  body: string;
  seconds: number;
}

/** What the overlay's windows show besides the snapshot. */
export interface OverlayView {
  inGame: boolean;
  /** The widget is being dragged into place. */
  moving: boolean;
  toast: OverlayToast | null;
  /** Goes up every time the panel opens. */
  panelSeq: number;
}

export type ReconnectMode = "off" | "crash" | "both";
export type FolderSource = "chosen" | "fivem" | "rockstar" | "steam" | "epic" | "folder";
export interface GameFolder {
  path: string;
  source: FolderSource;
}

export interface Snapshot {
  version: string;
  apiUrl: string;
  signedIn: boolean;
  /** Used without an account: everything stays on this PC. */
  offline: boolean;
  /** On the sign-in screen: what was used without an account, which signing in can bring along. */
  offlineData: { servers: number; sessions: number } | null;
  me: Me | null;
  sync: { state: "synced" | "pending" | "syncing" | "offline" | "paused" | "local"; message: string | null; pending: number };
  notice: string | null;
  fivem: {
    installed: boolean;
    legacy: string | null;
    enhanced: string | null;
    running: boolean;
    game: boolean;
    edition: Edition | null;
    /** Where GTA V and GTA V Enhanced themselves are. */
    games: { legacy: GameFolder | null; enhanced: GameFolder | null };
  };
  playing: { serverId: string | null; serverName: string | null; startedAt: string } | null;
  servers: ServerDoc[];
  playtime: PlaytimeView | null;
  friends: FriendList;
  announcement: Announcement | null;
  settings: SyncedSettings;
  local: LocalSettings;
  /** A rejoin waiting to happen after FiveM dropped you, or null. */
  reconnect: Rejoin | null;
  /** Full servers watched for a free slot. */
  queue: QueueWatch[];
  /** The in-game overlay: whether Windows took its shortcut. */
  overlay: { hotkeyOk: boolean };
  /** A newer FClient, with its release page. */
  update: { version: string; url: string } | null;
}

export type DisconnectKind = "crash" | "kick" | "connectionLost" | "ban";

export interface Rejoin {
  serverId: string;
  serverName: string;
  /** When FClient opens the server again (ISO time). */
  at: string;
  kind: DisconnectKind;
  detail: string | null;
}

export interface QueueWatch {
  address: string;
  name: string;
  since: string;
}

export interface ServerStatus {
  online: boolean;
  name: string | null;
  players: number;
  maxPlayers: number;
  iconUrl: string | null;
  /** The listing's wide banner (Cfx.re image host), or null. */
  bannerUrl: string | null;
  /** Which FiveM it runs on, from the Cfx.re list (null: not listed). */
  edition: Edition | null;
  endpoints: string[];
  pureLevel: number | null;
  locale: string | null;
  modPolicy: ModPolicy;
}

export interface PackManifest {
  format: number;
  name: string;
  version: string;
  author: string;
  description: string;
  preview: string | null;
}

export interface Pack {
  id: string;
  manifest: PackManifest;
  files: number;
  bytes: number;
  hasPrograms: boolean;
  hasReshade: boolean;
  hasGameFiles: boolean;
  touchesCitizen: boolean;
  previewPath: string | null;
}

export interface Applied {
  id: string;
  name: string;
  appliedAt: string;
  written: string[];
  backedUp: string[];
  backupDir: string;
}

export interface PacksState {
  packs: Pack[];
  applied: Applied | null;
  modsEnabled: boolean;
  /** FiveM Legacy was found (packs go there). */
  fivemFound: boolean;
  enhancedFound: boolean;
  fivemRunning: boolean;
}

export interface FriendRequestResult {
  /** "pending", or "accepted" when they had already asked you. */
  status: string;
  username: string;
}

// ---------- Browse servers (crates/core/src/browse.rs) ----------

export interface ListedServer {
  code: string;
  address: string;
  name: string;
  description: string;
  players: number;
  maxPlayers: number;
  locale: string | null;
  tags: string[];
  iconUrl: string | null;
  /** The listing's wide banner (Cfx.re image host), or null. */
  bannerUrl: string | null;
  /** Legacy or Enhanced, from the listing. */
  edition: Edition;
}

export interface BrowseQuery {
  text: string;
  locale: string | null;
  tag: string | null;
  edition: Edition | null;
  hideEmpty: boolean;
  hideFull: boolean;
  sort: "players" | "name";
  offset: number;
  limit: number;
}

export interface Facet {
  value: string;
  count: number;
}

export interface BrowsePage {
  total: number;
  all: number;
  servers: ListedServer[];
  locales: Facet[];
  tags: Facet[];
  fetchedAt: string;
}

// ---------- Tools (crates/core/src/maintenance.rs) ----------

export type CacheId = "cache" | "serverCache" | "serverCachePriv" | "nuiStorage" | "logs" | "crashes" | "gameStorage";

export interface CacheFolder {
  id: CacheId;
  path: string;
  exists: boolean;
  bytes: number;
  files: number;
  recommended: boolean;
}

export interface CleanResult {
  freed: number;
  skipped: number;
}

export interface Crash {
  at: string;
  file: string;
  message: string[];
}

export interface CrashReport {
  last7Days: number;
  recent: Crash[];
  folder: string;
}

export interface Usage {
  id: string;
  path: string;
  bytes: number;
}

// ---------- Game settings (crates/core/src/profiles.rs, src-tauri/src/cmd_profiles.rs) ----------

export type ProfileItem = "fivemCfg" | "graphics" | "kvs" | "citizenIni";
export type Preset = "low" | "medium" | "high";

export interface Profile {
  id: string;
  name: string;
  notes: string;
  createdAt: string;
  items: ProfileItem[];
}

export interface ProfilesState {
  profiles: Profile[];
  available: ProfileItem[];
  preset: Preset | null;
  channel: string | null;
  fivemFound: boolean;
  fivemRunning: boolean;
}

/** A mod file or folder in FiveM.app\mods or \plugins (ReShade's own files are on its card). */
export interface ModItem {
  /** "mods/<name>" or "plugins/<name>". */
  id: string;
  root: "mods" | "plugins";
  name: string;
  enabled: boolean;
  folder: boolean;
  files: number;
  bytes: number;
  /** Part of NaturalVision Evolved. */
  nve: boolean;
  /** The graphics pack it came with (managed on the Packs page). */
  pack: string | null;
}

export interface NveState {
  installed: boolean;
  enabled: boolean;
  /** Some parts on, others off. */
  partly: boolean;
  files: number;
  bytes: number;
}

export interface ReShadeState {
  installed: boolean;
  enabled: boolean;
  version: string | null;
  /** Preset files in plugins, relative with "/". */
  presets: string[];
  activePreset: string | null;
  effects: number;
  /** ReShade.ini points at every shader folder and a preset. */
  connected: boolean;
  /** ReShade's "full add-on support" build, made for single-player games. */
  fullAddons: boolean;
  /** Effects the active preset uses that aren't installed. */
  missing: string[];
}

export interface ModsState {
  appFolder: string | null;
  enhancedOnly: boolean;
  fivemRunning: boolean;
  /** Mods aren't switched off on the Packs page. */
  modsOn: boolean;
  items: ModItem[];
  nve: NveState;
  reshade: ReShadeState;
  /** ReShade came with this graphics pack. */
  reshadePack: string | null;
}

export interface ModInstalled {
  files: number;
  backup: string | null;
  nve: boolean;
  reshade: boolean;
}

export interface ReShadeInstalled {
  dll: boolean;
  shaderFiles: number;
  presets: number;
  backup: string | null;
}

export interface ReShadeConnected {
  preset: string | null;
  shaderFolders: number;
  textureFolders: number;
  effects: number;
  missing: string[];
  backup: string | null;
}
