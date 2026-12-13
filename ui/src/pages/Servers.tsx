import { useEffect, useMemo, useState } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import JoinButton from "../components/JoinButton";
import Menu from "../components/Menu";
import { Players, QueueButton, ServerIcon } from "../components/Server";
import { toast, toastError } from "../components/Toast";
import { Empty, PageHead, Section, Segmented } from "../components/ui";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago, duration, number, shortAddress } from "../lib/format";
import { useServerStatus } from "../lib/status";
import type { Edition, Pack, Profile, ServerDoc, ServerStatus, Snapshot, Total } from "../lib/types";

export default function Servers({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [packs, setPacks] = useState<Pack[]>([]);
  const [profiles, setProfiles] = useState<Profile[]>([]);

  useEffect(() => {
    void api.packsState().then((s) => setPacks(s.packs), () => undefined);
    void api.profilesState().then((s) => setProfiles(s.profiles), () => undefined);
  }, []);

  const listed = snapshot.servers.filter((s) => !s.removed);
  const statuses = useServerStatus(listed.map((s) => s.address));
  const totals = useMemo(() => new Map((snapshot.playtime?.totals ?? []).map((x) => [x.serverId, x])), [snapshot.playtime]);
  const q = query.trim().toLowerCase();
  const shown = listed.filter((s) => !q || s.name.toLowerCase().includes(q) || s.address.toLowerCase().includes(q));
  const byPlaytime = (a: ServerDoc, b: ServerDoc) => (totals.get(b.id)?.seconds ?? 0) - (totals.get(a.id)?.seconds ?? 0) || a.name.localeCompare(b.name);
  const pinned = shown.filter((s) => s.isPinned).sort(byPlaytime);
  const others = shown.filter((s) => !s.isPinned).sort(byPlaytime);

  async function add() {
    const values = await dialog.form({
      title: t.servers.add,
      confirm: t.servers.add,
      fields: [
        { key: "address", label: t.servers.addPlaceholder, required: true, maxLength: 200 },
        { key: "name", label: t.servers.namePlaceholder, maxLength: 120 },
      ],
    });
    const address = values?.address?.trim();
    if (!values || !address) return;
    const name = values.name?.trim();
    try {
      await api.addServer(address, name || undefined);
      toast(t.servers.added(name || shortAddress(address)));
    } catch (err) {
      toastError(err);
    }
  }

  const row = (server: ServerDoc) => (
    <ServerRow
      key={server.id}
      server={server}
      status={statuses[server.address]}
      total={totals.get(server.id)}
      snapshot={snapshot}
      packs={packs}
      profiles={profiles}
      open={open === server.id}
      onToggle={() => setOpen(open === server.id ? null : server.id)}
    />
  );

  return (
    <div className="page">
      <PageHead
        title={t.nav.servers}
        intro={t.servers.intro}
        actions={
          <>
            <button type="button" className="btn" onClick={() => go("browse")}><Icon name="compass" size={15} />{t.nav.browse}</button>
            <button type="button" className="btn btn-primary" onClick={() => void add()}><Icon name="plus" size={15} />{t.servers.add}</button>
          </>
        }
      />

      {listed.length === 0 ? (
        <Empty icon="server" title={t.servers.emptyTitle} text={t.servers.emptyText}>
          <button type="button" className="btn btn-primary" onClick={() => go("browse")}><Icon name="compass" size={15} />{t.nav.browse}</button>
        </Empty>
      ) : (
        <>
          {listed.length > 6 && (
            <label className="search">
              <Icon name="search" size={16} />
              <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t.servers.search} aria-label={t.servers.search} />
            </label>
          )}
          {shown.length === 0 && <p className="muted">{t.servers.nothingFound}</p>}
          {pinned.length > 0 && (
            <Section title={t.servers.pinned}>
              <ul className="panel rows">{pinned.map(row)}</ul>
            </Section>
          )}
          {others.length > 0 && (
            <Section title={pinned.length ? t.servers.others : t.nav.servers}>
              <ul className="panel rows">{others.map(row)}</ul>
            </Section>
          )}
        </>
      )}
    </div>
  );
}

