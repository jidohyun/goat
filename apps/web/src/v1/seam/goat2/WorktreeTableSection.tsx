// GOAT 2 inventory: v1 settingsLayout.tsx:206,306; DiskUsageSettings.tsx:174-185 list classes;
// ui/badge.tsx:46, ui/button.tsx:79, ui/alert-dialog.tsx:17-147 @ 916b5ccc1b2.
import { useState, useSyncExternalStore } from "react";
import type { WorktreeInventoryRow } from "@goat2/contracts-rs";
import { useOptionalHostClient } from "../../../host/HostProvider";
import { SettingsRow, SettingsSection } from "../../components/settings/settingsLayout";
import { storageRelativeTime } from "../../components/settings/DiskUsageSettings.logic";
import { formatBytes } from "../../lib/formatBytes";
import { Badge } from "../../components/ui/badge";
import { Button } from "../../components/ui/button";
import { AlertDialog, AlertDialogPopup, AlertDialogHeader, AlertDialogTitle, AlertDialogDescription, AlertDialogFooter } from "../../components/ui/alert-dialog";
import { useWorktreeInventory, type WorktreeRefusal } from "./worktreeInventory";
import { restoreWorkspace } from "./workspaceRestore";
import type { HostClient } from "../../../host/client";

const refusalText: Record<WorktreeRefusal, string> = {
  busy: "A thread is using this worktree.", main_checkout: "The main checkout cannot be removed.",
  project_folder: "The project folder cannot be removed.", unsaved_work: "This worktree has unsaved work.",
  in_use: "This worktree is in use.", not_a_worktree: "This folder is no longer a worktree.",
};

