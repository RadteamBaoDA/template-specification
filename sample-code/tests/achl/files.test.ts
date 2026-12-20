import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { canDownload, sanitizeName, storeOutput, storeUpload } from "../../app/achl/files.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { enforce } from "../../app/achl/retention.js";
import { suggest, loadTemplates } from "../../app/achl/suggest.js";
import { readTar, writeTar } from "../../app/achl/tarpack.js";
import { bridgeTar } from "./scripted-bridge.js";
import { xlsx, zip } from "./zip.js";

let dir: string;
let db: DatabaseSync;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-files-"));
  db = openAchlDb(join(dir, "t.sqlite"));
  seedAchl(db, fileURLToPath(new URL("../../achl-seed/", import.meta.url)));
});
afterEach(() => {
  db.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});
const up = (name: string, bytes: Buffer | string, templateId?: string) => storeUpload(db, dir, { name, bytes: Buffer.from(bytes), templateId });
const refused = (fn: () => unknown, code: string) => expect(fn).toThrow(expect.objectContaining({ status: 422, code }));

describe("storeUpload", () => {
  it("stores by sha256, sanitizes the name and records an input row", () => {
    const f = up("../../etc/Q4 report (final).csv", "a,b\n1,2\n");
    expect(f.name).toBe("Q4 report _final_.csv");
    expect(readdirSync(join(dir, "files"))).toEqual([f.sha256]);
    expect(f).toMatchObject({ role: "input", scanStatus: "clean", size: 8, contentType: "text/csv" });
    expect(sanitizeName("x".repeat(200) + ".csv")).toHaveLength(120);
    expect(sanitizeName("x".repeat(200) + ".csv").endsWith(".csv")).toBe(true);
    refused(() => sanitizeName("..."), "invalid_name");
  });

  it("refuses empty, oversized and binary-disguised files", () => {
    refused(() => up("a.csv", ""), "empty_file");
    refused(() => up("a.csv", Buffer.alloc(20 * 1024 * 1024 + 1, 65)), "file_too_large");
    expect(up("max.csv", Buffer.alloc(20 * 1024 * 1024, 65)).size).toBe(20 * 1024 * 1024);
    refused(() => up("a.csv", Buffer.from([0x4d, 0x5a, 0x90, 0x00])), "file_content_mismatch"); // MZ
    refused(() => up("a.txt", Buffer.from([0x61, 0x00, 0x62])), "file_content_mismatch"); // NUL byte
    refused(() => up("a.pdf", "not a pdf"), "file_content_mismatch");
  });

  it("allows OOXML only when it is a sane zip with [Content_Types].xml and no macros", () => {
    expect(up("a.xlsx", xlsx()).contentType).toContain("spreadsheetml");
    refused(() => up("a.xlsx", zip({ "xl/workbook.xml": "x" })), "file_content_mismatch"); // no [Content_Types].xml
    refused(() => up("a.docx", xlsx()), "file_content_mismatch"); // wrong package for the extension
    refused(() => up("a.xlsx", xlsx({ "xl/vbaProject.bin": "x" })), "macro_refused");
    refused(() => up("a.xlsm", xlsx()), "macro_refused");
    refused(() => up("a.xlsx", xlsx({ "../evil.txt": "x" })), "zip_unsafe");
    refused(() => up("a.xlsx", xlsx({ "/abs.txt": "x" })), "zip_unsafe");
    refused(() => up("a.xlsx", Buffer.from("PK\x03\x04 truncated")), "file_content_mismatch");
  });

  it("refuses macro-enabled, vbaProject and ActiveX content types even under an innocent name", () => {
    const ct = (t: string) => xlsx({ "[Content_Types].xml": t });
    refused(() => up("a.xlsx", ct('<Types><Override PartName="/xl/workbook.xml" ContentType="application/vnd.ms-excel.sheet.macroEnabled.main+xml"/></Types>')), "macro_refused");
    refused(() => up("a.xlsx", ct('<Types><Override PartName="/xl/x.bin" ContentType="application/vnd.ms-office.vbaProject"/></Types>')), "macro_refused");
    refused(() => up("a.xlsx", ct('<Types><Override PartName="/xl/activeX/a.xml" ContentType="application/vnd.ms-office.activeX+xml"/></Types>')), "macro_refused");
    expect(up("ok.xlsx", ct('<Types><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>')).size).toBeGreaterThan(0);
  });

  it("refuses archives (the only zip allowed is OOXML) and executables", () => {
    refused(() => up("a.zip", zip({ "a.txt": "x" })), "file_type_refused");
    refused(() => up("a.txt", zip({ "a.txt": "x" })), "archive_refused"); // zip bytes under a text name
    refused(() => up("a.tar", "x"), "file_type_refused");
    refused(() => up("a.exe", "x"), "file_type_refused");
    refused(() => up("a.txt", Buffer.from([0x1f, 0x8b, 8, 0])), "file_content_mismatch"); // gzip
  });

  it("checks the template's permitted sources when a template is given", () => {
    up("a.csv", "x", "jobbench_professional");
    refused(() => up("a.csv", "x", "lab_legal"), "file_type_not_permitted");
    refused(() => up("a.csv", "x", "nope"), "invalid_template");
  });
});

