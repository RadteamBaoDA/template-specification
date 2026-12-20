import { createHash, randomUUID } from "node:crypto";
import { inflateRawSync } from "node:zlib";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import { ApiError } from "../store.js";
import { nowMs } from "./db.js";
import { SEED_SCOPE } from "./fixtures.js";
import { RETENTION_DAYS } from "./retention.js";
import { loadTemplate } from "./suggest.js";

export const MAX_FILE_BYTES = 20 * 1024 * 1024;
export const MAX_FILES_PER_RUN = 10;
const MAX_NAME = 120;
const MAX_ZIP_ENTRIES = 10_000;
const MAX_ZIP_UNCOMPRESSED = 512 * 1024 * 1024;

export type ScanStatus = "pending" | "clean" | "pii_warn" | "secret_blocked" | "scan_failed";

export interface FileRow {
  id: string;
  owner: string;
  name: string;
  conversationId: string | null;
  role: "input" | "output";
  runId: string | null;
  sha256: string;
  size: number;
  contentType: string;
  scanStatus: ScanStatus;
  scanFindings: unknown;
  scannerVersions: unknown;
  releasedBy: string | null;
  createdAt: number;
  expiresAt: number;
}

const OOXML: Record<string, string> = { docx: "word/", xlsx: "xl/", pptx: "ppt/" };
const MACRO_EXT = new Set(["xlsm", "xlsb", "docm", "pptm", "xltm", "dotm", "potm", "xlam", "ppam"]);
const ARCHIVE_EXT = new Set(["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "war", "cab", "iso", "zst", "lz", "z"]);
const EXEC_EXT = new Set(["exe", "dll", "so", "dylib", "com", "bat", "cmd", "ps1", "vbs", "msi", "scr", "apk", "sh"]);
const TYPES: Record<string, string> = {
  csv: "text/csv", txt: "text/plain", md: "text/markdown", json: "application/json", html: "text/html",
  pdf: "application/pdf", png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif",
  docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  xlsx: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  pptx: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
};
// Magic prefixes that are never acceptable, whatever the extension says.
const BAD_MAGIC: Buffer[] = [Buffer.from("MZ"), Buffer.from([0x7f, 0x45, 0x4c, 0x46]), Buffer.from([0xca, 0xfe, 0xba, 0xbe]), Buffer.from([0x1f, 0x8b]),
  Buffer.from("7z\xbc\xaf", "latin1"), Buffer.from("Rar!"), Buffer.from("BZh"), Buffer.from([0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00])];

const refuse = (code: string): never => {
  throw new ApiError(422, code);
};

/** Conversation ids are opaque tokens: [\w.-]{1,200}. */
export const CONVERSATION_ID = /^[\w.-]{1,200}$/;

export const extOf = (name: string): string => {
  const i = name.lastIndexOf(".");
  return i < 0 ? "" : name.slice(i + 1).toLowerCase();
};

/** Basename restricted to [\w.\- ]{1,120}; throws invalid_name when nothing usable is left. */
export function sanitizeName(raw: string): string {
  let n = (raw.split(/[\\/]/).pop() ?? "").replace(/[^\w.\- ]/g, "_").trim().replace(/^\.+/, "");
  if (n.length > MAX_NAME) {
    const e = extOf(n);
    n = e && e.length < 16 ? `${n.slice(0, MAX_NAME - e.length - 1)}.${e}` : n.slice(0, MAX_NAME);
  }
  if (n === "" || /^[.\s_]*$/.test(n)) refuse("invalid_name");
  return n;
}

// Entry names of a zip from its central directory; throws on anything malformed.
function zipEntries(b: Buffer): { names: string[]; uncompressed: number; at: Map<string, { local: number; method: number; csize: number; size: number }> } {
  let eocd = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 22 - 0xffff); i--) {
    if (b.readUInt32LE(i) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new Error("no eocd");
  const count = b.readUInt16LE(eocd + 10);
  let off = b.readUInt32LE(eocd + 16);
  if (count > MAX_ZIP_ENTRIES) throw new Error("too many entries");
  const names: string[] = [];
  const at = new Map<string, { local: number; method: number; csize: number; size: number }>();
  const seen = new Set<string>();
  let uncompressed = 0;
  for (let n = 0; n < count; n++) {
    if (off + 46 > b.length || b.readUInt32LE(off) !== 0x02014b50) throw new Error("bad central directory");
    const nameLen = b.readUInt16LE(off + 28);
    const extraLen = b.readUInt16LE(off + 30);
    const commentLen = b.readUInt16LE(off + 32);
    uncompressed += b.readUInt32LE(off + 24);
    if (off + 46 + nameLen > b.length) throw new Error("bad central directory");
    const name = b.subarray(off + 46, off + 46 + nameLen).toString("utf8");
    if (seen.has(name.toLowerCase())) throw new Error("duplicate entry"); // OPC part names are case-insensitive
    seen.add(name.toLowerCase());
    names.push(name);
    at.set(name, { local: b.readUInt32LE(off + 42), method: b.readUInt16LE(off + 10), csize: b.readUInt32LE(off + 20), size: b.readUInt32LE(off + 24) });
    off += 46 + nameLen + extraLen + commentLen;
  }
  return { names, uncompressed, at };
}

const MAX_CONTENT_TYPES = 1024 * 1024;
// Office keys off the declared content type, not the part name: a renamed VBA part still declares one of these.
const MACRO_TYPES = /macroEnabled|vbaProject|activeX/i;

// UTF-16 (BOM) and numeric character references would otherwise hide a macro type from MACRO_TYPES.
function decodeXml(b: Buffer): string {
  let t: string;
  // UTF-32 BOMs (FF FE 00 00 / 00 00 FE FF): not decodable here, fail closed
  if ((b[0] === 0xff && b[1] === 0xfe && b[2] === 0 && b[3] === 0) || (b[0] === 0 && b[1] === 0 && b[2] === 0xfe && b[3] === 0xff)) throw new Error("utf32");
  if (b[0] === 0xff && b[1] === 0xfe) t = b.subarray(2).toString("utf16le");
  else if (b[0] === 0xfe && b[1] === 0xff) t = Buffer.from(b.subarray(2)).swap16().toString("utf16le");
  else t = b.toString("utf8");
  if (t.includes("\0")) throw new Error("bom-less utf16/utf32"); // NULs between letters would hide MACRO_TYPES
  const ch = (n: number) => (n <= 0x10ffff ? String.fromCodePoint(n) : "");
  return t.replace(/&#x([0-9a-f]+);/gi, (_, h) => ch(parseInt(h, 16))).replace(/&#(\d+);/g, (_, d) => ch(Number(d)));
}

// Text of [Content_Types].xml (stored or deflated); null when it cannot be read safely.
function contentTypes(b: Buffer, e: { local: number; method: number; csize: number; size: number }): string | null {
  if (e.size > MAX_CONTENT_TYPES || e.local + 30 > b.length || b.readUInt32LE(e.local) !== 0x04034b50) return null;
  const start = e.local + 30 + b.readUInt16LE(e.local + 26) + b.readUInt16LE(e.local + 28);
  if (start + e.csize > b.length) return null;
  const raw = b.subarray(start, start + e.csize);
  try {
    if (e.method === 0) return decodeXml(raw);
    if (e.method === 8) return decodeXml(inflateRawSync(raw, { maxOutputLength: MAX_CONTENT_TYPES }));
  } catch {
    // unreadable
  }
  return null;
}

// Magic bytes versus extension, before anything is stored or dispatched.
function checkContent(ext: string, bytes: Buffer): void {
  if (MACRO_EXT.has(ext)) refuse("macro_refused");
  if (ARCHIVE_EXT.has(ext) || EXEC_EXT.has(ext)) refuse("file_type_refused");
  const dir = OOXML[ext];
  if (dir !== undefined) {
    if (bytes.length < 4 || bytes.readUInt32LE(0) !== 0x04034b50) refuse("file_content_mismatch");
    let z: ReturnType<typeof zipEntries>;
    try {
      z = zipEntries(bytes);
    } catch {
      return refuse("file_content_mismatch");
    }
    for (const n of z.names) {
      if (n.startsWith("/") || n.includes("\\") || n.includes("\0") || n.split("/").includes("..")) refuse("zip_unsafe");
    }
    if (z.names.some((n) => /(^|\/)vbaProject\.bin$/i.test(n))) refuse("macro_refused");
    if (z.uncompressed > MAX_ZIP_UNCOMPRESSED) refuse("zip_unsafe");
    if (!z.names.includes("[Content_Types].xml") || !z.names.some((n) => n.startsWith(dir))) refuse("file_content_mismatch");
    const types = contentTypes(bytes, z.at.get("[Content_Types].xml")!);
    if (types === null) refuse("file_content_mismatch");
    else if (MACRO_TYPES.test(types)) refuse("macro_refused");
    return;
  }
  if (bytes.length >= 4 && (bytes.readUInt32LE(0) === 0x04034b50 || bytes.readUInt32LE(0) === 0x06054b50)) refuse("archive_refused");
  if (BAD_MAGIC.some((m) => bytes.subarray(0, m.length).equals(m))) refuse("file_content_mismatch");
  const magic: Record<string, Buffer> = { pdf: Buffer.from("%PDF-"), png: Buffer.from([0x89, 0x50, 0x4e, 0x47]), jpg: Buffer.from([0xff, 0xd8, 0xff]), jpeg: Buffer.from([0xff, 0xd8, 0xff]), gif: Buffer.from("GIF8") };
  const m = magic[ext];
  if (m) {
    if (!bytes.subarray(0, m.length).equals(m)) refuse("file_content_mismatch");
    return;
  }
  // Everything else must be text.
  if (bytes.subarray(0, 8192).includes(0)) refuse("file_content_mismatch");
}

const sha256Hex = (b: Buffer): string => createHash("sha256").update(b).digest("hex");

// Content-addressed blob store: data/files/<sha256>, atomic, an existing blob must match its name.
function putBlob(dataDir: string, bytes: Buffer): string {
  const sha = sha256Hex(bytes);
  const dir = join(dataDir, "files");
  const dest = join(dir, sha);
  mkdirSync(dir, { recursive: true });
  if (existsSync(dest) && sha256Hex(readFileSync(dest)) === sha) return sha;
  const tmp = join(dir, `.tmp-${randomUUID()}`);
  try {
    writeFileSync(tmp, bytes);
    renameSync(tmp, dest);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
  return sha;
}

interface Insert {
  name: string;
  bytes: Buffer;
  role: "input" | "output";
  conversationId?: string | null;
  runId?: string | null;
  scanStatus: ScanStatus;
  findings?: unknown;
  versions?: unknown;
}

function insertFile(db: DatabaseSync, dataDir: string, i: Insert): FileRow {
  const sha = putBlob(dataDir, i.bytes);
  const id = randomUUID();
  const now = nowMs();
  const ext = extOf(i.name);
  const row: FileRow = {
    id, owner: "operator", name: i.name, conversationId: i.conversationId ?? null, role: i.role, runId: i.runId ?? null,
    sha256: sha, size: i.bytes.length, contentType: TYPES[ext] ?? "application/octet-stream", scanStatus: i.scanStatus,
    scanFindings: i.findings ?? null, scannerVersions: i.versions ?? null, releasedBy: null, createdAt: now,
    expiresAt: now + RETENTION_DAYS.raw * 86_400_000,
  };
  db.prepare(
    "INSERT INTO achl_file(scope, id, owner, name, conversation_id, role, run_id, sha256, size, content_type, scan_status, scan_findings, scanner_versions, released_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
  ).run(SEED_SCOPE, id, row.owner, row.name, row.conversationId, row.role, row.runId, sha, row.size, row.contentType, row.scanStatus,
    i.findings === undefined ? null : JSON.stringify(i.findings), i.versions === undefined ? null : JSON.stringify(i.versions), now, row.expiresAt);
  return row;
}

/** Validates and stores a user upload (input role). Inputs are not scanned: their status is `clean`. Refuses with 422 before anything is dispatched. */
export function storeUpload(
  db: DatabaseSync,
  dataDir: string,
  input: { name: string; bytes: Buffer; templateId?: string; conversationId?: string },
): FileRow {
  if (input.bytes.length === 0) refuse("empty_file");
  if (input.bytes.length > MAX_FILE_BYTES) refuse("file_too_large");
  const name = sanitizeName(input.name);
  const ext = extOf(name);
  checkContent(ext, input.bytes);
  if (input.templateId !== undefined) {
    const t = loadTemplate(db, input.templateId);
    if (!t) refuse("invalid_template");
    else if (!t.permittedSources.some((s) => s.replace(/^\./, "").toLowerCase() === ext)) refuse("file_type_not_permitted");
  }
  return insertFile(db, dataDir, { name, bytes: input.bytes, role: "input", conversationId: input.conversationId, scanStatus: "clean" });
}

/** Stores one output file with the scan result of the checker (types, counts and ranges only; never values). */
export function storeOutput(
  db: DatabaseSync,
  dataDir: string,
  o: { runId: string; conversationId?: string | null; name: string; bytes: Buffer; scanStatus: ScanStatus; findings: unknown; versions: unknown },
): FileRow {
  return insertFile(db, dataDir, { name: sanitizeName(o.name), bytes: o.bytes, role: "output", conversationId: o.conversationId, runId: o.runId, scanStatus: o.scanStatus, findings: o.findings, versions: o.versions });
}

export function getFile(db: DatabaseSync, id: string): FileRow | undefined {
  const r = db.prepare("SELECT * FROM achl_file WHERE scope = ? AND id = ?").get(SEED_SCOPE, id) as Record<string, unknown> | undefined;
  if (!r) return undefined;
  const json = (v: unknown): unknown => (typeof v === "string" ? JSON.parse(v) : null);
  return {
    id: r.id as string, owner: r.owner as string, name: (r.name as string | null) ?? "file", conversationId: (r.conversation_id as string | null) ?? null,
    role: r.role as "input" | "output", runId: (r.run_id as string | null) ?? null, sha256: r.sha256 as string, size: r.size as number,
    contentType: (r.content_type as string | null) ?? "application/octet-stream", scanStatus: r.scan_status as ScanStatus,
    scanFindings: json(r.scan_findings), scannerVersions: json(r.scanner_versions), releasedBy: (r.released_by as string | null) ?? null,
    createdAt: r.created_at as number, expiresAt: r.expires_at as number,
  };
}

/** Bytes of a stored file; throws when the blob is missing or no longer matches its hash. */
export function readFileBytes(dataDir: string, f: Pick<FileRow, "sha256">): Buffer {
  const b = readFileSync(join(dataDir, "files", f.sha256));
  if (sha256Hex(b) !== f.sha256) throw new Error("stored file corrupt");
  return b;
}

/** `pending` is never downloadable; `pii_warn` needs the user's confirmation; blocked results need an admin release. */
export function canDownload(file: Pick<FileRow, "scanStatus" | "releasedBy">, opts: { confirmedPii: boolean }): boolean {
  switch (file.scanStatus) {
    case "clean":
      return true;
    case "pii_warn":
      return opts.confirmedPii;
    case "secret_blocked":
    case "scan_failed":
      return file.releasedBy !== null;
    default:
      return false;
  }
}
