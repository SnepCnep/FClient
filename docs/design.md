# FClient v2 design language

One look for the desktop app and the website, so they read as the same product.

## Principles

1. **Calm until something is live.** The interface is quiet graphite. Only live things get colour and glow: you
   playing, a friend playing, a server's player count. A glance tells you what is happening now.
2. **Servers bring their own colour.** A server's logo and banner come from its Cfx.re listing, and they carry the
   colour on cards, the hero and the detail panel. Without a banner, the logo is blurred into a backdrop. Without a
   logo, the backdrop is a gradient made from the server's name. The chrome around them stays neutral.
3. **Numbers are the content.** Playtime, players and pings are set in the mono face with tabular figures, never
   decorated.
4. **Hairlines, not boxes.** Group things with spacing and 1 px rules (ruled lists). Raise a surface only for
   things you act on: a card you can click, a menu, a dialog.
5. **One accent.** Iris marks the primary action and the current place. Status colours mean status, nothing else.
6. **Fast and light.** The only blur is the server backdrop: one image, drawn once. Nothing autoplays and the
   layout never shifts. `prefers-reduced-motion` turns every animation off.

## Layout

- **Frame.** A 232 px sidebar on the window background (`--bg`). The content sits on a rounded canvas
  (`--canvas`, 14 px radius, hairline border) that is inset from the window edge.
- **Sidebar.** The logo, then two nav groups (**Play**: Home, Browse servers, My servers, Friends, Playtime;
  **Your game**: Graphics packs, Game settings, Tools), Settings at the bottom, and the account card last. The
  account card opens a menu upward.
- **Top bar.** Search (opens the command palette, Ctrl K), the FiveM pill, then the window buttons. The window is
  frameless.
- **Command palette.** Friends who are playing, your servers (Enter joins), pages, and "search the server list".

## Colour tokens

| Token | Dark (default) | Light | Use |
| --- | --- | --- | --- |
| `--bg` | `#0A0B0E` | `#E7E9EE` | window, sidebar |
| `--canvas` | `#111318` | `#F6F7F9` | the content area |
| `--surface` | `#171A20` | `#FFFFFF` | panels, cards |
| `--raised` | `#1E2129` | `#FFFFFF` | menus, inputs |
| `--hover` | `#252933` | `#EEF0F4` | hovered rows |
| `--line` | `rgba(255,255,255,.065)` | `rgba(16,20,30,.08)` | hairlines |
| `--line-strong` | `rgba(255,255,255,.12)` | `rgba(16,20,30,.15)` | input borders, dividers that must show |
| `--text` | `#ECEEF2` | `#14161B` | body |
| `--muted` | `#9AA1AD` | `#5B6270` | secondary text |
| `--faint` | `#646B78` | `#8C929E` | captions, disabled |
| `--accent` | `#7C6CFF` | `#5B4BEA` | primary buttons, focus, current nav |
| `--accent-hover` | `#978BFF` | `#4C3CD6` | |
| `--accent-soft` | `rgba(124,108,255,.15)` | `rgba(91,75,234,.10)` | selected backgrounds |
| `--playing` | `#FF8A3D` | `#E5671A` | in game (ember) |
| `--online` | `#3DDC97` | `#13A86B` | online |
| `--idle` | `#E8B931` | `#B88A00` | idle (away), warnings |
| `--offline` | `#5A606B` | `#A3A8B2` | offline |
| `--danger` | `#FF5C6C` | `#D92D3F` | destructive |

Text on `--accent` is white. `--text` and `--muted` pass WCAG AA on `--canvas`, `--surface` and `--raised` in
both themes. `--faint` is for non-essential text only. Text on server art is white over a dark shade, in both themes.

## Type

- **Geist** for everything readable, **Geist Mono** for numbers, durations, join codes and friend keys. Both are OFL
  and self-hosted (never loaded from a CDN in the app).
- Scale (px): 12 · 13 · 14 (body in the app) · 16 (body on the site) · 20 · 30 (hero title) · 40 · 56 (site hero).
- Headlines: weight 600–650, letter-spacing −0.02em. Section titles: 15.5 px, weight 600.
- `font-variant-numeric: tabular-nums` wherever numbers line up.

## Shape and space

- Spacing on a 4 px grid: 4 · 8 · 12 · 16 · 24 · 32 · 48 · 64 · 96.
- Radius: 8 (inputs, small buttons) · 10–12 (cards, panels, menus) · 14 (canvas) · 16–18 (dialogs, palette, hero) · 999
  (pills, avatars). Server logos: 22% of their size; in the pill they're round.
- Shadow only on things that float (menus, dialogs, the palette, toasts).

## Signature elements

- **FiveM pill**: FiveM's state in one line, in the top bar. Closed: a grey dot and **Start FiveM** (plus an edition
  menu when both are installed). Open: a green dot. Playing: the server's logo, its name, an ember dot and a running
  timer in mono.
- **Server art**: the server's banner (or its blurred logo) under a dark shade, with the logo overlapping the bottom
  edge. It's used in the home hero ("Now playing" or "Jump back in"), on server cards and in the detail panel.
- **Presence ring**: avatars carry a 2 px ring in their status colour. Offline has no ring and a dimmed avatar.
- **Status dot**: an 8 px dot plus a text label (never colour alone). States: playing, online, idle, offline,
  server up, server down.
- **Stat tile**: a mono number over a small label. The week tile adds 7 mini bars and the change against last week.
- **Ruled list**: rows separated by `--line`, at least 56 px tall, with the main control on the right.

## Motion

150 ms ease-out for hovers and presses, 200 ms for panels (the detail panel slides in from the right) and 140 ms for
the palette. The ember pulse is 2.4 s and changes opacity only. Nothing moves on its own except things that are live.
