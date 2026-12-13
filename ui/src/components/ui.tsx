// Small building blocks used on every page.

import { useState, type ReactNode } from "react";
import type { PresenceState } from "../lib/types";
import Icon, { type IconName } from "./Icon";

/** A round picture (or the first letter) with a 2 px ring in the presence colour; offline is dimmed, no ring. */
export function Avatar({ name, src, presence, size = 36 }: { name: string; src?: string | null; presence?: PresenceState; size?: number }) {
  const [broken, setBroken] = useState(false);
  return (
    <span className={`avatar${presence ? ` ring-${presence}` : ""}`} style={{ width: size, height: size, fontSize: size * 0.42 }} aria-hidden>
      {src && !broken ? <img src={src} alt="" width={size} height={size} onError={() => setBroken(true)} /> : (name.trim()[0] ?? "?").toUpperCase()}
    </span>
  );
}

/** The backend's avatar URL for a user, or null when they have no picture. `apiUrl` is the backend's base URL. */
export function avatarUrl(apiUrl: string, userId: string, version: string | null): string | null {
  return version ? `${apiUrl}/api/users/${encodeURIComponent(userId)}/avatar?v=${encodeURIComponent(version)}` : null;
}

/** An 8 px dot plus its label: never colour alone. */
export function StatusDot({ state, children }: { state: "playing" | "online" | "idle" | "offline" | "up" | "down"; children: ReactNode }) {
  return (
    <span className={`status status-${state}`}>
      <span className="dot" aria-hidden />
      {children}
    </span>
  );
}

/** A number in mono over a small uppercase label. */
export function Stat({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="stat">
      <span className="label">{label}</span>
      <strong className="num">{value}</strong>
      {hint && <span className="faint">{hint}</span>}
    </div>
  );
}

export function Empty({ icon, title, text, children }: { icon: IconName; title: string; text?: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <span className="empty-icon"><Icon name={icon} size={22} /></span>
      <p className="empty-title">{title}</p>
      {text && <p className="muted">{text}</p>}
      {children}
    </div>
  );
}

/** A setting row: label (and hint) on the left, a switch on the right. */
export function Toggle({ label, hint, checked, onChange, disabled }: { label: string; hint?: string; checked: boolean; onChange: (value: boolean) => void; disabled?: boolean }) {
  return (
    <label className={`setting${disabled ? " is-disabled" : ""}`}>
      <span className="setting-text">
        <span>{label}</span>
        {hint && <span className="faint">{hint}</span>}
      </span>
      <input type="checkbox" role="switch" className="switch" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

/** A few mutually exclusive choices as one control. */
export function Segmented<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { value: T; label: string }[]; onChange: (value: T) => void }) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button key={o.value} type="button" role="radio" aria-checked={value === o.value} className={value === o.value ? "on" : undefined} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function PageHead({ title, intro, actions }: { title: string; intro?: string; actions?: ReactNode }) {
  return (
    <header className="page-head">
      <div>
        <h1>{title}</h1>
        {intro && <p className="muted">{intro}</p>}
      </div>
      {actions && <div className="page-actions">{actions}</div>}
    </header>
  );
}

export function Section({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="section">
      <div className="section-head">
        <h2 className="section-title">{title}</h2>
        {aside}
      </div>
      {children}
    </section>
  );
}
