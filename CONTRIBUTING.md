# Contributing to FClient

Thanks for helping. This page covers the rules that are never up for discussion, how to set up, and what makes a pull request easy to merge.

## Hard rules

FClient must stay something that server owners, Cfx.re and players can trust. A pull request that breaks one of these rules is closed, however useful it is:

1. **No memory access.** Nothing may inject into, hook, or read or write the memory of FiveM, GTA V or any of their processes. Asking Windows which processes run, when they started and where their `.exe` is, is the limit.
2. **No ban or anti-cheat evasion.** Nothing may hide FClient, spoof hardware IDs, clear traces for a banned player, or get around pure mode or server rules.
3. **Files only while FiveM is closed.** Graphics packs copy files into `FiveM.app` and nowhere else, never into the GTA V folder, and every change can be undone.
4. **The backend decides.** Permissions, limits and checks live in the API. The client may hide a button, but it never enforces a rule on its own.
5. **Tests never touch real data.** Set `FCLIENT_DATA_DIR` to a temporary folder. Tests that need a `FiveM.app` build a fake one in a temporary folder.

## Setup

See [Build it yourself](README.md#build-it-yourself). For interface work you only need Bun: `cd ui && bun run dev`, then open it in a browser with sample data.

## Before you open a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets   # no warnings
cargo test --workspace
cd ui && bun run typecheck && bun run build
```

- **Keep it small.** One change per pull request, and say why it's needed, not only what it does.
- **Add a test** for new behaviour in `crates/core`. Most of the logic lives there so it can be tested without a window.
- **Add every text in English and Dutch** (`ui/src/lib/i18n.ts`). Write short, plain sentences that say what happened and what to do next. Don't blame the user.
- **Follow the design language** in [docs/design.md](docs/design.md): its colour tokens, one accent colour, numbers in the mono font, and no new colours for one screen.
- **Ask before you add network traffic.** Every request costs hosting money. Read [docs/sync-protocol.md](docs/sync-protocol.md) first, and open an issue to discuss it.
- **Ask before you add a dependency,** with a short reason. Smaller is better: the app sits in the tray all day.

## Security

Please don't open a public issue for a security problem. Use GitHub's private vulnerability reporting on this repository instead.

## License

By contributing, you agree that your work is licensed under the GPL-3.0-or-later, like the rest of FClient.