function ServerRow({ server, status, total, snapshot, packs, profiles, open, onToggle }: {
  server: ServerDoc;
  status?: ServerStatus;
  total?: Total;
  snapshot: Snapshot;
  packs: Pack[];
  profiles: Profile[];
  open: boolean;
  onToggle: () => void;
}) {
  const { t } = useApp();
  const playingHere = snapshot.fivem.game && snapshot.playing?.serverId === server.id;
  const detailsId = `server-${server.id}`;

  async function rename() {
    const next = await dialog.prompt({ title: t.servers.renameTitle, label: t.packs.name, initial: server.name, confirm: t.common.save, maxLength: 120 });
    if (next && next !== server.name) await api.updateServer(server.id, { name: next }).catch(toastError);
  }
  async function shortcut(place: "desktop" | "startMenu") {
    try {
      const name = await api.createShortcut(server.id, place, server.name);
      toast(place === "desktop" ? t.servers.onDesktop(name) : t.servers.inStartMenu(name));
    } catch (err) {
      toastError(err);
    }
  }
  async function remove() {
    if (await dialog.confirm({ title: t.servers.removeConfirm(server.name), text: t.servers.removeText, confirm: t.common.remove, danger: true })) {
      await api.updateServer(server.id, { removed: true }).catch(toastError);
    }
  }

  return (
    <li className={`row server-row${open ? " is-open" : ""}${playingHere ? " is-live" : ""}`}>
      <div className="row-main">
        <button type="button" className="row-toggle" aria-expanded={open} aria-controls={detailsId} onClick={onToggle}>
          <ServerIcon name={server.name} src={status?.iconUrl} size={40} live={playingHere} />
          <span className="row-title">
            <strong>{server.name}</strong>
            <span className="row-sub">
              <span className="num">{shortAddress(server.address)}</span>
              {server.edition === "enhanced" && <span className="tag">{t.edition.enhanced}</span>}
              {total && total.seconds > 0 && <span className="faint">· {duration(total.seconds)}</span>}
            </span>
          </span>
          <Icon name="chevron" size={16} className="row-chevron" />
        </button>
        <span className="row-players"><Players status={status} /></span>
        <JoinButton serverId={server.id} playing={playingHere} />
        <Menu
          label={t.common.more}
          items={[
            { label: server.isPinned ? t.common.unpin : t.common.pin, icon: "pin", onSelect: () => void api.updateServer(server.id, { isPinned: !server.isPinned }).catch(toastError) },
            { label: t.common.rename, icon: "settings", onSelect: () => void rename() },
            { label: t.servers.desktopShortcut, icon: "link", onSelect: () => void shortcut("desktop") },
            { label: t.servers.startMenuShortcut, icon: "grid", onSelect: () => void shortcut("startMenu") },
            { label: t.common.remove, icon: "trash", danger: true, onSelect: () => void remove() },
          ]}
        />
      </div>
      {open && <ServerDetails id={detailsId} server={server} status={status} total={total} snapshot={snapshot} packs={packs} profiles={profiles} />}
    </li>
  );
}

function ServerDetails({ id, server, status, total, snapshot, packs, profiles }: {
  id: string;
  server: ServerDoc;
  status?: ServerStatus;
  total?: Total;
  snapshot: Snapshot;
  packs: Pack[];
  profiles: Profile[];
}) {
  const { t, lang } = useApp();
  const edition: Edition = server.edition ?? "legacy";
  const pack = snapshot.local.serverPacks[server.id] ?? "";
  const chosenProfile = snapshot.local.serverProfiles[server.id];
  const profile = chosenProfile && profiles.some((p) => p.id === chosenProfile) ? chosenProfile : "";
  const full = !!status?.online && status.maxPlayers > 0 && status.players >= status.maxPlayers;
  const policy = status?.modPolicy ?? (edition === "enhanced" ? "noMods" : undefined);
  const modsText =
    policy === "allMods" ? t.servers.mods.allMods
    : policy === "graphicsAndAudio" ? t.servers.mods.graphicsAndAudio
    : policy === "noMods" ? (edition === "enhanced" ? t.servers.mods.noModsEnhanced : t.servers.mods.noModsPure)
    : null;

  return (
    <div className="row-details" id={id}>
      <dl className="facts">
        <div>
          <dt>{t.servers.yourPlaytime}</dt>
          <dd className="num">{duration(total?.seconds ?? 0)}</dd>
        </div>
        <div>
          <dt>{t.servers.lastPlayed}</dt>
          <dd>{total?.lastPlayedAt ? ago(total.lastPlayedAt, lang) : t.servers.never}</dd>
        </div>
        <div className="facts-wide">
          <dt>{t.servers.runsOn}</dt>
          <dd>
            <Segmented<Edition>
              label={t.servers.runsOn}
              value={edition}
              options={[{ value: "legacy", label: t.edition.legacyLong }, { value: "enhanced", label: t.edition.enhancedLong }]}
              onChange={(next) => void api.setServerEdition(server.id, next).catch(toastError)}
            />
            <span className="faint small">{t.servers.editionHint}</span>
          </dd>
        </div>
        <div className="facts-wide">
          <dt><label htmlFor={`${id}-pack`}>{t.servers.packHere}</label></dt>
          <dd>
            <select
              id={`${id}-pack`}
              value={pack}
              disabled={policy === "noMods"}
              onChange={(e) => void api.setServerPack(server.id, e.target.value || null).catch(toastError)}
            >
              <option value="">{t.servers.packAny}</option>
              <option value="none">{t.servers.packNone}</option>
              {packs.map((p) => <option key={p.id} value={p.id}>{p.manifest.name}</option>)}
            </select>
            {modsText && <span className={`small ${policy === "noMods" ? "warn" : "faint"}`}>{modsText}</span>}
          </dd>
        </div>
        <div className="facts-wide">
          <dt><label htmlFor={`${id}-profile`}>{t.servers.profileHere}</label></dt>
          <dd>
            <select
              id={`${id}-profile`}
              value={edition === "enhanced" ? "" : profile}
              disabled={edition === "enhanced"}
              onChange={(e) => void api.setServerProfile(server.id, e.target.value || null).catch(toastError)}
            >
              <option value="">{t.servers.profileKeep}</option>
              {profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
            <span className="faint small">{edition === "enhanced" ? t.servers.profileLegacyOnly : profiles.length ? t.servers.profileHint : t.servers.profileNone}</span>
          </dd>
        </div>
      </dl>
      {status?.online && (
        <div className="players">
          <div className="section-title-row">
            <h3 className="section-title section-title-sm">{t.servers.playersOnline} · <span className="num">{number(status.players, lang)}</span></h3>
            <QueueButton address={server.address} name={server.name} full={full} small />
          </div>
        </div>
      )}
    </div>
  );
}
