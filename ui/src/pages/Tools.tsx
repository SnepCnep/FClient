// Tools: clean FiveM's cache, see the last crashes (with what FiveM said), and what takes up disk space.

import { useCallback, useEffect, useMemo, useState } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import { toast, toastError } from "../components/Toast";
import { PageHead, Segmented } from "../components/ui";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago, bytes } from "../lib/format";
import type { CacheFolder, CacheId, CrashReport, Edition, Snapshot, Usage } from "../lib/types";

const size = (n: number) => (n === 0 ? "0 MB" : bytes(n));

export default function Tools({ snapshot }: { snapshot: Snapshot }) {
  const { t } = useApp();
  const both = !!snapshot.fivem.legacy && !!snapshot.fivem.enhanced;
  const [edition, setEdition] = useState<Edition>(snapshot.fivem.legacy ? "legacy" : "enhanced");

  return (
    <div className="page">
      <PageHead
        title={t.tools.title}
        intro={t.tools.intro}
        actions={both && (
          <Segmented<Edition>
            label="FiveM"
            value={edition}
            options={[{ value: "legacy", label: t.edition.legacy }, { value: "enhanced", label: t.edition.enhanced }]}
            onChange={setEdition}
          />
        )}
      />
      {!snapshot.fivem.installed ? (
        <p className="notice notice-warn"><Icon name="alert" size={16} /><span>{t.tools.notFound}</span></p>
      ) : (
        <>
          <CacheCleaner edition={edition} running={snapshot.fivem.running} />
          <div className="tools-grid">
            <Crashes edition={edition} />
            <DiskUsage edition={edition} />
          </div>
        </>
      )}
    </div>
  );
}

function CacheCleaner({ edition, running }: { edition: Edition; running: boolean }) {
  const { t } = useApp();
  const [folders, setFolders] = useState<CacheFolder[] | null>(null);
  const [chosen, setChosen] = useState<Set<CacheId>>(new Set());
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    void api.toolsCache(edition).then((list) => {
      setFolders(list);
      setChosen(new Set(list.filter((f) => f.recommended && f.bytes > 0).map((f) => f.id)));
    }, toastError);
  }, [edition]);
  useEffect(load, [load]);

  const total = useMemo(() => (folders ?? []).filter((f) => chosen.has(f.id)).reduce((sum, f) => sum + f.bytes, 0), [folders, chosen]);

  async function clean() {
    const warnings = (folders ?? []).filter((f) => chosen.has(f.id) && t.tools.warnings[f.id]).map((f) => `${t.tools.folders[f.id]}: ${t.tools.warnings[f.id]}`);
    const ok = await dialog.confirm({ title: t.tools.cleanConfirm(size(total)), text: [t.tools.cleanText, ...warnings].join(" "), confirm: t.tools.clean, danger: true });
    if (!ok) return;
    setBusy(true);
    try {
      const result = await api.toolsClean([...chosen], edition);
      toast(result.skipped ? t.tools.cleanedSkipped(size(result.freed), result.skipped) : t.tools.cleaned(size(result.freed)));
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(false);
      load();
    }
  }

  const toggle = (id: CacheId) => setChosen((set) => {
    const next = new Set(set);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    return next;
  });

  return (
    <section className="section">
      <div className="section-head">
        <div>
          <h2 className="section-title">{t.tools.cache}</h2>
          <p className="section-hint">{t.tools.cacheHint}</p>
        </div>
      </div>
      <div className="panel">
        <ul className="rows cache-list">
          {(folders ?? []).filter((f) => f.exists).map((f) => (
            <li key={f.id} className="row">
              <label className={`row-main cache-row${f.bytes === 0 ? " is-empty" : ""}`}>
                <input type="checkbox" checked={chosen.has(f.id)} disabled={f.bytes === 0 || busy} onChange={() => toggle(f.id)} />
                <span className="row-title">
                  <strong>{t.tools.folders[f.id]}</strong>
                  {t.tools.warnings[f.id] && <span className="row-sub warn-text">{t.tools.warnings[f.id]}</span>}
                </span>
                <span className="num cache-size">{f.bytes === 0 ? <span className="faint">{t.tools.empty}</span> : size(f.bytes)}</span>
              </label>
            </li>
          ))}
          {!folders && <li className="row"><div className="row-main faint">{t.common.loading}</div></li>}
        </ul>
        <div className="panel-foot">
          <span className="muted">{running ? <span className="warn"><Icon name="lock" size={14} />{t.tools.closeFirst}</span> : t.tools.selected(size(total))}</span>
          <button type="button" className="btn btn-danger" disabled={running || busy || total === 0} onClick={() => void clean()}>
            <Icon name="trash" size={15} />
            {busy ? t.packs.working : t.tools.clean}
          </button>
        </div>
      </div>
    </section>
  );
}

