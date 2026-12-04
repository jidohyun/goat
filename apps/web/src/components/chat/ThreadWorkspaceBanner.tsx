import {
  describeThreadWorkspaceRecovery,
  describeThreadWorkspaceRestore,
  type ScopedThreadRef,
  type ThreadWorkspaceStatus,
} from "@goat/contracts";
import { squashAtomCommandFailure } from "@goat/client-runtime/state/runtime";
import { msg, useGT, useMessages } from "gt-react";
import { useState } from "react";
import { Button } from "../ui/button";
import { toastManager } from "../ui/toast";
import { serverEnvironment } from "../../state/server";
import { useAtomCommand } from "../../state/use-atom-command";

/** A thread's worktree that is gone, cleaned up, or back without its setup, and the ways forward. */
export function threadWorkspaceNeedsAttention(status: ThreadWorkspaceStatus | null | undefined) {
  return (
    status != null &&
    (status.state === "cleaned" || status.state === "missing" || status.setupIncomplete === true)
  );
}

const RESTORE_WORKTREE_ERROR = msg("Could not restore the worktree.");

export function ThreadWorkspaceBanner({
  threadRef,
  status,
  refresh,
}: {
  threadRef: ScopedThreadRef;
  status: ThreadWorkspaceStatus;
  refresh: () => void;
}) {
  const gt = useGT();
  const m = useMessages();
  const restore = useAtomCommand(serverEnvironment.restoreThreadWorkspace, {
    reportFailure: false,
  });
  const [pending, setPending] = useState<"restore" | "fresh" | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (!threadWorkspaceNeedsAttention(status)) return null;
  const setupOnly = status.state === "present";
  const failed = (detail: string) => {
    setPending(null);
    setError(detail);
  };
  const run = (mode: "restore" | "fresh") => {
    setPending(mode);
    setError(null);
    restore({
      environmentId: threadRef.environmentId,
      input: { threadId: threadRef.threadId, mode },
    }).then(
      (result) => {
        if (result._tag === "Success") {
          setPending(null);
          const { summary, lost } = describeThreadWorkspaceRestore({
            ...result.value,
            ...(status.branch === null ? {} : { previousBranch: status.branch }),
          });
          toastManager.add({
            type: "success",
            title: summary,
            ...(lost === null ? {} : { description: lost }),
          });
          refresh();
          return;
        }
        const failure = squashAtomCommandFailure(result);
        failed(
          typeof failure === "object" &&
            failure !== null &&
            "detail" in failure &&
            typeof failure.detail === "string"
            ? failure.detail
            : failure instanceof Error
              ? failure.message
              : RESTORE_WORKTREE_ERROR,
        );
      },
      () => failed(RESTORE_WORKTREE_ERROR),
    );
  };
  const recovery =
    status.state === "cleaned" || status.state === "missing"
      ? describeThreadWorkspaceRecovery({ ...status, state: status.state })
      : null;
  const [title, body] =
    setupOnly || recovery === null
      ? [
          gt("This worktree was recreated, but its setup did not finish."),
          gt("GOAT runs setup again before the next turn. You can also run it now."),
        ]
      : status.state === "cleaned"
        ? [gt("This thread's worktree was cleaned up to save space."), recovery.body]
        : [gt("This thread's worktree folder is missing."), recovery.body];
  const primary = setupOnly
    ? pending === "restore"
      ? gt("Running setup…")
      : gt("Run setup now")
    : pending === "restore"
      ? gt("Restoring…")
      : status.state === "cleaned"
        ? gt("Restore")
        : gt("Recreate");
  return (
    <div className="flex flex-wrap items-center gap-2 p-2">
      <div className="min-w-0 flex-1">
        <div>{title}</div>
        <div>{body}</div>
        {error && (
          <div role="alert">
            {gt(
              "{error} Start in a new worktree to keep working; the branch and any snapshot stay.",
              { error: error === RESTORE_WORKTREE_ERROR ? m(error) : error },
            )}
          </div>
        )}
      </div>
      {(recovery === null || recovery.inPlace) && (
        <Button
          size="xs"
          variant="ghost"
          disabled={pending !== null}
          onClick={() => run("restore")}
        >
          {primary}
        </Button>
      )}
      {!setupOnly && (
        <Button size="xs" variant="ghost" disabled={pending !== null} onClick={() => run("fresh")}>
          {pending === "fresh" ? gt("Starting…") : gt("Start in a new worktree")}
        </Button>
      )}
    </div>
  );
}
