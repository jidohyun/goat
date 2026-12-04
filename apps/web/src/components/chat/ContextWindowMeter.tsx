import { useGT, useMessages } from "gt-react";
import { Button } from "../ui/button";
import { cn } from "~/lib/utils";
import { type ContextWindowSnapshot, formatContextWindowTokens } from "~/lib/contextWindow";
import { Popover, PopoverPopup, PopoverTrigger } from "../ui/popover";
import {
  formatContextWindowCompactionMessage,
  formatContextWindowCost,
  formatContextWindowRemainingPercentage,
} from "./ContextWindowMeter.logic";
import { MinimizeIcon as Minimize2Icon } from "~/components/solar";
import { composerFloatingLayerProps } from "./composerEventScope";

function formatPercentage(value: number | null): string | null {
  if (value === null || !Number.isFinite(value)) {
    return null;
  }
  if (value < 10) {
    return `${value.toFixed(1).replace(/\.0$/, "")}%`;
  }
  return `${Math.round(value)}%`;
}

export function ContextWindowMeter(props: {
  /** Null until the provider reports usage; the ring then stays empty. */
  usage: ContextWindowSnapshot | null;
  unreportedMessage?: string | undefined;
  modelDisplayName?: string | null;
  onCompact?: (() => void) | undefined;
  compactDisabled?: boolean | undefined;
  compactDisabledReason?: string | null | undefined;
}) {
  const gt = useGT();
  const m = useMessages();
  const { usage, modelDisplayName, onCompact, compactDisabled, compactDisabledReason } = props;
  const unreportedMessage = props.unreportedMessage ?? gt("No usage reported yet");
  const usedPercentage = formatPercentage(usage?.usedPercentage ?? null);
  const normalizedPercentage = Math.max(0, Math.min(100, usage?.usedPercentage ?? 0));
  const leftPercentage = formatContextWindowRemainingPercentage(usage?.usedPercentage ?? null);
  const radius = 9.75;
  const circumference = 2 * Math.PI * radius;
  const dashOffset = circumference * (1 - normalizedPercentage / 100);
  const totalProcessedTokens = usage?.totalProcessedTokens ?? null;
  const showTotalProcessed = totalProcessedTokens !== null && totalProcessedTokens > 0;
  const isOverloaded = normalizedPercentage > 90;
  const usageColor = isOverloaded
    ? "var(--color-error)"
    : "color-mix(in oklab, var(--color-muted-foreground) 72%, transparent)";

  return (
    <Popover>
      <PopoverTrigger
        openOnHover
        delay={150}
        closeDelay={onCompact ? 150 : 0}
        render={
          <Button
            size="icon-sm"
            variant="ghost-muted"
            className="size-7"
            aria-label={
              usage === null
                ? gt("Context window: {status}", { status: unreportedMessage })
                : usage.maxTokens !== null && usedPercentage
                  ? gt("Context window {usedPercentage} used", { usedPercentage })
                  : gt("Context window {usedTokens} tokens used", {
                      usedTokens: formatContextWindowTokens(usage.usedTokens),
                    })
            }
          >
            <span className="relative flex size-4 items-center justify-center">
              <svg
                viewBox="0 0 24 24"
                className="-rotate-90 absolute inset-0 size-full transform-gpu mx-0!"
                aria-hidden="true"
              >
                <circle
                  cx="12"
                  cy="12"
                  r={radius}
                  fill="none"
                  // With no usage arc, the track alone identifies the control and needs 3:1 contrast.
                  className={
                    usage === null ? "stroke-muted-foreground/80" : "stroke-muted-foreground/24"
                  }
                  strokeWidth="3"
                />
                <circle
                  cx="12"
                  cy="12"
                  r={radius}
                  fill="none"
                  stroke={usageColor}
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeDasharray={circumference}
                  strokeDashoffset={dashOffset}
                  className="transition-[stroke-dashoffset,stroke] duration-500 ease-out motion-reduce:transition-none"
                />
              </svg>
            </span>
          </Button>
        }
      />
      <PopoverPopup
        {...composerFloatingLayerProps}
        tooltipStyle
        side="top"
        align="end"
        padding="none"
        width="sm"
        className="text-left whitespace-normal"
      >
        <div className="flex flex-col gap-2 p-(--floating-content-inset)">
          <div className="flex flex-col items-center gap-0.5 text-center text-xs leading-5 tabular-nums">
            <div className="text-muted-foreground">{gt("Context window:")}</div>
            {usage === null ? (
              <div className="font-medium">{unreportedMessage}</div>
            ) : usage.maxTokens !== null && usedPercentage ? (
              <>
                <div className={cn("font-medium", isOverloaded && "text-error-foreground")}>
                  {gt("{usedPercentage} used ({leftPercentage} left)", {
                    usedPercentage,
                    leftPercentage,
                  })}
                </div>
                <div className="font-medium">
                  {gt("{usedTokens} / {maxTokens} tokens used", {
                    usedTokens: formatContextWindowTokens(usage.usedTokens),
                    maxTokens: formatContextWindowTokens(usage.maxTokens ?? null),
                  })}
                </div>
              </>
            ) : (
              <div className="font-medium">
                {gt("{usedTokens} tokens used", {
                  usedTokens: formatContextWindowTokens(usage.usedTokens),
                })}
              </div>
            )}
          </div>
          {showTotalProcessed ? (
            <div className="flex items-center justify-between gap-3 text-2xs leading-4">
              <span className="text-secondary-label">{gt("Total processed")}</span>
              <span className="font-medium tabular-nums text-secondary-label">
                {formatContextWindowTokens(totalProcessedTokens)}
              </span>
            </div>
          ) : null}
          {usage?.cost != null ? (
            <div className="flex items-center justify-between gap-3 text-2xs leading-4">
              <span className="text-secondary-label">{gt("Cost")}</span>
              <span className="font-medium tabular-nums text-secondary-label">
                {formatContextWindowCost(usage.cost)}
              </span>
            </div>
          ) : null}
          {usage?.compactsAutomatically ? (
            <div className="mt-1 text-pretty text-secondary-label text-2xs font-medium">
              {m(
                formatContextWindowCompactionMessage(modelDisplayName, usage.autoCompactThreshold),
              )}
            </div>
          ) : null}
          {onCompact ? (
            <>
              <Button
                size="xs"
                variant="outline"
                className="mt-1 w-full justify-center"
                disabled={compactDisabled}
                onClick={onCompact}
              >
                <Minimize2Icon aria-hidden="true" />
                {gt("Compact context")}
              </Button>
              {compactDisabled && compactDisabledReason ? (
                <div className="text-pretty text-secondary-label text-2xs">
                  {compactDisabledReason}
                </div>
              ) : null}
            </>
          ) : null}
        </div>
      </PopoverPopup>
    </Popover>
  );
}
