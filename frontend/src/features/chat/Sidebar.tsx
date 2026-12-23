import { useRef, useState } from "react";
import { FolderOpen, Hash, Lock, LogOut, Mail, Menu, Plus, Radio, Settings } from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { cn } from "@/lib/cn";
import { useChatStore } from "@/stores/chatStore";
import type { Channel, VoicePresenceSnapshot, Workspace } from "@/types";
import { Avatar } from "@/components/ui/avatar";
import { Badge } from "@/components/ui/badge";
import { EntityItem, ItemGroup, ItemRow } from "@/components/ui/item";
import { IconButton } from "@/components/ui/icon-button";
import { controlIconClasses, controlTextClasses } from "@/components/ui/control-size";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { NewDmDialog } from "./NewDmDialog";
import { NewChannelDialog } from "./NewChannelDialog";
import { WorkspaceSettingsDialog } from "./WorkspaceSettingsDialog";
import { useShallow } from "zustand/react/shallow";
import { CHANNEL_FEATURE_VOICE, hasChannelFeature } from "./channelFeatures";
import { useContextSurface, type ContextAction } from "@/components/ui/context-actions";
import { createTagContextAction } from "@/features/tags/tagContextAction";
import { TagPickerDialog } from "@/features/tags/TagPickerDialog";
import { tagTone } from "@/features/tags/TagList";
import { useEntityTags } from "@/features/tags/useEntityTags";
import type { Tag } from "@/api/tags";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { leaveChannel } from "@/api/channels";

interface ChannelItemProps {
  channel: Channel;
  selected: boolean;
  onClick: () => void;
  voicePresence?: VoicePresenceSnapshot;
  tags?: Tag[];
  onSettings?: () => void;
  onLeave?: () => void;
}

function ChannelItem({ channel, selected, onClick, voicePresence, tags = [], onSettings, onLeave }: ChannelItemProps) {
  const surfaceRef = useRef<HTMLDivElement>(null);
  const voiceEnabled = hasChannelFeature(channel, CHANNEL_FEATURE_VOICE);
  const participants = voicePresence?.participants ?? [];
  const mentionLabel = `${channel.mention_count} unread mention${channel.mention_count === 1 ? "" : "s"}`;
  const unread = (channel.mention_count ?? 0) > 0 ? (
    <UnreadBadge
      title={mentionLabel}
      aria-label={mentionLabel}
      tone="mention"
      contentSize="regular"
    >
      @{channel.mention_count}
    </UnreadBadge>
  ) : (channel.unread_count ?? 0) > 0 ? (
    <UnreadBadge contentSize="regular" title={`${channel.unread_count} unread messages`} aria-label={`${channel.unread_count} unread messages`}>
      {channel.unread_count}
    </UnreadBadge>
  ) : null;
  const [tagTargetUri, setTagTargetUri] = useState<string | null>(null);
  const contextSurface = useContextSurface({
    surfaceRef,
    actions: () => [
      { id: "open", label: "Open", icon: <FolderOpen className="h-4 w-4" />, run: onClick },
      createTagContextAction(`cheers:channel/${channel.channel_id}`, setTagTargetUri),
      ...(onSettings ? [{ id: "settings", label: "Channel settings", icon: <Settings className="h-4 w-4" />, group: "secondary", run: onSettings } satisfies ContextAction] : []),
      ...(onLeave ? [{ id: "leave", label: "Leave channel", icon: <LogOut className="h-4 w-4" />, group: "danger", run: onLeave } satisfies ContextAction] : []),
    ],
  });
  return (
    // Context-menu gestures are delegated to the semantic ItemRow button.
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <div
      ref={surfaceRef}
      role="group"
      onContextMenu={contextSurface.onContextMenu}
      onKeyDown={contextSurface.onKeyDown}
      onPointerDown={contextSurface.onPointerDown}
      onPointerMove={contextSurface.onPointerMove}
      onPointerUp={contextSurface.onPointerUp}
      onPointerCancel={contextSurface.onPointerCancel}
      onPointerLeave={contextSurface.onPointerLeave}
      onClickCapture={contextSurface.onClickCapture}
    >
      <ItemGroup>
      <ItemRow
        kind="navigation"
        onClick={onClick}
        selected={selected}
        title={
          <span className={cn("truncate", channel.is_member === false && "opacity-50")}>
            {channel.name}
          </span>
        }
        leading={
          channel.avatar_url ? (
            <Avatar name={channel.name} src={channel.avatar_url} id={channel.channel_id} size="small" />
          ) : channel.type === "dm" ? (
            <Avatar name={channel.name} id={channel.channel_id} size="small" />
          ) : (
            <span className={cn("flex h-5 w-5 shrink-0 items-center justify-center transition-colors", !selected && "text-content-muted/70")}>
              {channel.type === "private"
                ? <Lock className="h-3.5 w-3.5" aria-hidden="true" />
                : <Hash className="h-3.5 w-3.5" aria-hidden="true" />}
            </span>
          )
        }
        status={voiceEnabled ? (
          <span className={cn(controlTextClasses.compact, "inline-flex items-center gap-1 tabular-nums", participants.length > 0 ? "text-success-400" : "text-content-muted")}>
            <Radio className="h-3.5 w-3.5" />
            {participants.length > 0 ? participants.length : null}
          </span>
        ) : undefined}
        criticalStatus={unread}
        trailing={tags.length > 0 ? (
          <Badge
            tone={tagTone(tags[0].color)}
            indicator
            className="max-w-28"
            title={tags.map((tag) => tag.name).join(", ")}
            aria-label={`Tags: ${tags.map((tag) => tag.name).join(", ")}`}
          >
            {tags[0].name}{tags.length > 1 ? ` +${tags.length - 1}` : ""}
          </Badge>
        ) : undefined}
        className={cn(
          "border-b-0 transition-all duration-100",
          !selected && "hover:bg-control/30"
        )}
      />
      {voiceEnabled && participants.length > 0 && (
        <div className="space-y-1 pb-1 pl-7 pr-1">
          {participants.map((participant) => (
            <EntityItem
              key={participant.user_id}
              containerRole="presentation"
              presentationLevel="minimal"
              controlSize="compact"
              title={participant.display_name}
              leading={<Avatar
                name={participant.display_name}
                src={participant.avatar_url}
                id={participant.user_id}
                size="small"
                online
              />}
              criticalStatus={<span className="sr-only">Online</span>}
              className="border-b-0"
            />
          ))}
        </div>
      )}
      </ItemGroup>
      {tagTargetUri && (
        <TagPickerDialog
          targetUri={tagTargetUri}
          title="Tag channel"
          workspaceId={channel.workspace_id}
          onClose={() => setTagTargetUri(null)}
        />
      )}
    </div>
  );
}

