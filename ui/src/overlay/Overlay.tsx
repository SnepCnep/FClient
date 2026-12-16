// The in-game overlay's three windows: the panel (opened with the shortcut), the friends widget and a notification.
// Each is its own small, transparent window over the game; which one this page is comes from its address
// (#overlay=panel, widget or toast). They render from the app's snapshot plus the overlay's own view, and tell the
// window how big their content is, so the rest of the screen stays the game's.

import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type MouseEvent, type RefObject } from "react";
import Icon from "../components/Icon";
import { Avatar, avatarUrl } from "../components/ui";
import { api, getBridge } from "../lib/backend";
import { duration, timer } from "../lib/format";
import { strings, type Lang, type Strings } from "../lib/i18n";
import { useSnapshot, useTick } from "../lib/store";
import type { Friend, OverlayView, ServerDoc, ServerStatus, Snapshot } from "../lib/types";

export type OverlayKind = "panel" | "widget" | "toast";

export function overlayKind(): OverlayKind | null {
  const match = /^#overlay=(panel|widget|toast)$/.exec(location.hash);
  return match ? (match[1] as OverlayKind) : null;
}

function useView(): OverlayView | null {
  const [view, setView] = useState<OverlayView | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void getBridge()
      .then((bridge) => bridge.onOverlay(setView))
      .then((unlisten) => (gone ? unlisten() : (off = unlisten)));
    void api.overlayView().then(setView);
    return () => {
      gone = true;
      off?.();
    };
  }, []);
  return view;
}

/** Tells the window the content's size whenever it changes (and again for every new `key`, e.g. a new toast). */
function useFit(ref: RefObject<HTMLElement | null>, key: unknown) {
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    let last = "";
    const report = (force: boolean) => {
      const box = element.getBoundingClientRect();
      const size = `${Math.ceil(box.width)}x${Math.ceil(box.height)}`;
      if (!force && size === last) return;
      last = size;
      void api.overlayFit(Math.ceil(box.width), Math.ceil(box.height)).catch(() => undefined);
    };
    const observer = new ResizeObserver(() => report(false));
    observer.observe(element);
    report(true);
    return () => observer.disconnect();
  }, [ref, key]);
}

const clock = (lang: Lang) => new Date().toLocaleTimeString(lang === "nl" ? "nl-NL" : "en-GB", { hour: "2-digit", minute: "2-digit" });

/** A friend's server is the one you play on (its address, or one of the addresses it's known by). */
function sameServer(server: ServerDoc | undefined, address: string | null): boolean {
  if (!server || !address) return false;
  const a = address.trim().toLowerCase();
  return server.address.toLowerCase() === a || (server.endpoints ?? "").split(",").some((e) => e.trim().toLowerCase() === a);
}

/** The server you play on now (null while the game doesn't run or the server isn't known). */
function currentServer(snapshot: Snapshot): ServerDoc | undefined {
  const id = snapshot.fivem.game ? snapshot.playing?.serverId : null;
  return id ? snapshot.servers.find((s) => s.id === id) : undefined;
}

function status(t: Strings, friend: Friend): string {
  const p = friend.presence;
  if (p.state === "playing") return p.serverName || t.overlay.playing;
  return p.state === "idle" ? t.overlay.idle : t.overlay.online;
}

const byPresence = (a: Friend, b: Friend) => {
  const rank = (f: Friend) => (f.presence.state === "playing" ? 0 : f.presence.state === "online" ? 1 : 2);
  return rank(a) - rank(b) || a.username.localeCompare(b.username, undefined, { sensitivity: "base" });
};

export default function Overlay({ kind }: { kind: OverlayKind }) {
  const snapshot = useSnapshot();
  const view = useView();
  const lang: Lang = snapshot?.settings.language === "nl" ? "nl" : "en";

  useEffect(() => {
    // Over a game it's always the dark look, on a transparent page.
    const root = document.documentElement;
    root.dataset.theme = "dark";
    root.classList.add("overlay-doc");
    root.lang = lang;
  }, [lang]);

  if (!snapshot || !view) return null;
  const t = strings[lang];
  const o = snapshot.local.overlay;
  const style = { zoom: o.scale, "--ov-alpha": o.opacity } as CSSProperties;
  if (kind === "panel") return <Panel snapshot={snapshot} view={view} t={t} lang={lang} style={style} />;
  if (kind === "widget") return <Widget snapshot={snapshot} view={view} t={t} lang={lang} style={style} />;
  return view.toast ? <Toast view={view} style={style} /> : null;
}

type Props = { snapshot: Snapshot; view: OverlayView; t: Strings; lang: Lang; style: CSSProperties };

