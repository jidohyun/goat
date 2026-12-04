import { useGT } from "gt-react";
import { RedoIcon as Redo2Icon } from "~/components/solar";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";

export function UserMessageIntentMarker({
  intent,
  unread,
}: {
  readonly intent: "steer" | "promoted_queued_to_steer";
  readonly unread: boolean;
}) {
  const gt = useGT();
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <div
            className="me-1 flex items-center justify-end gap-1 text-xs leading-none text-muted-foreground"
            data-user-message-intent={intent}
          />
        }
      >
        <Redo2Icon aria-hidden="true" className="size-3" />
        {unread ? gt("Steer · waiting to be read") : gt("Steer")}
      </TooltipTrigger>
      <TooltipPopup side="top">
        {unread
          ? gt(
              "Waiting for the agent to read this. It reads steers between steps, after a running command finishes.",
            )
          : intent === "promoted_queued_to_steer"
            ? gt("Originally queued, then promoted to steer the active turn")
            : gt("Steered the active turn")}
      </TooltipPopup>
    </Tooltip>
  );
}
