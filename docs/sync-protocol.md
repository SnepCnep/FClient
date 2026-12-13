# FClient sync protocol (v2)

How the FClient desktop app talks to the FClient backend. This file is the contract: the client in this repo and
the (private) backend both follow it. Anyone may build their own client against it; the backend validates
everything and never trusts the client.

## Why v2 exists

v1 kept the server busy on purpose: a presence heartbeat every 60 s (window open or game running), plus the running
play session re-uploaded every 30 s. A single player cost **~180 requests per hour**, and each heartbeat ran
`4 × friends + 1` database queries to build the friend list. On a free Vercel plan (about 1M function invocations
and 1M edge requests per month, roughly **23 requests per minute** for *all* users together) eight people playing at
the same time used the whole budget.

v2 has one rule: **the client only talks to the server when something changed, or when a lease is about to run
out.** Everything else happens on the PC: playtime is measured and saved locally, server status comes straight
from Cfx.re, updates come from GitHub Releases.

| | v1 | v2 |
| --- | --- | --- |
| Playing, window closed | 180 req/h | ~4 req/h + one per server switch |
| In the tray, not playing | 12 req/h | ~4 req/h |
| Window open | 60 req/h | 30 req/h (only while it is open) |
| Friend list | 4N+1 queries per request | 1 query, sent only when it changed |
| Sign-in | downloads every play session ever | totals per server + the last 14 days |
| Update check / announcement | own requests (hourly) | GitHub / carried by sync (0 requests) |

Example: 300 daily players (8 h in the tray, 3 h playing, 15 min with the window open) cost ~5.5M requests a month
on v1 and ~0.45M on v2.

## The one endpoint

```
POST /api/v2/sync
Authorization: Bearer <token>
Content-Type: application/json
```

Signing in, friend requests, avatars and account settings keep their own (rare) REST routes. Everything that used
to run on a timer is this one request.

### Request

```jsonc
{
  "protocol": 2,
  "client": { "version": "2.0.0", "platform": "windows" },
  // Why the client is syncing (for the backend's metrics; never trusted for anything).
  "reason": "start" | "game" | "change" | "open" | "poll" | "keepalive" | "quit",

  // What the client already has. The server leaves out sections that did not change.
  "have": {
    "rev": 41,              // data revision from the last response (null/missing = send everything)
    "friends": "9f2c…",     // hash of the friend list from the last response
    "announcement": "a-17"  // id of the announcement the client has (null = none)
  },

  // Optional. Missing = unchanged (the lease is still renewed).
  "presence": {
    "state": "online" | "idle" | "playing" | "offline",
    // Only while playing, and only when the user shares which server they play on.
    "server": { "name": "Example RP", "address": "cfx.re/join/abc123" }
  },

  // Optional, at most 200. Finished sessions from the outbox, and the running one with "open": true.
  "sessions": [
    { "id": "uuid", "serverId": "uuid" | null, "startedAt": "ISO-8601", "endedAt": "ISO-8601", "open": false }
  ],

  // Optional, at most 100. Changed saved servers (whole documents; "removed": true hides one).
  "servers": [
    { "id": "uuid", "name": "…", "address": "…", "isPinned": false, "autoAdded": true,
      "removed": false, "addedAt": "ISO-8601", "endpoints": "host:30120,…" }
  ],

  // Optional. The whole synced settings object, only when it changed.
  "settings": { "theme": "dark", "shareActivity": true, "appearOffline": false, "…": "…" },

  // Optional, default true. false = don't build the friend list (e.g. no friend notifications from the tray).
  "friends": true
}
```

### Response (200)

