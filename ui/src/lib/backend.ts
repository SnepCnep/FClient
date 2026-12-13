// Every call into the Rust side goes through here. In the app that's Tauri's IPC; in a plain browser
// (`bun run dev` without Tauri) it's the in-memory mock in ./mock.ts, so the UI can be built and checked anywhere.

import type {
  BrowsePage,
  BrowseQuery,
  CacheFolder,
  CacheId,
  CleanResult,
  CrashReport,
  Edition,
  FriendRequestResult,
  LocalSettings,
  ModInstalled,
  OverlayView,
  ModsState,
  Pack,
  PacksState,
  Preset,
  Profile,
  ProfileItem,
  ProfilesState,
  ReShadeConnected,
  ReShadeInstalled,
  ServerStatus,
  Snapshot,
  SyncedSettings,
  Usage,
} from "./types";

export interface Bridge {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  /** Fresh snapshots pushed by the engine (the "state" event). Returns an unsubscribe. */
  onState(listener: (snapshot: Snapshot) => void): Promise<() => void>;
  /** The overlay's own view, pushed when it changes (the "overlay" event). */
  onOverlay(listener: (view: OverlayView) => void): Promise<() => void>;
  window: { minimize(): Promise<void>; toggleMaximize(): Promise<void>; close(): Promise<void>; startDragging(): Promise<void> };
  pickPath(options: { directory?: boolean; extensions?: string[]; title: string }): Promise<string | null>;
  pickSavePath(options: { defaultName: string; title: string }): Promise<string | null>;
  openUrl(url: string): Promise<void>;
}

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const bridge: Promise<Bridge> = inTauri ? import("./tauri").then((m) => m.bridge) : import("./mock").then((m) => m.bridge);

export async function getBridge(): Promise<Bridge> {
  return bridge;
}

/** Commands reject with the Rust side's message (a string); make that an Error with the same text. */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await (await bridge).invoke<T>(command, args);
  } catch (err) {
    throw err instanceof Error ? err : new Error(String(err));
  }
}

