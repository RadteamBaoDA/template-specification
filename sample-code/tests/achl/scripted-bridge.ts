import type { AchlMetrics, BridgeEvent } from "../../app/achl/bridge-client.js";
import type { CheckerOutput } from "../../app/achl/checker.js";
import type { Bridge } from "../../app/achl/oneshot.js";
import type { CheckerRunInput, CheckerSandbox } from "../../app/achl/checker.js";
import type { RunSandbox, SandboxClient } from "../../app/sandbox.js";

// ---- tar like the bridge's: a "." root entry and "./name" files ----------------------------------------------------
function entry(name: string, body: Buffer, type: "0" | "5"): Buffer {
  const h = Buffer.alloc(512, 0);
  h.write(name, 0, 100, "utf8");
  h.write("0000644\0", 100, "ascii");
  h.write("0000000\0", 108, "ascii");
  h.write("0000000\0", 116, "ascii");
  h.write(body.length.toString(8).padStart(11, "0") + "\0", 124, "ascii");
  h.write("00000000000\0", 136, "ascii");
  h.fill(" ", 148, 156);
  h.write(type, 156, 1, "ascii");
  h.write("ustar\0" + "00", 257, "ascii");
  let sum = 0;
  for (const b of h) sum += b;
  h.write(sum.toString(8).padStart(6, "0") + "\0 ", 148, "ascii");
  return Buffer.concat([h, body, Buffer.alloc((512 - (body.length % 512)) % 512, 0)]);
}
export function bridgeTar(files: Record<string, string | Buffer>): Buffer {
  const parts = [entry(".", Buffer.alloc(0), "5")];
  for (const [p, text] of Object.entries(files)) parts.push(entry(`./${p}`, typeof text === "string" ? Buffer.from(text) : text, "0"));
  parts.push(Buffer.alloc(1024, 0));
  return Buffer.concat(parts);
}

// ---- scripted bridge: plays JSONL child lines for each prompt -------------------------------------------------------
export interface Turn {
  /** Child JSONL lines emitted after the prompt, e.g. {"type":"event","event":{"type":"agent_end"}}. */
  lines: string[];
  /** Files the agent leaves in /workspace after this turn (added to, or replacing, the earlier ones). */
  files?: Record<string, string | Buffer>;
  /** Emit nothing: the agent is still working until the run is stopped. */
  hold?: boolean;
}
export const END = JSON.stringify({ type: "event", event: { type: "agent_end" } });
export const GOOD_METRICS: AchlMetrics = { turns: 3, toolCalls: 4, invalidCalls: 0, retries: 0, repairs: 0, usageKnown: true };

export class ScriptedBridge implements Bridge {
  readonly prompts: { id: string; message: string }[] = [];
  launched: { mode: string; lease: number } | null = null;
  connected = false;
  snapshots = 0;
  killed = false;
  closed = false;
  private readonly workspace: Record<string, string | Buffer> = {};
  private readonly queue: BridgeEvent[] = [];
  private wake: (() => void) | null = null;

  constructor(
    private readonly turns: Turn[],
    private readonly opts: { inputs?: Record<string, string>; metrics?: unknown; usage?: { input: number; output: number } } = {},
  ) {
    Object.assign(this.workspace, opts.inputs ?? {});
  }

  async connect(_sb: RunSandbox): Promise<void> {
    this.connected = true;
  }
  async launch(mode: "achl" | "editor", lease: number): Promise<void> {
    this.launched = { mode, lease };
  }
  async prompt(id: string, message: string): Promise<void> {
    const turn = this.turns[this.prompts.length];
    this.prompts.push({ id, message });
    if (!turn) throw new Error("no scripted turn");
    Object.assign(this.workspace, turn.files ?? {});
    if (turn.hold) return;
    for (const line of turn.lines) {
      const m = JSON.parse(line) as { promptId?: string; event: { type: string } };
      this.push({ kind: "agent_event", promptId: m.promptId ?? id, event: m.event });
    }
  }
  async getState() {
    return { achlMetrics: (this.opts.metrics ?? GOOD_METRICS) as AchlMetrics, usage: this.opts.usage ?? { input: 100, output: 50 } };
  }
  async snapshot(_dir: string): Promise<{ tar: Buffer; sha256: string }> {
    this.snapshots += 1;
    return { tar: bridgeTar(this.workspace), sha256: "scripted" };
  }
  async *events(): AsyncGenerator<BridgeEvent> {
    for (;;) {
      const x = this.queue.shift();
      if (x === undefined) {
        await new Promise<void>((r) => (this.wake = r));
        this.wake = null;
        continue;
      }
      yield x;
      if (x.kind === "exit") return;
    }
  }
  abort(): void {}
  kill(): void {
    this.killed = true;
    this.push({ kind: "exit", code: null });
  }
  close(): void {
    this.closed = true;
  }
  private push(e: BridgeEvent): void {
    this.queue.push(e);
    this.wake?.();
  }
}

// ---- fake checker sandbox -------------------------------------------------------------------------------------------
export function checkerOut(results: Record<string, "pass" | "fail" | "unavailable">, extra: Partial<CheckerOutput> = {}): CheckerOutput {
  return {
    schema: 1,
    checksVersion: "v",
    results: Object.entries(results).map(([checkId, verdict]) => ({ checkId, verdict, errorCode: null })),
    limitations: [],
    scan: null,
    ...extra,
  };
}
export const cleanScan = (paths: string[]): NonNullable<CheckerOutput["scan"]> => ({
  status: "clean",
  files: paths.map((path) => ({ path, status: "clean", findings: [] })),
  versions: { detectSecrets: "1", anydoc: "1", rules: "1" },
});

export class FakeChecker implements CheckerSandbox {
  readonly calls: CheckerRunInput[] = [];
  constructor(private readonly outs: (CheckerOutput | Error)[]) {}
  async run(input: CheckerRunInput): Promise<CheckerOutput> {
    this.calls.push(input);
    const o = this.outs.shift();
    if (!o) throw new Error("no scripted checker output");
    if (o instanceof Error) throw o;
    return o;
  }
}

// ---- fake OpenSandbox ------------------------------------------------------------------------------------------------
export interface FakeSandbox extends SandboxClient {
  created: string[];
  destroyed: string[];
  provisioned: { id: string; files: { path: string; data: string | Buffer; mode: number }[] }[];
  onProvision?: (id: string, files: { path: string; data: string | Buffer; mode: number }[]) => void;
  failDestroy: boolean;
}
export function fakeSandbox(): FakeSandbox {
  const live = new Map<string, string>();
  let n = 0;
  const sb: FakeSandbox = {
    created: [],
    destroyed: [],
    provisioned: [],
    failDestroy: false,
    async create(runId) {
      const id = `sbx-${++n}`;
      live.set(id, runId);
      sb.created.push(id);
      return { id };
    },
    async provision() {
      throw new Error("not used");
    },
    async provisionAchl(id, opts) {
      sb.provisioned.push({ id, files: opts.files });
      sb.onProvision?.(id, opts.files);
      return { id, wssUrl: "wss://x.invalid:1/stream", ca: "CA", servername: "x.invalid", agentToken: "t" };
    },
    async findByRun(runId) {
      return [...live].filter(([, r]) => r === runId).map(([id]) => id);
    },
    async destroy(id) {
      if (sb.failDestroy) throw new Error("destroy_unconfirmed");
      live.delete(id);
      sb.destroyed.push(id);
    },
  };
  return sb;
}
