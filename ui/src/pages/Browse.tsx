// The public Cfx.re server list. The Rust side downloads it (at most every 10 minutes) and does the searching, so
// this page only ever holds the rows it shows, a page at a time while you scroll.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import Icon from "../components/Icon";
import { Capacity, QueueButton, ServerArt, ServerIcon } from "../components/Server";
import { toast, toastError } from "../components/Toast";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago, number } from "../lib/format";
import { useServerStatus } from "../lib/status";
import { useTick } from "../lib/store";
import type { BrowsePage, BrowseQuery, Edition, ListedServer, Snapshot } from "../lib/types";

const FILTERS_KEY = "fclient-browse";
const PAGE = 60;

type Filters = Pick<BrowseQuery, "locale" | "tag" | "edition" | "hideEmpty" | "hideFull" | "sort">;
// Opens on Legacy servers ("Legacy and Enhanced" is null).
const DEFAULTS: Filters = { locale: null, tag: null, edition: "legacy", hideEmpty: true, hideFull: false, sort: "players" };

function loadFilters(): Filters {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(FILTERS_KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

/** "nl-NL" → "Dutch (Netherlands)" in the user's language; the code itself when the browser doesn't know it. */
function languageName(locale: string, lang: string): string {
  try {
    return new Intl.DisplayNames([lang], { type: "language" }).of(locale) ?? locale;
  } catch {
    return locale;
  }
}

export default function Browse({ snapshot }: { snapshot: Snapshot }) {
  const { t, lang } = useApp();
  useTick(30_000);
  const [text, setText] = useState(() => sessionStorage.getItem("fclient-browse-text") ?? "");
  const [debounced, setDebounced] = useState(text);
  const [filters, setFilters] = useState<Filters>(loadFilters);
  const [page, setPage] = useState<BrowsePage | null>(null);
  const [rows, setRows] = useState<ListedServer[]>([]);
  const [loading, setLoading] = useState(true);
  const [more, setMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<ListedServer | null>(null);
  const request = useRef(0);
  const sentinel = useRef<HTMLDivElement>(null);

  // Searches from the command palette land here, also while the page is already open.
  useEffect(() => {
    const listen = (e: Event) => setText((e as CustomEvent<string>).detail);
    window.addEventListener("fclient:browse", listen);
    return () => window.removeEventListener("fclient:browse", listen);
  }, []);
  useEffect(() => {
    sessionStorage.setItem("fclient-browse-text", text);
    const id = setTimeout(() => setDebounced(text), 250);
    return () => clearTimeout(id);
  }, [text]);
  useEffect(() => localStorage.setItem(FILTERS_KEY, JSON.stringify(filters)), [filters]);

  const load = useCallback(
    async (offset: number, refresh = false) => {
      const id = ++request.current;
      if (offset === 0) setLoading(true);
      else setMore(true);
      try {
        const result = await api.browseServers({ text: debounced, ...filters, offset, limit: PAGE }, refresh);
        if (id !== request.current) return;
        setPage(result);
        setRows((before) => (offset === 0 ? result.servers : [...before, ...result.servers]));
        setError(null);
      } catch (err) {
        if (id === request.current) setError(err instanceof Error ? err.message : String(err));
      } finally {
        if (id === request.current) {
          setLoading(false);
          setMore(false);
        }
      }
    },
    [debounced, filters],
  );

  useEffect(() => {
    void load(0);
  }, [load]);

  // Next page when the end of the list scrolls into view.
  const hasMore = !!page && rows.length < page.total;
  useEffect(() => {
    const node = sentinel.current;
    if (!node || !hasMore || loading || more) return;
    const observer = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && void load(rows.length), { rootMargin: "400px" });
    observer.observe(node);
    return () => observer.disconnect();
  }, [hasMore, loading, more, rows.length, load]);

  const saved = useMemo(() => new Map(snapshot.servers.filter((s) => !s.removed).map((s) => [s.address, s.id])), [snapshot.servers]);
  const set = (patch: Partial<Filters>) => setFilters((f) => ({ ...f, ...patch }));
  const filtered = !!(debounced || filters.locale || filters.tag || filters.edition !== DEFAULTS.edition || filters.hideFull);

  return (
    <div className="page page-wide browse">
      <header className="page-head">
        <div>
          <h1>{t.browse.title}</h1>
          <p className="muted">
            {page ? t.browse.count(number(page.total, lang), number(page.all, lang)) : t.browse.loading}
            {page && <span className="faint"> · {t.browse.updated(ago(page.fetchedAt, lang))}</span>}
          </p>
        </div>
        <div className="page-actions">
          <button type="button" className="btn" disabled={loading} onClick={() => void load(0, true)}>
            <Icon name="refresh" size={15} />
            {t.browse.refresh}
          </button>
        </div>
      </header>

      <div className="toolbar">
        <label className="search search-lg">
          <Icon name="search" size={16} />
          <input type="search" value={text} onChange={(e) => setText(e.target.value)} placeholder={t.browse.search} aria-label={t.browse.search} autoFocus />
        </label>
        <label className="select">
          <Icon name="globe" size={15} />
          <select value={filters.locale ?? ""} onChange={(e) => set({ locale: e.target.value || null })} aria-label={t.browse.language}>
            <option value="">{t.browse.anyLanguage}</option>
            {page?.locales.map((f) => <option key={f.value} value={f.value}>{languageName(f.value, lang)} ({number(f.count, lang)})</option>)}
          </select>
        </label>
        <label className="select">
          <Icon name="tag" size={15} />
          <select value={filters.tag ?? ""} onChange={(e) => set({ tag: e.target.value || null })} aria-label={t.browse.tags}>
            <option value="">{t.browse.anyTag}</option>
            {page?.tags.map((f) => <option key={f.value} value={f.value}>{f.value} ({number(f.count, lang)})</option>)}
          </select>
        </label>
        <label className="select">
          <Icon name="gamepad" size={15} />
          <select value={filters.edition ?? ""} onChange={(e) => set({ edition: (e.target.value || null) as Edition | null })} aria-label={t.browse.edition}>
            <option value="">{t.browse.anyEdition}</option>
            <option value="legacy">{t.edition.legacyLong}</option>
            <option value="enhanced">{t.edition.enhancedLong}</option>
          </select>
        </label>
        <div className="segmented" role="radiogroup" aria-label={t.browse.sort}>
          {(["players", "name"] as const).map((sort) => (
            <button key={sort} type="button" role="radio" aria-checked={filters.sort === sort} className={filters.sort === sort ? "on" : undefined} onClick={() => set({ sort })}>
              {sort === "players" ? t.browse.sortPlayers : t.browse.sortName}
            </button>
          ))}
        </div>
        <button type="button" className={`chip${filters.hideEmpty ? " on" : ""}`} aria-pressed={filters.hideEmpty} onClick={() => set({ hideEmpty: !filters.hideEmpty })}>{t.browse.hideEmpty}</button>
        <button type="button" className={`chip${filters.hideFull ? " on" : ""}`} aria-pressed={filters.hideFull} onClick={() => set({ hideFull: !filters.hideFull })}>{t.browse.hideFull}</button>
      </div>

      {error && rows.length === 0 ? (
        <div className="panel panel-empty">
          <p className="empty-title">{t.browse.failed}</p>
          <p className="muted">{error}</p>
          <button type="button" className="btn" onClick={() => void load(0, true)}><Icon name="refresh" size={15} />{t.common.retry}</button>
        </div>
      ) : loading && rows.length === 0 ? (
        <div className="panel blist" aria-busy="true">
          <p className="blist-loading">
            <span className="spinner" aria-hidden />
            {t.browse.loading}
            <span className="faint">{t.browse.loadingHint}</span>
          </p>
          {Array.from({ length: 8 }, (_, i) => <div key={i} className="brow brow-skeleton" aria-hidden><span /><span /><span /></div>)}
        </div>
      ) : rows.length === 0 ? (
        <div className="panel panel-empty">
          <p className="empty-title">{t.browse.noneTitle}</p>
          <p className="muted">{t.browse.noneText}</p>
          {filtered && (
            <button type="button" className="btn" onClick={() => { setText(""); setFilters({ ...DEFAULTS, sort: filters.sort }); }}>{t.browse.clear}</button>
          )}
        </div>
      ) : (
        <div className={`panel blist${loading ? " is-loading" : ""}`}>
          {rows.map((server) => (
            <BrowseRow key={server.code} server={server} savedId={saved.get(server.address)} onOpen={() => setOpen(server)} />
          ))}
          <div ref={sentinel} className="blist-end">
            {more ? <><span className="spinner" aria-hidden />{t.browse.loadingMore}</> : !hasMore && rows.length > PAGE ? t.browse.end : null}
          </div>
        </div>
      )}

      {open && <ServerDrawer server={open} savedId={saved.get(open.address)} onClose={() => setOpen(null)} onTag={(tag) => { set({ tag }); setOpen(null); }} />}
    </div>
  );
}

function BrowseRow({ server, savedId, onOpen }: { server: ListedServer; savedId?: string; onOpen: () => void }) {
  const { t, lang } = useApp();
  const full = server.maxPlayers > 0 && server.players >= server.maxPlayers;
  return (
    <div className="brow">
      <button type="button" className="brow-main" onClick={onOpen}>
        <ServerIcon name={server.name} src={server.iconUrl} size={42} />
        <span className="brow-text">
          <strong>{server.name}</strong>
          <span className="brow-desc">{server.description || server.address}</span>
        </span>
        <span className="brow-tags">
          {server.edition === "enhanced" && <span className="tag tag-accent">{t.edition.enhanced}</span>}
          {server.locale && <span className="tag" title={languageName(server.locale, lang)}>{server.locale.split("-")[0]}</span>}
          {server.tags.slice(0, 3).map((tag) => <span key={tag} className="chip chip-static">{tag}</span>)}
        </span>
        <span className="brow-players">
          <span className="num">
            {full ? <span className="full">{t.browse.full}</span> : number(server.players, lang)}
            <span className="faint"> / {number(server.maxPlayers, lang)}</span>
          </span>
          <Capacity players={server.players} max={server.maxPlayers} />
        </span>
      </button>
      <span className="brow-actions">
        <SaveButton server={server} savedId={savedId} />
        <JoinListed server={server} savedId={savedId} small />
      </span>
    </div>
  );
}

function SaveButton({ server, savedId, wide }: { server: ListedServer; savedId?: string; wide?: boolean }) {
  const { t } = useApp();
  if (savedId) {
    return wide ? (
      <span className="btn btn-quiet" aria-disabled="true"><Icon name="check" size={15} />{t.browse.saved}</span>
    ) : (
      <span className="icon-btn is-on" title={t.browse.saved} aria-label={t.browse.saved}><Icon name="bookmark" size={17} /></span>
    );
  }
  const save = () => void api.addServer(server.address, server.name, server.edition).then(() => toast(t.browse.savedToast(server.name)), toastError);
  return wide ? (
    <button type="button" className="btn" onClick={save}><Icon name="bookmark" size={15} />{t.browse.save}</button>
  ) : (
    <button type="button" className="icon-btn" title={t.browse.save} aria-label={`${t.browse.save}: ${server.name}`} onClick={save}><Icon name="bookmark" size={17} /></button>
  );
}

/** Joining a listed server saves it first (joins go through your saved servers, like FiveM's own history). */
function JoinListed({ server, savedId, small, large }: { server: ListedServer; savedId?: string; small?: boolean; large?: boolean }) {
  const { t } = useApp();
  const [busy, setBusy] = useState(false);
  async function join() {
    setBusy(true);
    try {
      const id = savedId ?? (await api.addServer(server.address, server.name, server.edition));
      await api.join(id);
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(false);
    }
  }
  return (
    <button type="button" className={`btn btn-primary${small ? " btn-sm" : ""}${large ? " btn-lg" : ""}`} disabled={busy} onClick={() => void join()} aria-label={`${t.common.join}: ${server.name}`}>
      <Icon name="play" size={small ? 13 : 15} />
      {busy ? t.common.joining : t.common.join}
    </button>
  );
}

function ServerDrawer({ server, savedId, onClose, onTag }: { server: ListedServer; savedId?: string; onClose: () => void; onTag: (tag: string) => void }) {
  const { t, lang } = useApp();
  const statuses = useServerStatus([server.address]);
  const status = statuses[server.address];
  const players = status?.online ? status.players : server.players;
  const max = status?.online ? status.maxPlayers : server.maxPlayers;

  useEffect(() => {
    const keys = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [onClose]);

  async function copy() {
    await navigator.clipboard.writeText(`https://${server.address}`).then(() => toast(t.browse.linkCopied), toastError);
  }

  return (
    <div className="drawer-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <aside className="drawer" role="dialog" aria-modal="true" aria-label={server.name}>
        <ServerArt name={server.name} src={server.iconUrl} banner={server.bannerUrl} className="drawer-art">
          <button type="button" className="icon-btn drawer-close" aria-label={t.browse.close} onClick={onClose}><Icon name="close" size={18} /></button>
          <ServerIcon name={server.name} src={server.iconUrl} size={64} />
        </ServerArt>
        <div className="drawer-body">
          <h2 className="drawer-title">{server.name}</h2>
          <div className="drawer-stats">
            <span className="num drawer-players">{number(players, lang)}<span className="faint"> / {number(max, lang)}</span></span>
            <Capacity players={players} max={max} />
          </div>
          <div className="drawer-actions">
            <JoinListed server={server} savedId={savedId} large />
            <SaveButton server={server} savedId={savedId} wide />
            <button type="button" className="icon-btn" title={t.browse.copyLink} aria-label={t.browse.copyLink} onClick={() => void copy()}><Icon name="copy" size={17} /></button>
            <QueueButton address={server.address} name={server.name} full={max > 0 && players >= max} />
          </div>
          {server.description && <p className="drawer-desc">{server.description}</p>}
          <dl className="drawer-facts">
            <div>
              <dt>{t.browse.runsOn}</dt>
              <dd>{server.edition === "enhanced" ? t.edition.enhancedLong : t.edition.legacyLong}</dd>
            </div>
            {server.locale && (
              <div>
                <dt>{t.browse.language}</dt>
                <dd>{languageName(server.locale, lang)}</dd>
              </div>
            )}
            <div>
              <dt>{t.browse.address}</dt>
              <dd className="num">{server.address}</dd>
            </div>
          </dl>
          {server.tags.length > 0 && (
            <div className="drawer-tags">
              {server.tags.map((tag) => <button key={tag} type="button" className="chip" onClick={() => onTag(tag)}>{tag}</button>)}
            </div>
          )}
          <h3 className="section-title section-title-sm">{t.browse.playerList}</h3>
          {!status ? (
            <p className="faint small">{t.browse.loadingPlayers}</p>
          ) : status.playerList.length === 0 ? (
            <p className="faint small">{t.browse.noPlayerList}</p>
          ) : (
            <ul className="player-list">
              {status.playerList.slice(0, 200).map((p, i) => (
                <li key={`${p.name}-${i}`}>
                  <span>{p.name}</span>
                  <span className="num faint">{p.ping} ms</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      </aside>
    </div>
  );
}
