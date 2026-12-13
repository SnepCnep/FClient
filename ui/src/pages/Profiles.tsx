// Game settings: graphics presets, FiveM's update channel and settings profiles. Every change to FiveM's files needs
// FiveM closed, and backs up what it replaces first (the Rust side does both).

import { useCallback, useEffect, useState } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import Menu from "../components/Menu";
import { toast, toastError } from "../components/Toast";
import { PageHead } from "../components/ui";
import { api, getBridge } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago } from "../lib/format";
import type { Preset, Profile, ProfileItem, ProfilesState, Snapshot } from "../lib/types";

const PRESETS: Preset[] = ["low", "medium", "high"];
const CHANNELS = ["production", "beta", "canary"] as const;
const ITEMS: ProfileItem[] = ["fivemCfg", "graphics", "kvs", "citizenIni"];

export default function Profiles({ snapshot }: { snapshot: Snapshot }) {
  const { t, lang } = useApp();
  const [state, setState] = useState<ProfilesState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const reload = useCallback(() => void api.profilesState().then(setState, toastError), []);
  useEffect(reload, [reload, snapshot.fivem.running]);

  const locked = !state || state.fivemRunning || !state.fivemFound;

  async function work(key: string, task: () => Promise<unknown>, done?: string) {
    setBusy(key);
    try {
      await task();
      if (done) toast(done);
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(null);
      reload();
    }
  }

  async function save() {
    if (!state) return;
    const values = await dialog.form({
      title: t.profiles.saveCurrent,
      text: t.profiles.saveText,
      confirm: t.common.save,
      fields: [
        { key: "name", label: t.profiles.name, required: true, maxLength: 60 },
        { key: "notes", label: t.profiles.notes, multiline: true, maxLength: 1000 },
        ...ITEMS.map((item) => ({
          key: item,
          label: t.profiles.items[item],
          check: true,
          disabled: !state.available.includes(item),
          initial: state.available.includes(item) && item !== "kvs" && item !== "citizenIni" ? "1" : "",
        })),
      ],
    });
    if (!values) return;
    const items = ITEMS.filter((item) => values[item] === "1");
    const name = (values.name ?? "").trim();
    await work("save", () => api.profileSave(name, values.notes ?? "", items), t.profiles.saved(name));
  }

  async function importZip() {
    const path = await (await getBridge()).pickPath({ title: t.profiles.pickZip, extensions: ["zip"] });
    if (!path) return;
    await work("import", async () => {
      const made = await api.profileImport(path);
      toast(t.profiles.imported(made.name));
    });
  }

  async function apply(profile: Profile) {
    if (!(await dialog.confirm({ title: t.profiles.applyConfirm(profile.name), text: t.profiles.applyText, confirm: t.profiles.apply }))) return;
    await work(profile.id, () => api.profileApply(profile.id), t.profiles.applied(profile.name));
  }

  async function exportZip(profile: Profile) {
    const path = await (await getBridge()).pickSavePath({ defaultName: `${profile.name}.zip`, title: t.profiles.export });
    if (path) await work(profile.id, () => api.profileExport(profile.id, path), t.profiles.exported);
  }

  async function remove(profile: Profile) {
    if (await dialog.confirm({ title: t.profiles.deleteConfirm(profile.name), confirm: t.common.remove, danger: true })) {
      await work(profile.id, () => api.profileDelete(profile.id));
    }
  }

  const channel = state?.channel ?? "production";
  const custom = state?.channel && !(CHANNELS as readonly string[]).includes(state.channel) ? state.channel : null;

  return (
    <div className="page">
      <PageHead title={t.profiles.title} intro={t.profiles.intro} />
      {state && !state.fivemFound && <p className="notice notice-warn"><Icon name="alert" size={16} /><span>{t.profiles.notFound}</span></p>}
      {state?.fivemRunning && <p className="notice"><Icon name="lock" size={16} /><span>{t.profiles.closeFirst}</span></p>}

      <section className="section">
        <div className="section-head">
          <div>
            <h2 className="section-title">{t.profiles.presets}</h2>
            <p className="section-hint">{t.profiles.presetsHint}</p>
          </div>
        </div>
        <div className="presets">
          {PRESETS.map((preset, i) => {
            const current = state?.preset === preset;
            return (
              <div key={preset} className={`preset${current ? " is-current" : ""}`}>
                <div className="preset-meter" aria-hidden>
                  {PRESETS.map((_, n) => <span key={n} className={n <= i ? "on" : undefined} />)}
                </div>
                <strong>{t.profiles.preset[preset]}</strong>
                <p className="muted small">{t.profiles.presetText[preset]}</p>
                {current ? (
                  <span className="preset-current"><Icon name="check" size={14} />{t.profiles.current}</span>
                ) : (
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={locked || busy !== null}
                    onClick={() => void work(`preset-${preset}`, () => api.graphicsPreset(preset), t.profiles.presetApplied(t.profiles.preset[preset]))}
                  >
                    {busy === `preset-${preset}` ? t.packs.working : t.profiles.apply}
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </section>

      <section className="section">
        <div className="panel panel-pad setting-card">
          <div className="setting-text">
            <span className="setting-title">{t.profiles.channel}</span>
            <span className="faint small">{custom ? t.profiles.customChannel(custom) : t.profiles.channelHint}</span>
          </div>
          <div className="segmented" role="radiogroup" aria-label={t.profiles.channel}>
            {CHANNELS.map((c) => (
              <button
                key={c}
                type="button"
                role="radio"
                aria-checked={channel === c}
                className={channel === c ? "on" : undefined}
                disabled={locked || busy !== null}
                onClick={() => channel !== c && void work("channel", () => api.setUpdateChannel(c), t.profiles.channelSet(t.profiles.channels[c]))}
              >
                {t.profiles.channels[c]}
              </button>
            ))}
          </div>
        </div>
      </section>

      <section className="section">
        <div className="section-head">
          <div>
            <h2 className="section-title">{t.profiles.profiles}</h2>
            <p className="section-hint">{t.profiles.profilesHint}</p>
          </div>
          <div className="page-actions">
            <button type="button" className="btn" disabled={busy !== null} onClick={() => void importZip()}><Icon name="upload" size={15} />{t.profiles.import}</button>
            <button type="button" className="btn btn-primary" disabled={!state?.fivemFound || busy !== null} onClick={() => void save()}><Icon name="plus" size={15} />{t.profiles.saveCurrent}</button>
          </div>
        </div>
        {state && state.profiles.length === 0 ? (
          <div className="panel panel-empty">
            <p className="empty-title">{t.profiles.emptyTitle}</p>
            <p className="muted">{t.profiles.emptyText}</p>
          </div>
        ) : (
          <ul className="panel rows">
            {state?.profiles.map((profile) => (
              <li key={profile.id} className="row">
                <div className="row-main">
                  <span className="row-icon"><Icon name="settings" size={18} /></span>
                  <span className="row-title">
                    <strong>{profile.name}</strong>
                    <span className="row-sub">
                      {profile.items.map((item) => <span key={item} className="chip chip-static">{t.profiles.itemsShort[item]}</span>)}
                      <span className="faint">{ago(profile.createdAt, lang)}</span>
                      {profile.notes && <span className="faint">· {profile.notes}</span>}
                    </span>
                  </span>
                  <button type="button" className="btn btn-sm" disabled={locked || busy !== null} onClick={() => void apply(profile)}>
                    {busy === profile.id ? t.packs.working : t.profiles.apply}
                  </button>
                  <Menu
                    label={t.common.more}
                    items={[
                      { label: t.profiles.export, icon: "download", onSelect: () => void exportZip(profile) },
                      { label: t.common.remove, icon: "trash", danger: true, onSelect: () => void remove(profile) },
                    ]}
                  />
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
