import { useState, type FormEvent, type ReactNode } from "react";
import { dialog } from "../components/Dialog";
import Icon from "../components/Icon";
import Menu from "../components/Menu";
import { signInFromOffline } from "../components/Shell";
import { toast, toastError } from "../components/Toast";
import { Avatar, avatarUrl, Empty, PageHead, Section } from "../components/ui";
import { api } from "../lib/backend";
import { useApp } from "../lib/context";
import { ago } from "../lib/format";
import { useTick } from "../lib/store";
import type { Friend, FriendRequest, Snapshot } from "../lib/types";

export default function Friends({ snapshot }: { snapshot: Snapshot }) {
  const { t } = useApp();
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const { friends, incoming, outgoing } = snapshot.friends;

  async function add(e: FormEvent) {
    e.preventDefault();
    if (!query.trim()) return;
    setBusy(true);
    try {
      const result = await api.friendRequest(query.trim());
      toast(result.status === "accepted" ? t.friends.nowFriends(result.username) : t.friends.requestSent(result.username));
      setQuery("");
    } catch (err) {
      toastError(err);
    } finally {
      setBusy(false);
    }
  }

  async function copyKey() {
    if (!snapshot.me) return;
    await navigator.clipboard.writeText(snapshot.me.friendKey).catch(toastError);
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  }

  const groups = (["playing", "online", "offline"] as const)
    .map((group) => ({
      group,
      list: friends
        .filter((f) => (group === "online" ? f.presence.state === "online" || f.presence.state === "idle" : f.presence.state === group))
        .sort((a, b) => a.username.localeCompare(b.username)),
    }))
    .filter((g) => g.list.length > 0);

  if (snapshot.offline) {
    return (
      <div className="page">
        <PageHead title={t.friends.title} intro={t.friends.intro} />
        <Empty icon="users" title={t.offline.friendsTitle} text={t.offline.friendsText}>
          <button type="button" className="btn btn-primary" onClick={signInFromOffline}><Icon name="user" size={16} />{t.offline.signIn}</button>
        </Empty>
      </div>
    );
  }

  return (
    <div className="page">
      <PageHead title={t.friends.title} intro={t.friends.intro} />
      <div className="friend-bar">
        <form className="add-friend" onSubmit={add}>
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t.friends.addPlaceholder} aria-label={t.friends.addPlaceholder} maxLength={40} />
          <button type="submit" className="btn btn-primary" disabled={busy}><Icon name="plus" size={16} />{t.friends.add}</button>
        </form>
        {snapshot.me && (
          <div className="your-key">
            <span className="label">{t.friends.yourKey}</span>
            <span className="num key">{snapshot.me.friendKey}</span>
            <button type="button" className="btn btn-sm" onClick={() => void copyKey()}>
              <Icon name={copied ? "check" : "copy"} size={14} />
              {copied ? t.common.copied : t.common.copy}
            </button>
          </div>
        )}
      </div>

      {incoming.length > 0 && (
        <Section title={`${t.friends.requests} · ${incoming.length}`}>
          <ul className="rows">
            {incoming.map((r) => (
              <RequestRow key={r.id} request={r} snapshot={snapshot}>
                <button type="button" className="btn btn-sm btn-primary" onClick={() => void api.acceptRequest(r.id).then(() => toast(t.friends.nowFriends(r.username)), toastError)}>{t.friends.accept}</button>
                <button type="button" className="btn btn-sm" onClick={() => void api.dismissRequest(r.id).catch(toastError)}>{t.friends.decline}</button>
              </RequestRow>
            ))}
          </ul>
        </Section>
      )}

      {friends.length === 0 ? (
        <Empty icon="users" title={t.friends.noneTitle} text={t.friends.noneText} />
      ) : (
        groups.map(({ group, list }) => (
          <Section key={group} title={`${t.friends.groups[group]} · ${list.length}`}>
            <ul className="rows">
              {list.map((f) => (
                <li key={f.userId} className={`row${f.presence.state === "offline" ? " is-dim" : ""}`}>
                  <div className="row-main">
                    <Avatar name={f.username} src={avatarUrl(snapshot.apiUrl, f.userId, f.avatarVersion)} presence={f.presence.state} />
                    <FriendLine friend={f} snapshot={snapshot} />
                    <Menu
                      label={t.common.more}
                      items={[
                        {
                          label: t.friends.removeFriend,
                          icon: "trash",
                          danger: true,
                          onSelect: async () => {
                            if (await dialog.confirm({ title: t.friends.removeConfirm(f.username), confirm: t.common.remove, danger: true })) {
                              await api.removeFriend(f.userId).catch(toastError);
                            }
                          },
                        },
                      ]}
                    />
                  </div>
                </li>
              ))}
            </ul>
          </Section>
        ))
      )}

      {outgoing.length > 0 && (
        <Section title={t.friends.sent}>
          <ul className="rows">
            {outgoing.map((r) => (
              <RequestRow key={r.id} request={r} snapshot={snapshot}>
                <button type="button" className="btn btn-sm" onClick={() => void api.dismissRequest(r.id).catch(toastError)}>{t.friends.cancelRequest}</button>
              </RequestRow>
            ))}
          </ul>
        </Section>
      )}
    </div>
  );
}

function RequestRow({ request, snapshot, children }: { request: FriendRequest; snapshot: Snapshot; children: ReactNode }) {
  const { lang } = useApp();
  return (
    <li className="row">
      <div className="row-main">
        <Avatar name={request.username} src={avatarUrl(snapshot.apiUrl, request.userId, request.avatarVersion)} />
        <span className="row-title">
          <strong>{request.username}</strong>
          <span className="row-sub faint">{ago(request.createdAt, lang)}</span>
        </span>
        <span className="row-actions">{children}</span>
      </div>
    </li>
  );
}

/** Name and what they're doing, plus "Join" when they play on a server FClient can see. */
export function FriendLine({ friend, snapshot }: { friend: Friend; snapshot: Snapshot }) {
  const { t, lang } = useApp();
  useTick(30_000);
  const p = friend.presence;
  const text =
    p.state === "playing" ? (p.serverName ? t.friends.playingOn(p.serverName) : t.friends.playingHidden)
    : p.state === "online" ? t.friends.online
    : p.state === "idle" ? t.friends.idle
    : p.lastSeen ? t.friends.lastSeen(ago(p.lastSeen, lang)) : "";
  const since = p.state === "playing" && p.since ? ago(p.since, lang) : null;
  const sameServer = snapshot.fivem.game && !!p.serverAddress && snapshot.servers.some((s) => s.id === snapshot.playing?.serverId && s.address === p.serverAddress);

  async function join() {
    if (!p.serverAddress) return;
    try {
      const id = await api.addServer(p.serverAddress, p.serverName ?? undefined);
      await api.join(id);
    } catch (err) {
      toastError(err);
    }
  }

  return (
    <>
      <span className="row-title">
        <strong>{friend.username}</strong>
        <span className={`row-sub presence-${p.state}`}>
          {text}
          {since && <span className="faint"> · {since}</span>}
        </span>
      </span>
      {p.state === "playing" && p.serverAddress && !sameServer && (
        <button type="button" className="btn btn-sm" onClick={() => void join()}>
          <Icon name="play" size={14} />
          {t.common.join}
        </button>
      )}
    </>
  );
}
