// A "⋯" button with a small menu: closes on a choice, a click outside or Escape; arrow keys move between items.

import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import Icon, { type IconName } from "./Icon";

export type MenuItem = { label: string; hint?: string; icon?: IconName; danger?: boolean; onSelect: () => void };

/** `trigger` replaces the "⋯" icon (e.g. a chevron or a whole account card); `up` opens the list above it. */
export default function Menu({ label, items, trigger, up, className }: { label: string; items: MenuItem[]; trigger?: ReactNode; up?: boolean; className?: string }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !root.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    root.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") {
      setOpen(false);
      root.current?.querySelector<HTMLElement>(".menu-button")?.focus();
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const list = [...(root.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const at = list.indexOf(document.activeElement as HTMLElement);
    list[(at + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length]?.focus();
  }

  return (
    <div className={`menu${className ? ` ${className}` : ""}`} ref={root} onKeyDown={keys}>
      <button type="button" className={trigger ? "menu-button menu-trigger" : "icon-btn menu-button"} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        {trigger ?? <Icon name="more" size={18} />}
      </button>
      {open && (
        <div className={`menu-list${up ? " menu-up" : ""}`} role="menu">
          {items.map((item) => (
            <button
              key={item.label}
              type="button"
              role="menuitem"
              className={item.danger ? "menu-danger" : undefined}
              onClick={() => {
                setOpen(false);
                item.onSelect();
              }}
            >
              {item.icon && <Icon name={item.icon} size={16} />}
              <span>{item.label}</span>
              {item.hint && <span className="menu-hint">{item.hint}</span>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
