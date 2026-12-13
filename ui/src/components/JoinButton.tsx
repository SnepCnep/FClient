import { useState } from "react";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import Icon from "./Icon";
import { toastError } from "./Toast";

/** Join (closing FiveM first when it runs: that can take a few seconds, so the button says so). */
export default function JoinButton({ serverId, playing, small, large }: { serverId: string; playing?: boolean; small?: boolean; large?: boolean }) {
  const { t } = useApp();
  const [busy, setBusy] = useState(false);
  if (playing) {
    return (
      <span className="playing-here">
        <span className="ember" aria-hidden />
        {t.friends.groups.playing}
      </span>
    );
  }
  return (
    <button
      type="button"
      className={`btn btn-primary${small ? " btn-sm" : ""}${large ? " btn-lg" : ""}`}
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        try {
          await api.join(serverId);
        } catch (err) {
          toastError(err);
        } finally {
          setBusy(false);
        }
      }}
    >
      <Icon name="play" size={large ? 16 : 14} />
      {busy ? t.common.joining : t.common.join}
    </button>
  );
}
