// Pop-ups that answer with a promise: `await dialog.confirm(...)`, `await dialog.form(...)`. Escape cancels; the
// first field (or the main button) gets focus; focus goes back where it was afterwards.

import { useEffect, useRef, useState, type FormEvent } from "react";
import { useApp } from "../lib/context";

/** A text field, or with `check` a checkbox (its value is "1" when ticked, "" when not). */
type Field = { key: string; label: string; initial?: string; multiline?: boolean; required?: boolean; maxLength?: number; check?: boolean; disabled?: boolean; hint?: string };
type Request = {
  title: string;
  text?: string;
  confirm: string;
  danger?: boolean;
  fields: Field[];
  resolve: (values: Record<string, string> | null) => void;
};

let open: ((request: Request) => void) | null = null;

function ask(request: Omit<Request, "resolve">): Promise<Record<string, string> | null> {
  return new Promise((resolve) => {
    if (!open) return resolve(null);
    open({ ...request, resolve });
  });
}

export const dialog = {
  async confirm(options: { title: string; text?: string; confirm: string; danger?: boolean }): Promise<boolean> {
    return (await ask({ ...options, fields: [] })) !== null;
  },
  async prompt(options: { title: string; label: string; initial?: string; confirm: string; maxLength?: number }): Promise<string | null> {
    const values = await ask({ title: options.title, confirm: options.confirm, fields: [{ key: "value", label: options.label, initial: options.initial, required: true, maxLength: options.maxLength }] });
    return values ? (values.value ?? "").trim() || null : null;
  },
  form(options: { title: string; text?: string; confirm: string; fields: Field[] }): Promise<Record<string, string> | null> {
    return ask(options);
  },
};

export function DialogHost() {
  const { t } = useApp();
  const [request, setRequest] = useState<Request | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const box = useRef<HTMLFormElement>(null);
  const returnFocus = useRef<Element | null>(null);

  useEffect(() => {
    open = (next) => {
      returnFocus.current = document.activeElement;
      setValues(Object.fromEntries(next.fields.map((f) => [f.key, f.initial ?? ""])));
      setRequest(next);
    };
    return () => {
      open = null;
    };
  }, []);

  useEffect(() => {
    if (!request) return;
    const first = box.current?.querySelector<HTMLElement>("input, textarea") ?? box.current?.querySelector<HTMLElement>("button[type=submit]");
    first?.focus();
    if (first instanceof HTMLInputElement) first.select();
  }, [request]);

  function close(result: Record<string, string> | null) {
    request?.resolve(result);
    setRequest(null);
    (returnFocus.current as HTMLElement | null)?.focus?.();
  }

  if (!request) return null;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    close(values);
  };
  return (
    <div className="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && close(null)}>
      <form
        ref={box}
        className={`dialog${request.danger ? " dialog-danger" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="dialog-title"
        onSubmit={submit}
        onKeyDown={(e) => e.key === "Escape" && close(null)}
      >
        <h2 id="dialog-title">{request.title}</h2>
        {request.text && <p className="muted">{request.text}</p>}
        {request.fields.map((field) =>
          field.check ? (
            <label key={field.key} className={`check${field.disabled ? " is-disabled" : ""}`}>
              <input type="checkbox" checked={values[field.key] === "1"} disabled={field.disabled} onChange={(e) => setValues({ ...values, [field.key]: e.target.checked ? "1" : "" })} />
              <span>
                {field.label}
                {field.hint && <span className="faint small"> · {field.hint}</span>}
              </span>
            </label>
          ) : (
          <label key={field.key} className="field">
            <span>{field.label}</span>
            {field.multiline ? (
              <textarea rows={3} value={values[field.key] ?? ""} maxLength={field.maxLength} onChange={(e) => setValues({ ...values, [field.key]: e.target.value })} />
            ) : (
              <input value={values[field.key] ?? ""} required={field.required} maxLength={field.maxLength} onChange={(e) => setValues({ ...values, [field.key]: e.target.value })} />
            )}
          </label>
          ),
        )}
        <div className="dialog-actions">
          <button type="button" className="btn" onClick={() => close(null)}>{t.common.cancel}</button>
          <button type="submit" className={`btn ${request.danger ? "btn-danger" : "btn-primary"}`}>{request.confirm}</button>
        </div>
      </form>
    </div>
  );
}
