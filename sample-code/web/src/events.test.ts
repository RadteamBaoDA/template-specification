import { describe, expect, it } from "vitest";
import { applyEvent, initialState, type UiEvent } from "./events";

const delta: UiEvent = { seq: 1, type: "message.delta", data: { messageId: "m1", contentIndex: 0, delta: "hel" } };
const completed: UiEvent = { seq: 2, type: "message.completed", data: { messageId: "m1", contentIndex: 0, text: "hello" } };

describe("applyEvent", () => {
  it("replays workflow progress once and discards the failed draft on repair", () => {
    const selected = {seq:2,type:"adaptive.progress",data:{family:"code",stage:"selected"}};
    const state = [delta,selected,selected,
      {seq:3,type:"adaptive.progress",data:{family:"code",stage:"repair"}},
      {seq:4,type:"message.completed",data:{messageId:"m2",contentIndex:0,text:"corrected"}},
      {seq:5,type:"adaptive.metrics",data:{requests:2,calls:0,repairs:1,checks:2,errors:0,semanticVerified:false,verificationCalls:1}},
    ].reduce(applyEvent,initialState);
    expect(state.text).toBe("corrected");
    expect(state.harness).toMatchObject({family:"code",stages:["selected","repair"],repairs:1,semanticVerified:false,verificationCalls:1});
  });
  it("reconciles a duplicate delta and final snapshot", () => {
    const state = [delta, delta, completed].reduce(applyEvent, initialState);
    expect(state.text).toBe("hello");
    expect(state.lastSeq).toBe(completed.seq);
  });

  it("appends deltas per message and content index", () => {
    const events: UiEvent[] = [
      { seq: 1, type: "message.delta", data: { messageId: "m1", contentIndex: 0, delta: "a" } },
      { seq: 2, type: "message.delta", data: { messageId: "m1", contentIndex: 0, delta: "b" } },
      { seq: 3, type: "message.delta", data: { messageId: "m1", contentIndex: 1, delta: "c" } },
    ];
    expect(events.reduce(applyEvent, initialState).text).toBe("abc");
  });

  it("disables a pending interaction once it is resolved", () => {
    const requested: UiEvent = {
      seq: 1,
      type: "interaction.requested",
      data: { requestId: "p1", kind: "permission", decisions: ["allow_once", "deny"], summary: "Write hello.txt" },
    };
    const resolved: UiEvent = { seq: 2, type: "interaction.resolved", data: { requestId: "p1" } };
    const pending = applyEvent(initialState, requested);
    expect(pending.interactions.p1.status).toBe("pending");
    const after = applyEvent(pending, resolved);
    expect(after.interactions.p1.status).toBe("resolved");
  });

  it("keeps usage unknown when tokens are null", () => {
    const state = applyEvent(initialState, {
      seq: 1,
      type: "usage.updated",
      data: { inputTokens: null, outputTokens: null },
    });
    expect(state.usage).toBeUndefined();
  });

  it("records usage when tokens are reported", () => {
    const state = applyEvent(initialState, {
      seq: 1,
      type: "usage.updated",
      data: { inputTokens: 12, outputTokens: 3 },
    });
    expect(state.usage).toEqual({ inputTokens: 12, outputTokens: 3 });
  });

  it("flags a gap without applying the event", () => {
    const first = applyEvent(initialState, delta);
    const gapped = applyEvent(first, { seq: 3, type: "message.completed", data: { messageId: "m1", contentIndex: 0, text: "x" } });
    expect(gapped.gap).toBe(true);
    expect(gapped.lastSeq).toBe(1);
    expect(gapped.text).toBe("hel");
  });

  it("correlates tools by toolCallId", () => {
    const events: UiEvent[] = [
      { seq: 1, type: "tool.started", data: { toolCallId: "t1", name: "write_file", summary: "hello.txt" } },
      { seq: 2, type: "tool.updated", data: { toolCallId: "t1", summary: "writing" } },
      { seq: 3, type: "tool.finished", data: { toolCallId: "t1", summary: "done", isError: false } },
    ];
    const state = events.reduce(applyEvent, initialState);
    expect(Object.keys(state.tools)).toEqual(["t1"]);
    expect(state.tools.t1).toMatchObject({ name: "write_file", summary: "done", status: "finished", isError: false });
  });

  it("records run.finished outcome and marks the run finished", () => {
    const state = applyEvent(initialState, {
      seq: 1,
      type: "run.finished",
      data: { outcome: "completed", cleanup: "done", elapsedMs: 1200, errorCode: null },
    });
    expect(state.finished).toBe(true);
    expect(state.outcome).toBe("completed");
    expect(state.cleanup).toBe("done");
    expect(state.elapsedMs).toBe(1200);
    expect(state.errorCode).toBeNull();
  });

  it("upserts plan and subagent entries by id", () => {
    const events: UiEvent[] = [
      { seq: 1, type: "plan.updated", data: { id: "step-1", status: "running", summary: "Write" } },
      { seq: 2, type: "plan.updated", data: { id: "step-1", status: "done", summary: "Write" } },
      { seq: 3, type: "subagent.updated", data: { id: "sa1", status: "running", summary: "Search" } },
    ];
    const state = events.reduce(applyEvent, initialState);
    expect(Object.keys(state.plan)).toEqual(["step-1"]);
    expect(state.plan["step-1"].status).toBe("done");
    expect(state.subagents.sa1.status).toBe("running");
  });

  it("keeps content indexes separate within one message", () => {
    const state = [
      { seq: 1, type: "message.completed", data: { messageId: "m1", contentIndex: 0, text: "A" } },
      { seq: 2, type: "message.completed", data: { messageId: "m1", contentIndex: 1, text: "B" } },
    ].reduce(applyEvent, initialState);
    expect(state.text).toBe("AB");
  });

  it("joins separate assistant messages with a blank line", () => {
    const state = [
      { seq: 1, type: "message.completed", data: { messageId: "m1", contentIndex: 0, text: "A" } },
      { seq: 2, type: "message.completed", data: { messageId: "m2", contentIndex: 0, text: "B" } },
    ].reduce(applyEvent, initialState);
    expect(state.text).toBe("A\n\nB");
  });

  it("stores object choices from the backend", () => {
    const state = applyEvent(initialState, {
      seq: 1,
      type: "interaction.requested",
      data: {
        requestId: "q1",
        kind: "question",
        summary: "Pick",
        decisions: ["submit", "cancel"],
        choices: [{ id: "a", label: "Option A" }, "bad", { id: 3 }],
      },
    });
    expect(state.interactions.q1.choices).toEqual([{ id: "a", label: "Option A" }]);
  });

  it("keeps the resolved status and records run.status timeline", () => {
    const state = [
      { seq: 1, type: "run.status", data: { status: "running", cleanup: "pending" } },
      { seq: 2, type: "interaction.requested", data: { requestId: "p1", kind: "permission", decisions: ["allow_once", "deny"], summary: "x" } },
      { seq: 3, type: "run.status", data: { status: "waiting" } },
      { seq: 4, type: "interaction.resolved", data: { requestId: "p1", kind: "permission", status: "expired", decision: "deny" } },
    ].reduce(applyEvent, initialState);
    expect(state.timeline).toEqual([
      { seq: 1, status: "running" },
      { seq: 3, status: "waiting" },
    ]);
    expect(state.interactions.p1.resolution).toBe("expired");
  });
});
