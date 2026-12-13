// Settings → In-game overlay: the panel's shortcut and contents, the friends widget, the look, and notifications over
// the game. All of it stays on this PC.

import { useEffect, useState } from "react";
import Icon from "../components/Icon";
import { toast, toastError } from "../components/Toast";
import { Segmented, Toggle } from "../components/ui";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import type { LocalSettings, OverlaySettings, Snapshot, ToastCorner } from "../lib/types";

/** Browser key codes that make a shortcut, as the shortcut's text names them (KeyF → F, Digit1 → 1, PageUp…). */
const KEY = /^(?:Key([A-Z])|Digit(\d)|(F\d{1,2}|Numpad\d|Space|Home|End|Insert|Delete|PageUp|PageDown|Arrow(?:Up|Down|Left|Right)|Backquote|Minus|Equal|BracketLeft|BracketRight|Backslash|Semicolon|Quote|Comma|Period|Slash|Pause|ScrollLock))$/;

/** The shortcut for a key press ("Ctrl+Shift+F"), null for a lone modifier, or "" when it needs a modifier. */
function shortcutOf(e: KeyboardEvent): string | null {
  const match = KEY.exec(e.code);
  if (!match) return null;
  const key = match[1] ?? match[2] ?? match[3];
  const parts = [e.ctrlKey && "Ctrl", e.shiftKey && "Shift", e.altKey && "Alt", e.metaKey && "Win"].filter(Boolean);
  return parts.length ? [...parts, key].join("+") : "";
}

function HotkeyButton({ value, onChange }: { value: string; onChange: (keys: string) => void }) {
  const { t } = useApp();
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const keys = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey) return setRecording(false);
      const shortcut = shortcutOf(e);
      if (shortcut === null) return; // a modifier on its own: wait for the key
      if (shortcut === "") return toast(t.overlay.hotkeyNeedsModifier);
      setRecording(false);
      onChange(shortcut);
    };
    const stop = () => setRecording(false);
    window.addEventListener("keydown", keys, true);
    window.addEventListener("blur", stop);
    return () => {
      window.removeEventListener("keydown", keys, true);
      window.removeEventListener("blur", stop);
    };
  }, [recording, onChange, t]);

  return (
    <button type="button" className={`btn btn-sm hotkey-btn${recording ? " is-recording" : ""}`} onClick={() => setRecording((r) => !r)} aria-live="polite">
      <Icon name="key" size={14} />
      {recording ? t.overlay.hotkeyPress : value}
    </button>
  );
}

/** A slider that saves when it's let go (not on every step), shown as a percentage. */
function Percent({ label, value, min, max, step, onCommit }: { label: string; value: number; min: number; max: number; step: number; onCommit: (value: number) => void }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && onCommit(draft);
  return (
    <div className="setting">
      <span className="setting-text"><span>{label}</span></span>
      <span className="range-row">
        <input
          type="range"
          className="range"
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={Math.round(draft * 100)}
          onChange={(e) => setDraft(Number(e.target.value) / 100)}
          onPointerUp={commit}
          onKeyUp={commit}
          onBlur={commit}
        />
        <span className="num faint range-value">{Math.round(draft * 100)}%</span>
      </span>
    </div>
  );
}

