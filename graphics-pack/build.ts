// Builds FClient graphics packs from your own GTA V files and the recipes in ./recipes.
//
//   bun build.ts            every recipe
//   bun build.ts golden     one recipe (file name without .json)
//
// Input:  base/visualsettings.dat and base/timecycle/*.xml, exported from your own game (see README.md),
//         and your own mods in extras/shared (every pack) and extras/<recipe> (one pack): mods/*.rpf, plugins/, citizen/.
// Output: dist/<recipe>/ (a pack folder FClient can import) and dist/<Name> <version>.zip.
//
// Only lines and values a recipe names are changed; everything else is copied byte for byte. A rule that matches
// nothing stops the build, so a typo or an unexpected file never turns into a silently broken pack.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, extname, join, relative, resolve, sep } from "node:path";
import { listRpf } from "./rpf";

const HERE = import.meta.dir;
const BASE = join(HERE, "base");
const RECIPES = join(HERE, "recipes");
const DIST = join(HERE, "dist");
const EXTRAS = join(HERE, "extras");

type Op = { set?: number; scale?: number; add?: number; min?: number; max?: number; optional?: boolean };
type VisualRule = Op & { key?: string; match?: string; note?: string };
type CycleRule = Op & {
  var?: string;
  match?: string;
  /** Hour groups from config.json ("night", "dusk", ...) or hours that are time samples (e.g. [20, 21]). Default: all. */
  when?: (string | number)[];
  weathers?: string[];
  regions?: string[];
  note?: string;
};
type Recipe = {
  name: string;
  version: string;
  author: string;
  description: string;
  visualsettings?: VisualRule[];
  timecycle?: CycleRule[];
};
type Config = { timeSamples: number[]; groups: Record<string, number[]> };

const config: Config = JSON.parse(readFileSync(join(HERE, "config.json"), "utf8"));

function apply(value: number, op: Op): number {
  let v = value;
  if (op.set !== undefined) v = op.set;
  if (op.scale !== undefined) v *= op.scale;
  if (op.add !== undefined) v += op.add;
  if (op.min !== undefined) v = Math.max(op.min, v);
  if (op.max !== undefined) v = Math.min(op.max, v);
  return v;
}

/** Writes a number the way Rockstar's files do: plain decimals, no exponent, trailing zeros trimmed sensibly. */
function format(v: number, like: string): string {
  const decimals = like.includes(".") ? Math.max(1, like.split(".")[1]!.length) : 0;
  if (decimals === 0 && Number.isInteger(v)) return String(v);
  return v.toFixed(Math.max(decimals, 1));
}

function describe(rule: { key?: string; var?: string; match?: string }) {
  return rule.key ?? rule.var ?? `/${rule.match}/`;
}

// ---------- visualsettings.dat: "name   value" lines, "#" comments ----------

function buildVisualSettings(text: string, rules: VisualRule[], report: string[]): string {
  const lines = text.split(/\r?\n/);
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  for (const rule of rules) {
    const test = rule.key ? (k: string) => k === rule.key : new RegExp(rule.match!, "i").test.bind(new RegExp(rule.match!, "i"));
    let hits = 0;
    for (let i = 0; i < lines.length; i++) {
      const m = /^(\s*)([A-Za-z0-9_.\-]+)(\s+)(-?\d+(?:\.\d+)?)(.*)$/.exec(lines[i]!);
      if (!m || !test(m[2]!)) continue;
      const next = apply(Number(m[4]), rule);
      lines[i] = `${m[1]}${m[2]}${m[3]}${format(next, m[4]!)}${m[5]}`;
      hits++;
    }
    if (!hits && !rule.optional) throw new Error(`visualsettings: "${describe(rule)}" matches no line`);
    report.push(`  visualsettings ${describe(rule)}: ${hits} line${hits === 1 ? "" : "s"}`);
  }
  return lines.join(eol);
}

// ---------- timecycle: <cycle name=W><region name=R><var>v0 v1 … vN</var> ----------

function hoursToIndexes(when: (string | number)[] | undefined): Set<number> | null {
  if (!when) return null;
  const hours = when.flatMap((w) => (typeof w === "number" ? [w] : config.groups[w] ?? fail(`unknown hour group "${w}" (see config.json)`)));
  return new Set(
    hours.map((h) => {
      const at = config.timeSamples.indexOf(h);
      if (at < 0) fail(`hour ${h} isn't a time sample (${config.timeSamples.join(", ")})`);
      return at;
    }),
  );
}

