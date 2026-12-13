// How a server looks everywhere: its Cfx.re icon (or its first letter on a colour made from its name), its banner (or
// the blurred icon) behind cards, and the live player count.

import { useState, type CSSProperties, type ReactNode } from "react";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { number } from "../lib/format";
import { useSnapshot } from "../lib/store";
import type { ServerStatus } from "../lib/types";
import Icon from "./Icon";
import { toast, toastError } from "./Toast";
import { StatusDot } from "./ui";

/** A stable hue per name, for servers without an icon. */
export function hueOf(name: string): number {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return h % 360;
}

export function ServerIcon({ name, src, size = 40, live }: { name: string; src?: string | null; size?: number; live?: boolean }) {
  const [broken, setBroken] = useState<string | null>(null);
  const show = src && src !== broken;
  return (
    <span
      className={`server-icon${live ? " is-live" : ""}`}
      style={{ width: size, height: size, fontSize: size * 0.42, ...(show ? {} : { background: `linear-gradient(135deg, hsl(${hueOf(name)} 55% 46%), hsl(${(hueOf(name) + 50) % 360} 60% 28%))` }) }}
      aria-hidden
    >
      {show ? <img src={src} alt="" width={size} height={size} loading="lazy" onError={() => setBroken(src)} /> : (name.trim()[0] ?? "?").toUpperCase()}
    </span>
  );
}

/** The server's banner as a backdrop (cards, the hero, the detail panel); without one, its icon big and blurred. */
export function ServerArt({ name, src, banner, className, children }: { name: string; src?: string | null; banner?: string | null; className?: string; children?: ReactNode }) {
  const [broken, setBroken] = useState<string[]>([]);
  const fail = (url: string) => setBroken((list) => [...list, url]);
  const showBanner = banner && !broken.includes(banner) ? banner : null;
  const showIcon = !showBanner && src && !broken.includes(src) ? src : null;
  return (
    <div className={`art${showBanner ? " has-banner" : ""}${className ? ` ${className}` : ""}`} style={{ "--art-hue": hueOf(name) } as CSSProperties}>
      <div className="art-bg" aria-hidden>
        {showBanner && <img className="art-banner" src={showBanner} alt="" onError={() => fail(showBanner)} />}
        {showIcon && <img className="art-blur" src={showIcon} alt="" onError={() => fail(showIcon)} />}
        <div className="art-shade" />
      </div>
      {children}
    </div>
  );
}

/** "184 / 200" with a dot, "Offline", or "Checking…". */
export function Players({ status }: { status?: ServerStatus }) {
  const { t, lang } = useApp();
  if (!status) return <span className="faint">{t.servers.checking}</span>;
  if (!status.online) return <StatusDot state="down">{t.servers.offline}</StatusDot>;
  return (
    <StatusDot state="up">
      <span className="num">{number(status.players, lang)}</span>
      <span className="faint num">/ {number(status.maxPlayers, lang)}</span>
    </StatusDot>
  );
}

/** How full a server is, as a thin bar (with the numbers next to it in text). */
export function Capacity({ players, max }: { players: number; max: number }) {
  const share = max > 0 ? Math.min(1, players / max) : 0;
  return (
    <span className={`capacity${share >= 1 ? " is-full" : share >= 0.85 ? " is-busy" : ""}`} aria-hidden>
      <span style={{ width: `${Math.max(share > 0 ? 4 : 0, share * 100)}%` }} />
    </span>
  );
}

/** For a full server: FClient checks it every 20 s (for up to an hour) and says when there's a free slot. Shown while
 *  the server is full, and while it's being watched. */
export function QueueButton({ address, name, full, small }: { address: string; name: string; full: boolean; small?: boolean }) {
  const { t } = useApp();
  const snapshot = useSnapshot();
  const watched = snapshot?.queue.some((q) => q.address === address.trim().toLowerCase()) ?? false;
  if (!full && !watched) return null;
  const size = small ? " btn-sm" : "";
  if (watched) {
    return (
      <button type="button" className={`btn btn-watching${size}`} title={t.queue.watchingHint} onClick={() => void api.queueUnwatch(address).catch(toastError)}>
        <Icon name="bell" size={small ? 13 : 15} />
        {t.queue.watching}
      </button>
    );
  }
  return (
    <button type="button" className={`btn${size}`} title={t.queue.watchHint} onClick={() => void api.queueWatch(address, name).then(() => toast(t.queue.watchingToast(name)), toastError)}>
      <Icon name="bell" size={small ? 13 : 15} />
      {t.queue.watch}
    </button>
  );
}
