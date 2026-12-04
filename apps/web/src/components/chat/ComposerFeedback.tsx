import { gtFallback, type useGT } from "gt-react";
import {
  codexFeedbackNotice,
  type CodexFeedbackSubmission,
} from "@goat/client-runtime/state/threads";
import { MessageSquareIcon } from "~/components/solar";

import { writeTextToClipboard } from "../../hooks/useCopyToClipboard";
import { Button } from "../ui/button";
import { toastManager } from "../ui/toast";
import type { ComposerBannerStackItem } from "./ComposerBannerStack";

export function feedbackBannerItem(
  submission: CodexFeedbackSubmission,
  onDismiss: () => void,
  gt: ReturnType<typeof useGT> = gtFallback,
): ComposerBannerStackItem | null {
  const notice = codexFeedbackNotice(submission);
  if (!notice) return null;
  return {
    id: `feedback:${submission.id}`,
    variant:
      submission.status === "failed" ? "error" : submission.status === "sent" ? "success" : "info",
    priority: submission.status === "uploading" ? "activity" : "notice",
    icon: <MessageSquareIcon />,
    ...notice,
    actions:
      submission.status === "sent" ? (
        <Button
          size="xs"
          variant="ghost"
          onClick={() => {
            void writeTextToClipboard(submission.feedbackId, "Codex feedback thread ID").catch(
              (error: unknown) => {
                toastManager.add({
                  type: "error",
                  title: gt("Could not copy thread ID"),
                  description: error instanceof Error ? error.message : gt("An error occurred."),
                });
              },
            );
          }}
        >
          {gt("Copy ID")}
        </Button>
      ) : undefined,
    ...(submission.status !== "uploading"
      ? { dismissLabel: gt("Dismiss feedback notice"), onDismiss }
      : {}),
  };
}