describe("canDownload", () => {
  it("clean yes; pii_warn only confirmed; blocked only after an admin release; pending never", () => {
    const f = (scanStatus: any, releasedBy: string | null = null) => ({ scanStatus, releasedBy });
    expect(canDownload(f("clean"), { confirmedPii: false })).toBe(true);
    expect(canDownload(f("pii_warn"), { confirmedPii: false })).toBe(false);
    expect(canDownload(f("pii_warn"), { confirmedPii: true })).toBe(true);
    for (const s of ["secret_blocked", "scan_failed"]) {
      expect(canDownload(f(s), { confirmedPii: true })).toBe(false);
      expect(canDownload(f(s, "admin"), { confirmedPii: false })).toBe(true);
    }
    expect(canDownload(f("pending", "admin"), { confirmedPii: true })).toBe(false);
  });
});

describe("storeOutput", () => {
  it("keeps finding types, counts and ranges with the file", () => {
    const f = storeOutput(db, dir, { runId: "r1", name: "out.md", bytes: Buffer.from("x"), scanStatus: "pii_warn", findings: [{ type: "email", count: 2, ranges: [[1, 2]], lang: "en" }], versions: { rules: "1" } });
    expect(f).toMatchObject({ role: "output", runId: "r1", scanStatus: "pii_warn" });
    const row = db.prepare("SELECT scan_findings, scanner_versions FROM achl_file WHERE id = ?").get(f.id) as { scan_findings: string; scanner_versions: string };
    expect(JSON.parse(row.scan_findings)[0]).toEqual({ type: "email", count: 2, ranges: [[1, 2]], lang: "en" });
  });
});

describe("suggest", () => {
  const templates = () => loadTemplates(db);
  it("returns null on tie and on no match", () => {
    expect(suggest(templates(), "hello", ["md"])).toBeNull(); // four templates accept .md
    expect(suggest(templates(), "hello", [])).toBeNull();
  });
  it("returns the single strictly best template (NFC, case-insensitive, any language)", () => {
    expect(suggest(templates(), "Please cite the CITATION", ["txt"])).toBe("lab_legal");
    expect(suggest(templates(), "tổng hợp báo cáo".normalize("NFD"), [])).toBe("jobbench_professional");
    expect(suggest(templates(), "reconcile this workbook", [".json"])).toBe("workbuddy_office");
  });
});

describe("tarpack", () => {
  it("reads a bridge tar and writes a clean one without ./ entries", () => {
    const files = readTar(bridgeTar({ "a.txt": "A", "d/b.txt": "B" }));
    expect([...files.keys()]).toEqual(["a.txt", "d/b.txt"]);
    const clean = writeTar(files);
    expect([...readTar(clean)].map(([k, v]) => [k, v.toString()])).toEqual([["a.txt", "A"], ["d/b.txt", "B"]]);
    expect(clean.subarray(0, 5).toString()).toBe("a.txt");
  });
  it("refuses unsafe names and non-regular entries", () => {
    expect(() => readTar(bridgeTar({ "../x": "x" }))).toThrow();
    expect(() => writeTar(new Map([["../x", Buffer.from("x")]]))).toThrow();
    expect(() => writeTar(new Map([["/abs", Buffer.from("x")]]))).toThrow();
    const link = bridgeTar({ "l": "x" });
    link[512 + 156] = "2".charCodeAt(0);
    expect(() => readTar(link)).toThrow();
  });
});

describe("A-I4 file retention", () => {
  it("enforce deletes expired file rows and unreferenced blobs, keeps a blob a live row still names", () => {
    const a = up("a.csv", "x,y\n1,2\n");
    const b = up("b.csv", "x,y\n1,2\n"); // same bytes, same blob
    const c = up("c.csv", "p,q\n3,4\n");
    const t = Date.now();
    db.prepare("UPDATE achl_file SET expires_at = ? WHERE id IN (?, ?)").run(t - 1, a.id, c.id);
    db.prepare("UPDATE achl_file SET expires_at = ? WHERE id = ?").run(t + 60_000, b.id);
    expect(enforce(db, t, dir).files).toBe(2);
    expect(db.prepare("SELECT id FROM achl_file").all()).toEqual([{ id: b.id }]);
    expect(readdirSync(join(dir, "files"))).toEqual([b.sha256]);
  });
});

