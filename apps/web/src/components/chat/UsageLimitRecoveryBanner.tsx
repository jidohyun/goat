import {
  type OrchestrationV2LimitRecovery,
  type OrchestrationV2LimitRecoveryUpdate,
  type RunId,
} from "@goat/contracts";
import { GaugeIcon } from "~/components/solar";
import {
  CHATGPT_USAGE_LIMIT_CODE,
  CHATGPT_WORKSPACE_USAGE_LIMIT_CODE,
} from "@goat/shared/usageLimits";
import { useState } from "react";
import { gtFallback, useGT } from "gt-react";
import { type TimestampFormat } from "@goat/contracts/settings";
import { deadlineStore } from "@goat/client-runtime/clock";
import { limitRecoveryOwnsSnooze } from "@goat/client-runtime/state/thread-execution";

import { useDeadlinePassed } from "../../hooks/useDeadline";
import { OpenAI } from "../Icons";
import { ChatGptUsageButton } from "../settings/ChatGptUsageButton";
import { Button } from "../ui/button";
import { formatUpcomingTimestamp } from "../../timestampFormat";
import { toastManager } from "../ui/toast";
import type { ComposerBannerStackItem } from "./ComposerBannerStack";
import { copyAdminRequest } from "./ThreadErrorBanner";

type RecoveryProps = {
  runId: RunId;
  errorCode: string | null;
  resetAt: string | null;
  stoppedAt: string;
  settled: boolean;
  requestPending: boolean;
  snoozedUntil: string | null;
  recovery: OrchestrationV2LimitRecovery | null;
  timestampFormat: TimestampFormat;
  resetPassed?: boolean;
  displayPassed?: boolean;
  onChange: (recovery: OrchestrationV2LimitRecoveryUpdate) => Promise<void>;
};

function displayTime(props: RecoveryProps): string | null {
  const { runId, resetAt, recovery, snoozedUntil } = props;
  return recovery?.runId === runId &&
    recovery.resetAt === resetAt &&
    recovery.autoResume &&
    resetAt !== null &&
    snoozedUntil !== null &&
    Date.parse(snoozedUntil) > Date.parse(resetAt)
    ? snoozedUntil
    : resetAt;
}

export function useUsageLimitRecoveryBannerItem(
  props: RecoveryProps | null,
): ComposerBannerStackItem | null {
  const resetAt = props?.resetAt ?? null;
  const displayAt = props ? displayTime(props) : null;
  const resetPassed = useDeadlinePassed(resetAt === null ? null : Date.parse(resetAt));
  const displayPassed = useDeadlinePassed(displayAt === null ? null : Date.parse(displayAt));
  const gt = useGT();
  return props ? usageLimitRecoveryBannerItem({ ...props, resetPassed, displayPassed }, gt) : null;
}

