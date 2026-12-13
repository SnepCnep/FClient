// The real bridge: Tauri's IPC, window and plugins. Only loaded inside the app.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { Bridge } from "./backend";
import type { OverlayView, Snapshot } from "./types";

export const bridge: Bridge = {
  invoke: (command, args) => invoke(command, args),
  onState: (listener) => listen<Snapshot>("state", (event) => listener(event.payload)),
  onOverlay: (listener) => listen<OverlayView>("overlay", (event) => listener(event.payload)),
  window: {
    minimize: () => getCurrentWindow().minimize(),
    toggleMaximize: () => getCurrentWindow().toggleMaximize(),
    close: () => getCurrentWindow().close(),
    startDragging: () => getCurrentWindow().startDragging(),
  },
  async pickPath({ directory, extensions, title }) {
    const picked = await open({
      title,
      directory: directory ?? false,
      multiple: false,
      filters: extensions ? [{ name: extensions.join(", "), extensions }] : undefined,
    });
    return typeof picked === "string" ? picked : null;
  },
  async pickSavePath({ defaultName, title }) {
    return (await save({ title, defaultPath: defaultName, filters: [{ name: "Zip", extensions: ["zip"] }] })) ?? null;
  },
  openUrl: (url) => openUrl(url),
};
