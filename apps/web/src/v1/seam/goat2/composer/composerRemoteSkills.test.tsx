// @vitest-environment jsdom
// A thread on another machine runs that machine's skills: its composer must not offer this machine's skill catalog
// (the names may not exist there), and the skill trigger says why (owner remote parity sweep, 2026-12-04).
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { expect, it } from "vitest";
import type { GlobalSkillEntry } from "@goat2/contracts-rs";
import { HostClient } from "../../../../host/client.ts";
import { blankCard, FakeHost } from "../../../../host/fakeHost.ts";
import { HostProvider } from "../../../../host/HostProvider.tsx";
import { memoryStorage } from "../../../../host/outbox.ts";
import { useComposerTriggerSources } from "./useComposerTriggerSources.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const skills: GlobalSkillEntry[] = [{ name: "goat:review", path: "/home/.goat/skills/review", scope: "goat", enabled: true, displayName: "Code Review", description: "Review pull request diffs" }];

function skillMenu(threadId: string) {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  const fake = new FakeHost({ epoch: "test", threads: {}, bots: [], projects: [] });
  const client = new HostClient(fake, { outbox: memoryStorage(), cache: null, demo: "test" });
  const local = blankCard("local-card", "user", "Local", "2026-12-04T00:00:00Z", { botId: null, parent: null, model: "m", cwd: "/repo" });
  const remote = { ...local, id: "remote-card", title: "Remote", machine: { nodeId: "mbp-hub", name: "jun's MacBook Pro" } };
  let result!: ReturnType<typeof useComposerTriggerSources>;
  function Harness() {
    result = useComposerTriggerSources({
      trigger: { kind: "skill", query: "", rangeStart: 0, rangeEnd: 1 },
      cwd: "/repo", threadId, cardsOverride: { "local-card": local, "remote-card": remote }, sideChatAvailable: false, canFork: false,
      globalSkillsOverride: skills, composerSkillsOverride: null, computerUseTargetsOverride: null,
    });
    return null;
  }
  act(() => root.render(createElement(HostProvider, { value: { client, now: () => new Date(), desktop: false, build: null }, children: createElement(Harness) })));
  const done = () => { act(() => root.unmount()); host.remove(); client.close(); };
  return { result, done };
}

it("a remote thread's skill trigger offers none of this machine's skills and says why", () => {
  const { result, done } = skillMenu("remote-card");
  try {
    expect(result.items).toEqual([]);
    expect(result.emptyMessage).toBe("Skills on jun's MacBook Pro isn't available yet · Local threads only for now");
  } finally { done(); }
});

it("a local thread's skill trigger still offers this machine's skills", () => {
  const { result, done } = skillMenu("local-card");
  try {
    expect(result.items.some((item) => JSON.stringify(item).includes("goat:review"))).toBe(true);
  } finally { done(); }
});

