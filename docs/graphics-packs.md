# Graphics packs

A graphics pack is a set of visual mods for FiveM that FClient can put on, switch, and take off again in one click. FClient only copies files into `FiveM.app`. It does that only while FiveM is closed, and it backs up every file it replaces.

## What a pack looks like

A pack is a folder or a `.zip` with the same layout as `FiveM.app`, plus a small manifest:

```
My Pack/
├── fclient-pack.json          manifest (name, author, ...)
├── preview.jpg                optional, shown in the app (jpg, png or webp)
├── citizen/                   loose game data that replaces FiveM's own copy
│   └── common/data/
│       ├── visualsettings.dat         light, sun, bloom, night brightness
│       └── timecycle/w_*.xml          sky and colour per hour and weather
├── plugins/                   ReShade (dxgi.dll, ReShade.ini, presets, shaders)
└── mods/                      .rpf archives (texture packs, NaturalVision-style mods)
```

A pack needs at least one of `citizen`, `plugins` or `mods`. Everything else in the pack is ignored. A `.zip` may wrap everything in one extra folder: FClient looks a few levels down.

### `fclient-pack.json`

```json
{
  "format": 1,
  "name": "Golden Hour",
  "version": "1.0",
  "author": "SnepCnep",
  "description": "Warm evenings, deeper nights, lighter on the GPU than ReShade.",
  "preview": "preview.jpg"
}
```

Only `name` is required. Without a manifest, FClient uses the folder or file name.

## What FClient checks when you import a pack

Nothing lands in the library until the whole pack has been checked:

- **Paths.** Every path must stay inside `citizen`, `plugins` or `mods`. Paths with `..`, a drive letter or a root are refused.
- **Programs.** `.exe`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.scr`, `.msi` and `.com` files are refused: no graphics pack needs them.
- **Code FiveM loads.** `.dll` and `.asi` files are allowed, because ReShade is a `dxgi.dll`. The app marks such packs with "Runs code: only use it if you trust the maker".
- **Size.** At most 40 GB and 50,000 files.

## Putting a pack on and taking it off

1. FiveM must be closed. While it runs, the packs page is locked.
2. If another pack is on, FClient takes it off first.
3. Every file the pack will overwrite is copied to `%APPDATA%\FClient\pack-backups\`, and the plan is saved to `applied-pack.json`. If the PC crashes halfway, the change can still be undone.
4. The pack's files are copied in. Files of 4 MB or more are hard-linked when the library and FiveM are on the same drive, so a 6 GB texture pack doesn't take 12 GB.

Taking a pack off removes exactly the files it wrote, puts the backups back and removes folders it created that are now empty.

### "Load mods" switch

The switch renames `mods` and `plugins` to `mods.off` and `plugins.off`, like FClient v1 did. Nothing is deleted. Files in `citizen` aren't affected, so to stop a `citizen` pack, take the pack off.

### Your current mods as a pack

"Save my mods as a pack" copies what is in `mods` and `plugins` right now into a new pack, for example mods you installed by hand. You can then switch it on and off like any other pack, or export it. `citizen` isn't copied, because it also holds FiveM's own files.

### A pack per server

On the Servers page you can choose a pack for each server. When you join that server from FClient, the pack is put on first. If the server wouldn't load the pack anyway, FClient skips it (see below).

## Which servers load which packs

| Where you play | What loads |
| --- | --- |
| FiveM Legacy, pure mode off (`sv_pureLevel 0`) | everything |
| FiveM Legacy, pure mode 1 | graphics and audio mods only |
| FiveM Legacy, pure mode 2 | no mods |
| FiveM Enhanced | no mods: graphics mods can't load while Enhanced is in early access |

FClient reads each server's pure mode from Cfx.re and shows it on the Servers page. It never tries to get around it.

## Making a pack to share

- **Start from your own game's files.** Export `visualsettings.dat` and the `timecycle` files from your own GTA V install (for example with CodeWalker or OpenIV), change them, and put them under `citizen/common/data/`. Never mod the GTA V folder itself: FiveM then asks you to verify your game files.
- **Test it** on a server with pure mode off, then on one with pure mode 1.
- **Export it** from the app (⋯ → Export). This gives a `.zip` anyone can import.
- **Only share what you may share.** Third-party shaders and textures have their own licences. Respect them, and credit their makers in `description`.
