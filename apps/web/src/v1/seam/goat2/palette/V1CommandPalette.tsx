// GOAT 2 seam (G20): Single app-root mount of GOAT 1's verbatim lifted CommandPalette (@916b5ccc1b2).
import { useEffect, useLayoutEffect, useRef } from "react";
import { CommandPalette } from "../../../components/CommandPalette";
import { subscribePanelMenuAction } from "../../../lib/panelMenuActions";
import { V1Boundary } from "../../V1Boundary.tsx";
import { installPalettePort, type PaletteHostPort } from "./palettePort.ts";

export type V1CommandPaletteProps = PaletteHostPort;

export function V1CommandPalette(props: V1CommandPaletteProps) {
  const latestRef = useRef<PaletteHostPort>(props);
  latestRef.current = props;

  // Keep a stable object identity while reactive fields are unchanged,
  // and update synchronously via useLayoutEffect so consumers subscribed to usePalettePort() see the port on render 1.
  const nextSnapshot: PaletteHostPort = {
    browse: (partialPath, cwd) => latestRef.current.browse(partialPath, cwd),
    openProjectFolder: (workspaceRoot) => latestRef.current.openProjectFolder(workspaceRoot),
    cards: () => latestRef.current.cards(),
    openThread: (threadId) => latestRef.current.openThread(threadId),
    openNewThread: () => latestRef.current.openNewThread(),
    openBot: (botId) => latestRef.current.openBot(botId),
    projectsUnavailable: () => latestRef.current.projectsUnavailable(),
    searcher: props.searcher,
    connected: props.connected,
    bots: props.bots,
    cwd: props.cwd ?? null,
    activeThreadId: props.activeThreadId ?? null,
    ...(props.onToggleSidebar ? { onToggleSidebar: () => latestRef.current.onToggleSidebar?.() } : {}),
    ...(props.onToggleRightPanel ? { onToggleRightPanel: () => latestRef.current.onToggleRightPanel?.() } : {}),
    ...(props.onToggleDiff ? { onToggleDiff: () => latestRef.current.onToggleDiff?.() } : {}),
  };

  useLayoutEffect(() => {
    installPalettePort(nextSnapshot);
  }, [props.connected, props.searcher, props.bots, props.cwd, props.activeThreadId]);

  useEffect(() => {
    const offPanel = subscribePanelMenuAction((action) => {
      if (action === "rightPanel.toggle") {
        latestRef.current.onToggleRightPanel?.();
      }
    });
    return () => {
      offPanel();
      installPalettePort(null);
    };
  }, []);

  return (
    <V1Boundary data-command-palette-root="" style={{ display: "contents" }}>
      <CommandPalette>{null}</CommandPalette>
    </V1Boundary>
  );
}
