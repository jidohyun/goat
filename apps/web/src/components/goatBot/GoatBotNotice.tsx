import { Link } from "@tanstack/react-router";
import { gtFallback, msg, useGT, useMessages } from "gt-react";
import type { ReactNode } from "react";
import {
  goatBotRefusalStep,
  goatBotRefusedBy,
  goatBotRefusedText,
  type GoatBotAvailability,
} from "@goat/client-runtime/goatBot";

import { APP_DISPLAY_NAME } from "~/branding";
import { type GlobalAgentLegacyRoute } from "~/globalAgentRoute";

import { Button } from "../ui/button";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle } from "../ui/empty";
import { GoatBotAvatar } from "./GoatBotAvatar";
import {
  useGoatBotMainName,
  useGoatBotMember,
  useGoatBotName,
  useGoatBotPicture,
} from "./goatBotMemberContext";

const EXAMPLES = [
  msg("Fix the flaky test in my project"),
  msg("Review the latest changes"),
  msg("How is the work going?"),
] as const;

export function statusLine(
  availability: GoatBotAvailability,
  gt: ReturnType<typeof useGT> = gtFallback,
): string {
  switch (availability.kind) {
    case "ready":
      return gt("Answers here, works in its own threads");
    case "connecting":
      return gt("Connecting…");
    case "offline":
    case "home_offline":
      return availability.refused === true ? gt("Not accepted") : gt("Offline");
    case "legacy_active":
      return gt("Waiting for the global agent");
    case "error":
      return gt("Couldn't connect");
    case "unsupported":
      return gt("Not available on this server");
  }
}

export function GoatBotNotice({
  availability,
  homeMove,
  onRetryAvailability,
  legacyAgentRoute,
  onSelectExample,
}: {
  readonly availability: GoatBotAvailability;
  readonly onRetryAvailability: (() => void) | undefined;
  readonly legacyAgentRoute: GlobalAgentLegacyRoute | null;
  readonly homeMove?:
    | { readonly label: string; readonly busy: boolean; readonly onMove: () => void }
    | undefined;
  readonly onSelectExample?: ((text: string) => void) | undefined;
}) {
  const gt = useGT();
  const m = useMessages();
  const member = useGoatBotMember();
  const picture = useGoatBotPicture();
  const openName = useGoatBotName();
  const mainName = useGoatBotMainName();
  const copy = noticeCopy(availability, mainName, openName, gt);
  // A member introduces itself by its own name and purpose.
  const { title, description, retryLabel } =
    member !== null && availability.kind === "ready"
      ? {
          ...copy,
          title: member.name,
          description:
            member.purpose || gt("It answers here and does the work in its own threads."),
        }
      : copy;
  const actions: ReactNode[] = [];
  if (availability.kind === "home_offline" && homeMove)
    actions.push(
      <Button
        key="move"
        size="sm"
        variant="outline"
        disabled={homeMove.busy}
        onClick={homeMove.onMove}
      >
        {gt("Move {mainName} to {label}", { mainName, label: homeMove.label })}
      </Button>,
    );
  if (retryLabel !== null && onRetryAvailability !== undefined) {
    actions.push(
      <Button key="retry" size="sm" variant="outline" onClick={onRetryAvailability}>
        {retryLabel}
      </Button>,
    );
  }
  if (legacyAgentRoute !== null && availability.kind !== "ready") {
    actions.push(
      <Button
        key="legacy"
        size="sm"
        variant="outline"
        render={
          legacyAgentRoute.kind === "thread" ? (
            <Link
              to="/$environmentId/$threadId"
              params={{
                environmentId: legacyAgentRoute.environmentId,
                threadId: legacyAgentRoute.threadId,
              }}
            />
          ) : (
            <Link to="/draft/$draftId" params={{ draftId: legacyAgentRoute.draftId }} />
          )
        }
      >
        {gt("Open global agent")}
      </Button>,
    );
  }
  return (
    <Empty size="compact" className="min-h-0 flex-1">
      <EmptyHeader className="max-w-md">
        <GoatBotAvatar
          size="lg"
          emoji={picture.emoji}
          accent={picture.accent}
          className="mx-auto mb-4"
        />
        <EmptyTitle>{title}</EmptyTitle>
        <EmptyDescription>{description}</EmptyDescription>
      </EmptyHeader>
      {/* The examples are coding requests for the main bot; a member's purpose says what it does. */}
      {availability.kind === "ready" && onSelectExample && member === null ? (
        <EmptyContent>
          <div className="flex flex-col items-center gap-2">
            {EXAMPLES.map((example) => (
              <button
                key={example}
                type="button"
                className="rounded-full border border-border bg-transparent px-3 py-1.5 text-sm hover:bg-accent"
                onClick={() => onSelectExample(m(example))}
              >
                {m(example)}
              </button>
            ))}
          </div>
        </EmptyContent>
      ) : null}
      {actions.length > 0 ? (
        <EmptyContent>
          <div className="flex flex-wrap justify-center gap-2">{actions}</div>
        </EmptyContent>
      ) : null}
    </Empty>
  );
}

function noticeCopy(
  availability: GoatBotAvailability,
  mainName: string,
  openName: string,
  gt: ReturnType<typeof useGT> = gtFallback,
): {
  title: string;
  description: string;
  retryLabel: string | null;
} {
  const refusedBy = goatBotRefusedBy(availability);
  if (refusedBy !== null)
    return {
      title: goatBotRefusedText(refusedBy),
      // A browser whose session ended pairs again through a reload.
      description:
        goatBotRefusalStep(availability) ??
        gt("Pair this device with {refusedBy} again to send messages.", { refusedBy }),
      retryLabel: null,
    };
  switch (availability.kind) {
    case "ready":
      return {
        title: mainName,
        description: gt(
          "Text it like a person. It answers here and does the work in its own threads.",
        ),
        retryLabel: null,
      };
    case "connecting":
      return {
        title: gt("Connecting to {mainName}…", { mainName }),
        description: gt("This takes a moment."),
        retryLabel: null,
      };
    case "home_offline":
      return {
        title: gt("Waiting for {mainName}'s computer", { mainName }),
        description: offlineHomeCopy(availability, mainName, gt),
        retryLabel: null,
      };
    case "offline":
      return {
        title: gt("{mainName}'s computer is offline", { mainName }),
        description: gt("You can send messages again once it reconnects."),
        retryLabel: null,
      };
    case "legacy_active":
      return {
        title: gt("Your global agent is still working"),
        description: gt(
          "This becomes GOAT Bot when it finishes. Its history stays in the global agent.",
        ),
        retryLabel: gt("Check again"),
      };
    case "error":
      return {
        title: gt("Couldn't reach {openName}", { openName }),
        description: availability.message ?? gt("Couldn't reach {openName}", { openName }),
        retryLabel: gt("Try again"),
      };
    case "unsupported":
      return {
        title: gt("GOAT Bot isn't available here yet"),
        description: gt(
          "This server doesn't support GOAT Bot. Update {appName} on the server to chat with it.",
          { appName: APP_DISPLAY_NAME },
        ),
        retryLabel: null,
      };
  }
}

export function offlineHomeCopy(
  availability: Extract<GoatBotAvailability, { kind: "home_offline" }>,
  mainName: string,
  gt: ReturnType<typeof useGT> = gtFallback,
) {
  return availability.known
    ? gt("{mainName} runs on {label}, which isn't connected.", {
        mainName,
        label: availability.label,
      })
    : gt("{mainName}'s home ({label}) isn't a computer this app knows.", {
        mainName,
        label: availability.label,
      });
}