function fail(message: string): never {
  throw new Error(message);
}

function buildTimecycle(file: string, text: string, rules: CycleRule[], hits: Map<CycleRule, number>): string {
  return text.replace(/<cycle\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/cycle>/g, (cycle, weather: string, cycleBody: string) => {
    const body = cycleBody.replace(/<region\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/region>/g, (region, name: string, regionBody: string) => {
      const out = regionBody.replace(/<([A-Za-z0-9_]+)>([^<]*)<\/\1>/g, (whole, variable: string, values: string) => {
        const numbers = values.trim().split(/\s+/);
        if (numbers.length !== config.timeSamples.length || numbers.some((n) => !/^-?\d+(\.\d+)?$/.test(n))) return whole;
        let changed = false;
        for (const rule of rules) {
          if (rule.var ? rule.var !== variable : !new RegExp(rule.match!, "i").test(variable)) continue;
          if (rule.weathers && !rule.weathers.includes(weather.toUpperCase())) continue;
          if (rule.regions && !rule.regions.includes(name.toUpperCase())) continue;
          const slots = hoursToIndexes(rule.when);
          for (let i = 0; i < numbers.length; i++) {
            if (slots && !slots.has(i)) continue;
            numbers[i] = format(apply(Number(numbers[i]), rule), numbers[i]!);
          }
          hits.set(rule, (hits.get(rule) ?? 0) + 1);
          changed = true;
        }
        if (!changed) return whole;
        const lead = /^\s*/.exec(values)![0];
        const tail = /\s*$/.exec(values)![0];
        return `<${variable}>${lead}${numbers.join(" ")}${tail}</${variable}>`;
      });
      return region.replace(regionBody, () => out);
    });
    return cycle.replace(cycleBody, () => body);
  });
  void file;
}

/** Checks the exported files look like the time-sample layout config.json expects, before anything is built. */
function checkTimecycleLayout(files: string[]) {
  const counts = new Map<number, number>();
  for (const file of files) {
    for (const m of readFileSync(file, "utf8").matchAll(/<([A-Za-z0-9_]+)>([^<]*)<\/\1>/g)) {
      const n = m[2]!.trim().split(/\s+/).length;
      if (n > 1) counts.set(n, (counts.get(n) ?? 0) + 1);
    }
  }
  const [common] = [...counts].sort((a, b) => b[1] - a[1])[0] ?? [0];
  if (common !== config.timeSamples.length) {
    fail(`the timecycle files have ${common} values per variable, config.json lists ${config.timeSamples.length} time samples. Fix config.json first.`);
  }
}

// ---------- your own files: extras/shared and extras/<recipe> ----------

