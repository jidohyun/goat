import type { EnvironmentId, ScopedThreadRef } from "@goat/contracts";
import { mediaFileReference } from "@goat/client-runtime/media-reference";
import { useGT } from "gt-react";
import { useEffect, useRef, useState } from "react";

import { useAssetUrlRefresh, useAssetUrlState } from "~/assets/assetUrls";
import { MediaActions, type MediaActionSource } from "~/components/media/MediaActions";
import { MediaImagePreview } from "~/components/media/MediaImagePreview";
import { MediaVideoPlayer } from "~/components/media/MediaVideoPlayer";
import { usePreparedConnection } from "~/state/session";

import { AudioPreview } from "./AudioPreview";
import { FileSurfaceFailure, FileSurfaceLoading } from "./fileSurfaceChrome";
import {
  refreshedRevision,
  workspaceAssetResource,
  workspaceMediaPreviewUrl,
  workspacePreviewAssetResource,
} from "./filePreviewMode";

export function WorkspaceImagePreview(props: {
  readonly environmentId: EnvironmentId;
  readonly threadRef: ScopedThreadRef;
  readonly draft: boolean;
  readonly absolutePath: string;
  readonly workspaceRoot: string;
  readonly alt: string;
  readonly workspaceMutationId: string | null;
  readonly refreshRequestId: number;
}) {
  const resource = workspacePreviewAssetResource({
    threadRef: props.threadRef,
    draft: props.draft,
    workspaceRoot: props.workspaceRoot,
    absolutePath: props.absolutePath,
  });
  const assetUrl = useAssetUrlState(
    props.environmentId,
    resource,
    refreshedRevision(props.workspaceMutationId, props.refreshRequestId),
  );
  const refreshAssetUrl = useAssetUrlRefresh(props.environmentId, resource);
  const connection = usePreparedConnection(props.environmentId);
  const wasDisconnected = useRef(false);
  const [retryId, setRetryId] = useState(0);
  useEffect(() => {
    if (connection._tag === "None") {
      wasDisconnected.current = true;
    } else if (wasDisconnected.current) {
      wasDisconnected.current = false;
      void refreshAssetUrl()
        .then(() => {
          setRetryId((current) => current + 1);
        })
        .catch(() => undefined);
    }
  }, [connection._tag, refreshAssetUrl]);
  const imageUrl =
    assetUrl._tag === "Success"
      ? workspaceMediaPreviewUrl(
          assetUrl.url,
          props.workspaceMutationId,
          `${props.refreshRequestId}-${retryId}`,
        )
      : null;
  const actionsSource: MediaActionSource = {
    kind: "image",
    name: props.alt,
    src: imageUrl,
    reference: mediaFileReference(props.absolutePath, props.workspaceRoot),
    asset: { environmentId: props.environmentId, resource },
  };

  return (
    <MediaActions source={actionsSource}>
      <div className="flex min-h-0 flex-1">
        <MediaImagePreview
          src={imageUrl}
          name={props.alt}
          sourceFailed={assetUrl._tag === "Failure"}
          onRetry={async () => {
            await refreshAssetUrl();
            setRetryId((current) => current + 1);
          }}
        />
      </div>
    </MediaActions>
  );
}

export function WorkspaceVideoPreview(props: {
  readonly environmentId: EnvironmentId;
  readonly threadRef: ScopedThreadRef;
  readonly draft: boolean;
  readonly absolutePath: string;
  readonly workspaceRoot: string;
  readonly name: string;
  readonly workspaceMutationId: string | null;
  readonly refreshRequestId: number;
}) {
  const resource = workspaceAssetResource({
    kind: "media-file",
    threadRef: props.threadRef,
    draft: props.draft,
    workspaceRoot: props.workspaceRoot,
    absolutePath: props.absolutePath,
  });
  const assetUrl = useAssetUrlState(
    props.environmentId,
    resource,
    refreshedRevision(props.workspaceMutationId, props.refreshRequestId),
  );
  const refreshAssetUrl = useAssetUrlRefresh(props.environmentId, resource);
  // Servers that report the file's revision let an unchanged file stay loaded; older ones
  // only offer the workspace mutation, which changes after every command.
  const fileRevision = assetUrl._tag === "Success" ? assetUrl.fileRevision : undefined;
  const revision = fileRevision ?? props.workspaceMutationId;
  const latestUrl =
    assetUrl._tag === "Success"
      ? workspaceMediaPreviewUrl(assetUrl.url, revision, props.refreshRequestId)
      : null;

  return (
    <div className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-4">
      <MediaVideoPlayer
        src={latestUrl}
        sourceFailed={assetUrl._tag === "Failure"}
        label={props.name}
        revision={refreshedRevision(revision, props.refreshRequestId)}
        preload="metadata"
        className="flex h-full min-h-0 w-full max-w-5xl items-center justify-center"
        onRetry={refreshAssetUrl}
        actionsSource={{
          kind: "video",
          name: props.name,
          src: latestUrl,
          reference: mediaFileReference(props.absolutePath, props.workspaceRoot),
          asset: { environmentId: props.environmentId, resource },
        }}
      />
    </div>
  );
}

export function WorkspaceAudioPreview(props: {
  readonly environmentId: EnvironmentId;
  readonly threadRef: ScopedThreadRef;
  readonly draft: boolean;
  readonly absolutePath: string;
  readonly workspaceRoot: string;
  readonly name: string;
  readonly workspaceMutationId: string | null;
  readonly refreshRequestId: number;
}) {
  const gt = useGT();
  const resource = workspaceAssetResource({
    kind: "media-file",
    threadRef: props.threadRef,
    draft: props.draft,
    workspaceRoot: props.workspaceRoot,
    absolutePath: props.absolutePath,
  });
  const assetUrl = useAssetUrlState(
    props.environmentId,
    resource,
    refreshedRevision(props.workspaceMutationId, props.refreshRequestId),
  );
  const refreshAssetUrl = useAssetUrlRefresh(props.environmentId, resource);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  // Servers that report the file's revision let an unchanged file stay loaded; older ones
  // only offer the workspace mutation, which changes after every command.
  const fileRevision = assetUrl._tag === "Success" ? assetUrl.fileRevision : undefined;
  const revision = fileRevision ?? props.workspaceMutationId;
  const url =
    assetUrl._tag === "Success"
      ? workspaceMediaPreviewUrl(assetUrl.url, revision, props.refreshRequestId)
      : null;
  if (assetUrl._tag === "Failure" || (url !== null && failedUrl === url)) {
    return (
      <FileSurfaceFailure
        message={gt("Unable to load audio.")}
        onRetry={() => {
          setFailedUrl(null);
          void refreshAssetUrl().catch(() => undefined);
        }}
      />
    );
  }
  if (url === null) return <FileSurfaceLoading />;
  return (
    <AudioPreview
      src={url}
      name={props.name}
      revision={revision}
      onError={() => setFailedUrl(url)}
    />
  );
}
