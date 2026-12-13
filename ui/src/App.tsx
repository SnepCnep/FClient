import { useEffect, useMemo, useState, type ReactElement } from "react";
import { DialogHost } from "./components/Dialog";
import Icon from "./components/Icon";
import { BareTitleBar, CommandPalette, Sidebar, TopBar } from "./components/Shell";
import { ToastHost } from "./components/Toast";
import { api } from "./lib/backend";
import { Ctx, type Page } from "./lib/context";
import { strings, type Lang } from "./lib/i18n";
import { useSnapshot } from "./lib/store";
import Browse from "./pages/Browse";
import Friends from "./pages/Friends";
import Home from "./pages/Home";
import Mods from "./pages/Mods";
import Packs from "./pages/Packs";
import Playtime from "./pages/Playtime";
import Profiles from "./pages/Profiles";
import Servers from "./pages/Servers";
import Settings from "./pages/Settings";
import SignIn from "./pages/SignIn";
import Tools from "./pages/Tools";

export default function App() {
  const snapshot = useSnapshot();
  const [page, setPage] = useState<Page>("home");
  const [palette, setPalette] = useState(false);
  const lang: Lang = snapshot?.settings.language === "nl" ? "nl" : "en";
  const theme = snapshot?.settings.theme ?? "system";

  // "system" follows Windows, also when it changes while the window is open.
  useEffect(() => {
    const query = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      document.documentElement.dataset.theme = theme === "system" ? (query.matches ? "light" : "dark") : theme;
    };
    apply();
    query.addEventListener("change", apply);
    return () => query.removeEventListener("change", apply);
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  // Ctrl+K anywhere opens the palette (in the app, with or without an account).
  const signedIn = !!snapshot && (snapshot.signedIn || snapshot.offline);
  useEffect(() => {
    if (!signedIn) return;
    const keys = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((open) => !open);
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [signedIn]);

  const ctx = useMemo(() => ({ lang, t: strings[lang], page, go: setPage }), [lang, page]);

  let body;
  if (!snapshot) {
    body = <div className="boot" aria-busy="true" />;
  } else if (!snapshot.signedIn && !snapshot.offline) {
    body = (
      <>
        <BareTitleBar />
        <SignIn snapshot={snapshot} />
      </>
    );
  } else {
    const pages: Record<Page, ReactElement> = {
      home: <Home snapshot={snapshot} />,
      browse: <Browse snapshot={snapshot} />,
      servers: <Servers snapshot={snapshot} />,
      friends: <Friends snapshot={snapshot} />,
      playtime: <Playtime snapshot={snapshot} />,
      packs: <Packs snapshot={snapshot} />,
      mods: <Mods snapshot={snapshot} />,
      profiles: <Profiles snapshot={snapshot} />,
      tools: <Tools snapshot={snapshot} />,
      settings: <Settings snapshot={snapshot} />,
    };
    body = (
      <div className="frame">
        <Sidebar snapshot={snapshot} />
        <div className="main">
          <TopBar snapshot={snapshot} onSearch={() => setPalette(true)} />
          <main className="canvas">
            <div className={`content content-${page}`} key={page}>
              {snapshot.notice && (
                <p className="notice notice-warn banner" role="alert">
                  <Icon name="alert" size={16} />
                  <span>{snapshot.notice}</span>
                  <button type="button" className="btn btn-sm" onClick={() => void api.dismissNotice()}>{strings[lang].common.ok}</button>
                </p>
              )}
              {pages[page]}
            </div>
          </main>
        </div>
        <CommandPalette snapshot={snapshot} open={palette} onClose={() => setPalette(false)} />
      </div>
    );
  }

  return (
    <Ctx.Provider value={ctx}>
      <div className="app">
        {body}
        <ToastHost />
        <DialogHost />
      </div>
    </Ctx.Provider>
  );
}
