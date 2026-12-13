import { useState, type FormEvent } from "react";
import Icon from "../components/Icon";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { acceptSnapshot } from "../lib/store";
import type { Snapshot } from "../lib/types";

export default function SignIn({ snapshot }: { snapshot: Snapshot }) {
  const { t } = useApp();
  const [mode, setMode] = useState<"signIn" | "register">("signIn");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState<"form" | "discord" | "offline" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [bring, setBring] = useState(true);
  // What was used without an account comes along, unless the box is unticked.
  const keep = !!snapshot.offlineData && bring;

  async function run(kind: "form" | "discord" | "offline", action: () => Promise<Snapshot>) {
    setBusy(kind);
    setError(null);
    try {
      acceptSnapshot(await action());
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    void run("form", () => (mode === "signIn" ? api.login(username, password, keep) : api.register(username, password, keep)));
  }

  return (
    <div className="signin">
      <form className="signin-card" onSubmit={submit}>
        <img src="/logo.png" alt="" width={44} height={44} />
        <h1>{mode === "signIn" ? t.signIn.title : t.signIn.registerTitle}</h1>
        <p className="muted">{t.signIn.subtitle}</p>
        {snapshot.notice && <p className="notice notice-warn" role="alert"><Icon name="alert" size={16} />{snapshot.notice}</p>}
        {error && <p className="notice notice-warn" role="alert"><Icon name="alert" size={16} />{error}</p>}
        {snapshot.offlineData && (
          <label className="check signin-bring">
            <input type="checkbox" checked={bring} onChange={(e) => setBring(e.target.checked)} />
            <span>{t.signIn.bringOffline(snapshot.offlineData.servers, snapshot.offlineData.sessions)}</span>
          </label>
        )}

        <button type="button" className="btn btn-discord" disabled={!!busy} onClick={() => void run("discord", () => api.loginDiscord(keep))}>
          <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M19.6 5.3A17 17 0 0 0 15.4 4l-.5 1a15.7 15.7 0 0 0-5.8 0l-.5-1a17 17 0 0 0-4.2 1.3C1.7 9.3 1 13.2 1.3 17a17 17 0 0 0 5.2 2.6l1.1-1.8a11 11 0 0 1-1.7-.8l.4-.3a12.2 12.2 0 0 0 11.4 0l.4.3-1.7.8 1.1 1.8A17 17 0 0 0 22.7 17c.4-4.4-.7-8.2-3.1-11.7ZM8.7 14.7c-1 0-1.9-1-1.9-2.2s.8-2.2 1.9-2.2 1.9 1 1.9 2.2-.8 2.2-1.9 2.2Zm6.6 0c-1 0-1.9-1-1.9-2.2s.8-2.2 1.9-2.2 1.9 1 1.9 2.2-.8 2.2-1.9 2.2Z" /></svg>
          {busy === "discord" ? t.signIn.waitingDiscord : t.signIn.discord}
        </button>
        <p className="or"><span>{t.signIn.or}</span></p>

        <label className="field">
          <span>{t.signIn.username}</span>
          <input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" required minLength={3} maxLength={24} autoFocus />
        </label>
        <label className="field">
          <span>{t.signIn.password}</span>
          <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete={mode === "signIn" ? "current-password" : "new-password"} required minLength={mode === "register" ? 8 : 1} />
          {mode === "register" && <small className="faint">{t.signIn.passwordHint}</small>}
        </label>
        <button type="submit" className="btn btn-primary btn-block" disabled={!!busy}>
          {busy === "form" ? t.common.loading : mode === "signIn" ? t.signIn.signIn : t.signIn.register}
        </button>
        <button type="button" className="link" onClick={() => setMode(mode === "signIn" ? "register" : "signIn")}>
          {mode === "signIn" ? t.signIn.toRegister : t.signIn.toSignIn}
        </button>
        <div className="signin-offline">
          <button type="button" className="btn btn-block" disabled={!!busy} onClick={() => void run("offline", api.useOffline)}>
            {snapshot.offlineData ? t.signIn.continueOffline : t.signIn.useOffline}
          </button>
          <small className="faint">{t.signIn.offlineHint}</small>
        </div>
      </form>
    </div>
  );
}
