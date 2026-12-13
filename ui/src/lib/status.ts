// Live server status for the addresses on screen, shared by every page. The Rust side caches a minute too and asks
// Cfx.re (or the server itself), never the FClient backend.

import { useEffect, useState } from "react";
import { api } from "./backend";
import type { ServerStatus } from "./types";

const cache = new Map<string, ServerStatus>();
const REFRESH_MS = 60_000;

/** Status per address (missing = still checking). Refreshes every minute while the page shows. */
export function useServerStatus(addresses: string[]): Record<string, ServerStatus> {
  const key = [...new Set(addresses)].sort().join("|");
  const [statuses, setStatuses] = useState<Record<string, ServerStatus>>(() => pick(key));

  useEffect(() => {
    if (!key) return;
    let alive = true;
    const list = key.split("|");
    const load = () =>
      api
        .serverStatus(list)
        .then((result) => {
          for (const [address, status] of Object.entries(result)) cache.set(address, status);
          if (alive) setStatuses(pick(key));
        })
        .catch(() => undefined);
    setStatuses(pick(key));
    void load();
    const timer = setInterval(() => document.visibilityState === "visible" && void load(), REFRESH_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [key]);

  return statuses;
}

function pick(key: string): Record<string, ServerStatus> {
  const out: Record<string, ServerStatus> = {};
  for (const address of key ? key.split("|") : []) {
    const status = cache.get(address);
    if (status) out[address] = status;
  }
  return out;
}
