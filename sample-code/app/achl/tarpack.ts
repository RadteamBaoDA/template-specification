// Host-side tar reader/writer for workspace snapshots. The bridge tar carries a "." root entry and "./" names; the
// checker wants clean relative names. Files and directories only: any link, device or unsafe name refuses the whole tar.

const MAX_ENTRIES = 5000;
const BLOCK = 512;

const cstr = (b: Buffer, off: number, len: number): string => {
  const s = b.subarray(off, off + len);
  const z = s.indexOf(0);
  return s.subarray(0, z < 0 ? s.length : z).toString("utf8");
};

/** Normalizes a tar entry name to a safe relative path; null for the root ("."); throws on anything unsafe. */
export function safeName(raw: string): string | null {
  let n = raw;
  while (n.startsWith("./")) n = n.slice(2);
  n = n.replace(/\/+$/, "");
  if (n === "" || n === ".") return null;
  if (n.startsWith("/") || n.includes("\\") || n.includes("\0") || Buffer.byteLength(n) > 255) throw new Error("tar name unsafe");
  if (n.split("/").some((p) => p === "" || p === "." || p === "..")) throw new Error("tar name unsafe");
  return n;
}

/** Reads regular files from a tar (pax/GNU long names honoured). Directories are implied by file paths. */
export function readTar(tar: Buffer): Map<string, Buffer> {
  const files = new Map<string, Buffer>();
  let off = 0;
  let longName: string | null = null;
  let paxPath: string | null = null;
  let entries = 0;
  while (off + BLOCK <= tar.length) {
    const h = tar.subarray(off, off + BLOCK);
    if (h.every((b) => b === 0)) break;
    const type = String.fromCharCode(h[156]!);
    const size = parseInt(cstr(h, 124, 12).trim() || "0", 8);
    if (!Number.isFinite(size) || size < 0) throw new Error("tar bad size");
    const start = off + BLOCK;
    if (start + size > tar.length) throw new Error("tar truncated");
    const body = tar.subarray(start, start + size);
    off = start + size + ((BLOCK - (size % BLOCK)) % BLOCK);
    if (type === "L") {
      longName = cstr(body, 0, body.length);
      continue;
    }
    if (type === "x") {
      paxPath = /(?:^|\n)\d+ path=([^\n]*)/.exec(body.toString("utf8"))?.[1] ?? null;
      continue;
    }
    if (type === "g") continue;
    let name = longName ?? paxPath ?? cstr(h, 0, 100);
    if (longName === null && paxPath === null && cstr(h, 257, 6).startsWith("ustar")) {
      const prefix = cstr(h, 345, 155);
      if (prefix) name = `${prefix}/${name}`;
    }
    longName = paxPath = null;
    if (type !== "0" && type !== "\0" && type !== "5") throw new Error("tar entry type refused");
    if (++entries > MAX_ENTRIES) throw new Error("tar too many entries");
    const safe = safeName(name);
    if (type === "5" || safe === null) continue;
    if (files.has(safe)) throw new Error("tar duplicate entry");
    files.set(safe, Buffer.from(body));
  }
  return files;
}

// ustar splits a long name into prefix (<=155) and name (<=100) at a "/".
function splitName(name: string): [string, string] {
  if (Buffer.byteLength(name) <= 100) return ["", name];
  for (let i = name.indexOf("/"); i >= 0; i = name.indexOf("/", i + 1)) {
    const prefix = name.slice(0, i);
    const rest = name.slice(i + 1);
    if (Buffer.byteLength(prefix) <= 155 && Buffer.byteLength(rest) <= 100) return [prefix, rest];
  }
  throw new Error("tar name too long");
}

/** Writes a clean ustar: regular files only (parent directories are created by the extractor), never a "./" entry. */
export function writeTar(files: Map<string, Buffer>): Buffer {
  const blocks: Buffer[] = [];
  for (const [rawName, body] of [...files].sort(([a], [b]) => (a < b ? -1 : 1))) {
    const name = safeName(rawName);
    if (name === null) throw new Error("tar name unsafe");
    const [prefix, short] = splitName(name);
    const h = Buffer.alloc(BLOCK, 0);
    h.write(short, 0, 100, "utf8");
    h.write("0000644\0", 100, "ascii");
    h.write("0000000\0", 108, "ascii");
    h.write("0000000\0", 116, "ascii");
    h.write(body.length.toString(8).padStart(11, "0") + "\0", 124, "ascii");
    h.write("00000000000\0", 136, "ascii");
    h.fill(" ", 148, 156);
    h.write("0", 156, 1, "ascii");
    h.write("ustar\0" + "00", 257, "ascii");
    if (prefix) h.write(prefix, 345, 155, "utf8");
    let sum = 0;
    for (const b of h) sum += b;
    h.write(sum.toString(8).padStart(6, "0") + "\0 ", 148, "ascii");
    blocks.push(h, body, Buffer.alloc((BLOCK - (body.length % BLOCK)) % BLOCK, 0));
  }
  blocks.push(Buffer.alloc(BLOCK * 2, 0));
  return Buffer.concat(blocks);
}
