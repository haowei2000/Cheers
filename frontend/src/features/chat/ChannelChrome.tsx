import type { ReactNode } from "react";
import { ArrowLeft, Hash, Mail } from "@/components/icons/actions/action-icons";
import { Button as UiButton } from "@/components/ui/button";
import { ControlSizeProvider } from "@/components/ui/control-size";
import { WindowChromeActions } from "@/features/desktop/WindowChromeActions";
import { useWindowChromePlacement } from "@/features/desktop/WindowChromeContext";
import { ChannelHeaderSlot } from "./extensions/ChannelHeaderSlot";
import { VoiceToolbarHost } from "./VoiceRoomToolbar";

export function ChannelChrome({
  title,
  purpose,
  isDm,
  sidebarToggle,
  onBack,
  actions,
  channelId,
  panelNavigation,
  isVoiceChannel = false,
}: {
  title: string;
  purpose?: string | null;
  isDm: boolean;
  sidebarToggle?: ReactNode;
  onBack?: () => void;
  actions: ReactNode;
  channelId?: string;
  panelNavigation?: ReactNode;
  isVoiceChannel?: boolean;
}) {
  const placement = useWindowChromePlacement();

  if (placement === "window") {
    return <WindowChromeActions>{isVoiceChannel && <VoiceToolbarHost />}{panelNavigation}{actions}</WindowChromeActions>;
  }

  return (
    <ControlSizeProvider size="regular">
    <div className="relative z-30 flex h-11 shrink-0 items-center gap-3 bg-panel px-4 max-md:gap-1 max-md:px-2">
      {sidebarToggle && <div className="-ml-1 mr-1">{sidebarToggle}</div>}
      {onBack && (
        <UiButton
          variant="ghost"
          onClick={onBack}
          title="Back to channels"
          aria-label="Back to channels"
          content="icon"
          controlSize="regular"
          className="-ml-1 flex shrink-0 items-center justify-center rounded-sm text-content-primary hover:bg-zinc-800 hover:text-content-strong md:hidden"
        >
          <ArrowLeft className="h-5 w-5" aria-hidden="true" />
        </UiButton>
      )}
      {isDm ? (
        <Mail className="h-4 w-4 shrink-0 text-content-muted max-md:hidden" aria-hidden="true" />
      ) : (
        <Hash className="h-4 w-4 shrink-0 text-content-muted max-md:hidden" aria-hidden="true" />
      )}
      <div className="flex min-w-0 items-baseline gap-2">
        <span className="min-w-0 truncate font-utility text-regular font-semibold tracking-tight text-content-strong max-md:pl-1">
          {title}
        </span>
      </div>
      {isVoiceChannel && <VoiceToolbarHost />}
      {!panelNavigation && purpose && (
        <div className="hidden min-w-0 items-center gap-2 pl-1 md:flex">
          <span className="select-none font-utility text-content-muted/40" aria-hidden="true">—</span>
          <span className="truncate font-reading text-compact italic text-content-muted">{purpose}</span>
        </div>
      )}
      {channelId && <ChannelHeaderSlot channelId={channelId} />}
      <div className="min-w-0 flex-1" />
      {panelNavigation && <div data-channel-panel-tabs="" className="min-w-0 shrink overflow-hidden">{panelNavigation}</div>}
      {actions}
    </div>
    </ControlSizeProvider>
  );
}
