// Mods: every mod in FiveM Legacy one by one, NaturalVision Evolved as a whole, and ReShade with its "connect" step
// (ReShade.ini pointed at every shader folder and the preset). Changes need FiveM closed; nothing is ever deleted.

import { useCallback, useEffect, useState } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import Menu from "../components/Menu";
import { toast, toastError } from "../components/Toast";
import { Empty, PageHead, StatusDot, Toggle } from "../components/ui";
import { api, getBridge } from "../lib/backend";
import { useApp } from "../lib/context";
import { bytes } from "../lib/format";
import type { ModItem, ModsState, ReShadeConnected, Snapshot } from "../lib/types";

export default function Mods({ snapshot }: { snapshot: Snapshot }) {
  const { t, go } = useApp();
  const [state, setState] = useState<ModsState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(() => api.modsState().then(setState, toastError), []);
  // Reload when FiveM opens or closes (mods only change while it's closed) and when the installs change.
  useEffect(() => {
    void load();
  }, [load, snapshot.fivem.running, snapshot.fivem.legacy]);

  async function run<T>(key: string, action: () => Promise<T>, done?: (result: T) => string | null) {
    setBusy(key);
    try {
      const result = await action();
      const text = done?.(result);
      if (text) toast(text);
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(null);
      void load();
    }
  }

  async function pick(directory: boolean, title: string, extensions: string[]) {
    return (await getBridge()).pickPath({ directory, extensions: directory ? undefined : extensions, title });
  }

  async function installMod(directory: boolean, title = directory ? t.mods.pickModFolder : t.mods.pickMod) {
    const path = await pick(directory, title, ["rpf", "zip"]);
    if (path) {
      await run("install", () => api.modInstall(path), (r) => [t.mods.installed(r.files), r.backup && t.mods.backedUp].filter(Boolean).join(" "));
    }
  }

  async function installReShade(directory: boolean) {
    const path = await pick(directory, t.mods.pickReShade, ["exe", "dll", "zip"]);
    if (!path) return;
    await run("reshade-install", () => api.reshadeInstall(path), ([installed, connected]) =>
      [installed.dll && t.mods.reshadeInstalled, installed.shaderFiles > 0 && t.mods.shadersAdded(installed.shaderFiles), connected && connectedText(connected)].filter(Boolean).join(" "),
    );
  }

  function connectedText(c: ReShadeConnected) {
    return c.missing.length ? t.mods.missing(c.missing.join(", ")) : t.mods.connectedTo(c.preset, c.shaderFolders);
  }

  async function removeMod(item: ModItem) {
    if (await dialog.confirm({ title: t.mods.removeConfirm(item.name), text: t.mods.removeText, confirm: t.common.remove, danger: true })) {
      await run(`remove-${item.id}`, () => api.modRemove(item.id), () => t.mods.removed(item.name));
    }
  }

  async function removeReShade() {
    if (await dialog.confirm({ title: t.mods.reshadeRemove, text: t.mods.reshadeRemoveText, confirm: t.common.remove, danger: true })) {
      await run("reshade-remove", () => api.reshadeRemove(), () => t.mods.reshadeRemoved);
    }
  }

  const blocked = !state ? null : !state.appFolder ? (state.enhancedOnly ? t.mods.enhancedOnly : t.mods.notFound) : null;
  // Nothing can change (FiveM open, mods switched off, no Legacy); while busy only the controls wait.
  const frozen = !state || !!blocked || state.fivemRunning || !state.modsOn;
  const locked = frozen || !!busy;
  const nve = state?.nve;
  const reshade = state?.reshade;
  const reshadeLocked = locked || !!state?.reshadePack;

  return (
    <div className="page">
      <PageHead
        title={t.mods.title}
        intro={t.mods.intro}
        actions={
          state?.appFolder && (
            <button type="button" className="btn" onClick={() => void api.openFolder(state.appFolder!).catch(toastError)}>
              <Icon name="folder" size={16} />
              {t.mods.openFolder}
            </button>
          )
        }
      />

      {blocked && <p className="notice notice-warn"><Icon name="alert" size={16} /><span>{blocked}</span></p>}
      {state && !blocked && state.fivemRunning && <p className="notice"><Icon name="lock" size={16} /><span>{t.mods.closeFirst}</span></p>}
      {state && !blocked && !state.modsOn && (
        <p className="notice notice-warn">
          <Icon name="alert" size={16} />
          <span>{t.mods.modsOff}</span>
          <button type="button" className="btn btn-sm" onClick={() => go("packs")}>{t.mods.toPacks}</button>
        </p>
      )}

      {state && !blocked && nve && reshade && (
        <>
          {snapshot.fivem.enhanced && <p className="faint small">{t.mods.legacyOnly}</p>}
          <div className="tools-grid">
            <section className="panel panel-pad tool-card">
              <div className="tool-head">
                <span className="tool-icon"><Icon name="sun" size={18} /></span>
                <div>
                  <h2 className="section-title">{t.mods.nve}</h2>
                  <p className="muted small">
                    {!nve.installed ? t.mods.nveNone : [nve.partly ? t.mods.nvePartly : null, t.mods.files(nve.files), bytes(nve.bytes)].filter(Boolean).join(" · ")}
                  </p>
                </div>
              </div>
              {nve.installed ? (
                <Toggle
                  label={t.mods.nveUse}
                  hint={nve.partly ? t.mods.nvePartly : undefined}
                  checked={nve.enabled}
                  disabled={locked}
                  onChange={(on) => void run("nve", () => api.nveSetEnabled(on), () => (on ? t.mods.nveOn : t.mods.nveOff))}
                />
              ) : (
                <p className="small">{t.mods.nveAbout}</p>
              )}
              <div className="mods-actions">
                <button type="button" className={`btn btn-sm${nve.installed ? "" : " btn-primary"}`} disabled={locked} onClick={() => void installMod(false, t.mods.pickNve)}>
                  <Icon name="download" size={14} />
                  {busy === "install" ? t.mods.working : nve.installed ? t.mods.nveUpdate : t.mods.nveInstall}
                </button>
                <button type="button" className="btn btn-sm btn-icon" disabled={locked} aria-label={t.mods.fromFolder} title={t.mods.fromFolder} onClick={() => void installMod(true, t.mods.pickNve)}>
                  <Icon name="folder" size={14} />
                </button>
              </div>
            </section>

            <section className="panel panel-pad tool-card">
              <div className="tool-head">
                <span className={`tool-icon${reshade.installed && (!reshade.connected || reshade.missing.length || reshade.fullAddons) ? " is-warn" : ""}`}><Icon name="wand" size={18} /></span>
                <div>
                  <h2 className="section-title">{t.mods.reshade}</h2>
                  <p className="muted small">
                    {!reshade.installed ? (
                      t.mods.reshadeNone
                    ) : (
                      <>
                        <StatusDot state={reshade.connected ? "up" : "down"}>{reshade.connected ? t.mods.connected : t.mods.notConnected}</StatusDot>
                        {" · "}
                        {reshade.version ? t.mods.reshadeVersion(reshade.version) : t.mods.reshadeNotRun}
                        {" · "}
                        {t.mods.effects(reshade.effects)}
                      </>
                    )}
                  </p>
                </div>
              </div>
              {state.reshadePack && <p className="faint small">{t.mods.fromPack(state.reshadePack)}. {t.mods.packHint}</p>}
              {reshade.installed ? (
                <>
                  <Toggle
                    label={t.mods.reshadeUse}
                    checked={reshade.enabled}
                    disabled={reshadeLocked}
                    onChange={(on) => void run("reshade", () => api.reshadeSetEnabled(on))}
                  />
                  <label className="field">
                    <span>{t.mods.preset}</span>
                    {reshade.presets.length ? (
                      <select
                        value={reshade.activePreset ?? ""}
                        disabled={locked}
                        onChange={(e) => void run("connect", () => api.reshadeConnect(e.target.value), connectedText)}
                      >
                        {!reshade.activePreset && <option value="" disabled>—</option>}
                        {reshade.presets.map((p) => <option key={p} value={p}>{p}</option>)}
                      </select>
                    ) : (
                      <span className="faint small">{t.mods.noPresets}</span>
                    )}
                  </label>
                  {reshade.fullAddons && (
                    <p className="notice notice-warn small"><Icon name="alert" size={16} /><span>{t.mods.fullAddons}</span></p>
                  )}
                  {reshade.missing.length > 0 && (
                    <p className="notice notice-warn small"><Icon name="alert" size={16} /><span>{t.mods.missing(reshade.missing.join(", "))}</span></p>
                  )}
                  <p className="faint small">{t.mods.connectHint}</p>
                </>
              ) : (
                <p className="small">{t.mods.reshadeAbout}</p>
              )}
              <div className="mods-actions">
                {reshade.installed && (
                  <button type="button" className={`btn btn-sm${reshade.connected ? "" : " btn-primary"}`} disabled={locked} onClick={() => void run("connect", () => api.reshadeConnect(null), connectedText)}>
                    <Icon name="link" size={14} />
                    {busy === "connect" ? t.mods.working : t.mods.connect}
                  </button>
                )}
                <button
                  type="button"
                  className={`btn btn-sm${reshade.installed ? "" : " btn-primary"}`}
                  disabled={reshadeLocked}
                  title={reshade.installed ? t.mods.reshadeUpdate : undefined}
                  onClick={() => void installReShade(false)}
                >
                  <Icon name="download" size={14} />
                  {busy === "reshade-install" ? t.mods.working : reshade.installed ? t.mods.reshadeUpdate : t.mods.reshadeInstall}
                </button>
                <button type="button" className="btn btn-sm btn-icon" disabled={reshadeLocked} aria-label={t.mods.fromFolder} title={t.mods.fromFolder} onClick={() => void installReShade(true)}>
                  <Icon name="folder" size={14} />
                </button>
                {reshade.installed && !state.reshadePack && !frozen && (
                  <Menu label={t.common.more} items={[{ label: t.mods.reshadeRemove, icon: "trash", danger: true, onSelect: () => void removeReShade() }]} />
                )}
              </div>
            </section>
          </div>

          <section className="section">
            <div className="section-head">
              <div>
                <h2 className="section-title">{t.mods.list}</h2>
                <p className="section-hint">{t.mods.listHint}</p>
              </div>
              <div className="mods-actions">
                <button type="button" className="btn btn-sm btn-primary" disabled={locked} onClick={() => void installMod(false)}>
                  <Icon name="plus" size={14} />
                  {busy === "install" ? t.mods.working : t.mods.install}
                </button>
                <button type="button" className="btn btn-sm btn-icon" disabled={locked} aria-label={t.mods.fromFolder} title={t.mods.fromFolder} onClick={() => void installMod(true)}>
                  <Icon name="folder" size={14} />
                </button>
              </div>
            </div>
            {state.items.length === 0 ? (
              <Empty icon="layers" title={t.mods.emptyTitle} text={t.mods.emptyText} />
            ) : (
              <ul className="rows">
                {state.items.map((item) => (
                  <li key={item.id} className={`row${item.enabled ? "" : " is-dim"}`}>
                    <div className="row-main">
                      <span className="mod-icon" aria-hidden><Icon name={item.folder ? "folder" : "layers"} size={16} /></span>
                      <span className="row-title">
                        <strong title={item.name}>{item.name}</strong>
                        <span className="row-sub">
                          {[item.root, item.folder ? t.mods.files(item.files) : null, bytes(item.bytes), item.pack && t.mods.fromPack(item.pack)].filter(Boolean).join(" · ")}
                          {item.nve && <span className="tag tag-accent">NVE</span>}
                          {!item.enabled && <span className="tag">{t.mods.off}</span>}
                        </span>
                      </span>
                      <div className="row-actions">
                        <input
                          type="checkbox"
                          role="switch"
                          className="switch"
                          aria-label={item.name}
                          title={item.pack ? t.mods.packHint : undefined}
                          checked={item.enabled}
                          disabled={locked || !!item.pack}
                          onChange={(e) => void run(`toggle-${item.id}`, () => api.modSetEnabled(item.id, e.target.checked))}
                        />
                        {!item.pack && !frozen && (
                          <Menu label={t.common.more} items={[{ label: t.common.remove, icon: "trash", danger: true, onSelect: () => void removeMod(item) }]} />
                        )}
                      </div>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </>
      )}
    </div>
  );
}
