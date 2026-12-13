// The window's frame: the sidebar (brand, navigation, you), the top bar (search, FiveM's state, window buttons) and
// the command palette. The window has no system frame, so the top bar and the brand are drag regions.

import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { api, getBridge } from "../lib/backend";
import { useApp, type Page } from "../lib/context";
import { timer } from "../lib/format";
import { useServerStatus } from "../lib/status";
import { acceptSnapshot, useTick } from "../lib/store";
import type { Edition, Snapshot } from "../lib/types";
import Icon, { type IconName } from "./Icon";
import Menu from "./Menu";
import { ServerIcon } from "./Server";
import { toast, toastError } from "./Toast";
import { Avatar, avatarUrl } from "./ui";

export function WindowButtons() {
  const { t } = useApp();
  const win = (action: "minimize" | "toggleMaximize" | "close") => () => void getBridge().then((b) => b.window[action]());
  return (
    <div className="window-buttons">
      <button type="button" aria-label={t.window.minimize} onClick={win("minimize")}><Icon name="minimize" size={16} /></button>
      <button type="button" aria-label={t.window.maximize} onClick={win("toggleMaximize")}><Icon name="maximize" size={13} /></button>
      <button type="button" aria-label={t.window.close} className="window-close" onClick={win("close")}><Icon name="close" size={16} /></button>
    </div>
  );
}

/** The bare bar for screens without the sidebar (sign-in): drag region plus window buttons. */
export function BareTitleBar() {
  return (
    <header className="bare-titlebar" data-tauri-drag-region>
      <WindowButtons />
    </header>
  );
}

type NavItem = { page: Page; icon: IconName };
const PLAY: NavItem[] = [
  { page: "home", icon: "home" },
  { page: "browse", icon: "compass" },
  { page: "servers", icon: "server" },
  { page: "friends", icon: "users" },
  { page: "playtime", icon: "clock" },
];
const GAME: NavItem[] = [
  { page: "packs", icon: "image" },
  { page: "mods", icon: "layers" },
  { page: "profiles", icon: "settings" },
  { page: "tools", icon: "toolbox" },
];
export const ALL_PAGES: NavItem[] = [...PLAY, ...GAME, { page: "settings", icon: "gear" }];

export function Sidebar({ snapshot }: { snapshot: Snapshot }) {
  const { t, page, go } = useApp();
  const requests = snapshot.friends.incoming.length;
  const playingFriends = snapshot.friends.friends.filter((f) => f.presence.state === "playing").length;

  const item = ({ page: target, icon }: NavItem) => (
    <li key={target}>
      <button type="button" className="nav-item" aria-current={page === target ? "page" : undefined} onClick={() => go(target)}>
        <Icon name={icon} size={18} />
        <span>{t.nav[target]}</span>
        {target === "friends" && requests > 0 && <span className="badge" aria-label={`${requests} ${t.friends.requests}`}>{requests}</span>}
        {target === "friends" && requests === 0 && playingFriends > 0 && <span className="nav-live num">{playingFriends}</span>}
      </button>
    </li>
  );

  return (
    <aside className="sidebar">
      <div className="brand" data-tauri-drag-region>
        <img src="/logo.png" alt="" width={22} height={22} data-tauri-drag-region />
        <span data-tauri-drag-region>FClient</span>
      </div>
      <nav className="nav" aria-label="FClient">
        <p className="nav-group">{t.navGroups.play}</p>
        <ul>{PLAY.map(item)}</ul>
        <p className="nav-group">{t.navGroups.game}</p>
        <ul>{GAME.map(item)}</ul>
      </nav>
      <ul className="nav nav-bottom">{item({ page: "settings", icon: "gear" })}</ul>
      {snapshot.update && <UpdateNote version={snapshot.update.version} url={snapshot.update.url} />}
      <AccountCard snapshot={snapshot} />
    </aside>
  );
}

/** A newer FClient: opens its release page on GitHub (nothing is downloaded by itself). */
function UpdateNote({ version, url }: { version: string; url: string }) {
  const { t } = useApp();
  return (
    <button type="button" className="update-note" title={t.shell.updateHint} onClick={() => void getBridge().then((b) => b.openUrl(url)).catch(toastError)}>
      <Icon name="download" size={15} />
      <span>{t.shell.update(version)}</span>
    </button>
  );
}

/** Back to the sign-in screen from using FClient without an account. */
export function signInFromOffline() {
  void api.leaveOffline().then(acceptSnapshot).catch(toastError);
}

