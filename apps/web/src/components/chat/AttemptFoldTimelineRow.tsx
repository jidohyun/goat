import { useGT } from "gt-react";
import { use } from "react";
import { ChevronDownIcon, ChevronRightIcon } from "~/components/solar";
import { TimelineRowCtx, type TimelineRow } from "./timelineRowContext";
import { useDeferredWorkLoading } from "./useDeferredWorkLoading";
import { WorkHistorySkeleton } from "./WorkHistorySkeleton";

export function AttemptFoldTimelineRow({
  row,
}: {
  row: Extract<TimelineRow, { kind: "attempt-fold" }>;
}) {
  const gt = useGT();
  const ctx = use(TimelineRowCtx);
  const { loading, error, toggle } = useDeferredWorkLoading(row, () =>
    ctx.onToggleAttemptFold(row.attemptId),
  );
  return (
    <div>
      <button
        type="button"
        aria-expanded={row.expanded}
        data-scroll-anchor-ignore
        data-superseded-attempt-id={row.attemptId}
        onClick={toggle}
        aria-busy={loading}
        className="flex w-full cursor-pointer select-none items-center gap-2 rounded-md border border-border/60 bg-muted/20 px-2.5 py-2 text-left transition-colors hover:bg-muted/35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/70"
      >
        {row.expanded ? (
          <ChevronDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
        ) : (
          <ChevronRightIcon className="size-3.5 shrink-0 text-muted-foreground" />
        )}
        <span className="text-xs font-medium text-foreground/80">
          {row.label}
          {error ? ` · ${error}` : ""}
        </span>
        <span className="text-2xs text-muted-foreground">{gt("Cut off by a steer")}</span>
      </button>
      {loading ? <WorkHistorySkeleton /> : null}
    </div>
  );
}