export function usageLimitRecoveryBannerItem(
  props: RecoveryProps,
  gt: ReturnType<typeof useGT> = gtFallback,
): ComposerBannerStackItem {
  const { runId, errorCode, resetAt, stoppedAt, timestampFormat, settled, requestPending } = props;
  const canSchedule =
    !settled && !requestPending && resetAt !== null && Date.parse(resetAt) > Date.parse(stoppedAt);
  const workspaceLimit = errorCode === CHATGPT_WORKSPACE_USAGE_LIMIT_CODE;
  const chatGptLimit = workspaceLimit || errorCode === CHATGPT_USAGE_LIMIT_CODE;
  const recoveryActions = canSchedule ? (
    <RecoveryActions key={`${runId}:${resetAt}`} {...props} />
  ) : null;
  const resetPassed = props.resetPassed ?? (resetAt !== null && Date.parse(resetAt) <= Date.now());
  const displayAt = displayTime(props);
  const displayPassed =
    props.displayPassed ?? (displayAt !== null && Date.parse(displayAt) <= Date.now());
  const resumes =
    canSchedule &&
    props.recovery?.runId === runId &&
    props.recovery.resetAt === resetAt &&
    props.recovery.autoResume;
  const shownAt = resumes && !displayPassed ? displayAt : resetAt;
  const resetDescription = shownAt
    ? resumes && !displayPassed
      ? gt("Resumes {time}", { time: formatUpcomingTimestamp(shownAt, timestampFormat) })
      : resetPassed
        ? gt("Reset {time}", { time: formatUpcomingTimestamp(shownAt, timestampFormat) })
        : gt("Resets {time}", { time: formatUpcomingTimestamp(shownAt, timestampFormat) })
    : gt("Reset time unavailable; retry manually");
  if (!chatGptLimit) {
    return {
      id: `usage-limit-recovery:${runId}`,
      variant: "warning",
      priority: "urgent",
      icon: <GaugeIcon />,
      title: gt("Usage limit reached"),
      description: resetDescription,
      actions: recoveryActions,
    };
  }

  return {
    id: `usage-limit-recovery:${runId}`,
    variant: "warning",
    priority: "urgent",
    icon: <OpenAI aria-hidden="true" />,
    title: gt("ChatGPT usage limit reached"),
    description: workspaceLimit
      ? gt("You've reached your workspace's limit for using your ChatGPT plan in other apps.")
      : resetDescription,
    actions: (
      <>
        {recoveryActions}
        {workspaceLimit ? (
          <Button size="xs" variant="ghost" onClick={copyAdminRequest}>
            {gt("Copy request for admin")}
          </Button>
        ) : (
          <ChatGptUsageButton size="xs" variant="ghost" />
        )}
      </>
    ),
  };
}

function RecoveryActions({ runId, resetAt, recovery, snoozedUntil, onChange }: RecoveryProps) {
  const gt = useGT();
  const [pending, setPending] = useState(false);

  const scheduled =
    recovery?.runId === runId && recovery.resetAt === resetAt && recovery.autoResume;
  // The server leaves snoozedUntil in place after the timer wakes the thread,
  // so a snooze whose reset has passed is no longer active.
  const resetPassed = useDeadlinePassed(resetAt === null ? null : Date.parse(resetAt));
  const snoozed =
    limitRecoveryOwnsSnooze({ runId, resetAt, recovery, snoozedUntil }) && !resetPassed;
  async function toggle(action: "resume" | "snooze") {
    if (resetAt === null) return;
    if (action === "snooze" && !snoozed && Date.parse(resetAt) <= Date.now()) {
      toastManager.add({
        type: "error",
        title: gt("Could not snooze thread"),
        description: gt("The reset time has passed. Retry the thread manually."),
      });
      // The deadline timer can lag after a throttled tab or sleep; disable now.
      deadlineStore(Date.parse(resetAt)).refresh();
      return;
    }
    setPending(true);
    try {
      await onChange({
        runId,
        resetAt,
        ...(action === "resume" ? { autoResume: !scheduled } : { snooze: !snoozed }),
      });
    } catch (cause) {
      toastManager.add({
        type: "error",
        title:
          action === "resume" ? gt("Could not change auto-resume") : gt("Could not snooze thread"),
        description: cause instanceof Error ? cause.message : gt("An error occurred."),
      });
    }
    setPending(false);
  }
  // Inline errors would widen the actions column and crush the title.
  return (
    <>
      <Button size="xs" variant="ghost" disabled={pending} onClick={() => void toggle("resume")}>
        {pending
          ? gt("Saving...")
          : scheduled
            ? gt("Cancel auto-resume")
            : resetPassed
              ? gt("Resume now")
              : gt("Resume at reset")}
      </Button>
      <Button
        size="xs"
        variant="ghost"
        disabled={pending || (!snoozed && resetPassed)}
        onClick={() => void toggle("snooze")}
      >
        {pending ? gt("Saving...") : snoozed ? gt("Wake now") : gt("Snooze until reset")}
      </Button>
    </>
  );
}
