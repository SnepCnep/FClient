// Short confirmations and errors in the corner, gone after a few seconds. Call `toast()` from anywhere.

import { useEffect, useState } from "react";
import Icon from "./Icon";

type Item = { id: number; text: string; tone: "ok" | "error" };

let push: ((item: Item) => void) | null = null;
let next = 1;

export function toast(text: string, tone: Item["tone"] = "ok") {
  push?.({ id: next++, text, tone });
}

export function toastError(err: unknown) {
  toast(err instanceof Error ? err.message : String(err), "error");
}

export function ToastHost() {
  const [items, setItems] = useState<Item[]>([]);
  useEffect(() => {
    push = (item) => {
      setItems((list) => [...list.slice(-2), item]);
      setTimeout(() => setItems((list) => list.filter((i) => i.id !== item.id)), item.tone === "error" ? 7000 : 3500);
    };
    return () => {
      push = null;
    };
  }, []);
  return (
    <div className="toasts" role="status" aria-live="polite">
      {items.map((item) => (
        <div key={item.id} className={`toast toast-${item.tone}`}>
          <Icon name={item.tone === "ok" ? "check" : "alert"} size={16} />
          <span>{item.text}</span>
        </div>
      ))}
    </div>
  );
}