export default function OverlaySection({ snapshot, setLocal }: { snapshot: Snapshot; setLocal: (patch: Partial<LocalSettings>) => void }) {
  const { t } = useApp();
  const o = snapshot.local.overlay;
  const set = (patch: Partial<OverlaySettings>) => setLocal({ overlay: { ...o, ...patch } });
  const run = (action: Promise<unknown>) => void action.catch(toastError);

  return (
    <>
      <section className="settings-group">
        <h2 className="section-title">{t.overlay.title} <span className="faint normal">· {t.settings.localHint}</span></h2>
        <Toggle label={t.overlay.enabled} hint={t.overlay.enabledHint} checked={o.enabled} onChange={(enabled) => set({ enabled })} />
        {o.enabled && (
          <>
            <div className="setting">
              <span className="setting-text">
                <span>{t.overlay.hotkey}</span>
                <span className={snapshot.overlay.hotkeyOk ? "faint" : "warn small"}>{snapshot.overlay.hotkeyOk ? t.overlay.hotkeyHint : t.overlay.hotkeyTaken}</span>
              </span>
              <HotkeyButton value={o.hotkey} onChange={(hotkey) => set({ hotkey })} />
            </div>
            <Toggle label={t.overlay.panelServer} checked={o.panelServer} onChange={(panelServer) => set({ panelServer })} />
            <Toggle label={t.overlay.panelFriends} checked={o.panelFriends} onChange={(panelFriends) => set({ panelFriends })} />
            <Toggle label={t.overlay.panelRequests} checked={o.panelRequests} onChange={(panelRequests) => set({ panelRequests })} />
          </>
        )}
      </section>

      {o.enabled && (
        <>
          <section className="settings-group">
            <h2 className="section-title section-title-row">
              <span>{t.overlay.widget}</span>
              <span className="setting-actions">
                {o.widget && (
                  <button type="button" className="btn btn-sm" onClick={() => run(api.overlayMoveWidget().then(() => toast(t.overlay.moveHint)))}>
                    <Icon name="grid" size={14} />
                    {t.overlay.moveWidget}
                  </button>
                )}
                {(o.widgetPosition || o.panelPosition) && (
                  <button type="button" className="btn btn-sm" onClick={() => run(api.overlayResetPositions())}>{t.overlay.resetPositions}</button>
                )}
              </span>
            </h2>
            <Toggle label={t.overlay.widgetShow} hint={t.overlay.widgetHint} checked={o.widget} onChange={(widget) => set({ widget })} />
            {o.widget && (
              <>
                <div className="setting">
                  <span className="setting-text"><span>{t.overlay.widgetFriends}</span></span>
                  <Segmented
                    label={t.overlay.widgetFriends}
                    value={o.widgetFriends}
                    options={(["server", "online"] as const).map((v) => ({ value: v, label: t.overlay.widgetFriendsOptions[v] }))}
                    onChange={(widgetFriends) => set({ widgetFriends })}
                  />
                </div>
                <Toggle label={t.overlay.widgetServer} checked={o.widgetServer} onChange={(widgetServer) => set({ widgetServer })} />
                <Toggle label={t.overlay.widgetSession} checked={o.widgetSession} onChange={(widgetSession) => set({ widgetSession })} />
                <Toggle label={t.overlay.widgetClock} checked={o.widgetClock} onChange={(widgetClock) => set({ widgetClock })} />
                <Toggle label={t.overlay.widgetOnlyInGame} checked={o.widgetOnlyInGame} onChange={(widgetOnlyInGame) => set({ widgetOnlyInGame })} />
              </>
            )}
          </section>

          <section className="settings-group">
            <h2 className="section-title">{t.overlay.look}</h2>
            <Percent label={t.overlay.opacity} value={o.opacity} min={40} max={100} step={5} onCommit={(opacity) => set({ opacity })} />
            <Percent label={t.overlay.size} value={o.scale} min={80} max={140} step={10} onCommit={(scale) => set({ scale })} />
          </section>

          <section className="settings-group">
            <h2 className="section-title section-title-row">
              <span>{t.overlay.toasts}</span>
              {o.toasts && (
                <button type="button" className="btn btn-sm" onClick={() => run(api.overlayTestToast(t.overlay.testTitle, t.overlay.testBody))}>
                  <Icon name="bell" size={14} />
                  {t.overlay.test}
                </button>
              )}
            </h2>
            <Toggle label={t.overlay.toastsShow} hint={t.overlay.toastsHint} checked={o.toasts} onChange={(toasts) => set({ toasts })} />
            {o.toasts && (
              <>
                <div className="setting setting-stack">
                  <span className="setting-text"><span>{t.overlay.toastCorner}</span></span>
                  <Segmented<ToastCorner>
                    label={t.overlay.toastCorner}
                    value={o.toastCorner}
                    options={(["top-left", "top-right", "bottom-left", "bottom-right"] as const).map((v) => ({ value: v, label: t.overlay.toastCorners[v] }))}
                    onChange={(toastCorner) => set({ toastCorner })}
                  />
                </div>
                <div className="setting">
                  <span className="setting-text"><span>{t.overlay.toastSeconds}</span></span>
                  <Segmented
                    label={t.overlay.toastSeconds}
                    value={String(o.toastSeconds)}
                    options={["4", "6", "10", "15"].map((v) => ({ value: v, label: t.overlay.seconds(Number(v)) }))}
                    onChange={(seconds) => set({ toastSeconds: Number(seconds) })}
                  />
                </div>
              </>
            )}
          </section>
        </>
      )}
    </>
  );
}