// Argument names are camelCase: Tauri maps them to the Rust parameters (server_id → serverId).
export const api = {
  getState: () => call<Snapshot>("get_state"),
  setWindowVisible: (visible: boolean) => call<void>("set_window_visible", { visible }),

  /** `bringOffline`: what was used without an account on this PC comes into the account. */
  login: (username: string, password: string, bringOffline = false) => call<Snapshot>("login", { username, password, bringOffline }),
  register: (username: string, password: string, bringOffline = false) => call<Snapshot>("register", { username, password, bringOffline }),
  loginDiscord: (bringOffline = false) => call<Snapshot>("login_discord", { bringOffline }),
  /** Use FClient without an account, or go back to the sign-in screen from there. */
  useOffline: () => call<Snapshot>("use_offline"),
  leaveOffline: () => call<Snapshot>("leave_offline"),
  logout: () => call<void>("logout"),
  dismissNotice: () => call<void>("dismiss_notice"),

  launchFivem: (edition?: Edition) => call<void>("launch_fivem", { edition: edition ?? null }),
  join: (serverId: string) => call<void>("join", { serverId }),
  serverStatus: (addresses: string[]) => call<Record<string, ServerStatus>>("server_status", { addresses }),

  addServer: (address: string, name?: string, edition?: Edition) => call<string>("add_server", { address, name: name ?? null, edition: edition ?? null }),
  updateServer: (id: string, patch: { name?: string; isPinned?: boolean; removed?: boolean }) => call<void>("update_server", { id, patch }),
  /** A Windows shortcut that joins the server (or, without one, the server played last). Returns its name. */
  createShortcut: (serverId: string | null, place: "desktop" | "startMenu", name: string) => call<string>("create_shortcut", { serverId, place, name }),
  setServerEdition: (id: string, edition: Edition) => call<void>("set_server_edition", { id, edition }),
  setSettings: (settings: SyncedSettings, local: LocalSettings) => call<void>("set_settings", { settings, local }),
  searchFolders: () => call<Snapshot>("search_folders"),
  queueWatch: (address: string, name: string) => call<void>("queue_watch", { address, name }),
  queueUnwatch: (address: string) => call<void>("queue_unwatch", { address }),
  cancelReconnect: () => call<void>("cancel_reconnect"),

  overlayView: () => call<OverlayView>("overlay_view"),
  /** An overlay window's content size: the window gets exactly that. */
  overlayFit: (width: number, height: number) => call<void>("overlay_fit", { width, height }),
  overlayClosePanel: () => call<void>("overlay_close_panel"),
  overlayOpenApp: () => call<void>("overlay_open_app"),
  overlayMoveWidget: () => call<void>("overlay_move_widget"),
  overlayMoveDone: () => call<void>("overlay_move_done"),
  overlayResetPositions: () => call<void>("overlay_reset_positions"),
  overlayTestToast: (title: string, body: string) => call<void>("overlay_test_toast", { title, body }),
  overlayDismissToast: () => call<void>("overlay_dismiss_toast"),

  friendRequest: (query: string) => call<FriendRequestResult>("friend_request", { query }),
  acceptRequest: (id: string) => call<void>("accept_request", { id }),
  dismissRequest: (id: string) => call<void>("dismiss_request", { id }),
  removeFriend: (userId: string) => call<void>("remove_friend", { userId }),

  packsState: () => call<PacksState>("packs_state"),
  packImport: (path: string) => call<Pack>("pack_import", { path }),
  packApply: (id: string) => call<void>("pack_apply", { id }),
  packRestore: () => call<void>("pack_restore"),
  packRemove: (id: string) => call<void>("pack_remove", { id }),
  packExport: (id: string, path: string) => call<void>("pack_export", { id, path }),
  packCapture: (name: string, author: string, description: string) => call<Pack>("pack_capture", { name, author, description }),
  setModsEnabled: (enabled: boolean) => call<void>("set_mods_enabled", { enabled }),
  setServerPack: (serverId: string, packId: string | null) => call<void>("set_server_pack", { serverId, packId }),
  setServerProfile: (serverId: string, profileId: string | null) => call<void>("set_server_profile", { serverId, profileId }),
  packPreview: (id: string) => call<string | null>("pack_preview", { id }),

  modsState: () => call<ModsState>("mods_state"),
  modSetEnabled: (id: string, enabled: boolean) => call<void>("mod_set_enabled", { id, enabled }),
  modRemove: (id: string) => call<string>("mod_remove", { id }),
  modInstall: (path: string) => call<ModInstalled>("mod_install", { path }),
  nveSetEnabled: (enabled: boolean) => call<number>("nve_set_enabled", { enabled }),
  reshadeInstall: (path: string) => call<[ReShadeInstalled, ReShadeConnected | null]>("reshade_install", { path }),
  reshadeSetEnabled: (enabled: boolean) => call<void>("reshade_set_enabled", { enabled }),
  reshadeConnect: (preset: string | null) => call<ReShadeConnected>("reshade_connect", { preset }),
  reshadeRemove: () => call<string>("reshade_remove"),

  browseServers: (query: BrowseQuery, refresh = false) => call<BrowsePage>("browse_servers", { query, refresh }),

  toolsCache: (edition?: Edition) => call<CacheFolder[]>("tools_cache", { edition: edition ?? null }),
  toolsClean: (ids: CacheId[], edition?: Edition) => call<CleanResult>("tools_clean", { ids, edition: edition ?? null }),
  toolsCrashes: (edition?: Edition) => call<CrashReport>("tools_crashes", { edition: edition ?? null }),
  toolsDisk: (edition?: Edition) => call<Usage[]>("tools_disk", { edition: edition ?? null }),
  openFolder: (path: string) => call<void>("open_folder", { path }),

  profilesState: (edition?: Edition) => call<ProfilesState>("profiles_state", { edition: edition ?? null }),
  profileSave: (name: string, notes: string, items: ProfileItem[], edition?: Edition) => call<Profile>("profile_save", { name, notes, items, edition: edition ?? null }),
  profileApply: (id: string, edition?: Edition) => call<string>("profile_apply", { id, edition: edition ?? null }),
  profileDelete: (id: string) => call<void>("profile_delete", { id }),
  profileExport: (id: string, path: string) => call<void>("profile_export", { id, path }),
  profileImport: (path: string) => call<Profile>("profile_import", { path }),
  graphicsPreset: (preset: Preset, edition?: Edition) => call<string>("graphics_preset", { preset, edition: edition ?? null }),
  setUpdateChannel: (channel: string, edition?: Edition) => call<string>("set_update_channel", { channel, edition: edition ?? null }),

  quit: () => call<void>("quit"),
};