function AccountCard({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  const me = snapshot.me;
  const sync = snapshot.sync;
  if (snapshot.offline) {
    return (
      <div className="account">
        <Menu
          label={t.shell.account}
          up
          className="account-menu"
          trigger={
            <>
              <Avatar name="?" size={32} />
              <span className="account-text">
                <strong>{t.offline.name}</strong>
                <span className="sync sync-local">
                  <span className="dot" aria-hidden />
                  {t.sync.local}
                </span>
              </span>
              <Icon name="down" size={14} className="account-chevron" />
            </>
          }
          items={[
            { label: t.offline.signIn, hint: t.offline.signInHint, icon: "user", onSelect: signInFromOffline },
            { label: t.nav.settings, icon: "gear", onSelect: () => go("settings") },
          ]}
        />
      </div>
    );
  }
  if (!me) return null;
  const syncText = sync.state === "syncing" ? t.sync.syncing : sync.state === "offline" ? t.sync.offline : sync.state === "paused" ? t.sync.paused : sync.state === "pending" ? t.sync.pending(sync.pending) : t.sync.synced;
  const presence = snapshot.settings.appearOffline ? "offline" : snapshot.fivem.game ? "playing" : "online";

  async function copyKey() {
    try {
      await navigator.clipboard.writeText(me!.friendKey);
      toast(t.shell.keyCopied);
    } catch (err) {
      toastError(err);
    }
  }

  return (
    <div className="account">
      <Menu
        label={t.shell.account}
        up
        className="account-menu"
        trigger={
          <>
            <Avatar name={me.username} src={avatarUrl(snapshot.apiUrl, me.id, me.avatarVersion)} presence={presence} size={32} />
            <span className="account-text">
              <strong>{me.username}</strong>
              <span className={`sync sync-${sync.state}`}>
                <span className="dot" aria-hidden />
                {syncText}
              </span>
            </span>
            <Icon name="down" size={14} className="account-chevron" />
          </>
        }
        items={[
          { label: t.shell.copyKey, hint: me.friendKey, icon: "copy", onSelect: () => void copyKey() },
          { label: t.nav.settings, icon: "gear", onSelect: () => go("settings") },
          { label: t.shell.signOut, icon: "logout", danger: true, onSelect: () => void api.logout().catch(toastError) },
        ]}
      />
      {sync.state === "paused" && sync.message && <p className="sync-why">{sync.message}</p>}
    </div>
  );
}

export function TopBar({ snapshot, onSearch }: { snapshot: Snapshot; onSearch: () => void }) {
  const { t } = useApp();
  return (
    <header className="topbar" data-tauri-drag-region>
      <button type="button" className="search-trigger" onClick={onSearch}>
        <Icon name="search" size={15} />
        <span>{t.shell.search}</span>
        <kbd>Ctrl K</kbd>
      </button>
      <span className="topbar-fill" data-tauri-drag-region />
      <FiveMPill snapshot={snapshot} />
      <WindowButtons />
    </header>
  );
}

/** FiveM's state in one pill: the only part of the frame that moves on its own while you play. */
function FiveMPill({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  useTick(1000);
  const { fivem, playing } = snapshot;
  const start = (edition?: Edition) => void api.launchFivem(edition).then(() => toast(t.live.open), toastError);
  const current = fivem.game && playing?.serverId ? snapshot.servers.find((s) => s.id === playing.serverId) : undefined;
  const status = useServerStatus(current ? [current.address] : [])[current?.address ?? ""];

  const rejoin = snapshot.reconnect;
  if (rejoin) {
    const left = Math.max(0, Math.ceil((Date.parse(rejoin.at) - Date.now()) / 1000));
    const why = t.live.dropped[rejoin.kind];
    return (
      <div className="pill pill-rejoin" role="status" title={rejoin.detail ? `${why}: ${rejoin.detail}` : why}>
        <span className="spinner" aria-hidden />
        <span className="pill-text">{left > 0 ? t.live.rejoinIn(rejoin.serverName, left) : t.live.rejoining(rejoin.serverName)}</span>
        <button type="button" className="pill-cancel" onClick={() => void api.cancelReconnect().catch(toastError)}>{t.live.cancel}</button>
      </div>
    );
  }

  if (fivem.game) {
    const name = playing?.serverName ?? current?.name ?? t.live.playing;
    return (
      <div className={`pill pill-playing${current ? " has-icon" : ""}`} role="status" title={name}>
        {current ? <ServerIcon name={name} src={status?.iconUrl} size={24} /> : <span className="ember" aria-hidden />}
        <span className="pill-text">{name}</span>
        {fivem.edition === "enhanced" && <span className="tag">{t.edition.enhanced}</span>}
        {playing && (
          <span className="pill-timer num">
            {current && <span className="ember" aria-hidden />}
            {timer(playing.startedAt)}
          </span>
        )}
      </div>
    );
  }
  if (!fivem.installed) {
    return (
      <button type="button" className="pill pill-warn" onClick={() => go("settings")}>
        <Icon name="alert" size={14} />
        <span className="pill-text">{t.live.notFound}</span>
      </button>
    );
  }
  if (fivem.running) {
    return (
      <div className="pill" role="status">
        <span className="pill-dot pill-dot-on" aria-hidden />
        <span className="pill-text">{t.live.open}</span>
      </div>
    );
  }
  return (
    <div className="pill pill-closed">
      <span className="pill-dot" aria-hidden />
      <span className="pill-text">{t.live.closed}</span>
      <button type="button" className="pill-play" onClick={() => start(fivem.legacy ? "legacy" : "enhanced")}>
        <Icon name="play" size={12} />
        {t.live.start}
      </button>
      {fivem.legacy && fivem.enhanced && (
        <Menu
          label={t.shell.startWhich}
          className="pill-more"
          trigger={<Icon name="down" size={14} />}
          items={[
            { label: t.edition.legacyLong, icon: "play", onSelect: () => start("legacy") },
            { label: t.edition.enhancedLong, icon: "play", onSelect: () => start("enhanced") },
          ]}
        />
      )}
    </div>
  );
}

// ---------- command palette ----------

type Command = { id: string; group: string; label: string; hint?: ReactNode; icon: IconName | { image: string | null; letter: string }; run: () => void };

/** Tell the Browse page to search for `text` (it may already be open). */
export function searchServerList(text: string) {
  sessionStorage.setItem("fclient-browse-text", text);
  window.dispatchEvent(new CustomEvent("fclient:browse", { detail: text }));
}

export function CommandPalette({ snapshot, open, onClose }: { snapshot: Snapshot; open: boolean; onClose: () => void }) {
  const { t, go } = useApp();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const list = useRef<HTMLUListElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActive(0);
    }
  }, [open]);

  const commands = useMemo<Command[]>(() => {
    const q = query.trim().toLowerCase();
    const words = q.split(/\s+/).filter(Boolean);
    const hit = (...fields: string[]) => words.every((w) => fields.some((f) => f.toLowerCase().includes(w)));
    const join = (serverId: string) => () => void api.join(serverId).catch(toastError);

    const playingFriends = snapshot.friends.friends
      .filter((f) => f.presence.state === "playing" && f.presence.serverAddress && hit(f.username, f.presence.serverName ?? ""))
      .slice(0, 4)
      .map<Command>((f) => ({
        id: `friend-${f.userId}`,
        group: t.palette.friends,
        label: f.username,
        hint: f.presence.serverName ?? undefined,
        icon: { image: avatarUrl(snapshot.apiUrl, f.userId, f.avatarVersion), letter: f.username[0] ?? "?" },
        run: () =>
          void api
            .addServer(f.presence.serverAddress!, f.presence.serverName ?? undefined)
            .then((id) => api.join(id))
            .catch(toastError),
      }));

    const servers = snapshot.servers
      .filter((s) => !s.removed && hit(s.name, s.address))
      .sort((a, b) => Number(b.isPinned) - Number(a.isPinned))
      .slice(0, q ? 8 : 5)
      .map<Command>((s) => ({ id: `server-${s.id}`, group: t.palette.servers, label: s.name, hint: t.palette.join, icon: "play", run: join(s.id) }));

    const pages = ALL_PAGES.filter((p) => hit(t.nav[p.page])).map<Command>((p) => ({
      id: `page-${p.page}`,
      group: t.palette.pages,
      label: t.nav[p.page],
      hint: t.palette.open,
      icon: p.icon,
      run: () => go(p.page),
    }));

    const searchList: Command[] = q
      ? [{ id: "browse", group: t.nav.browse, label: t.palette.searchList(query.trim()), icon: "compass", run: () => { searchServerList(query.trim()); go("browse"); } }]
      : [];
    return [...playingFriends, ...servers, ...pages, ...searchList];
  }, [query, snapshot, t, go]);

  useEffect(() => setActive(0), [query]);
  useEffect(() => {
    list.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);

  if (!open) return null;

  function run(command: Command | undefined) {
    if (!command) return;
    onClose();
    command.run();
  }

  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") onClose();
    else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, commands.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(commands[active]);
    }
  }

  let lastGroup = "";
  return (
    <div className="palette-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="palette" role="dialog" aria-modal="true" aria-label={t.palette.placeholder} onKeyDown={keys}>
        <label className="palette-input">
          <Icon name="search" size={18} />
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t.palette.placeholder}
            aria-label={t.palette.placeholder}
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={commands[active] ? `palette-${commands[active]!.id}` : undefined}
          />
          <kbd>Esc</kbd>
        </label>
        <ul className="palette-list" id="palette-list" role="listbox" ref={list}>
          {commands.length === 0 && <li className="palette-empty">{t.palette.empty}</li>}
          {commands.map((c, i) => {
            const header = c.group !== lastGroup ? c.group : null;
            lastGroup = c.group;
            return (
              <li key={c.id} role="presentation">
                {header && <p className="palette-group">{header}</p>}
                <button
                  type="button"
                  id={`palette-${c.id}`}
                  role="option"
                  aria-selected={i === active}
                  data-index={i}
                  className="palette-item"
                  onMouseMove={() => setActive(i)}
                  onClick={() => run(c)}
                >
                  {typeof c.icon === "string" ? (
                    <span className="palette-icon"><Icon name={c.icon} size={16} /></span>
                  ) : (
                    <Avatar name={c.icon.letter} src={c.icon.image} size={26} presence="playing" />
                  )}
                  <span className="palette-label">{c.label}</span>
                  {c.hint && <span className="palette-hint">{c.hint}</span>}
                </button>
              </li>
            );
          })}
        </ul>
        <p className="palette-foot">{t.palette.hint}</p>
      </div>
    </div>
  );
}
