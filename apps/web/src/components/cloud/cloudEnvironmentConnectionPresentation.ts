import { msg } from "gt-react";
import {
  connectionStatusText,
  type EnvironmentConnectionPresentation,
} from "@goat/client-runtime/connection";

export interface SavedCloudEnvironmentConnectionPresentation {
  readonly buttonLabel: string;
  readonly statusText: string;
  readonly tone: "connected" | "connecting" | "error" | "idle";
}

export function presentSavedCloudEnvironmentConnection(
  connection: EnvironmentConnectionPresentation,
): SavedCloudEnvironmentConnectionPresentation {
  switch (connection.phase) {
    case "connected":
      return {
        buttonLabel: msg("Connected"),
        statusText: connectionStatusText(connection),
        tone: "connected",
      };
    case "connecting":
      return {
        buttonLabel: msg("Connecting…"),
        statusText: connectionStatusText(connection),
        tone: "connecting",
      };
    case "reconnecting":
      // A host that is away (asleep, off the network) reads as idle: it is
      // expected, retries on its own, and must not animate for hours.
      if (connection.unreachable)
        return {
          buttonLabel: msg("Unreachable"),
          statusText: connectionStatusText(connection),
          tone: "idle",
        };
      return {
        buttonLabel: msg("Reconnecting…"),
        statusText: connectionStatusText(connection),
        tone: "connecting",
      };
    case "unsupported":
      return {
        buttonLabel: msg("Client not supported"),
        statusText: connectionStatusText(connection),
        tone: "idle",
      };
    case "error":
      return {
        buttonLabel: msg("Connection failed"),
        statusText: connectionStatusText(connection),
        tone: "error",
      };
    case "offline":
      return {
        buttonLabel: msg("Offline"),
        statusText: connectionStatusText(connection),
        tone: "idle",
      };
    case "available":
      return {
        buttonLabel: msg("Not connected"),
        statusText: connectionStatusText(connection),
        tone: "idle",
      };
  }
}