function Crashes({ edition }: { edition: Edition }) {
  const { t, lang } = useApp();
  const [report, setReport] = useState<CrashReport | null>(null);
  useEffect(() => void api.toolsCrashes(edition).then(setReport, toastError), [edition]);
  const last = report?.recent[0];

  return (
    <section className="panel panel-pad tool-card">
      <div className="tool-head">
        <span className={`tool-icon${report && report.last7Days > 0 ? " is-warn" : ""}`}><Icon name="zap" size={18} /></span>
        <div>
          <h2 className="section-title">{t.tools.crashes}</h2>
          <p className="muted small">
            {!report ? t.common.loading : report.last7Days === 0 ? t.tools.noCrashes : t.tools.crashCount(report.last7Days)}
          </p>
        </div>
      </div>
      {last && (
        <>
          <p className="small">{t.tools.lastCrash(ago(last.at, lang))}</p>
          <div className="crash-message">
            <span className="label">{t.tools.fivemSaid}</span>
            {last.message.length ? <pre>{last.message.join("\n")}</pre> : <p className="faint small">{t.tools.noMessage}</p>}
          </div>
          <div>
            <span className="label">{t.tools.tips}</span>
            <ul className="tips">
              {t.tools.tipList.map((tip) => <li key={tip}>{tip}</li>)}
            </ul>
          </div>
        </>
      )}
      {report && (
        <button type="button" className="btn btn-sm tool-action" onClick={() => void api.openFolder(report.folder).catch(toastError)}>
          <Icon name="folder" size={14} />
          {t.tools.openCrashes}
        </button>
      )}
    </section>
  );
}

function DiskUsage({ edition }: { edition: Edition }) {
  const { t } = useApp();
  const [usage, setUsage] = useState<Usage[] | null>(null);
  const load = useCallback(() => {
    setUsage(null);
    void api.toolsDisk(edition).then(setUsage, toastError);
  }, [edition]);
  useEffect(load, [load]);
  const total = (usage ?? []).reduce((sum, u) => sum + u.bytes, 0);
  const max = Math.max(1, ...(usage ?? []).map((u) => u.bytes));

  return (
    <section className="panel panel-pad tool-card">
      <div className="tool-head">
        <span className="tool-icon"><Icon name="disk" size={18} /></span>
        <div>
          <h2 className="section-title">{t.tools.disk}</h2>
          <p className="muted small">{usage ? t.tools.total(size(total)) : t.common.loading}</p>
        </div>
        <button type="button" className="icon-btn tool-refresh" aria-label={t.tools.measure} title={t.tools.measure} onClick={load}><Icon name="refresh" size={16} /></button>
      </div>
      <ul className="usage">
        {(usage ?? []).map((u) => (
          <li key={u.id}>
            <button type="button" className="usage-row" title={`${t.tools.open}: ${u.path}`} onClick={() => void api.openFolder(u.path).catch(toastError)}>
              <span className="usage-name">{t.tools.folders[u.id] ?? u.id}</span>
              <span className="num usage-size">{size(u.bytes)}</span>
              <span className="usage-bar" aria-hidden><span style={{ width: `${Math.max(2, (u.bytes / max) * 100)}%` }} /></span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
