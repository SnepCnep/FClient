import { createContext, useContext } from "react";
import { strings, type Lang, type Strings } from "./i18n";

export type Page = "home" | "browse" | "servers" | "friends" | "playtime" | "packs" | "mods" | "profiles" | "tools" | "settings";

export interface AppContext {
  lang: Lang;
  t: Strings;
  page: Page;
  go: (page: Page) => void;
}

export const Ctx = createContext<AppContext>({ lang: "en", t: strings.en, page: "home", go: () => undefined });

/** The current language's texts, the page and navigation. */
export function useApp(): AppContext {
  return useContext(Ctx);
}
