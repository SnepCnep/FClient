import { useState } from "react";
import Icon from "../components/Icon";
import { signInFromOffline } from "../components/Shell";
import { toast, toastError } from "../components/Toast";
import { PageHead, Segmented, Toggle } from "../components/ui";
import { api, getBridge } from "../lib/backend";
import { useApp } from "../lib/context";
import type { LocalSettings, Snapshot, SyncedSettings } from "../lib/types";
import OverlaySection from "./OverlaySettings";

const WEBSITE = "https://fclient.snepcnep.nl";
const SOURCE = "https://github.com/SnepCnep/fclient";

export default function Settings({ snapshot }: { snapshot: Snapshot }) {
  const { t } = useApp();
  const synced = snapshot.settings;
  const local = snapshot.local;

  // Every change saves at once: synced ones go out with the next sync, local ones stay here.
  const setSynced = (patch: Partial<SyncedSettings>) => void api.setSettings({ ...synced, ...patch }, local).catch(toastError);
  const setLocal = (patch: Partial<LocalSettings>) => void api.setSettings(synced, { ...local, ...patch }).catch(toastError);

  type FolderKey = "fivemFolder" | "enhancedFolder" | "gtaFolder" | "gtaEnhancedFolder";
  async function chooseFolder(key: FolderKey, what: string) {
    const path = await (await getBridge()).pickPath({ directory: true, title: t.settings.chooseTitle(what) });
    if (path) setLocal({ [key]: path });
  }

  const [searching, setSearching] = useState(false);
  const searchAgain = () => {
    setSearching(true);
    void api
      .searchFolders()
      .then(() => toast(t.settings.searched))
      .catch(toastError)
      .finally(() => setSearching(false));
  };

  const folderRow = (key: FolderKey, label: string, found: string | null, how?: string) => (
    <div className="setting">
      <span className="setting-text">
        <span>{label}</span>
        <span className={`small ${found ? "faint num" : "warn"}`} title={found ?? undefined}>{found ?? t.settings.notFound}</span>
        {found && how && <span className="faint small">{how}</span>}
      </span>
      <span className="setting-actions">
        {found && (
          <button type="button" className="btn btn-sm btn-icon" title={t.settings.openFolder} aria-label={`${t.settings.openFolder}: ${label}`} onClick={() => void api.openFolder(found).catch(toastError)}>
            <Icon name="external" size={14} />
          </button>
        )}
        {local[key] && <button type="button" className="btn btn-sm" onClick={() => setLocal({ [key]: null })}>{t.settings.detect}</button>}
        <button type="button" className="btn btn-sm" onClick={() => void chooseFolder(key, label)}><Icon name="folder" size={14} />{t.settings.choose}</button>
      </span>
    </div>
  );
  const games = snapshot.fivem.games;
  const shareOff = synced.appearOffline || !synced.shareActivity;

  const open = (url: string) => () => void getBridge().then((b) => b.openUrl(url));

  return (
    <div className="page page-narrow">
      <PageHead title={t.settings.title} />

      <section className="settings-group">
        <h2 className="section-title">{t.settings.appearance}</h2>
        <div className="setting">
          <span className="setting-text"><span>{t.settings.theme}</span></span>
          <Segmented
            label={t.settings.theme}
            value={synced.theme}
            options={(["system", "dark", "light"] as const).map((v) => ({ value: v, label: t.settings.themes[v] }))}
            onChange={(theme) => setSynced({ theme })}
          />
        </div>
        <div className="setting">
          <span className="setting-text"><span>{t.settings.language}</span></span>
          <Segmented label={t.settings.language} value={synced.language} options={[{ value: "en", label: "English" }, { value: "nl", label: "Nederlands" }]} onChange={(language) => setSynced({ language })} />
        </div>
      </section>

      <section className="settings-group">
        <h2 className="section-title">{t.settings.playtime}</h2>
        <Toggle label={t.settings.trackPlaytime} hint={t.settings.trackPlaytimeHint} checked={synced.trackPlaytime} onChange={(trackPlaytime) => setSynced({ trackPlaytime })} />
        <Toggle label={t.settings.autoAdd} hint={t.settings.autoAddHint} checked={synced.autoAddServers} onChange={(autoAddServers) => setSynced({ autoAddServers })} />
        <Toggle label={t.settings.restartOnJoin} hint={t.settings.restartOnJoinHint} checked={local.restartOnJoin} onChange={(restartOnJoin) => setLocal({ restartOnJoin })} />
      </section>

      {/* Privacy and friend notifications only matter with an account (friends). */}
      {!snapshot.offline && (
      <>
      <section className="settings-group">
        <h2 className="section-title">{t.settings.privacy}</h2>
        <Toggle label={t.settings.appearOffline} hint={t.settings.appearOfflineHint} checked={synced.appearOffline} onChange={(appearOffline) => setSynced({ appearOffline })} />
        <Toggle label={t.settings.shareActivity} hint={t.settings.shareActivityHint} checked={synced.shareActivity} disabled={synced.appearOffline} onChange={(shareActivity) => setSynced({ shareActivity })} />
        <div className="setting setting-stack">
          <span className="setting-text"><span>{t.settings.friendRequests}</span></span>
          <Segmented
            label={t.settings.friendRequests}
            value={synced.friendRequests}
            options={(["everyone", "key", "nobody"] as const).map((v) => ({ value: v, label: t.settings.requestOptions[v] }))}
            onChange={(friendRequests) => setSynced({ friendRequests })}
          />
        </div>
      </section>

      <section className="settings-group">
        <h2 className="section-title">{t.settings.notifications}</h2>
        <Toggle label={t.settings.notifyPlaying} checked={synced.notifyFriendPlaying} onChange={(notifyFriendPlaying) => setSynced({ notifyFriendPlaying })} />
        <Toggle label={t.settings.notifyMine} checked={synced.notifyFriendOnMyServers} onChange={(notifyFriendOnMyServers) => setSynced({ notifyFriendOnMyServers })} />
        <Toggle label={t.settings.notifySame} checked={synced.notifyFriendSameServer} onChange={(notifyFriendSameServer) => setSynced({ notifyFriendSameServer })} />
      </section>
      </>
      )}

      <section className="settings-group">
        <h2 className="section-title">{t.settings.thisPc} <span className="faint normal">· {t.settings.localHint}</span></h2>
        <Toggle label={t.settings.closeToTray} checked={local.closeToTray} onChange={(closeToTray) => setLocal({ closeToTray })} />
        <Toggle label={t.settings.startWithWindows} checked={local.startWithWindows} onChange={(startWithWindows) => setLocal({ startWithWindows })} />
      </section>

      <section className="settings-group">
        <h2 className="section-title section-title-row">
          <span>{t.settings.gameFolders} <span className="faint normal">· {t.settings.localHint}</span></span>
          <button type="button" className="btn btn-sm" disabled={searching} onClick={searchAgain}>
            {searching ? <span className="spinner" aria-hidden /> : <Icon name="search" size={14} />}
            {t.settings.searchAgain}
          </button>
        </h2>
        {folderRow("fivemFolder", t.settings.legacyFolder, snapshot.fivem.legacy)}
        {folderRow("enhancedFolder", t.settings.enhancedFolder, snapshot.fivem.enhanced)}
        {folderRow("gtaFolder", t.settings.gtaFolder, games.legacy?.path ?? null, games.legacy ? t.settings.found[games.legacy.source] : undefined)}
        {folderRow("gtaEnhancedFolder", t.settings.gtaEnhancedFolder, games.enhanced?.path ?? null, games.enhanced ? t.settings.found[games.enhanced.source] : undefined)}
      </section>

      <section className="settings-group">
        <h2 className="section-title">{t.settings.inGame} <span className="faint normal">· {t.settings.localHint}</span></h2>
        <div className="setting setting-stack">
          <span className="setting-text">
            <span>{t.settings.reconnect}</span>
            <span className="faint">{t.settings.reconnectHint}</span>
          </span>
          <Segmented
            label={t.settings.reconnect}
            value={local.reconnect}
            options={(["off", "crash", "both"] as const).map((v) => ({ value: v, label: t.settings.reconnectOptions[v] }))}
            onChange={(reconnect) => setLocal({ reconnect })}
          />
        </div>
        <Toggle label={t.settings.notifyDisconnect} hint={t.settings.notifyDisconnectHint} checked={local.notifyDisconnect} onChange={(notifyDisconnect) => setLocal({ notifyDisconnect })} />
        <Toggle label={t.settings.discordStatus} hint={t.settings.discordStatusHint} checked={local.discordStatus && !shareOff} disabled={shareOff} onChange={(discordStatus) => setLocal({ discordStatus })} />
      </section>

      <OverlaySection snapshot={snapshot} setLocal={setLocal} />

      <section className="settings-group">
        <h2 className="section-title">{t.settings.account}</h2>
        {snapshot.offline ? (
          <div className="setting">
            <span className="setting-text">
              <span>{t.offline.settingsLine}</span>
              <span className="faint small">{t.offline.settingsHint}</span>
            </span>
            <button type="button" className="btn btn-sm btn-primary" onClick={signInFromOffline}><Icon name="user" size={14} />{t.offline.signIn}</button>
          </div>
        ) : (
          <div className="setting">
            <span className="setting-text">
              <span>{t.settings.signedInAs(snapshot.me?.username ?? "")}</span>
              <span className="faint small">{t.settings.syncedHint}</span>
            </span>
            <button type="button" className="btn btn-sm" onClick={() => void api.logout().catch(toastError)}><Icon name="logout" size={14} />{t.settings.signOut}</button>
          </div>
        )}
      </section>

      <section className="settings-group">
        <h2 className="section-title">{t.settings.about}</h2>
        <div className="setting">
          <span className="setting-text">
            <span>{t.settings.version(snapshot.version)}</span>
            <span className="faint small">{t.settings.server(snapshot.apiUrl.replace(/^https?:\/\//, ""))}</span>
          </span>
          <span className="setting-actions">
            <button type="button" className="btn btn-sm" onClick={open(WEBSITE)}>{t.settings.website}<Icon name="external" size={14} /></button>
            <button type="button" className="btn btn-sm" onClick={open(SOURCE)}>{t.settings.source}<Icon name="external" size={14} /></button>
          </span>
        </div>
        <div className="setting">
          <span className="setting-text"><span>{t.settings.quit}</span></span>
          <button type="button" className="btn btn-sm btn-danger-quiet" onClick={() => void api.quit()}><Icon name="power" size={14} />{t.settings.quit}</button>
        </div>
      </section>
    </div>
  );
}