const ROOTS = ["mods", "plugins", "citizen"];
// The same rules as FClient's importer (fclient/crates/core/src/packs.rs), so a pack that builds also imports.
/** Never part of a graphics pack: programs, scripts and shortcuts Windows would run. */
const BLOCKED = [
  "exe", "com", "scr", "pif", "cpl", "msi", "msp", "msc", "bat", "cmd", "ps1", "psm1", "psd1", "vb", "vbs", "vbe",
  "js", "jse", "ws", "wsf", "wsh", "wsc", "sct", "hta", "jar", "reg", "lnk", "url", "scf", "inf", "sys", "drv",
  "ocx", "application", "appref-ms", "gadget", "xbap", "settingcontent-ms", "library-ms", "searchconnector-ms", "xll",
  "appx", "appxbundle", "msix", "msixbundle", "diagcab", "py", "pyw", "pyz", "pyc", "chm", "hlp", "ps1xml", "ps2",
  "ps2xml", "psc1", "psc2", "msh", "msh1", "msh2", "mshxml", "msh1xml", "msh2xml", "mof", "iso", "img", "vhd", "vhdx",
];
/** `citizen` is FiveM's own folder: only game data may go there. */
const CITIZEN_DATA = [
  "dat", "xml", "meta", "ymt", "ytd", "ydr", "ydd", "yft", "ybn", "ycd", "ypt", "ytyp", "ymap", "ynv", "gfx", "rpf",
  "dds", "png", "jpg", "jpeg", "txt", "ini", "awc", "rel", "nametable", "ide",
];
/** Code FiveM loads (ReShade's dxgi.dll): only in plugins, and FClient tells the player. */
const PROGRAMS = ["dll", "asi"];
const DEVICE_NAMES = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/** Why FClient would refuse this pack path, or null when it's fine. */
function refused(rel: string): string | null {
  const parts = rel.split("/");
  const ext = extname(rel).slice(1).toLowerCase();
  const bad = parts.find((p) => !p || /[.\s]$/.test(p) || /[\x00-\x1f:<>"|?*\\]/.test(p) || DEVICE_NAMES.test(p.split(".")[0]!.trimEnd()));
  if (bad !== undefined) return `"${bad}" isn't a name Windows keeps as written`;
  if (BLOCKED.includes(ext)) return `.${ext} files are never part of a graphics pack`;
  if (parts[0]!.toLowerCase() === "citizen" && !CITIZEN_DATA.includes(ext)) return `only game data can go in citizen (not .${ext || "files without an extension"})`;
  if (parts[0]!.toLowerCase() !== "plugins" && PROGRAMS.includes(ext)) return `.${ext} files can only go in plugins`;
  return null;
}

function filesUnder(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => join(e.parentPath, e.name));
}

/** Copies extras into the pack after checking them. Returns the pack-relative paths it wrote. */
function copyExtras(slug: string, out: string, generated: Set<string>, report: string[]): string[] {
  const written: string[] = [];
  for (const source of [join(EXTRAS, "shared"), join(EXTRAS, slug)]) {
    if (!existsSync(source)) continue;
    for (const entry of readdirSync(source)) {
      if (!ROOTS.includes(entry.toLowerCase())) fail(`${relative(HERE, join(source, entry))}: only "mods", "plugins" and "citizen" can go in a pack`);
    }
    for (const file of filesUnder(source)) {
      const rel = relative(source, file).split(sep).join("/");
      const ext = extname(file).slice(1).toLowerCase();
      const why = refused(rel);
      if (why) fail(`${relative(HERE, file)}: ${why}`);
      if (generated.has(rel.toLowerCase())) fail(`${relative(HERE, file)}: the recipe already makes ${rel}; remove one of the two`);
      if (written.some((w) => w.toLowerCase() === rel.toLowerCase())) {
        report.push(`  note: extras/${slug}/${rel} replaces the one in extras/shared`);
      }
      const target = join(out, rel);
      mkdirSync(dirname(target), { recursive: true });
      cpSync(file, target);
      if (PROGRAMS.includes(ext)) report.push(`  runs code: ${rel} (FClient warns players: only for makers they trust)`);
      if (!written.includes(rel)) written.push(rel);
    }
  }
  return written;
}

/** Lists what each .rpf in the pack replaces, and warns when two of them replace the same game file. */
function checkArchives(out: string, report: string[]) {
  const owners = new Map<string, string[]>();
  for (const file of filesUnder(join(out, "mods")).filter((f) => f.toLowerCase().endsWith(".rpf"))) {
    const rel = relative(out, file).split(sep).join("/");
    const size = statSync(file).size;
    // The table of contents is at the start; nested archives need the whole file. Huge texture packs are only listed if they fit.
    if (size > 2 * 1024 ** 3) {
      report.push(`  ${rel}: ${bytes(size)}, too big to look inside`);
      continue;
    }
    const listing = listRpf(readFileSync(file));
    if (!listing.ok) {
      report.push(`  ${rel}: ${bytes(size)}, can't look inside (${listing.reason})`);
      continue;
    }
    report.push(`  ${rel}: ${bytes(size)}, replaces ${listing.files.length} game file${listing.files.length === 1 ? "" : "s"}`);
    for (const inner of listing.files) {
      const key = inner.toLowerCase();
      owners.set(key, [...(owners.get(key) ?? []), rel]);
    }
  }
  const clashes = [...owners].filter(([, by]) => by.length > 1);
  for (const [path, by] of clashes.slice(0, 20)) report.push(`  CLASH: ${path} is in ${by.join(" and ")}; only one of them wins`);
  if (clashes.length > 20) report.push(`  CLASH: ${clashes.length - 20} more files are in more than one .rpf`);
}

function bytes(n: number): string {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(1)} GB`;
  if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

function folderSize(dir: string): number {
  return filesUnder(dir).reduce((sum, f) => sum + statSync(f).size, 0);
}

// ---------- main ----------

const wanted = process.argv.slice(2);
const slugs = readdirSync(RECIPES)
  .filter((f) => f.endsWith(".json"))
  .map((f) => basename(f, ".json"))
  .filter((slug) => !wanted.length || wanted.includes(slug));
if (!slugs.length) fail(`no recipe found${wanted.length ? ` for ${wanted.join(", ")}` : ""}`);
const recipes = slugs.map((slug) => ({ slug, recipe: JSON.parse(readFileSync(join(RECIPES, `${slug}.json`), "utf8")) as Recipe }));

// The game's own files are only needed by recipes with rules; a pack of only your own mods builds without them.
const needsBase = recipes.some(({ recipe }) => recipe.visualsettings?.length || recipe.timecycle?.length);
if (needsBase && !existsSync(join(BASE, "visualsettings.dat"))) {
  fail(`base/visualsettings.dat is missing. Export it from your own game first (see README.md).`);
}
const cycleDir = join(BASE, "timecycle");
const cycleFiles = existsSync(cycleDir) ? readdirSync(cycleDir).filter((f) => f.toLowerCase().endsWith(".xml")).map((f) => join(cycleDir, f)) : [];
if (needsBase && cycleFiles.length) checkTimecycleLayout(cycleFiles);

for (const { slug, recipe } of recipes) {
  const hasRules = Boolean(recipe.visualsettings?.length || recipe.timecycle?.length);
  const hasExtras = filesUnder(join(EXTRAS, "shared")).length > 0 || filesUnder(join(EXTRAS, slug)).length > 0;
  if (!hasRules && !hasExtras) {
    console.log(`${slug}: no rules and no extras yet, skipped (a pack must change something)`);
    continue;
  }
  const report: string[] = [`${recipe.name} ${recipe.version}`];
  const out = join(DIST, slug);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const data = join(out, "citizen", "common", "data");
  const generated = new Set<string>();

  // Only files a rule changed go in: an unchanged copy of a game file would only override other mods for nothing.
  if (recipe.visualsettings?.length) {
    const before = readFileSync(join(BASE, "visualsettings.dat"), "utf8");
    const after = buildVisualSettings(before, recipe.visualsettings, report);
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, "visualsettings.dat"), after);
    generated.add("citizen/common/data/visualsettings.dat");
  }

  const rules = recipe.timecycle ?? [];
  if (rules.length) {
    if (!cycleFiles.length) fail(`${slug}: the recipe changes the timecycle, but base/timecycle has no .xml files`);
    const hits = new Map<CycleRule, number>();
    for (const file of cycleFiles) {
      const before = readFileSync(file, "utf8");
      const after = buildTimecycle(file, before, rules, hits);
      if (after === before) continue;
      mkdirSync(join(data, "timecycle"), { recursive: true });
      writeFileSync(join(data, "timecycle", basename(file)), after);
      generated.add(`citizen/common/data/timecycle/${basename(file)}`.toLowerCase());
    }
    for (const rule of rules) {
      const n = hits.get(rule) ?? 0;
      if (!n && !rule.optional) fail(`${slug}: timecycle "${describe(rule)}" matches nothing`);
      report.push(`  timecycle ${describe(rule)}${rule.when ? ` @ ${rule.when.join(",")}` : ""}: ${n} variable${n === 1 ? "" : "s"}`);
    }
  }

  const extras = copyExtras(slug, out, new Set([...generated].map((g) => g.toLowerCase())), report);
  if (extras.length) report.push(`  your own files: ${extras.length}`);
  checkArchives(out, report);

  const preview = ["jpg", "png", "webp"].map((e) => `${slug}.${e}`).find((p) => existsSync(join(RECIPES, p)));
  if (preview) cpSync(join(RECIPES, preview), join(out, `preview${extname(preview)}`));
  const manifest = {
    format: 1,
    name: recipe.name,
    version: recipe.version,
    author: recipe.author,
    description: recipe.description,
    ...(preview ? { preview: `preview${extname(preview)}` } : {}),
  };
  writeFileSync(join(out, "fclient-pack.json"), JSON.stringify(manifest, null, 2) + "\n");

  // Windows' zip tool chokes on very big files; FClient imports the folder just as well.
  const total = folderSize(out);
  const zip = join(DIST, `${recipe.name} ${recipe.version}.zip`);
  rmSync(zip, { force: true });
  if (total > 1.5 * 1024 ** 3) {
    report.push(`  ${bytes(total)}: too big for a .zip, import the folder dist/${slug} instead`);
  } else {
    const zipped = spawnSync("powershell", ["-NoProfile", "-Command", `Compress-Archive -Path '${resolve(out)}\\*' -DestinationPath '${zip}'`], { stdio: "inherit" });
    if (zipped.status !== 0) fail(`could not zip ${slug}`);
    report.push(`  -> ${relative(HERE, zip)} (${bytes(statSync(zip).size)})`);
  }
  console.log(report.join("\n"));
}