interface Props {
  workspace?: Workspace;
  /** Mobile: opens the workspace/nav drawer (renders a hamburger in the header). */
  onOpenNav?: () => void;
  /** Mobile: notified after a channel is picked so the layout can push the chat screen. */
  onChannelSelected?: () => void;
}

export function Sidebar({ workspace, onOpenNav, onChannelSelected }: Props) {
  const {
    channels,
    selectedChannelId,
    selectChannel,
    selectedWorkspaceId,
    voicePresenceByChannel,
    setChannels,
    requestChannelSettings,
  } = useChatStore(
    useShallow((state) => ({
      channels: state.channels,
      selectedChannelId: state.selectedChannelId,
      selectChannel: state.selectChannel,
      selectedWorkspaceId: state.selectedWorkspaceId,
      voicePresenceByChannel: state.voicePresenceByChannel,
      setChannels: state.setChannels,
      requestChannelSettings: state.requestChannelSettings,
    })),
  );
  const [dmOpen, setDmOpen] = useState(false);
  const [channelOpen, setChannelOpen] = useState(false);
  const [wsSettingsOpen, setWsSettingsOpen] = useState(false);
  const [leaveTarget, setLeaveTarget] = useState<Channel | null>(null);
  const [leaving, setLeaving] = useState(false);
  // Only team workspaces have a settings panel (the personal workspace isn't managed).
  const canOpenSettings = !!workspace && workspace.kind !== "personal";
  // DMs are consolidated into the personal workspace; team workspaces list only
  // their own channels.
  const isPersonal = workspace?.kind === "personal";

  const publicChannels = channels.filter(
    (c) => c.type !== "dm" && c.type !== "private"
  );
  const privateChannels = channels.filter((c) => c.type === "private");
  const dms = channels.filter((c) => c.type === "dm");
  const channelTags = useEntityTags(channels.map((c) => `cheers:channel/${c.channel_id}`));

  // Selecting a channel also notifies the mobile layout (push the chat screen).
  const pick = (id: string) => {
    selectChannel(id);
    onChannelSelected?.();
  };
  const openSettings = (channel: Channel) => {
    pick(channel.channel_id);
    requestChannelSettings(channel.channel_id);
  };
  const confirmLeave = async () => {
    if (!leaveTarget) return;
    setLeaving(true);
    try {
      await leaveChannel(leaveTarget.channel_id);
      setChannels(channels.filter((channel) => channel.channel_id !== leaveTarget.channel_id));
      if (selectedChannelId === leaveTarget.channel_id) selectChannel(null);
      toast.success(`Left ${leaveTarget.name}`);
      setLeaveTarget(null);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Failed to leave channel");
    } finally {
      setLeaving(false);
    }
  };

  return (
    <div className="w-60 max-md:w-full max-md:flex-1 max-md:min-w-0 bg-sidebar border-r border-control/80 flex flex-col shrink-0">
      {/* Workspace header with editorial typography and channel action */}
      <div className="flex h-11 shrink-0 items-center justify-between border-b border-control/80 px-3">
        {onOpenNav && (
          <IconButton
            onClick={onOpenNav}
            label="Open navigation"
            title="Workspaces & navigation"
            controlSize="comfortable"
            className="-ml-2 mr-1"
          >
            <Menu className={controlIconClasses.comfortable} />
          </IconButton>
        )}
        <span className="min-w-0 flex-1 truncate font-utility text-regular font-semibold tracking-tight text-content-strong">
          {workspace?.name ?? "Workspace"}
        </span>
        <div className="ml-1 flex shrink-0 items-center gap-1">
          {canOpenSettings && (
            <IconButton
              controlSize="compact"
              onClick={() => setWsSettingsOpen(true)}
              label="Workspace settings"
              title="Workspace settings"
            >
              <Settings className={controlIconClasses.compact} />
            </IconButton>
          )}
          <IconButton
            controlSize="compact"
            onClick={() => setChannelOpen(true)}
            label="New channel"
            title="New channel"
          >
            <Plus className={controlIconClasses.compact} />
          </IconButton>
        </div>
      </div>

      {/* Channel and DM list */}
      <div className="flex-1 space-y-1 overflow-y-auto overscroll-contain px-2 py-2 max-md:pb-[calc(0.75rem+env(safe-area-inset-bottom))]">
        {/* Public channels */}
        <div className="space-y-1">
          {publicChannels.map((ch) => (
            <ChannelItem
              key={ch.channel_id}
              channel={ch}
              selected={selectedChannelId === ch.channel_id}
              onClick={() => pick(ch.channel_id)}
              voicePresence={voicePresenceByChannel[ch.channel_id]}
              tags={channelTags[`cheers:channel/${ch.channel_id}`]}
              onSettings={() => openSettings(ch)}
              onLeave={ch.is_member === false ? undefined : () => setLeaveTarget(ch)}
            />
          ))}
        </div>

        {/* Private channels */}
        {privateChannels.length > 0 && (
          <div className="space-y-1 pt-1">
            {privateChannels.map((ch) => (
              <ChannelItem
                key={ch.channel_id}
                channel={ch}
                selected={selectedChannelId === ch.channel_id}
                onClick={() => pick(ch.channel_id)}
                voicePresence={voicePresenceByChannel[ch.channel_id]}
                tags={channelTags[`cheers:channel/${ch.channel_id}`]}
                onSettings={() => openSettings(ch)}
                onLeave={() => setLeaveTarget(ch)}
              />
            ))}
          </div>
        )}

        {/* Direct messages: divided by a graphic hairline divider with mail icon and add action */}
        {isPersonal && (
          <>
            <div
              className="relative my-2 flex items-center justify-between px-1 py-1"
              role="separator"
              aria-label="Direct messages"
            >
              <div className="flex-1 border-t border-control/80" />
              <span className="mx-2 flex items-center text-content-muted/60" title="Direct messages">
                <Mail className="h-3.5 w-3.5" aria-hidden="true" />
              </span>
              <div className="flex-1 border-t border-control/80" />
              <IconButton
                controlSize="compact"
                label="New direct message"
                title="New direct message"
                onClick={() => setDmOpen(true)}
                className="ml-1 text-content-primary hover:text-content-strong hover:bg-control-hover active:bg-control-active shrink-0"
              >
                <Plus className={controlIconClasses.compact} />
              </IconButton>
            </div>

            <div className="space-y-1">
              {dms.map((ch) => (
                <ChannelItem
                  key={ch.channel_id}
                  channel={{ ...ch, name: ch.peer_name || ch.name || "Direct Message" }}
                  selected={selectedChannelId === ch.channel_id}
                  tags={channelTags[`cheers:channel/${ch.channel_id}`]}
                  onClick={() => pick(ch.channel_id)}
                />
              ))}
            </div>
          </>
        )}
      </div>
      {dmOpen && (
        <NewDmDialog onClose={() => setDmOpen(false)} onPicked={onChannelSelected} />
      )}
      {channelOpen && selectedWorkspaceId && (
        <NewChannelDialog
          workspaceId={selectedWorkspaceId}
          onClose={() => setChannelOpen(false)}
          onPicked={onChannelSelected}
        />
      )}
      {wsSettingsOpen && workspace && (
        <WorkspaceSettingsDialog
          workspace={workspace}
          onClose={() => setWsSettingsOpen(false)}
        />
      )}
      {leaveTarget && (
        <ConfirmDialog
          title="Leave channel?"
          confirmAction="leave"
          confirmLabel="Leave channel"
          busy={leaving}
          onConfirm={() => void confirmLeave()}
          onClose={() => !leaving && setLeaveTarget(null)}
        >
          You will leave <strong className="text-content-primary">{leaveTarget.name}</strong> and it will be removed from this sidebar.
        </ConfirmDialog>
      )}
    </div>
  );
}
