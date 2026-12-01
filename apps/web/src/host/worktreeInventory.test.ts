import { expect, it } from "vitest";
import { HostClient } from "./client";
import { FakeHost } from "./fakeHost";
import { demoWorld } from "./demoWorld";
import { memoryStorage } from "./outbox";

it("sends inventory reads and keyed removal frames", async () => {
  const host = new FakeHost(demoWorld(), { connect: "open" });
  const client = new HostClient(host, { outbox: memoryStorage(), cache: null, demo: "test" });
  await new Promise(resolve => setTimeout(resolve, 5));
  expect(await client.listWorktrees({ repo: "/repo" })).toMatchObject({ ok: false, error: { reason: "not_available" } });
  expect(await client.removeWorktree({ threadId: "t" }, { force: true, deleteBranch: true })).toMatchObject({ ok: false, error: { reason: "not_available" } });
  expect(host.received.filter(f => f.type === "list_worktrees" || f.type === "remove_worktree")).toEqual([
    expect.objectContaining({ type: "list_worktrees", repo: "/repo", reqId: expect.any(String), clientRequestId: expect.any(String) }),
    expect.objectContaining({ type: "remove_worktree", threadId: "t", force: true, deleteBranch: true, reqId: expect.any(String), clientRequestId: expect.any(String) }),
  ]);
  client.close();
});
