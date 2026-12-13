import { useCallback, useEffect, useState } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import Menu from "../components/Menu";
import { toast, toastError } from "../components/Toast";
import { Empty, PageHead, Toggle } from "../components/ui";
import { api, getBridge } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago, bytes } from "../lib/format";
import type { Pack, PacksState, Snapshot } from "../lib/types";

export default function Packs({ snapshot }: { snapshot: Snapshot }) {
  const { t, lang } = useApp();
  const [state, setState] = useState<PacksState | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(() => api.packsState().then(setState, toastError), []);
  // Reload when FiveM opens or closes (packs can only change while it's closed) and when the installs change.
  useEffect(() => {
    void load();
  }, [load, snapshot.fivem.running, snapshot.fivem.legacy]);

  async function run(key: string, action: () => Promise<unknown>, done?: string) {
    setBusy(key);
    try {
      await action();
      if (done) toast(done);
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(null);
      void load();
    }
  }

  async function importPack(directory: boolean) {
    const bridge = await getBridge();
    const path = await bridge.pickPath({ directory, extensions: directory ? undefined : ["zip"], title: directory ? t.packs.pickFolder : t.packs.pickZip });
    if (!path) return;
    setBusy("import");
    try {
      const pack = await api.packImport(path);
      toast(t.packs.imported(pack.manifest.name));
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(null);
      void load();
    }
  }

  async function capture() {
    const values = await dialog.form({
      title: t.packs.captureTitle,
      text: t.packs.captureText,
      confirm: t.common.save,
      fields: [
        { key: "name", label: t.packs.name, required: true, maxLength: 60 },
        { key: "author", label: t.packs.author, initial: snapshot.me?.username ?? "", maxLength: 60 },
        { key: "description", label: t.packs.description, multiline: true, maxLength: 300 },
      ],
    });
    if (!values?.name?.trim()) return;
    await run("capture", () => api.packCapture(values.name!.trim(), values.author ?? "", values.description ?? ""), t.packs.saved(values.name.trim()));
  }

  async function exportPack(pack: Pack) {
    const path = await (await getBridge()).pickSavePath({ defaultName: `${pack.manifest.name}.zip`, title: t.packs.export });
    if (path) await run(`export-${pack.id}`, () => api.packExport(pack.id, path), t.packs.exported);
  }

  async function removePack(pack: Pack) {
    if (await dialog.confirm({ title: t.packs.removeConfirm(pack.manifest.name), text: t.packs.removeText, confirm: t.common.remove, danger: true })) {
      await run(`remove-${pack.id}`, () => api.packRemove(pack.id));
    }
  }

  // Graphics mods only load in FiveM Legacy; say why when that's all there is.
  const blocked = !state ? null : !state.fivemFound ? (state.enhancedFound ? t.packs.enhancedOnly : t.packs.notFound) : null;
  const locked = !!state?.fivemRunning || !!blocked;

  return (
    <div className="page">
      <PageHead
        title={t.packs.title}
        intro={t.packs.intro}
        actions={
          <>
            <button type="button" className="btn" disabled={!!busy} onClick={() => void importPack(true)}><Icon name="folder" size={16} />{t.packs.importFolder}</button>
            <button type="button" className="btn btn-primary" disabled={!!busy} onClick={() => void importPack(false)}><Icon name="upload" size={16} />{t.packs.importZip}</button>
          </>
        }
      />

      {blocked && <p className="notice notice-warn"><Icon name="alert" size={16} />{blocked}</p>}
      {state?.fivemRunning && !blocked && <p className="notice"><Icon name="lock" size={16} />{t.packs.closeFirst}</p>}

      {state && !blocked && (
        <div className="pack-status">
          <div>
            <p className="pack-current">
              {state.applied ? (
                <>
                  <span className="status status-up"><span className="dot" aria-hidden />{t.packs.onNow(state.applied.name)}</span>
                  <span className="faint"> · {ago(state.applied.appliedAt, lang)}</span>
                </>
              ) : (
                <span className="muted">{t.packs.noneOn}</span>
              )}
            </p>
            {state.enhancedFound && <p className="faint small">{t.packs.legacyOnly}</p>}
          </div>
          <div className="pack-status-actions">
            {state.applied && (
              <button type="button" className="btn" disabled={locked || !!busy} onClick={() => void run("restore", () => api.packRestore(), t.packs.restored)}>
                {busy === "restore" ? t.packs.working : t.packs.takeOff}
              </button>
            )}
            <button type="button" className="btn" disabled={!!busy || !!blocked} onClick={() => void capture()}>
              <Icon name="download" size={16} />
              {t.packs.capture}
            </button>
          </div>
        </div>
      )}

      {state && !blocked && (
        <Toggle
          label={t.packs.modsOn}
          hint={state.modsEnabled ? t.packs.pureNote : t.packs.modsOff}
          checked={state.modsEnabled}
          disabled={locked || !!busy}
          onChange={(enabled) => void run("mods", () => api.setModsEnabled(enabled))}
        />
      )}

      {state && state.packs.length === 0 ? (
        <Empty icon="image" title={t.packs.emptyTitle} text={t.packs.emptyText} />
      ) : (
        <div className="pack-grid">
          {state?.packs.map((pack) => {
            const on = state.applied?.id === pack.id;
            return (
              <article key={pack.id} className={`pack${on ? " is-on" : ""}`}>
                <PackPreview id={pack.id} />
                <div className="pack-body">
                  <div className="pack-title">
                    <strong>{pack.manifest.name}</strong>
                    {on && <span className="tag tag-accent">{t.packs.on}</span>}
                  </div>
                  <p className="faint small">
                    {[pack.manifest.author && t.packs.by(pack.manifest.author), pack.manifest.version && `v${pack.manifest.version}`, t.packs.files(pack.files), bytes(pack.bytes)].filter(Boolean).join(" · ")}
                  </p>
                  {pack.manifest.description && <p className="pack-description">{pack.manifest.description}</p>}
                  {(pack.hasReshade || pack.hasPrograms) && (
                    <p className="pack-flags">
                      {pack.hasReshade && <span className="tag">{t.packs.reshade}</span>}
                      {pack.hasPrograms && <span className="warn small"><Icon name="alert" size={14} />{t.packs.programs}</span>}
                    </p>
                  )}
                  <div className="pack-actions">
                    {on ? (
                      <button type="button" className="btn" disabled={locked || !!busy} onClick={() => void run("restore", () => api.packRestore(), t.packs.restored)}>
                        {busy === "restore" ? t.packs.working : t.packs.takeOff}
                      </button>
                    ) : (
                      <button type="button" className="btn btn-primary" disabled={locked || !!busy} onClick={() => void run(`apply-${pack.id}`, () => api.packApply(pack.id), t.packs.applied(pack.manifest.name))}>
                        {busy === `apply-${pack.id}` ? t.packs.working : t.packs.putOn}
                      </button>
                    )}
                    <Menu
                      label={t.common.more}
                      items={[
                        { label: t.packs.export, icon: "upload", onSelect: () => void exportPack(pack) },
                        { label: t.common.remove, icon: "trash", danger: true, onSelect: () => void removePack(pack) },
                      ]}
                    />
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}

/** The pack's picture (read by the Rust side: the webview can't open library files itself). */
function PackPreview({ id }: { id: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void api.packPreview(id).then((url) => alive && setSrc(url), () => undefined);
    return () => {
      alive = false;
    };
  }, [id]);
  return <div className="pack-preview">{src ? <img src={src} alt="" /> : <Icon name="image" size={28} />}</div>;
}