/** The panel: your server and this session, friends online (with Join), and a few buttons. Esc closes it. */
function Panel({ snapshot, view, t, lang, style }: Props) {
  const root = useRef<HTMLDivElement>(null);
  useFit(root, view.panelSeq);
  useTick(1000);
  const o = snapshot.local.overlay;
  const server = currentServer(snapshot);
  const [live, setLive] = useState<ServerStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Fresh players and logo every time it opens.
  const address = server?.address ?? null;
  useEffect(() => {
    setError(null);
    setLive(null);
    if (!address || !o.panelServer) return;
    let gone = false;
    void api
      .serverStatus([address])
      .then((statuses) => !gone && setLive(Object.values(statuses)[0] ?? null))
      .catch(() => undefined);
    return () => {
      gone = true;
    };
  }, [address, view.panelSeq, o.panelServer]);

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") void api.overlayClosePanel();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const playing = snapshot.fivem.game;
  const session = playing && snapshot.playing ? timer(snapshot.playing.startedAt) : "—";
  const eyebrow = server ? t.overlay.playingOn : playing ? t.overlay.playingFivem : t.overlay.notOnServer;
  const name = server?.name ?? (playing ? t.overlay.serverUnknown : snapshot.fivem.running ? t.overlay.starting : t.overlay.closed);
  const full = live && live.online && live.maxPlayers > 0 ? live : null;

  const online = snapshot.friends.friends.filter((f) => f.presence.state !== "offline").sort(byPresence);
  const requests = o.panelRequests ? snapshot.friends.incoming.length : 0;

  async function join(friend: Friend) {
    const p = friend.presence;
    if (!p.serverAddress) return;
    try {
      const id = await api.addServer(p.serverAddress, p.serverName ?? undefined);
      await api.overlayClosePanel();
      await api.join(id);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  const drag = (e: MouseEvent) => {
    if (e.button === 0 && !(e.target as HTMLElement).closest("button")) void getBridge().then((b) => b.window.startDragging());
  };

  return (
    <div className="ov-root ov-panel" ref={root} style={style}>
      <div className="ov-card">
        <header className="ov-head" onMouseDown={drag}>
          <img src="/logo.png" alt="" width={28} height={28} />
          <span className="ov-head-text">
            <strong>FClient</strong>
            <span className="ov-faint">{t.overlay.subtitle}</span>
          </span>
          <span className="ov-clock num">{clock(lang)}</span>
          <button type="button" className="ov-icon-btn" title={t.overlay.close} aria-label={t.overlay.close} onClick={() => void api.overlayClosePanel()}>
            <Icon name="close" size={14} />
          </button>
        </header>

        {o.panelServer && (
          <section className="ov-server">
            <div className="ov-server-top">
              <span className="ov-server-icon">{full?.iconUrl ? <img src={full.iconUrl} alt="" /> : <Icon name="server" size={18} />}</span>
              <span className="ov-server-text">
                <span className="ov-eyebrow">{eyebrow}</span>
                <strong className="ov-server-name">{name}</strong>
              </span>
            </div>
            <div className="ov-stats">
              <span>
                <span className="ov-eyebrow">{t.overlay.session}</span>
                <strong className="num">{session}</strong>
              </span>
              <span>
                <span className="ov-eyebrow">{t.overlay.players}</span>
                <strong className="num">{full ? `${full.players} / ${full.maxPlayers}` : "—"}</strong>
                {full && (
                  <span className="ov-bar" aria-hidden>
                    <span style={{ width: `${Math.min(100, (full.players / full.maxPlayers) * 100)}%` }} />
                  </span>
                )}
              </span>
            </div>
          </section>
        )}

        {o.panelFriends && (
          <section className="ov-friends">
            <div className="ov-friends-head">
              <span className="ov-eyebrow">{t.overlay.friendsOnline}</span>
              {online.length > 0 && <span className="ov-count num">{online.length}</span>}
              {requests > 0 && <span className="ov-requests">{t.overlay.requests(requests)}</span>}
            </div>
            {online.length === 0 ? (
              <p className="ov-empty">{t.overlay.noFriendsOnline}</p>
            ) : (
              <ul className="ov-list">
                {online.slice(0, 12).map((f) => (
                  <li key={f.userId}>
                    <Avatar name={f.username} src={avatarUrl(snapshot.apiUrl, f.userId, f.avatarVersion)} presence={f.presence.state} size={30} />
                    <span className="ov-friend-text">
                      <strong>{f.username}</strong>
                      <span className={`ov-faint presence-${f.presence.state}`}>{status(t, f)}</span>
                    </span>
                    {f.presence.state === "playing" && f.presence.serverAddress && !sameServer(server, f.presence.serverAddress) && (
                      <button type="button" className="ov-btn ov-btn-accent" onClick={() => void join(f)}>
                        <Icon name="play" size={12} />
                        {t.overlay.join}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}

        {error && <p className="ov-error">{error}</p>}

        <div className="ov-actions">
          <button type="button" className="ov-btn" onClick={() => void api.overlayMoveWidget()}>
            <Icon name="grid" size={14} />
            {t.overlay.moveWidget}
          </button>
          <button type="button" className="ov-btn" onClick={() => void api.overlayOpenApp()}>
            <Icon name="external" size={14} />
            {t.overlay.openApp}
          </button>
        </div>
        <p className="ov-hint">{t.overlay.hint(o.hotkey)}</p>
      </div>
    </div>
  );
}

/** The friends widget: pills with your server and friends, like a voice overlay. Clicks go through it (except while
 *  it's being moved). */
function Widget({ snapshot, view, t, lang, style }: Props) {
  const root = useRef<HTMLDivElement>(null);
  useFit(root, view.moving);
  useTick(10_000);
  const o = snapshot.local.overlay;
  const playing = snapshot.fivem.game;
  const server = currentServer(snapshot);

  const parts: string[] = [];
  if (o.widgetSession && playing && snapshot.playing) parts.push(duration((Date.now() - Date.parse(snapshot.playing.startedAt)) / 1000));
  if (o.widgetClock) parts.push(clock(lang));
  const header = o.widgetServer || parts.length > 0;

  const friends = snapshot.friends.friends
    .filter((f) =>
      o.widgetFriends === "online"
        ? f.presence.state !== "offline"
        : !!server && f.presence.state === "playing" && sameServer(server, f.presence.serverAddress),
    )
    .sort(byPresence)
    .slice(0, 12);

  const drag = (e: MouseEvent) => {
    if (view.moving && e.button === 0 && !(e.target as HTMLElement).closest("button")) void getBridge().then((b) => b.window.startDragging());
  };
  const showStatus = o.widgetFriends === "online";

  return (
    <div className={`ov-root ov-widget${view.moving ? " is-moving" : ""}`} ref={root} style={style} onMouseDown={drag}>
      {header && (
        <div className="ov-pill ov-pill-head">
          <img src="/logo.png" alt="" width={16} height={16} />
          {o.widgetServer && <strong>{server?.name ?? (playing ? "FiveM" : "FClient")}</strong>}
          {parts.length > 0 && <span className="ov-faint num">{parts.join(" · ")}</span>}
        </div>
      )}
      {friends.map((f) => (
        <div className="ov-pill" key={f.userId}>
          <Avatar name={f.username} src={avatarUrl(snapshot.apiUrl, f.userId, f.avatarVersion)} presence={f.presence.state} size={24} />
          <span className="ov-friend-text">
            <strong>{f.username}</strong>
            {showStatus && <span className="ov-faint">{status(t, f)}</span>}
          </span>
        </div>
      ))}
      {/* While moving with nobody to show: two examples, so you see the size it will have. */}
      {friends.length === 0 && view.moving &&
        ["Alex", "Sam"].map((name, i) => (
          <div className="ov-pill" key={name}>
            <Avatar name={name} presence={i === 0 ? "playing" : "online"} size={24} />
            <span className="ov-friend-text">
              <strong>{name}</strong>
              {showStatus && <span className="ov-faint">{t.overlay.example}</span>}
            </span>
          </div>
        ))}
      {friends.length === 0 && !view.moving && !header && (
        <div className="ov-pill ov-faint">{o.widgetFriends === "online" ? t.overlay.noFriendsOnline : t.overlay.noFriendsOnServer}</div>
      )}
      {view.moving && (
        <div className="ov-move">
          <span>{t.overlay.dragToMove}</span>
          <button type="button" className="ov-btn ov-btn-accent" onClick={() => void api.overlayMoveDone()}>
            {t.overlay.done}
          </button>
        </div>
      )}
    </div>
  );
}

/** A notification in the chosen corner, with a line that runs down until it goes. Clicking it closes it. */
function Toast({ view, style }: { view: OverlayView; style: CSSProperties }) {
  const root = useRef<HTMLDivElement>(null);
  const toast = view.toast!;
  useFit(root, toast.id);
  return (
    <div className="ov-root ov-toast-wrap" ref={root} style={style}>
      <button type="button" className="ov-toast" onClick={() => void api.overlayDismissToast()}>
        <span className="ov-toast-bar" aria-hidden />
        <img src="/logo.png" alt="" width={28} height={28} />
        <span className="ov-toast-text">
          <strong>{toast.title}</strong>
          {toast.body && <span>{toast.body}</span>}
        </span>
        <span className="ov-toast-time" key={toast.id} style={{ animationDuration: `${toast.seconds}s` }} aria-hidden />
      </button>
    </div>
  );
}
