<p align="center"><img src="assets/logo.png" width="88" alt=""></p>

<h1 align="center">FClient</h1>

<p align="center">A small companion app for FiveM: your playtime, your friends, your servers and your graphics packs in one place.<br>Windows · FiveM Legacy and FiveM Enhanced · GPL-3.0-or-later</p>

> **FClient 2 is here.** It replaces FClient 0.9 with a faster rewrite that is open source and works with FiveM Enhanced. Get the installer from [Releases](https://github.com/SnepCnep/FClient/releases).

---

## What it does

- **Playtime.** Counts how long you play and on which server, on every PC you sign in on. It works offline and syncs later.
- **Friends.** Shows who's online and which server they're on. You can join a friend in one click.
- **Servers.** Saves your servers with live player counts from Cfx.re. Servers you join from FiveM's own list are added automatically. Each server remembers whether it runs on FiveM Legacy or Enhanced.
- **Graphics packs.** Turns visual mods on, switches between them or takes them off in one click. FClient backs up every file a pack replaces and puts it back when you take the pack off. See [docs/graphics-packs.md](docs/graphics-packs.md).
- **Mods.** Lists every mod in FiveM one by one, so you can turn any of them off without deleting it. NaturalVision Evolved switches on and off as a whole, from your own download (FClient never downloads paid mods). ReShade installs from its own setup file, and FClient points `ReShade.ini` at all your shaders and your preset.
- **In-game overlay.** Press Ctrl+Shift+F over the game to see your server, this session and friends who are online, and join a friend from there. A small friends widget and notifications can show over the game too. These are ordinary always-on-top windows, so they show over FiveM in borderless or windowed mode; nothing is added to FiveM.
- **Account optional.** Servers, playtime, graphics packs and mods also work without an account, and then everything stays on your PC. Friends and syncing between PCs need an account. If you sign in later, FClient can bring along what you did without one (playtime from the last 90 days).
- **Quiet by design.** It runs in the tray and only talks to the server when something changed, so it stays cheap to host. See [docs/sync-protocol.md](docs/sync-protocol.md).
- **Update notice.** Every 6 hours it checks this repository's release list on GitHub and shows when a newer version is out. It never downloads or installs anything by itself. Betas are offered newer betas and full versions; full versions are offered only full versions.

## What it never does

FClient is not a cheat, a trainer or an anti-cheat bypass, and it is built so that it can't become one:

- It never injects into, hooks or reads the memory of FiveM or GTA V.
- To see what's running, it only asks Windows which processes exist, when they started and where their `.exe` is. For the overlay it also asks which window is in front.
- The overlay's shortcut is a Windows hotkey (`RegisterHotKey`), not a keyboard hook.
- To see which server you joined, it reads FiveM's own server-history file.
- It only changes files while FiveM is closed. Graphics packs are plain file copies into `FiveM.app`, and every change can be undone.
- It has no tools to dodge bans and never touches server-side rules. Pure mode decides what loads, and FClient tells you which packs won't work on a server.

## Install

Download the installer from [Releases](https://github.com/SnepCnep/FClient/releases). Each release lists the installer's SHA-256. It installs per user, so you don't need admin rights.

## Build it yourself

You need:

- Windows 10 or 11 (WebView2 comes with them)
- [Rust](https://rustup.rs) 1.85 or newer
- [Bun](https://bun.sh)
- The Tauri CLI: `cargo install tauri-cli --version "^2"`

```sh
cd ui && bun install && cd ..
cargo tauri dev      # run the app with hot reload
cargo tauri build    # build the NSIS installer in target/release/bundle/nsis
```

### Working on the interface only

```sh
cd ui
bun run dev          # http://localhost:5173
```

Opened in a normal browser, the interface uses built-in sample data, so you don't need FiveM, an account or the Rust side. Add `?scene=idle`, `?scene=playing`, `?scene=enhanced`, `?scene=signedout`, `?scene=offline` or `?scene=update` to the URL to see each situation, and `#overlay=panel`, `#overlay=widget` or `#overlay=toast` to see the in-game overlay's windows.

### Settings for development

| Variable | What it does |
| --- | --- |
| `FCLIENT_DATA_DIR` | Keeps FClient's data in this folder instead of `%APPDATA%\FClient`. Use it for testing, so you never touch your real data. |
| `FCLIENT_API_URL` | Points the app at another backend, such as `http://localhost:3000`. Debug builds read it when they start. Release builds take it at build time, which is how you build for your own server. Profile pictures only load from the official site in release builds: for a local backend, build with `cargo tauri build --config tauri.localhost.conf.json` (from `src-tauri`), and for your own server add its address to `img-src` in `tauri.conf.json`. |

### Checks

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cd ui && bun run typecheck
```

## How the code is laid out

| Folder | What's in it |
| --- | --- |
| `crates/core` | Everything that doesn't need a window: finding FiveM, playtime, sync with the backend, saved servers, graphics packs. Tested on its own. |
| `src-tauri` | The desktop app: window, tray, commands for the interface, the background loop that watches FiveM. |
| `ui` | The interface (React and TypeScript, built with Vite). `src/lib/backend.ts` lists every command the app offers. |
| `docs` | The sync protocol, the graphics pack format and the design language. |
| `graphics-pack` | The builder for FClient's own graphics packs: recipes that change your own exported game files (see its README). Rockstar's files are never in this repository. |

The backend (API and website) is not in this repository. The client talks to it only through the protocol in [docs/sync-protocol.md](docs/sync-protocol.md). The backend checks everything a client sends, so a modified client can't do more than the real one.

## Contributing

Pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first: it has a few hard rules about what FClient will never do.

## License

FClient is free software under the [GNU General Public License v3.0 or later](LICENSE).

FClient is not affiliated with Cfx.re, Rockstar Games or Take-Two Interactive. FiveM is a trademark of its owners.
