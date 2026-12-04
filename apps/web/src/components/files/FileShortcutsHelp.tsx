import { msg, useGT, useMessages } from "gt-react";
import { KeyboardIcon } from "~/components/solar";
import { useAtomValue } from "@effect/atom-react";

import { Button } from "~/components/ui/button";
import { Popover, PopoverPopup, PopoverTitle, PopoverTrigger } from "~/components/ui/popover";
import { Tooltip, TooltipPopup, TooltipTrigger } from "~/components/ui/tooltip";
import { isMacPlatform } from "~/lib/utils";
import { primaryServerKeybindingsAtom } from "~/state/server";

import { fileViewShortcutLabel, type FileViewCommand } from "./fileViewCommands";

const COMMAND_ROWS: ReadonlyArray<readonly [FileViewCommand, string]> = [
  ["files.find", msg("Search files, or find in the open file")],
  ["files.open", msg("Open the focused file")],
  ["files.pageDown", msg("Next page")],
  ["files.pageUp", msg("Previous page")],
  ["files.expandRecursive", msg("Open a folder and its subfolders")],
  ["files.collapseRecursive", msg("Close a folder and its subfolders")],
  ["files.expandAll", msg("Expand all folders")],
  ["files.collapseAll", msg("Collapse all folders")],
  ["files.goToLine", msg("Go to line")],
  ["files.toggleFocus", msg("Switch between the tree and the file")],
  ["files.revealInFileManager", msg("Reveal in the file manager")],
  ["files.refresh", msg("Refresh")],
  ["files.copyPath", msg("Copy full path")],
  ["files.copyRelativePath", msg("Copy relative path")],
  ["files.copyName", msg("Copy name")],
  ["files.copyContents", msg("Copy contents")],
];

function builtInRows(): ReadonlyArray<readonly [string, string]> {
  const mod = isMacPlatform(navigator.platform) ? "⌘" : "Ctrl+";
  return [
    [msg("Move between rows"), "↑ ↓ Home End"],
    [msg("Open or close a folder"), "→ ←"],
    [msg("Open a file or toggle a folder"), "Enter, Space"],
    [msg("Select a range or another row"), `Shift+↑↓, Shift-click, ${mod}click`],
    [msg("Search by typing a letter"), "a–z"],
  ];
}

/**
 * Lists the Files panel and file view shortcuts with their current keys, so a rebind
 * in Settings shows up here. Built-in tree keys are listed but are not rebindable.
 */
export function FileShortcutsHelp() {
  const gt = useGT();
  const m = useMessages();
  const keybindings = useAtomValue(primaryServerKeybindingsAtom);
  return (
    <Popover>
      <Tooltip>
        <TooltipTrigger
          render={
            <PopoverTrigger
              render={
                <Button
                  type="button"
                  variant="ghost-muted"
                  size="icon-xs"
                  aria-label={gt("File keyboard shortcuts")}
                />
              }
            />
          }
        >
          <KeyboardIcon className="size-3.5" />
        </TooltipTrigger>
        <TooltipPopup>{gt("Keyboard shortcuts")}</TooltipPopup>
      </Tooltip>
      <PopoverPopup width="md" padding="compact" align="end">
        <PopoverTitle className="mb-2">{gt("File shortcuts")}</PopoverTitle>
        <dl
          className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1 text-xs"
          aria-label={gt("File shortcuts")}
        >
          {builtInRows().map(([label, keys]) => (
            <div key={label} className="contents">
              <dt className="text-muted-foreground">{m(label)}</dt>
              <dd className="font-medium">{keys}</dd>
            </div>
          ))}
          {COMMAND_ROWS.map(([command, label]) => (
            <div key={command} className="contents" data-command={command}>
              <dt className="text-muted-foreground">{m(label)}</dt>
              <dd className="font-medium">
                {fileViewShortcutLabel(keybindings, command) ?? gt("Not set")}
              </dd>
            </div>
          ))}
        </dl>
      </PopoverPopup>
    </Popover>
  );
}
