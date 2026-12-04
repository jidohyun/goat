import { BRAND_CHANNEL_LABEL, type BrandChannel } from "@goat/shared/brandChannels";

import { cn } from "../../lib/utils";

export function BrandChannelPill({ channel }: { channel: BrandChannel }) {
  if (channel === "stable") return null;
  return (
    <span
      data-environment-identification="pill"
      className={cn(
        "inline-flex h-5 items-center text-2xs font-medium",
        channel === "dev" ? "text-channel-dev" : "text-channel-nightly",
      )}
    >
      {BRAND_CHANNEL_LABEL[channel]}
    </span>
  );
}
