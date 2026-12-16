// The one piece of global state: the engine's latest snapshot. The engine pushes a new one on every change, so the
// UI never polls for it.

import { useEffect, useState, useSyncExternalStore } from "react";
import { api, getBridge } from "./backend";
import type { Snapshot } from "./types";

let current: Snapshot | null = null;
const subscribers = new Set<() => void>();

function set(next: Snapshot) {
  current = next;
  subscribers.forEach((notify) => notify());
}

let started = false;
function start() {
  if (started) return;
  started = true;
  void getBridge().then((bridge) => bridge.onState(set));
  void api.getState().then(set);
  // The overlay's windows aren't "the window" (they show over the game while the app's window may be closed).
  if (location.hash.startsWith("#overlay=")) return;
  // The engine only refreshes friends while the window shows (and once a minute otherwise).
  const visible = () => void api.setWindowVisible(document.visibilityState === "visible").catch(() => undefined);
  document.addEventListener("visibilitychange", visible);
  visible();
}

/** The latest snapshot (null until the first one arrived). */
export function useSnapshot(): Snapshot | null {
  start();
  return useSyncExternalStore(
    (notify) => {
      subscribers.add(notify);
      return () => subscribers.delete(notify);
    },
    () => current,
  );
}

/** Commands that answer with a snapshot (sign-in) hand it over at once, before the event arrives. */
export function acceptSnapshot(snapshot: Snapshot) {
  set(snapshot);
}

/** Re-renders every `ms` while mounted (running timers, "5 minutes ago"). */
export function useTick(ms: number): number {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const id = setInterval(() => setTick((t) => t + 1), ms);
    return () => clearInterval(id);
  }, [ms]);
  return tick;
}
