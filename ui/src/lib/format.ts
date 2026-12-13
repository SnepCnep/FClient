// Numbers, durations and dates, in the user's language.

import type { Lang } from "./i18n";

const locale = (lang: Lang) => (lang === "nl" ? "nl-NL" : "en-GB");

/** 0 → "0m", 2700 → "45m", 11520 → "3h 12m", 763200 → "212h". Big totals drop the minutes. */
export function duration(seconds: number): string {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  const hours = Math.floor(minutes / 60);
  if (hours === 0) return `${minutes}m`;
  if (hours >= 100) return `${hours.toLocaleString("en-US")}h`;
  const rest = minutes % 60;
  return rest ? `${hours}h ${rest}m` : `${hours}h`;
}

/** A running timer: "4:07", "1:02:33". */
export function timer(fromIso: string, now = Date.now()): string {
  const total = Math.max(0, Math.floor((now - Date.parse(fromIso)) / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

/** "just now", "5 minutes ago", "yesterday", "3 weeks ago". */
export function ago(iso: string | null, lang: Lang, now = Date.now()): string {
  if (!iso) return "";
  const seconds = Math.round((Date.parse(iso) - now) / 1000);
  const rtf = new Intl.RelativeTimeFormat(locale(lang), { numeric: "auto" });
  const abs = Math.abs(seconds);
  if (abs < 45) return lang === "nl" ? "zojuist" : "just now";
  if (abs < 3600) return rtf.format(Math.round(seconds / 60), "minute");
  if (abs < 86_400) return rtf.format(Math.round(seconds / 3600), "hour");
  if (abs < 86_400 * 7) return rtf.format(Math.round(seconds / 86_400), "day");
  if (abs < 86_400 * 30) return rtf.format(Math.round(seconds / (86_400 * 7)), "week");
  if (abs < 86_400 * 365) return rtf.format(Math.round(seconds / (86_400 * 30)), "month");
  return rtf.format(Math.round(seconds / (86_400 * 365)), "year");
}

export function shortDay(day: string, lang: Lang): string {
  return new Date(`${day}T12:00:00`).toLocaleDateString(locale(lang), { day: "numeric", month: "short" });
}

export function weekday(day: string, lang: Lang): string {
  return new Date(`${day}T12:00:00`).toLocaleDateString(locale(lang), { weekday: "short" });
}

export function number(n: number, lang: Lang): string {
  return n.toLocaleString(locale(lang));
}

export function bytes(n: number): string {
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  if (n < 1024 ** 3) return `${Math.round(n / 1024 ** 2)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

/** "cfx.re/join/abc123" → "abc123"; anything else as it is. */
export function shortAddress(address: string): string {
  return address.replace(/^cfx\.re\/join\//i, "");
}
