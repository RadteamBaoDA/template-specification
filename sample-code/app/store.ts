import { createCipheriv, createDecipheriv, randomBytes, randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { dirname } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { isBaseUrlAllowed, type Settings } from "./config.js";

// Error with a stable machine code only. Never carries input values.
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
  ) {
    super(code);
  }
}

export interface PublicProvider {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  hasKey: boolean;
}

// Internal use only (proxy). Never returned by any management route.
export interface ResolvedProvider {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  apiKey: string | null;
}

export interface ProviderPatch {
  name?: string;
  baseUrl?: string;
  model?: string;
  apiKey?: string | null;
}

interface ProviderRow {
  id: string;
  name: string;
  base_url: string;
  model: string;
  api_key_iv: Uint8Array | null;
  api_key_tag: Uint8Array | null;
  api_key_ct: Uint8Array | null;
}

const SCHEMA = `
CREATE TABLE IF NOT EXISTS providers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  base_url TEXT NOT NULL,
  model TEXT NOT NULL,
  api_key_iv BLOB,
  api_key_tag BLOB,
  api_key_ct BLOB
);
CREATE TABLE IF NOT EXISTS active_slot (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  sessionId TEXT NOT NULL,
  providerId TEXT NOT NULL
);
`;

export class ProviderStore {
  private readonly db: DatabaseSync;

  constructor(
    dbPath: string,
    private readonly masterKey: Buffer,
    private readonly allowlist: Pick<Settings, "allowedBaseUrls" | "trustedLocalUrls">,
  ) {
    mkdirSync(dirname(dbPath), { recursive: true });
    this.db = new DatabaseSync(dbPath);
    this.db.exec(SCHEMA);
  }

  close(): void {
    this.db.close();
  }

  listPublic(): PublicProvider[] {
    const rows = this.db.prepare("SELECT * FROM providers ORDER BY rowid").all() as unknown as ProviderRow[];
    return rows.map(toPublic);
  }

  create(input: { name: string; baseUrl: string; model: string; apiKey: string | null }): PublicProvider {
    return this.tx(() => {
      this.assertNameFree(input.name, null);
      const id = randomUUID();
      const enc = input.apiKey === null ? null : this.encrypt(input.apiKey, id, input.baseUrl);
      this.db
        .prepare(
          "INSERT INTO providers (id, name, base_url, model, api_key_iv, api_key_tag, api_key_ct) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .run(id, input.name, input.baseUrl, input.model, enc?.iv ?? null, enc?.tag ?? null, enc?.ct ?? null);
      return toPublic(this.row(id));
    });
  }

  update(id: string, patch: ProviderPatch): PublicProvider {
    return this.tx(() => {
      const current = this.row(id);
      this.assertNotReserved(id);
      const baseUrlChanged = patch.baseUrl !== undefined && patch.baseUrl !== current.base_url;
      // A changed URL must never keep the previous credential: the caller decides explicitly.
      if (baseUrlChanged && patch.apiKey === undefined) throw new ApiError(422, "key_decision_required");
      if (patch.name !== undefined) this.assertNameFree(patch.name, id);

      let iv = current.api_key_iv;
      let tag = current.api_key_tag;
      let ct = current.api_key_ct;
      if (patch.apiKey === null) {
        iv = tag = ct = null;
      } else if (typeof patch.apiKey === "string") {
        const enc = this.encrypt(patch.apiKey, id, patch.baseUrl ?? current.base_url);
        iv = enc.iv;
        tag = enc.tag;
        ct = enc.ct;
      }

      this.db
        .prepare("UPDATE providers SET name = ?, base_url = ?, model = ?, api_key_iv = ?, api_key_tag = ?, api_key_ct = ? WHERE id = ?")
        .run(
          patch.name ?? current.name,
          patch.baseUrl ?? current.base_url,
          patch.model ?? current.model,
          iv,
          tag,
          ct,
          id,
        );
      return toPublic(this.row(id));
    });
  }

  delete(id: string): void {
    this.tx(() => {
      this.row(id);
      this.assertNotReserved(id);
      this.db.prepare("DELETE FROM providers WHERE id = ?").run(id);
    });
  }

  resolve(id: string): ResolvedProvider {
    const row = this.row(id);
    // The operator may have removed this endpoint since it was saved.
    if (!isBaseUrlAllowed(row.base_url, this.allowlist)) throw new Error("provider endpoint is no longer allowed");
    return {
      id: row.id,
      name: row.name,
      baseUrl: row.base_url,
      model: row.model,
      apiKey: row.api_key_ct === null ? null : this.decrypt(row),
    };
  }

  private row(id: string): ProviderRow {
    const row = this.db.prepare("SELECT * FROM providers WHERE id = ?").get(id) as ProviderRow | undefined;
    if (!row) throw new ApiError(404, "not_found");
    return row;
  }

  private assertNameFree(name: string, exceptId: string | null): void {
    const row = this.db.prepare("SELECT id FROM providers WHERE name = ?").get(name) as { id: string } | undefined;
    if (row && row.id !== exceptId) throw new ApiError(409, "duplicate_name");
  }

  private assertNotReserved(id: string): void {
    const row = this.db.prepare("SELECT 1 AS busy FROM active_slot WHERE providerId = ?").get(id);
    if (row) throw new ApiError(409, "provider_in_use");
  }

  // Check-and-write happen inside one IMMEDIATE transaction so a reservation cannot interleave.
  private tx<T>(fn: () => T): T {
    this.db.exec("BEGIN IMMEDIATE");
    try {
      const result = fn();
      this.db.exec("COMMIT");
      return result;
    } catch (err) {
      try {
        this.db.exec("ROLLBACK");
      } catch {
        // keep the original error
      }
      throw err;
    }
  }

  // AAD binds the ciphertext to its row id and endpoint: a swapped row or edited URL fails authentication.
  private encrypt(plaintext: string, id: string, baseUrl: string): { iv: Buffer; tag: Buffer; ct: Buffer } {
    const iv = randomBytes(12);
    const cipher = createCipheriv("aes-256-gcm", this.masterKey, iv, { authTagLength: 16 });
    cipher.setAAD(Buffer.from(id + "\n" + baseUrl));
    const ct = Buffer.concat([cipher.update(plaintext, "utf8"), cipher.final()]);
    return { iv, tag: cipher.getAuthTag(), ct };
  }

  private decrypt(row: ProviderRow): string {
    // Any authentication failure is fatal: no plaintext or partial fallback.
    try {
      if (row.api_key_tag?.length !== 16) throw new Error("bad tag");
      const decipher = createDecipheriv("aes-256-gcm", this.masterKey, row.api_key_iv as Uint8Array, { authTagLength: 16 });
      decipher.setAAD(Buffer.from(row.id + "\n" + row.base_url));
      decipher.setAuthTag(row.api_key_tag);
      return Buffer.concat([decipher.update(row.api_key_ct as Uint8Array), decipher.final()]).toString("utf8");
    } catch {
      throw new Error("stored provider key is unreadable");
    }
  }
}

function toPublic(row: ProviderRow): PublicProvider {
  return {
    id: row.id,
    name: row.name,
    baseUrl: row.base_url,
    model: row.model,
    hasKey: row.api_key_ct !== null,
  };
}
