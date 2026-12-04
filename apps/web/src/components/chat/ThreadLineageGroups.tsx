import { scopedThreadKey } from "@goat/client-runtime/environment";
import type { ScopedThreadRef } from "@goat/contracts";
import { useGT } from "gt-react";
import { useRef, useState, type ReactNode } from "react";
import { ArrowRightIcon, BotIcon, ChevronDownIcon, PlusIcon, RocketIcon } from "~/components/solar";
import { cn } from "~/lib/utils";
import { CollapsibleSectionHeader, SectionHeaderStatus } from "../ui/collapsible-section-header";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";
import type { LineageRow } from "./RemoteLineageRow";
import { ThreadDetailsControl } from "./ThreadDetailsControl";
import { ThreadRelationshipIcon, threadRelationshipStatusLabel } from "./ThreadRelationshipIcon";
import {
  THREAD_DETAILS_PANEL_CHEVRON_CLASS,
  THREAD_DETAILS_PANEL_ICON_CLASS,
  THREAD_DETAILS_PANEL_LABEL_CLASS,
  THREAD_DETAILS_PANEL_ROW_CONTENT_CLASS,
} from "./threadDetailsPanelStyles";

const THREAD_LINEAGE_INITIAL_COUNT = 6;
const THREAD_LINEAGE_PAGE_COUNT = 12;

function resolveThreadLineageWindow<Row>(
  rows: ReadonlyArray<Row>,
  visibleCount: number,
): { readonly visibleRows: ReadonlyArray<Row>; readonly hiddenCount: number } {
  const visibleRows = rows.slice(0, visibleCount);
  return { visibleRows, hiddenCount: rows.length - visibleRows.length };
}

export function ThreadLineageRowList(props: {
  readonly hiddenCount: number;
  readonly onShowMore: () => void;
  readonly children: ReactNode;
}) {
  const gt = useGT();
  const listRef = useRef<HTMLUListElement>(null);
  const showMore = () => {
    const exhausting = props.hiddenCount <= THREAD_LINEAGE_PAGE_COUNT;
    props.onShowMore();
    // The button unmounts on the final page; focus the list so focus isn't dropped.
    if (exhausting) listRef.current?.focus({ preventScroll: true });
  };

  return (
    <>
      {/* ScrollArea's max-height viewport measures badly inside this scrolling panel. */}
      <ul
        ref={listRef}
        tabIndex={-1}
        aria-label={gt("Related threads")}
        className="scrollbar-on-hover m-0 max-h-[13.5rem] list-none overflow-x-hidden overflow-y-auto p-0 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/70 has-data-workflow-expanded:max-h-[min(28rem,55dvh)]"
      >
        {props.children}
      </ul>
      {props.hiddenCount > 0 ? (
        <button
          type="button"
          onClick={showMore}
          className={`flex h-8 w-full cursor-pointer items-center rounded-lg ${THREAD_DETAILS_PANEL_ROW_CONTENT_CLASS} text-sm font-medium text-muted-foreground/70 hover:bg-black/[0.055] hover:text-foreground/80 dark:hover:bg-white/[0.075]`}
        >
          <PlusIcon aria-hidden className="size-4 shrink-0" />
          {gt("Show {count} more", {
            count: Math.min(props.hiddenCount, THREAD_LINEAGE_PAGE_COUNT),
          })}
        </button>
      ) : null}
    </>
  );
}