describe("N-4 retention file system errors", () => {
  it("a blob that cannot be unlinked does not roll back the retention pass", () => {
    const a = up("a.csv", "x,y\n1,2\n");
    const blob = join(dir, "files", a.sha256);
    rmSync(blob, { force: true });
    mkdirSync(blob);
    writeFileSync(join(blob, "pin"), "x"); // a non-empty directory: rmSync without recursive throws
    const t = Date.now();
    db.prepare("UPDATE achl_file SET expires_at = ? WHERE id = ?").run(t - 1, a.id);
    expect(enforce(db, t, dir).files).toBe(1);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_file").get()).toEqual({ n: 0 });
  });
});

describe("B2 macro content type obfuscation", () => {
  let dir: string;
  const up = (bytes: Buffer) => {
    dir = mkdtempSync(join(tmpdir(), "achl-wp1-"));
    const db = openAchlDb(join(dir, "t.sqlite"));
    try {
      return storeUpload(db, dir, { name: "a.xlsx", bytes });
    } finally {
      db.close();
    }
  };
  afterEach(() => rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }));
  const base = (ct: string) => zip({ "[Content_Types].xml": ct, "xl/workbook.xml": "<w/>" });
  it("decodes numeric character references", () => {
    const ct = '<Types><Override ContentType="application/vnd.ms-office.&#x76;baProject"/></Types>';
    expect(() => up(base(ct))).toThrow(expect.objectContaining({ code: "macro_refused" }));
  });
  it("decodes UTF-16LE with BOM", () => {
    const txt = "<Types><Override ContentType='application/vnd.ms-office.vbaProject'/></Types>"; // even length ASCII
    const pad = txt.length % 2 ? txt + " " : txt;
    const body = Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(pad, "utf16le")]);
    const ph = "Q".repeat(body.length);
    const zb = base(ph);
    const at = zb.indexOf(ph);
    body.copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "macro_refused" }));
  });
  // raw bytes substituted into a stored entry (placeholder keeps the zip layout valid)
  const raw = (body: Buffer) => {
    const ph = "Q".repeat(body.length);
    const zb = base(ph);
    body.copy(zb, zb.indexOf(ph));
    return zb;
  };
  const vba = "<Types><Override ContentType='application/vnd.ms-office.vbaProject'/></Types>";
  const u32 = (be: boolean) => {
    const b = Buffer.alloc(vba.length * 4);
    [...vba].forEach((c, i) => (be ? b.writeUInt32BE(c.charCodeAt(0), i * 4) : b.writeUInt32LE(c.charCodeAt(0), i * 4)));
    return b;
  };
  it.each([
    ["BOM-less UTF-16LE", () => Buffer.from(vba, "utf16le")],
    ["BOM-less UTF-16BE", () => Buffer.from(vba, "utf16le").swap16()],
    ["BOM-less UTF-32LE", () => u32(false)],
    ["UTF-32LE with BOM", () => Buffer.concat([Buffer.from([0xff, 0xfe, 0, 0]), u32(false)])],
  ])("refuses %s", (_n, mk) => {
    expect(() => up(raw(mk()))).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
  it("still accepts plain UTF-8", () => {
    expect(up(base("<Types/>")).name).toBe("a.xlsx");
  });
  it("refuses duplicate entry names", () => {
    const zb = zip({ "[Content_Types].xml": "<Types/>", "xl/workbook.xml": "<w/>", "xl/b.xml": "<b/>", "xl/a.xml": "<a/>" });
    for (let at = zb.indexOf("xl/b.xml"); at >= 0; at = zb.indexOf("xl/b.xml", at + 1)) Buffer.from("xl/a.xml").copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
  it("refuses entry names that differ only in case (OPC part names are case-insensitive)", () => {
    const zb = zip({ "[Content_Types].xml": "<Types/>", "xl/workbook.xml": "<w/>", "xl/b.xml": "<b/>", "xl/a.xml": "<a/>" });
    for (let at = zb.indexOf("xl/b.xml"); at >= 0; at = zb.indexOf("xl/b.xml", at + 1)) Buffer.from("XL/A.xml").copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
});
