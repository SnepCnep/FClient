# FClient Pack: design

## What we're making

One complete graphics pack that is fully our own: **FClient Pack**. It's one finished look, not three small variants.
Later, a lighter **Performance** version can be built from the same parts.

**The look in one line:** cinematic but clean. Warm golden hours, crisp days without grey haze, and deep blue nights
where city lights glow.

Two rules for every choice:

- **It must stay playable for roleplay.** You can see faces at night, and signs and roads stay readable.
- **It must cost about the same FPS as the normal game** without ReShade (at most about 3% less, measured at the same spot).

## The look, moment by moment

| Moment | What it should look like |
| --- | --- |
| Sunrise (5–7) | Low, warm orange-pink sun, long soft shadows, a little haze only near the horizon |
| Day (10–16) | Neutral to slightly warm, rich shadows, deep blue sky overhead, no grey haze over the city |
| Sunset (19–20) | The strongest moment: golden light, a sky going from orange to purple |
| Night (21–4) | Deep blue, never pitch black. Faces stay readable. Street lights, neon and headlights are bright, with a soft glow |
| Rain | Darker and cooler, wet roads that reflect lights, less fog than the normal game |
| Interiors | Like the normal game or slightly warmer, never darker |

## The parts

| # | Part | What changes | How we make it | Needs artwork? |
| --- | --- | --- | --- | --- |
| 1 | Light and colour | sun, sky colour, shadows, exposure for each hour and weather (timecycle), light strength (visualsettings) | recipes + `build.ts` | no |
| 2 | Night lights | headlights, street lights, neon, glow (bloom), lens flare strength | recipes | no |
| 3 | Weather | rain, fog, clouds, wet roads, per weather type | recipes | no |
| 4 | Sky and clouds | cloud and sky textures, stars, moon | `.rpf` with our own textures | yes |
| 5 | Effects | blood, tyre smoke, rain drops, explosions | `.rpf` made in CodeWalker or OpenIV | yes |
| 6 | Textures | roads, water, trees | `.rpf` | yes, and large files |
| 7 | ReShade | an extra sharpen and colour preset | `plugins/` | optional, off by default |

## The order we build it in

1. **Phase 1, the look (parts 1–3).** This is what we make first. It changes only data files, so the download stays
   small, and it makes the biggest visible difference.
2. **Phase 2, sky and lights polish (part 4, plus our own glow and lens flare textures).**
3. **Phase 3, effects (part 5).**
4. **Phase 4, textures (part 6).** Only if phases 1–3 land well, because these downloads are big.

Each phase ends with a version you can actually play: 1.0 after phase 1, 1.1 after phase 2, and so on.

## What's needed to start

- **The original files, exported once (README step 1).** Until these are in `base/`, the builder has nothing to
  change. This is the only thing blocking phase 1.
- **A test server** of our own, tried with `sv_pureLevel 0` and `sv_pureLevel 1`, to see what works where.
  On level 2, and on FiveM for GTAV Enhanced, no graphics mods load at all.
- **Fixed test spots, so before and after can be compared:**

  | Spot | What it checks |
  | --- | --- |
  | Legion Square | city lights, neon, faces at night |
  | Mirror Park lake | sunset, water, sky |
  | Del Perro Pier | sunrise and sunset over the sea |
  | Highway near Tataviam | headlights and tail lights at night |
  | Sandy Shores | desert haze in the middle of the day |
  | Paleto Forest | trees, shadows, rain |

  Times to check: 06:00, 13:00, 19:30 and 23:00. Weathers: `EXTRASUNNY`, `CLEAR`, `RAIN` and `FOGGY`. Keep the
  screenshots in `shots/<version>/` (this folder isn't shared, see `.gitignore`).

## Rules

- **Only our own values and our own artwork.** Never copy files or values from other packs, paid or free.
- **Never share `base/` or `dist/` publicly.** They contain Rockstar's files.
- **Everything can be taken off.** FClient's **Take off** puts the original files back.
- **Players are always told when a pack includes ReShade** (it's code that FiveM loads).
