# FClient graphics packs

Three graphics packs for FiveM, built from your own GTA V files:

| Pack | For whom | In short |
| --- | --- | --- |
| **FClient Clear** | busy servers, older PCs | clean and sharp, fewer effects (bloom, lens flare, blur, haze), slightly brighter nights |
| **FClient Golden** | the cinematic look | warm sunrises and sunsets, deep blue nights, glowing city lights |
| **FClient Vivid** | streamers | punchy colour and contrast, brighter nights, no haze |

The recipes change two kinds of game data:

- `visualsettings.dat`: light strength, sun, bloom, lens flare, headlights and night brightness
- the timecycle files: sky and colour for each hour and weather

Without ReShade, the packs cost about as much FPS as the vanilla game. You can add your own mods too (see "Your own mods" below). FClient puts everything in `FiveM.app` (`citizen`, `mods`, `plugins`), never in the GTA V folder.

## 1. Export the original files (once)

You do this with OpenIV. Exporting only reads files, so your game isn't changed.

1. Open OpenIV, choose **GTA V → Windows**, and select your GTA V folder. You don't need "Edit mode".
2. Go to `update` › `update.rpf` › `common` › `data`.
3. Right-click `visualsettings.dat`, choose **Extract**, and pick the `base` folder next to this README (make it if it isn't there).
4. Open the `timecycle` folder there, select everything (Ctrl+A), choose **Extract**, and pick `base\timecycle`.

You should end up with:

```
graphics-pack/
└── base/
    ├── visualsettings.dat
    └── timecycle/
        ├── w_extrasunny.xml
        ├── w_clear.xml
        └── … (the other w_*.xml and timecycle_mods_*.xml files)
```

## 2. Build

```sh
bun build.ts            # all packs
bun build.ts golden     # one pack
```

This creates, for each pack, a folder in `dist/` and a `.zip`, for example `dist/FClient Golden 1.0.zip`.

The build stops if the files don't look the way it expects (an unknown setting, or a different number of times of day). That way a typo never turns into a broken pack.

## 3. Try it

1. Close FiveM.
2. In FClient, go to **Graphics packs → Import .zip** and choose the pack from `dist/`.
3. Click **Put on**, start FiveM, and look around at noon, at sunset and at night, in clear weather and in rain.
4. Want something stronger or softer? Change the numbers in `recipes/<pack>.json`, build again, and import again. **Take off** always puts the original files back.

For the best result, set Shader Quality to at least High and Post FX to at least High in GTA's graphics settings.

## Your own mods: .rpf files, ReShade, loose files

A pack can also carry mods you made yourself: blood effects, sky and clouds, particles, textures, or a ReShade preset. Put them in `extras/` (git leaves this folder out), laid out like `FiveM.app`:

```
extras/
├── shared/                    goes into every pack
│   └── mods/
│       └── my-bloodfx.rpf
└── golden/                    only into FClient Golden (the folder name is the recipe name)
    ├── mods/
    │   └── golden-sky.rpf
    └── plugins/               ReShade: dxgi.dll, ReShade.ini, the preset and its shaders
```

- **`mods/`** takes `.rpf` archives that replace game files. You make them in OpenIV (New → Archive, and save it unencrypted/"OPEN") or in CodeWalker's RPF Explorer.
- **`plugins/`** is for ReShade. It's code that FiveM loads, so FClient shows players a warning on packs that include it.
- **`citizen/`** takes loose game files. Use it only for things a recipe doesn't already make.

When you build, the builder:

- **refuses** files that don't belong in a graphics pack (`.exe`, `.bat`, scripts, other folders), and files that would overwrite something the recipe makes;
- **lists** how many game files each `.rpf` replaces;
- **warns about clashes**: if two `.rpf` files replace the same game file, only one of them wins in-game, so you see `CLASH: … is in a.rpf and b.rpf`. Remove the file from one of the two.

It can only look inside unencrypted `.rpf` files. Encrypted ones are copied as they are, with a note.

A recipe with no rules but with files in `extras/` still builds. That way you can also make a pack of only your own mods.

**Only put in what you made yourself or are allowed to share.** Blood packs, sky mods and ReShade presets from other people have their own licences, and most of them forbid sharing them in your own pack.

## How a recipe works

A recipe is a JSON file in `recipes/`. Each rule names one setting and says what to do with it:

```json
{ "key": "some.visualsettings.key", "scale": 1.3 }
{ "match": "^lensflare\\.", "scale": 0.3 }
{ "var": "postfx_exposure", "add": 0.15, "when": ["night"], "weathers": ["CLEAR", "EXTRASUNNY"] }
```

| Field | What it does |
| --- | --- |
| `key` / `match` | a `visualsettings.dat` setting, by exact name or by regex |
| `var` / `match` | a timecycle variable, by exact name or by regex |
| `set`, `scale`, `add`, `min`, `max` | the new value: set it, multiply it, add to it, then keep it between `min` and `max` |
| `when` | timecycle only: hours or hour groups from `config.json` (`night`, `dawn`, `day`, `dusk`) |
| `weathers`, `regions` | timecycle only: which weathers (`EXTRASUNNY`, `RAIN`…) and regions (`GLOBAL`, `URBAN`) |
| `optional` | don't stop the build when the rule matches nothing |

Anything a rule doesn't name stays exactly as it is in your own files.

## Sharing

- **Don't put `base/` or `dist/` in a public repository.** They are Rockstar's files. `.gitignore` already leaves them out.
- What's yours to share are the recipes and this build script. Anyone can build the same packs from their own game.
- Handing out the built packs is how every FiveM graphics pack is shared, but they still contain modified Rockstar files. Whether you do that is your call.
- These are your own packs, with your own values. Don't copy files or values from other paid or free packs: most of them forbid that in their terms.
