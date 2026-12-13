// Reads the table of contents of an RPF7 archive (GTA V's package format), so the builder can tell which game files
// a mod replaces and warn when two mods replace the same one. It only reads the file list, never file contents.
//
// Only unencrypted archives can be read: "OPEN" ones, as OpenIV and CodeWalker save mods. The game's own archives
// are encrypted; they're reported as such and left alone.

const MAGIC = 0x52504637; // "RPF7"
const OPEN = 0x4e45504f; // "OPEN"
const DIRECTORY = 0x7fffff00;
const BLOCK = 512;

export type RpfListing = { ok: true; files: string[] } | { ok: false; reason: string };

export function listRpf(bytes: Uint8Array): RpfListing {
  try {
    const files: string[] = [];
    read(bytes, 0, bytes.length, "", files, 0);
    return { ok: true, files };
  } catch (err) {
    return { ok: false, reason: err instanceof Error ? err.message : String(err) };
  }
}

function read(bytes: Uint8Array, start: number, length: number, prefix: string, out: string[], depth: number) {
  if (depth > 4) throw new Error("archives nested too deep");
  if (length < 16 || start + length > bytes.length) throw new Error("cut off");
  const view = new DataView(bytes.buffer, bytes.byteOffset + start, length);
  if (view.getUint32(0, true) !== MAGIC) throw new Error("not an RPF7 archive");
  const count = view.getUint32(4, true);
  const namesLength = view.getUint32(8, true);
  const encryption = view.getUint32(12, true);
  if (encryption !== OPEN && encryption !== 0) throw new Error("encrypted (a game archive, or saved encrypted)");
  const namesAt = 16 + count * 16;
  if (count === 0 || namesAt + namesLength > length) throw new Error("broken table of contents");

  const name = (offset: number) => {
    let end = namesAt + offset;
    while (end < namesAt + namesLength && view.getUint8(end) !== 0) end++;
    return new TextDecoder().decode(new Uint8Array(view.buffer, view.byteOffset + namesAt + offset, end - namesAt - offset));
  };

  const visit = (index: number, path: string, seen: Set<number>) => {
    if (index >= count || seen.has(index)) throw new Error("broken table of contents");
    seen.add(index);
    const at = 16 + index * 16;
    if (view.getUint32(at + 4, true) === DIRECTORY) {
      const first = view.getUint32(at + 8, true);
      const children = view.getUint32(at + 12, true);
      for (let i = first; i < first + children; i++) {
        const childAt = 16 + i * 16;
        const isDir = view.getUint32(childAt + 4, true) === DIRECTORY;
        const childName = isDir ? name(view.getUint32(childAt, true)) : name(view.getUint16(childAt, true));
        visit(i, path ? `${path}/${childName}` : childName, seen);
      }
      return;
    }
    const isResource = (view.getUint8(at + 7) & 0x80) !== 0;
    const size = view.getUint8(at + 2) | (view.getUint8(at + 3) << 8) | (view.getUint8(at + 4) << 16);
    const offset = (view.getUint8(at + 5) | (view.getUint8(at + 6) << 8) | (view.getUint8(at + 7) << 16)) & 0x7fffff;
    const full = prefix + path;
    if (!isResource && full.toLowerCase().endsWith(".rpf")) {
      // An archive inside the archive: list what's in it, under its own path.
      const realSize = size || view.getUint32(at + 8, true);
      read(bytes, start + offset * BLOCK, realSize, `${full}/`, out, depth + 1);
      return;
    }
    out.push(full);
  };
  visit(0, "", new Set());
}
