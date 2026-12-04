import { T, useGT, Var } from "gt-react";
import type { OrchestrationV2PendingBackgroundTask } from "@goat/contracts";
import { backgroundWorkHoldsCompletion } from "@goat/shared/orchestrationV2PendingBackgroundWork";
import { useFormattingLocale } from "../../i18n/I18nProvider";
import { Button } from "../ui/button";
import {
  Dialog,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
  DialogTrigger,
} from "../ui/dialog";
import { ShellCommandBlock } from "./ShellCommandBlock";

export function BackgroundWorkDetails({
  tasks,
}: {
  readonly tasks: ReadonlyArray<OrchestrationV2PendingBackgroundTask>;
}) {
  const gt = useGT();
  const locale = useFormattingLocale();
  return (
    <Dialog>
      <DialogTrigger render={<Button size="xs" variant="ghost" />}>{gt("Details")}</DialogTrigger>
      <DialogPopup>
        <DialogHeader>
          <DialogTitle>{gt("Background work")}</DialogTitle>
        </DialogHeader>
        <DialogPanel>
          <div className="space-y-5">
            {tasks.map((task) => (
              <section key={task.taskId} className="space-y-2 text-sm">
                <h3 className="font-medium">
                  {task.description && task.description !== task.command
                    ? task.description
                    : task.command
                      ? gt("Command")
                      : task.kind.replaceAll("_", " ")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {backgroundWorkHoldsCompletion([task]) ? gt("Waiting") : gt("Running")}
                </p>
                {task.startedAt ? (
                  <p className="text-xs text-muted-foreground">
                    <T>
                      Started{" "}
                      <time dateTime={task.startedAt}>
                        <Var>{new Date(task.startedAt).toLocaleString(locale)}</Var>
                      </time>
                    </T>
                  </p>
                ) : null}
                {task.command ? (
                  <div className="rounded-md border border-border bg-muted/20 p-3 font-mono text-xs whitespace-pre-wrap break-words">
                    <ShellCommandBlock command={task.command} />
                  </div>
                ) : null}
              </section>
            ))}
          </div>
        </DialogPanel>
      </DialogPopup>
    </Dialog>
  );
}