export function ThreadLineageGroup(props: {
  readonly label: string | null;
  readonly rows: ReadonlyArray<LineageRow>;
  readonly expanded: boolean;
  readonly children: (rows: ReadonlyArray<LineageRow>) => ReactNode;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(props.expanded);
  const [visibleCount, setVisibleCount] = useState(THREAD_LINEAGE_INITIAL_COUNT);
  const { visibleRows, hiddenCount } = resolveThreadLineageWindow(props.rows, visibleCount);
  const failedCount = props.rows.filter((row) => {
    const status = "remote" in row ? row.remote.status : row.edge.status;
    return status === "failed" || status === "error";
  }).length;
  if (props.rows.length === 0) return null;
  return (
    <div>
      {props.label ? (
        <ThreadDetailsControl aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          <BotIcon aria-hidden className={THREAD_DETAILS_PANEL_ICON_CLASS} />
          <span className={cn(THREAD_DETAILS_PANEL_LABEL_CLASS, "min-w-0 flex-1 truncate")}>
            {props.label}
          </span>
          {failedCount > 0 ? (
            <SectionHeaderStatus>
              {gt("{count} failed", { count: failedCount })}
            </SectionHeaderStatus>
          ) : null}
          {expanded ? null : (
            <span className="shrink-0 text-xs font-normal tabular-nums text-muted-foreground">
              {props.rows.length}
            </span>
          )}
          <ChevronDownIcon
            aria-hidden
            className={cn(
              THREAD_DETAILS_PANEL_CHEVRON_CLASS,
              "transition-transform",
              !expanded && "rotate-180 redesign:-rotate-90",
            )}
          />
        </ThreadDetailsControl>
      ) : null}
      {expanded ? (
        <ThreadLineageRowList
          hiddenCount={hiddenCount}
          onShowMore={() => setVisibleCount((count) => count + THREAD_LINEAGE_PAGE_COUNT)}
        >
          {props.children(visibleRows)}
        </ThreadLineageRowList>
      ) : null}
    </div>
  );
}

export interface LaunchedThreadRow {
  readonly ref: ScopedThreadRef;
  readonly title: string;
  readonly status: string | null;
}

export function LaunchedThreadGroup(props: {
  readonly rows: ReadonlyArray<LaunchedThreadRow>;
  readonly anyInstanceBadge: boolean;
  readonly onOpenThread: (ref: ScopedThreadRef) => void;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(true);
  const [visibleCount, setVisibleCount] = useState(THREAD_LINEAGE_INITIAL_COUNT);
  const { visibleRows, hiddenCount } = resolveThreadLineageWindow(props.rows, visibleCount);
  if (props.rows.length === 0) return null;
  return (
    <div>
      <CollapsibleSectionHeader expanded={expanded} onClick={() => setExpanded(!expanded)}>
        {gt("Launched")}
        {!expanded && ` (${props.rows.length})`}
      </CollapsibleSectionHeader>
      {expanded ? (
        <ThreadLineageRowList
          hiddenCount={hiddenCount}
          onShowMore={() => setVisibleCount((count) => count + THREAD_LINEAGE_PAGE_COUNT)}
        >
          {visibleRows.map((row) => (
            <li
              key={scopedThreadKey(row.ref)}
              className="group relative flex h-8 items-center rounded-lg"
            >
              <Tooltip>
                <TooltipTrigger
                  delay={200}
                  render={
                    <ThreadDetailsControl
                      size="sm"
                      variant="ghost"
                      part="row"
                      aria-label={gt("Open launched thread: {title}", { title: row.title })}
                      onClick={() => props.onOpenThread(row.ref)}
                    />
                  }
                >
                  <ThreadRelationshipIcon
                    anyInstanceBadge={props.anyInstanceBadge}
                    fallbackIcon={RocketIcon}
                    status={row.status}
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-left text-sm font-medium leading-4 text-foreground/85">
                      {row.title}
                    </span>
                  </span>
                  <ArrowRightIcon className="size-3 shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100" />
                  <span className="shrink-0 text-2xs text-muted-foreground">
                    {threadRelationshipStatusLabel(row.status)}
                  </span>
                </TooltipTrigger>
                <TooltipPopup side="left">{gt("Open launched thread in this chat")}</TooltipPopup>
              </Tooltip>
            </li>
          ))}
        </ThreadLineageRowList>
      ) : null}
    </div>
  );
}
