import { useMemo, useState } from "react";
import Icon from "../components/Icon";
import JoinButton from "../components/JoinButton";
import { signInFromOffline } from "../components/Shell";
import { Players, ServerArt, ServerIcon } from "../components/Server";
import { Avatar, avatarUrl } from "../components/ui";
import { toast, toastError } from "../components/Toast";
import { api, getBridge } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago, duration, timer, weekday } from "../lib/format";
import { useServerStatus } from "../lib/status";
import { useTick } from "../lib/store";
import type { ServerDoc, ServerStatus, Snapshot, Total } from "../lib/types";
import { FriendLine } from "./Friends";

const HIDDEN_KEY = "fclient-hidden-announcement";

export default function Home({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  const totals = snapshot.playtime?.totals ?? [];
  const byId = useMemo(() => new Map(totals.map((x) => [x.serverId, x])), [totals]);
  const visible = snapshot.servers.filter((s) => !s.removed);

  // Pinned first, then the most played: the ones you most likely want.
  const favourites = [...visible]
    .sort((a, b) => Number(b.isPinned) - Number(a.isPinned) || (byId.get(b.id)?.seconds ?? 0) - (byId.get(a.id)?.seconds ?? 0))
    .slice(0, 6);

  // The hero: where you are now, or the server you played last.
  const playingServer = snapshot.fivem.game && snapshot.playing?.serverId ? snapshot.servers.find((s) => s.id === snapshot.playing!.serverId) : undefined;
  const lastPlayed = [...totals]
    .filter((x) => x.serverId && x.lastPlayedAt && visible.some((s) => s.id === x.serverId))
    .sort((a, b) => Date.parse(b.lastPlayedAt!) - Date.parse(a.lastPlayedAt!))[0];
  const lastServer = lastPlayed ? visible.find((s) => s.id === lastPlayed.serverId) : undefined;
  const heroServer = playingServer ?? (snapshot.fivem.game ? undefined : lastServer);

  const statuses = useServerStatus([...favourites, ...(heroServer ? [heroServer] : [])].map((s) => s.address));

  const [hidden, setHidden] = useState(() => localStorage.getItem(HIDDEN_KEY));
  const announcement = snapshot.announcement && snapshot.announcement.id !== hidden ? snapshot.announcement : null;

  return (
    <div className="page page-wide">
      {announcement && (
        <aside className={`announcement tone-${announcement.tone}`}>
          <Icon name="megaphone" size={18} />
          <p>{announcement.text}</p>
          {announcement.link && (
            <button type="button" className="btn btn-sm" onClick={() => void getBridge().then((b) => b.openUrl(announcement.link!))}>
              {announcement.linkText ?? t.common.more}
              <Icon name="external" size={14} />
            </button>
          )}
          <button
            type="button"
            className="icon-btn"
            aria-label={t.home.hide}
            onClick={() => {
              localStorage.setItem(HIDDEN_KEY, announcement.id);
              setHidden(announcement.id);
            }}
          >
            <Icon name="close" size={16} />
          </button>
        </aside>
      )}

      <Hero snapshot={snapshot} server={heroServer} status={heroServer ? statuses[heroServer.address] : undefined} total={heroServer ? byId.get(heroServer.id) : undefined} />

      <Tiles snapshot={snapshot} />

      <div className="home-grid">
        <section className="section">
          <div className="section-head">
            <h2 className="section-title">{t.home.yourServers}</h2>
            {visible.length > favourites.length && (
              <button type="button" className="link" onClick={() => go("servers")}>{t.home.allServers}<Icon name="arrow" size={14} /></button>
            )}
          </div>
          {favourites.length === 0 ? (
            <div className="panel panel-empty">
              <p className="empty-title">{t.home.noServersTitle}</p>
              <p className="muted">{t.home.noServersText}</p>
              <button type="button" className="btn btn-primary" onClick={() => go("browse")}><Icon name="compass" size={16} />{t.hero.browse}</button>
            </div>
          ) : (
            <div className="scards">
              {favourites.map((server) => (
                <ServerCard key={server.id} server={server} status={statuses[server.address]} total={byId.get(server.id)} here={snapshot.fivem.game && snapshot.playing?.serverId === server.id} />
              ))}
            </div>
          )}
        </section>

        <section className="section">
          <div className="section-head">
            <h2 className="section-title">{t.home.friendsNow}</h2>
            {snapshot.friends.friends.length > 0 && (
              <button type="button" className="link" onClick={() => go("friends")}>{t.home.allFriends}<Icon name="arrow" size={14} /></button>
            )}
          </div>
          <FriendsPanel snapshot={snapshot} />
        </section>
      </div>
    </div>
  );
}

function Hero({ snapshot, server, status, total }: { snapshot: Snapshot; server?: ServerDoc; status?: ServerStatus; total?: Total }) {
  const { t, lang, go } = useApp();
  useTick(1000);
  const playing = snapshot.fivem.game;
  const name = playing ? (snapshot.playing?.serverName ?? server?.name ?? t.live.playing) : server?.name;

  async function lastShortcut() {
    try {
      toast(t.servers.onDesktop(await api.createShortcut(null, "desktop", t.hero.lastShortcutName)));
    } catch (err) {
      toastError(err);
    }
  }

  if (!playing && !server) {
    return (
      <ServerArt name="FClient" className="hero hero-find">
        <div className="hero-body">
          <p className="eyebrow">{t.nav.browse}</p>
          <h1 className="hero-title">{t.hero.findTitle}</h1>
          <p className="hero-meta">{t.hero.findText}</p>
          <div className="hero-actions">
            <button type="button" className="btn btn-primary btn-lg" onClick={() => go("browse")}><Icon name="compass" size={16} />{t.hero.browse}</button>
          </div>
        </div>
      </ServerArt>
    );
  }

  return (
    <ServerArt name={name ?? ""} src={status?.iconUrl} banner={status?.bannerUrl} className={`hero${playing ? " is-live" : ""}`}>
      <div className="hero-body">
        <ServerIcon name={name ?? "?"} src={status?.iconUrl} size={72} live={playing} />
        <div className="hero-text">
          <p className="eyebrow">
            {playing ? <span className="ember" aria-hidden /> : null}
            {playing ? t.hero.nowPlaying : t.hero.jumpBack}
            {playing && snapshot.fivem.edition === "enhanced" && <span className="tag">{t.edition.enhanced}</span>}
          </p>
          <h1 className="hero-title">{name}</h1>
          <p className="hero-meta">
            {server && <Players status={status} />}
            {!playing && total?.lastPlayedAt && <span>{t.hero.lastPlayed(ago(total.lastPlayedAt, lang))}</span>}
            {total && total.seconds > 0 && <span>{t.hero.totalHere(duration(total.seconds))}</span>}
            {playing && !snapshot.settings.trackPlaytime && <span className="warn">{t.live.notTracking}</span>}
          </p>
          {!playing && server && (
            <div className="hero-actions">
              <JoinButton serverId={server.id} large />
              <button type="button" className="btn btn-glass btn-lg" onClick={() => go("browse")}><Icon name="compass" size={16} />{t.hero.browse}</button>
              <button type="button" className="btn btn-glass btn-lg btn-icon" title={t.hero.lastShortcut} aria-label={t.hero.lastShortcut} onClick={() => void lastShortcut()}><Icon name="link" size={16} /></button>
            </div>
          )}
        </div>
        {playing && snapshot.playing && (
          <div className="hero-timer">
            <span className="num">{timer(snapshot.playing.startedAt)}</span>
            <span>{t.hero.session}</span>
          </div>
        )}
      </div>
    </ServerArt>
  );
}

function Tiles({ snapshot }: { snapshot: Snapshot }) {
  const { t, lang } = useApp();
  const days = snapshot.playtime?.days ?? [];
  const totals = snapshot.playtime?.totals ?? [];
  const today = days.at(-1)?.seconds ?? 0;
  const thisWeek = days.slice(-7);
  const week = thisWeek.reduce((sum, d) => sum + d.seconds, 0);
  const before = days.slice(-14, -7).reduce((sum, d) => sum + d.seconds, 0);
  const change = week - before;
  const total = totals.reduce((sum, x) => sum + x.seconds, 0);
  const sessions = totals.reduce((sum, x) => sum + x.sessions, 0);
  const top = totals.filter((x) => x.serverId).sort((a, b) => b.seconds - a.seconds)[0];
  const topName = top ? snapshot.servers.find((s) => s.id === top.serverId)?.name : undefined;
  const max = Math.max(1, ...thisWeek.map((d) => d.seconds));

  return (
    <div className="tiles">
      <div className="tile">
        <span className="tile-label">{t.home.today}</span>
        <strong className="tile-value num">{duration(today)}</strong>
      </div>
      <div className="tile tile-week">
        <div>
          <span className="tile-label">{t.hero.thisWeek}</span>
          <strong className="tile-value num">{duration(week)}</strong>
          {before + week > 0 && (
            <span className={`tile-hint ${change >= 0 ? "up" : "down"}`}>{t.hero.vsLastWeek(`${change >= 0 ? "+" : "−"}${duration(Math.abs(change))}`)}</span>
          )}
        </div>
        <div className="mini-bars" role="img" aria-label={thisWeek.map((d) => `${weekday(d.day, lang)} ${duration(d.seconds)}`).join(", ")}>
          {thisWeek.map((d) => (
            <span key={d.day} title={`${weekday(d.day, lang)}: ${duration(d.seconds)}`}>
              <span style={{ height: d.seconds ? `${Math.max(8, (d.seconds / max) * 100)}%` : 0 }} />
            </span>
          ))}
        </div>
      </div>
      <div className="tile">
        <span className="tile-label">{t.home.total}</span>
        <strong className="tile-value num">{duration(total)}</strong>
        <span className="tile-hint">{t.playtime.sessions(sessions)}</span>
      </div>
      <div className="tile">
        <span className="tile-label">{t.hero.mostPlayed}</span>
        <strong className="tile-value tile-name">{topName ?? "—"}</strong>
        {top && <span className="tile-hint num">{duration(top.seconds)}</span>}
      </div>
    </div>
  );
}

function ServerCard({ server, status, total, here }: { server: ServerDoc; status?: ServerStatus; total?: Total; here: boolean }) {
  const { t, lang } = useApp();
  return (
    <article className={`scard${here ? " is-live" : ""}`}>
      <ServerArt name={server.name} src={status?.iconUrl} banner={status?.bannerUrl} className="scard-art">
        <ServerIcon name={server.name} src={status?.iconUrl} size={46} live={here} />
        {server.isPinned && <span className="scard-pin" title={t.common.pin}><Icon name="pin" size={13} /></span>}
      </ServerArt>
      <div className="scard-body">
        <strong className="scard-name" title={server.name}>{server.name}</strong>
        <span className="scard-meta">
          <Players status={status} />
        </span>
        <div className="scard-foot">
          <span className="faint small">
            {total?.seconds ? duration(total.seconds) : t.servers.never}
            {total?.lastPlayedAt ? ` · ${ago(total.lastPlayedAt, lang)}` : ""}
          </span>
          <JoinButton serverId={server.id} playing={here} small />
        </div>
      </div>
    </article>
  );
}

function FriendsPanel({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  if (snapshot.offline) {
    return (
      <div className="panel panel-empty">
        <p className="muted">{t.offline.friendsShort}</p>
        <button type="button" className="btn" onClick={signInFromOffline}><Icon name="user" size={16} />{t.offline.signIn}</button>
      </div>
    );
  }
  const order = { playing: 0, online: 1, idle: 2, offline: 3 } as const;
  const around = snapshot.friends.friends
    .filter((f) => f.presence.state !== "offline")
    .sort((a, b) => order[a.presence.state] - order[b.presence.state])
    .slice(0, 7);
  if (around.length === 0) {
    return (
      <div className="panel panel-empty">
        <p className="muted">{snapshot.friends.friends.length ? t.home.nobodyOnline : t.home.noFriends}</p>
        {snapshot.friends.friends.length === 0 && <button type="button" className="btn" onClick={() => go("friends")}><Icon name="plus" size={16} />{t.friends.add}</button>}
      </div>
    );
  }
  return (
    <ul className="panel rows">
      {around.map((f) => (
        <li key={f.userId} className="row">
          <div className="row-main">
            <Avatar name={f.username} src={avatarUrl(snapshot.apiUrl, f.userId, f.avatarVersion)} presence={f.presence.state} size={32} />
            <FriendLine friend={f} snapshot={snapshot} />
          </div>
        </li>
      ))}
    </ul>
  );
}