function Inventory({ client, removalUnavailable, setRemovalUnavailable }: { client: HostClient; removalUnavailable: boolean; setRemovalUnavailable: (value: boolean) => void }) {
  const { state, refresh, remove } = useWorktreeInventory(client);
  const [confirmation, setConfirmation] = useState<{ row: WorktreeInventoryRow; force: boolean } | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const fail = (path: string, error: unknown) => setErrors(previous => ({ ...previous, [path]: error instanceof Error ? error.message : String(error) }));
  const removeRow = async (row: WorktreeInventoryRow, force: boolean) => {
    setConfirmation(null); setPending(row.path);
    setErrors(previous => ({ ...previous, [row.path]: "" }));
    try {
      const result = await remove({ path: row.path }, force ? { force: true } : {});
      if (result.ok) await refresh();
      else if (result.error.reason === "not_available") setRemovalUnavailable(true);
      else if (result.reason === "unsaved_work" && !force) setConfirmation({ row, force: true });
      else setErrors(previous => ({ ...previous, [row.path]: result.reason === "other" ? result.error.message : refusalText[result.reason] }));
    } catch (error) { fail(row.path, error); }
    finally { setPending(null); }
  };
  const restoreRow = async (row: WorktreeInventoryRow, threadId: string) => {
    setPending(row.path); setErrors(previous => ({ ...previous, [row.path]: "" }));
    try {
      await restoreWorkspace({ status: id => client.getThreadWorkspaceStatus(id), restore: (id, mode) => client.restoreThreadWorkspace(id, mode) }, threadId, "restore");
      await refresh();
    } catch (error) { fail(row.path, error); }
    finally { setPending(null); }
  };
  if (state.status === "unavailable" || state.status === "loading") return null;
  const inventory = state.status === "ready" ? state.inventory : null;
  return <SettingsSection title="Worktrees on this Mac" headerAction={<Button size="xs" variant="outline" onClick={() => void refresh()}>Refresh</Button>}>
    {state.status === "error" && <SettingsRow title="Could not load worktrees" status={<span role="alert">{state.message}</span>} />}
    {inventory?.worktrees.length === 0 && <SettingsRow title="No worktrees found" />}
    {inventory?.worktrees.map(row => {
      const busy = row.threads.some(thread => thread.busy);
      const thread = row.threads[0];
      const badges = [row.main && "Main checkout", row.missing && "Missing", busy && "Busy", row.dirtyCount !== null && row.dirtyCount > 0 && `${row.dirtyCount} uncommitted`, row.aheadCount !== null && row.aheadCount > 0 && `${row.aheadCount} unpushed`, !row.managed && "Set by hand"].filter((value): value is string => typeof value === "string");
      return <SettingsRow key={row.path} data-worktree-path={row.path} title={row.branch ?? "Detached"} status={errors[row.path] ? <span role="alert">{errors[row.path]}</span> : undefined} control={<div className="flex flex-wrap gap-2">
        {row.missing && thread && <Button size="xs" variant="outline" disabled={pending !== null} onClick={() => void restoreRow(row, thread.threadId)}>Restore</Button>}
        {!removalUnavailable && !row.main && !busy && <Button size="xs" variant="outline" disabled={pending !== null} onClick={() => setConfirmation({ row, force: false })}>Remove</Button>}
      </div>}>
        <div className="space-y-1 pb-2 text-xs text-muted-foreground">
          <p className="break-all">{row.path}</p>
          <p>{row.threads.map(item => item.title).join(", ") || "No linked threads"} · {row.sizeBytes === null ? "–" : formatBytes(row.sizeBytes)}{row.lastUsedAt !== null && <> · {storageRelativeTime(row.lastUsedAt, "en")}</>}</p>
          <div className="flex flex-wrap gap-1">{badges.map(badge => <Badge key={badge} variant="secondary" size="sm">{badge}</Badge>)}</div>
          {row.cleanup?.planned && <p>{row.cleanup.reason}</p>}
        </div>
      </SettingsRow>;
    })}
    {removalUnavailable && <SettingsRow title={<span className="text-muted-foreground">Removing worktrees is not available on this host yet.</span>} />}
    {inventory && inventory.snapshots.length > 0 && <SettingsRow title="Snapshots"><ul className="flex flex-col gap-0.5 pb-2 text-xs text-muted-foreground">{inventory.snapshots.map(snapshot => <li key={snapshot.snapshotRef} className="flex min-w-0 flex-wrap items-center gap-2"><span className="min-w-0 flex-1 truncate">{snapshot.branch ?? "Detached"} · {inventory.worktrees.flatMap(row => row.threads).find(thread => thread.threadId === snapshot.threadId)?.title ?? snapshot.threadId}</span><span>Taken {storageRelativeTime(snapshot.createdAt, "en")}</span><span>{snapshot.restoredAt ? `Restored ${storageRelativeTime(snapshot.restoredAt, "en")}` : "Not restored"}</span></li>)}</ul></SettingsRow>}
    {inventory?.truncated && <SettingsRow title={<span className="text-muted-foreground">The list was cut short.</span>} />}
    <AlertDialog open={confirmation !== null} onOpenChange={open => { if (!open) setConfirmation(null); }}>
      <AlertDialogPopup><AlertDialogHeader><AlertDialogTitle>{confirmation?.force ? "Remove anyway?" : "Delete the worktree too?"}</AlertDialogTitle><AlertDialogDescription>{confirmation?.force ? `This worktree has ${confirmation.row.dirtyCount ?? "unknown"} uncommitted changes. Remove it anyway?` : `Remove this worktree: ${confirmation?.row.path ?? ""}`}</AlertDialogDescription></AlertDialogHeader><AlertDialogFooter><Button variant="outline" onClick={() => setConfirmation(null)}>Cancel</Button><Button variant="destructive" onClick={() => { if (confirmation) void removeRow(confirmation.row, confirmation.force); }}>{confirmation?.force ? "Remove anyway" : "Remove"}</Button></AlertDialogFooter></AlertDialogPopup>
    </AlertDialog>
  </SettingsSection>;
}

function ConnectedInventory({ client }: { client: HostClient }) {
  const [removalUnavailable, setRemovalUnavailable] = useState(false);
  const snapshot = useSyncExternalStore(client.subscribe, client.getSnapshot, client.getSnapshot);
  return snapshot.connection === "open" ? <Inventory client={client} removalUnavailable={removalUnavailable} setRemovalUnavailable={setRemovalUnavailable} /> : null;
}

export function V1WorktreeTableSection() {
  const client = useOptionalHostClient();
  return client ? <ConnectedInventory client={client} /> : null;
}