```jsonc
{
  "rev": 42,
  "serverTime": "ISO-8601",
  "me": { "id": "…", "username": "…", "friendKey": "ABCD-EFGH", "avatarVersion": "…", "role": "user" },

  // Everything the client sent that is now stored. Remove these from the outbox.
  "ack": { "sessions": ["uuid"], "servers": ["uuid"], "settings": true },
  // Items the server refused (invalid). Drop them; retrying won't help.
  "rejected": [{ "kind": "session", "id": "uuid", "error": "endedAt must be after startedAt." }],

  // Only when rev differs from have.rev (another PC, an admin, or this request changed something).
  "data": {
    "servers": [ /* every saved server, removed ones included */ ],
    "settings": { },
    "playtime": {
      "totals": [{ "serverId": "uuid" | null, "seconds": 7200, "sessions": 3, "lastPlayedAt": "ISO-8601" }],
      // Sessions of the last 14 days, so the client can bucket them into its own local days.
      "recent": [{ "id": "uuid", "serverId": "uuid" | null, "startedAt": "ISO-8601", "endedAt": "ISO-8601" }]
    }
  },

  // Only when its hash differs from have.friends (and "friends" was not false).
  "friends": {
    "hash": "9f2c…",
    "friends": [{ "userId": "…", "username": "…", "avatarVersion": null, "discord": null, "friendsSince": "…",
                  "presence": { "state": "playing", "serverName": "…", "serverAddress": "…", "since": "…", "lastSeen": "…" } }],
    "incoming": [{ "id": "…", "userId": "…", "username": "…", "avatarVersion": null, "createdAt": "…" }],
    "outgoing": [ ]
  },

  // Only when it differs from have.announcement: an object, or null when it was taken down.
  "announcement": { "id": "…", "text": "…", "link": "https://…" | null, "linkText": null, "tone": "info" | "release" | "warning" },

  // How often to come back. The backend can slow every client down without a release.
  "timing": { "activeSeconds": 120, "idleSeconds": 900, "leaseSeconds": 1200 }
}
```

### Errors

| Status | Client does |
| --- | --- |
| 400 | The request itself is malformed (a client bug). Log it, drop the payload's changes, don't retry the same body. |
| 401 | Session expired: sign out locally, keep the outbox for the next sign-in of the same account. |
| 403 | Banned (`error` holds the reason): sign out and show it. |
| 413 | Too big: split the outbox (fewer sessions per request). |
| 426 | Client too old (`minVersion` in the body): show the update prompt, stop syncing. |
| 429 / 503 | Wait `Retry-After` seconds (or back off), keep everything queued. |
| network error | Back off 5 s → 10 s → … → 10 min, keep everything queued. |

## When the client syncs

The client keeps a local **outbox** (sessions and servers waiting to be sent, settings changed flag). A sync sends the
outbox, the current presence and `have`. Triggers:

| Trigger | When | Notes |
| --- | --- | --- |
| `start` | signed in / app started | also sends sessions left over from a crash |
| `game` | game started, stopped, or switched servers | debounced 5 s; a stop carries the finished session |
| `change` | a server or setting changed locally | debounced 10 s, so a burst of edits is one request |
| `open` | the main window opened | skipped when the last sync was < 30 s ago |
| `poll` | every `activeSeconds` | **only while the window is visible** (fresh friend list) |
| `keepalive` | every `idleSeconds` | renews the presence lease; the running session rides along |
| `quit` | quit, sign-out, Windows shutting down or going to sleep | `presence.state = "offline"`, 3 s timeout, best effort |

Rules:
- Never more than one request in flight; triggers that arrive meanwhile merge into the next one.
- At least 5 s between two syncs, except `quit`.
- Every sync renews the presence lease, so a `game` or `change` sync resets the keepalive timer.
- The running session is never sent on its own: it rides along with syncs that happen anyway. Locally it is
  written to disk every 30 s, so a crash loses at most 30 s; the next `start` sends it.
- With `appearOffline` on, the client still syncs (sessions, servers), with `presence.state = "offline"`.

## Server rules

- **Presence** is a lease: `expires_at = now + leaseSeconds` on every sync (`now` for `"offline"`). Friends see
  `offline` once it runs out. `since` only resets when the state or server changes.
- **Sessions** are upserts by `(user, id)`, so sending one twice is harmless. Accepted: `endedAt ≥ startedAt`, at most
  24 h long, `endedAt` not more than 5 min in the future, `startedAt` within the last 90 days.
- **rev** goes up whenever the user's servers, sessions or settings change, from any client or an admin.
- **friends.hash** is a hash of the friend list exactly as it would be sent; equal hash = nothing is sent.
- Rate limit: 30 syncs per minute per user. Body limit: 256 KB.
- `timing` comes from the backend's environment (`SYNC_ACTIVE_SECONDS`, `SYNC_IDLE_SECONDS`, `PRESENCE_LEASE_SECONDS`).

## Things that never touch the backend

| What | Where it comes from |
| --- | --- |
| Server status, players, icons | Cfx.re (`frontend.cfx-services.net`) or the server's own `/dynamic.json` |
| Updates | GitHub Releases of this repo (signed `latest.json`) |
| Playtime while playing | measured locally from the process list and FiveM's history file |
| Avatars | `GET /api/users/:id/avatar?v=<avatarVersion>` once per version, then cached on disk |
