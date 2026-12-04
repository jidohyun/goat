import { useGT } from "gt-react";
import { PlusIcon } from "~/components/solar";

export function SidebarEmptyState(props: {
  hasProjects: boolean;
  scopeCount: number;
  scopeName: string | undefined;
  hasSettled: boolean;
  onAddProject: () => void;
  onShowAll: () => void;
}) {
  const gt = useGT();
  const buttonClass =
    "inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-sidebar-border px-2.5 py-1 text-2xs font-medium text-sidebar-muted-foreground transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground";
  return (
    <div className="flex flex-col items-center gap-2 px-2 py-6 text-center text-xs text-muted-foreground/60">
      {!props.hasProjects ? (
        <>
          <span>{gt("No projects yet")}</span>
          <button type="button" onClick={props.onAddProject} className={buttonClass}>
            <PlusIcon className="-mx-0.5 size-3" /> {gt("Add project")}
          </button>
        </>
      ) : props.scopeCount > 0 ? (
        <>
          <span>
            {props.hasSettled
              ? props.scopeCount > 1
                ? gt("No active threads in these projects")
                : gt("No active threads in {project}", { project: props.scopeName ?? "" })
              : props.scopeCount > 1
                ? gt("No threads in these projects yet")
                : gt("No threads in {project} yet", { project: props.scopeName ?? "" })}
          </span>
          <button type="button" onClick={props.onShowAll} className={buttonClass}>
            {gt("Show all projects")}
          </button>
        </>
      ) : (
        gt("No threads yet")
      )}
    </div>
  );
}
