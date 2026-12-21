import { Input as UiInput } from "@/components/ui/input";
import { HelpLabel } from "@/components/ui/help-text";
import { Select as UiSelect } from "@/components/ui/select";
import { useEffect, useMemo, useRef, useState } from "react";
import toast from "react-hot-toast";
import { AlertTriangle, Bug, ClipboardList, Code2, Hash, Layers, Link2, Loader2, LogOut, MessageSquare, Mic, MicOff, Plus, Rocket, Settings, ShieldAlert, ShieldCheck, Sparkles, Trash2, Users, Wrench } from "@/components/icons/actions/action-icons";
import { Badge } from "@/components/ui/badge";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import {
  createActivityStackType,
  deleteActivityStackType,
  listActivityStacks,
  type ActivityStackType,
} from "@/api/activityStacks";
import { FloatPage } from "@/components/ui/float-page";
import { SectionNav, type SectionNavItem } from "@/components/ui/section-nav";
import { SettingsSection } from "@/components/ui/settings-card";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import { Button } from "@/components/ui/button";
import { Avatar } from "@/components/ui/avatar";
import { EntityItem, OperationsItem } from "@/components/ui/item";
import { IconButton } from "@/components/ui/icon-button";
import { controlIconClasses } from "@/components/ui/control-size";
import { cn } from "@/lib/cn";
import {
  CollectionDeleteItem,
  CollectionEmptyItem,
  CollectionManager,
  CollectionPickerItem,
  type CollectionMode,
} from "@/components/ui/collection-manager";
import { AvatarUpload } from "@/components/ui/AvatarUpload";
import { uploadChannelAvatar } from "@/api/avatars";
import {
  listChannelMembers,
  addChannelMember,
  removeChannelMember,
  updateChannel,
  deleteChannel,
  leaveChannel,
  setChannelMemberRole,
  searchInvitable,
  type InvitableItem,
  enableChannelFeature,
  disableChannelFeature,
} from "@/api/channels";

const CHANNEL_ROLES = ["owner", "admin", "member", "readonly"] as const;
// Bots can never own/administer a channel — the backend rejects those roles.
const BOT_ROLES = ["member", "readonly"] as const;
// Human labels for the raw role constants — the wire value stays raw, only the
// visible option text changes.
const ROLE_LABELS: Record<string, string> = {
  owner: "Owner",
  admin: "Admin",
  member: "Member",
  readonly: "Read-only",
};
import { useChatStore } from "@/stores/chatStore";
import { useAuthStore, useIsAdmin } from "@/stores/authStore";
import { InviteLinksSection } from "./InviteLinksSection";
import type { Channel, MemberItem } from "@/types";
import { TaskClaimSettings } from "./TaskClaimSettings";
import type { ConversationMode } from "./ConversationModePicker";
import { CHANNEL_FEATURE_VOICE, hasChannelFeature } from "./channelFeatures";

// Channel admin panel: rename/purpose, member list (add/remove members — users
// AND bots, invited alike), and delete. Management controls are gated on the
// caller being an owner/admin of the channel (or a global admin); the backend
// enforces the same.
export function ChannelSettingsDialog({
  channel,
  onClose,
}: {
  channel: Channel;
  onClose: () => void;
}) {
  const me = useAuthStore((s) => s.user);
  const globalAdmin = useIsAdmin();
  const patchChannel = useChatStore((s) => s.patchChannel);
  const channels = useChatStore((s) => s.channels);
  const setChannels = useChatStore((s) => s.setChannels);
  const selectChannel = useChatStore((s) => s.selectChannel);

  const [name, setName] = useState(channel.name);
  const [purpose, setPurpose] = useState(channel.purpose ?? "");
  const [conversationMode, setConversationMode] = useState<ConversationMode>(
    channel.conversation_mode ?? "chat",
  );
  const [savedMeta, setSavedMeta] = useState({
    name: channel.name,
    purpose: channel.purpose ?? "",
    conversationMode: channel.conversation_mode ?? "chat" as ConversationMode,
  });
  const [members, setMembers] = useState<MemberItem[]>([]);
  const [savingMeta, setSavingMeta] = useState(false);
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);
  const [savingVoice, setSavingVoice] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [confirmingLeave, setConfirmingLeave] = useState(false);
  const [confirmDeleteTypeId, setConfirmDeleteTypeId] = useState<string | null>(null);

  const [query, setQuery] = useState("");
  const [memberQuery, setMemberQuery] = useState("");
  const [memberMode, setMemberMode] = useState<CollectionMode>({ kind: "browse" });
  const [results, setResults] = useState<InvitableItem[]>([]);
  const [searching, setSearching] = useState(false);

  const myRole = members.find(
    (m) => m.member_type === "user" && m.member_id === me?.user_id
  )?.role;
  const canManage = globalAdmin || myRole === "owner" || myRole === "admin";
  const hasVoice = hasChannelFeature(channel, CHANNEL_FEATURE_VOICE);
  const voiceToggleLabel = hasVoice
    ? "Voice enabled (click to disable)"
    : "Voice disabled (click to enable)";
  const visibleMembers = useMemo(() => {
    const normalized = memberQuery.trim().toLocaleLowerCase();
    if (!normalized) return members;
    return members.filter((member) => (
      `${member.display_name ?? ""} ${member.username ?? ""} ${member.role ?? ""} ${member.member_type}`
        .toLocaleLowerCase()
        .includes(normalized)
    ));
  }, [memberQuery, members]);

  async function refreshMembers() {
    try {
      setMembers(await listChannelMembers(channel.channel_id));
    } catch {
      /* not a member / no access */
    }
  }

  useEffect(() => {
    void refreshMembers();
  }, [channel.channel_id]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const next = {
      name: channel.name,
      purpose: channel.purpose ?? "",
      conversationMode: channel.conversation_mode ?? "chat" as ConversationMode,
    };
    setSavedMeta(next);
    setName(next.name);
    setPurpose(next.purpose);
    setConversationMode(next.conversationMode);
  }, [channel.channel_id, channel.name, channel.purpose, channel.conversation_mode]);

  useEffect(() => {
    const q = query.trim();
    if (q.length < 2) {
      setResults([]);
      return;
    }
    setSearching(true);
    const t = setTimeout(() => {
      searchInvitable(channel.channel_id, q)
        .then(setResults)
        .catch(() => setResults([]))
        .finally(() => setSearching(false));
    }, 250);
    return () => clearTimeout(t);
  }, [query, channel.channel_id]);

  const skipNameBlurSaveRef = useRef(false);
  const skipPurposeBlurSaveRef = useRef(false);

  async function saveName() {
    const trimmed = name.trim();
    if (!trimmed) {
      setName(savedMeta.name);
      return;
    }
    if (trimmed === savedMeta.name || savingMeta) return;
    setSavingMeta(true);
    setSaveState("saving");
    setSaveError(null);
    try {
      const updated = await updateChannel(channel.channel_id, { name: trimmed });
      patchChannel(channel.channel_id, updated);
      setSavedMeta((prev) => ({ ...prev, name: trimmed }));
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to update channel name");
      setSaveState("error");
    } finally {
      setSavingMeta(false);
    }
  }

  async function savePurpose() {
    const trimmed = purpose.trim();
    if (trimmed === savedMeta.purpose || savingMeta) return;
    setSavingMeta(true);
    setSaveState("saving");
    setSaveError(null);
    try {
      const updated = await updateChannel(channel.channel_id, { purpose: trimmed || null });
      patchChannel(channel.channel_id, updated);
      setSavedMeta((prev) => ({ ...prev, purpose: trimmed }));
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to update purpose");
      setSaveState("error");
    } finally {
      setSavingMeta(false);
    }
  }

  async function handleModeChange(newMode: ConversationMode) {
    if (newMode === conversationMode || savingMeta) return;
    setSavingMeta(true);
    setSaveState("saving");
    setSaveError(null);
    try {
      const updated = await updateChannel(channel.channel_id, {
        conversation_mode: newMode,
      });
      patchChannel(channel.channel_id, updated);
      setConversationMode(newMode);
      setSavedMeta((prev) => ({ ...prev, conversationMode: newMode }));
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to update layout");
      setSaveState("error");
    } finally {
      setSavingMeta(false);
    }
  }

  async function uploadAvatar(file: File) {
    const avatar_url = await uploadChannelAvatar(channel.channel_id, file);
    patchChannel(channel.channel_id, { avatar_url });
    return avatar_url;
  }

  async function setVoiceEnabled(enabled: boolean) {
    if (savingVoice) return;
    setSavingVoice(true);
    try {
      const result = enabled
        ? await enableChannelFeature(channel.channel_id, CHANNEL_FEATURE_VOICE)
        : await disableChannelFeature(channel.channel_id, CHANNEL_FEATURE_VOICE);
      patchChannel(channel.channel_id, {
        features: result.features,
        kind: result.features.includes(CHANNEL_FEATURE_VOICE) ? "voice" : "text",
      });
      toast.success(enabled ? "Voice enabled" : "Voice disabled");
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Failed to update Voice");
    } finally {
      setSavingVoice(false);
    }
  }

  async function addMember(it: InvitableItem) {
    try {
      const result = await addChannelMember(channel.channel_id, {
        member_id: it.member_id,
        member_type: it.member_type,
      });
      const who = it.display_name || it.username || it.member_id.slice(0, 8);
      const message = {
        active: `Added ${who}`,
        pending: `Invited ${who}`,
        pending_workspace: `Invited ${who} to the workspace first`,
        pending_owner: `Sent ${who}'s owner an approval request`,
      }[result.status];
      toast.success(message);
      setQuery("");
      setResults([]);
      setMemberMode({ kind: "browse" });
      await refreshMembers();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to add member. Try again.");
    }
  }

  async function removeMember(m: MemberItem) {
    try {
      await removeChannelMember(channel.channel_id, m.member_id);
      await refreshMembers();
      setMemberMode({ kind: "browse" });
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to remove member. Try again.");
    }
  }

  async function doDelete() {
    setDeleting(true);
    try {
      await deleteChannel(channel.channel_id);
      setChannels(channels.filter((c) => c.channel_id !== channel.channel_id));
      selectChannel(null);
      toast.success("Channel deleted");
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to delete channel. Try again.");
      setDeleting(false);
    }
  }

  async function changeRole(m: MemberItem, role: string) {
    try {
      await setChannelMemberRole(channel.channel_id, m.member_id, role);
      await refreshMembers();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to update member role. Try again.");
    }
  }

  async function leave() {
    try {
      await leaveChannel(channel.channel_id);
      setChannels(channels.filter((c) => c.channel_id !== channel.channel_id));
      selectChannel(null);
      toast.success("Left channel");
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to leave channel. Try again.");
    }
  }

  type ChannelSettingsSection = "general" | "members" | "stacks" | "links" | "danger";
  const [section, setSection] = useState<ChannelSettingsSection>("general");
  const [stackTypes, setStackTypes] = useState<ActivityStackType[]>([]);
  const [newStackTypeLabel, setNewStackTypeLabel] = useState("");
  const [newStackTypeTone, setNewStackTypeTone] = useState("accent");
  const [newStackTypeIcon, setNewStackTypeIcon] = useState("layers");

  useEffect(() => {
    if (section !== "stacks") return;
    listActivityStacks(channel.channel_id)
      .then((snap) => setStackTypes(snap.types))
      .catch(() => undefined);
  }, [section, channel.channel_id]);

  const hasLinks = canManage && channel.type === "public" && Boolean(channel.workspace_id);
  const hasDanger = canManage || Boolean(myRole);
  const navItems: SectionNavItem<ChannelSettingsSection>[] = useMemo(() => {
    const items: SectionNavItem<ChannelSettingsSection>[] = [
      { id: "general", label: "General", icon: Settings },
      { id: "members", label: "Members", icon: Users, badge: members.length },
      { id: "stacks", label: "Activity Stacks", icon: Layers },
    ];
    if (hasLinks) items.push({ id: "links", label: "Links", icon: Link2 });
    if (hasDanger) items.push({ id: "danger", label: "Danger zone", icon: ShieldAlert });
    return items;
  }, [members.length, hasLinks, hasDanger]);

  return (
    <FloatPage
      title={`Channel settings · ${channel.name}`}
      icon={Hash}
      storageKey="cheers.channel-settings"
      onClose={onClose}
      navigation={
        <SectionNav
          ariaLabel="Channel settings sections"
          items={navItems}
          selected={section}
          onSelect={setSection}
        />
      }
    >
      <div className="space-y-6">
        {section === "general" && (
          <div className="space-y-6">
            <AutoSaveSection
              title="Channel profile"
              saveState={saveState}
              error={saveError}
            >
              <div className="flex items-start gap-3">
                {/* Avatar / Icon: click to edit */}
                <div className="shrink-0">
                  {channel.type !== "dm" && canManage ? (
                    <AvatarUpload
                      name={savedMeta.name}
                      id={channel.channel_id}
                      src={channel.avatar_url}
                      size="large"
                      onUpload={uploadAvatar}
                    />
                  ) : (
                    <Avatar
                      name={savedMeta.name}
                      id={channel.channel_id}
                      src={channel.avatar_url}
                      size="large"
                    />
                  )}
                </div>

                {/* Details */}
                <div className="min-w-0 flex-1 space-y-2">
                  {/* Header row: Name (left) & Channel Type + Voice (right) */}
                  <div className="flex items-center justify-between gap-2">
                    {canManage ? (
                      <UiInput
                        id="channel-settings-name"
                        aria-label="Channel name"
                        value={name}
                        disabled={savingMeta}
                        onChange={(e) => setName(e.target.value)}
                        onBlur={() => {
                          if (skipNameBlurSaveRef.current) {
                            skipNameBlurSaveRef.current = false;
                            return;
                          }
                          void saveName();
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") e.currentTarget.blur();
                          if (e.key === "Escape") {
                            skipNameBlurSaveRef.current = true;
                            setName(savedMeta.name);
                            e.currentTarget.blur();
                          }
                        }}
                        controlSize="compact"
                        className="min-w-0 flex-1"
                      />
                    ) : (
                      <span className="flex min-w-0 items-center font-utility text-regular font-semibold text-content-primary">
                        {channel.type !== "dm" && <span className="select-none text-content-muted">#</span>}
                        <span className="truncate">{savedMeta.name}</span>
                      </span>
                    )}

                    {/* Right controls: Channel type + Voice (non-DM) */}
                    {channel.type !== "dm" && (
                      <div className="flex shrink-0 items-center gap-1">
                        <UiSelect
                          value={conversationMode}
                          disabled={!canManage || savingMeta}
                          onChange={(e) => void handleModeChange(e.target.value as ConversationMode)}
                          controlSize="compact"
                          aria-label="Channel type"
                          title="Channel type"
                        >
                          <option value="chat">Chat</option>
                          <option value="discuss">Discuss</option>
                        </UiSelect>

                        <IconButton
                          label={voiceToggleLabel}
                          title={voiceToggleLabel}
                          controlSize="compact"
                          tone={hasVoice ? "success" : "neutral"}
                          disabled={!canManage || savingVoice}
                          onClick={() => void setVoiceEnabled(!hasVoice)}
                        >
                          {savingVoice ? (
                            <Loader2 className={cn("animate-spin", controlIconClasses.compact)} />
                          ) : hasVoice ? (
                            <Mic className={controlIconClasses.compact} />
                          ) : (
                            <MicOff className={cn(controlIconClasses.compact, "text-content-muted/60")} />
                          )}
                        </IconButton>
                      </div>
                    )}
                  </div>

                  {/* Purpose row */}
                  {canManage ? (
                    <UiInput
                      id="channel-settings-purpose"
                      aria-label="Channel purpose"
                      value={purpose}
                      placeholder="Add a purpose…"
                      disabled={savingMeta}
                      onChange={(e) => setPurpose(e.target.value)}
                      onBlur={() => {
                        if (skipPurposeBlurSaveRef.current) {
                          skipPurposeBlurSaveRef.current = false;
                          return;
                        }
                        void savePurpose();
                      }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") e.currentTarget.blur();
                        if (e.key === "Escape") {
                          skipPurposeBlurSaveRef.current = true;
                          setPurpose(savedMeta.purpose);
                          e.currentTarget.blur();
                        }
                      }}
                      controlSize="compact"
                    />
                  ) : (
                    <p className={cn("truncate font-reading text-compact italic", savedMeta.purpose ? "text-content-secondary" : "text-content-muted")}>
                      {savedMeta.purpose || "No purpose set"}
                    </p>
                  )}
                </div>
              </div>
            </AutoSaveSection>
            {canManage && (
              <TaskClaimSettings
                channelId={channel.channel_id}
                bots={members.filter((m) => m.member_type === "bot" && m.status === "active")}
              />
            )}
          </div>
        )}

        {section === "members" && (
        <CollectionManager
          label="Members"
          count={members.length}
          query={memberQuery}
          onQueryChange={setMemberQuery}
          searchPlaceholder="Search members"
          addLabel="Add member"
          onAdd={() => {
            setQuery("");
            setResults([]);
            setMemberMode({ kind: "add" });
          }}
          showAdd={canManage}
          addDisabled={memberMode.kind !== "browse"}
          searchDisabled={memberMode.kind !== "browse"}
          presentationLevel="medium"
          controlSize="regular"
        >
          {memberMode.kind === "add" && (
            <CollectionPickerItem
              title="Add workspace member or bot"
              query={query}
              onQueryChange={setQuery}
              placeholder="Search workspace members or bots…"
              onCancel={() => setMemberMode({ kind: "browse" })}
            >
              {searching && <OperationsItem title="Searching…" />}
              {!searching && query.trim().length < 2 && (
                <OperationsItem title="Type at least 2 characters" />
              )}
              {!searching && query.trim().length >= 2 && results.length === 0 && (
                <OperationsItem title="No matching members" />
              )}
              {!searching && results.map((it) => (
                <EntityItem
                  key={`${it.member_type}:${it.member_id}`}
                  disabled={it.already_member}
                  onClick={() => void addMember(it)}
                  title={it.display_name || it.username || it.member_id.slice(0, 8)}
                  leading={<Avatar name={it.display_name || it.username} src={it.avatar_url} id={it.member_id} size="regular" />}
                  status={it.member_type === "bot" ? <span className="font-utility text-compact uppercase text-content-muted">Bot</span> : undefined}
                  criticalStatus={it.requires_workspace_acceptance ? <span className="font-utility text-compact uppercase text-warning-400">Workspace first</span> : undefined}
                  trailing={it.already_member ? <span className="font-utility text-compact text-content-muted">Already in</span> : undefined}
                />
              ))}
            </CollectionPickerItem>
          )}

          {visibleMembers.map((m) => {
            if (memberMode.kind === "delete" && memberMode.id === m.member_id) {
              return (
                <CollectionDeleteItem
                  key={m.member_id}
                  title={`Remove ${m.display_name || m.username || "member"}?`}
                  description="They will lose access to this channel."
                  onCancel={() => setMemberMode({ kind: "browse" })}
                  onConfirm={() => void removeMember(m)}
                />
              );
            }
            const canChangeRole = canManage && m.status === "active" && m.member_id !== me?.user_id;
            const canRemove = canManage && m.member_id !== me?.user_id && m.role !== "owner";
            const roleLabel = ROLE_LABELS[m.role ?? "member"] ?? m.role ?? "Member";
            return (
              <EntityItem
                key={m.member_id}
                title={m.display_name || m.username || m.member_id.slice(0, 8)}
                leading={(
                  <Avatar
                    name={m.display_name || m.username}
                    src={m.avatar_url}
                    id={m.member_id}
                    size="regular"
                    online={m.is_online === true ? true : m.is_online === false && m.member_type === "bot" ? false : undefined}
                  />
                )}
                status={!canChangeRole ? (
                  <span className="font-utility text-compact uppercase text-content-muted">
                    {m.member_type === "bot" ? `Bot · ${roleLabel}` : roleLabel}
                  </span>
                ) : m.member_type === "bot" ? (
                  <span className="font-utility text-compact uppercase text-content-muted">Bot</span>
                ) : undefined}
                criticalStatus={m.status && m.status !== "active" ? (
                  <span className="font-utility text-compact uppercase text-warning-400">
                    {m.status === "pending_owner" ? "Waiting for owner" : m.status === "pending_workspace" ? "Waiting for workspace" : "Pending"}
                  </span>
                ) : undefined}
                actions={canChangeRole || canRemove ? (
                  <>
                    {canChangeRole && (
                      <UiSelect
                        aria-label={`Role for ${m.display_name || m.username || "member"}`}
                        value={m.role ?? "member"}
                        onChange={(event) => void changeRole(m, event.target.value)}
                        controlSize="compact"
                      >
                        {(m.member_type === "bot" ? BOT_ROLES : CHANNEL_ROLES).map((role) => (
                          <option key={role} value={role}>{ROLE_LABELS[role] ?? role}</option>
                        ))}
                      </UiSelect>
                    )}
                    {canRemove && (
                      <IconButton
                        label={`Remove ${m.display_name || m.username || "member"}`}
                        tone="danger"
                        controlSize="compact"
                        onClick={() => setMemberMode({ kind: "delete", id: m.member_id })}
                      >
                        <Trash2 className={controlIconClasses.compact} />
                      </IconButton>
                    )}
                  </>
                ) : undefined}
              />
            );
          })}

          {visibleMembers.length === 0 && memberMode.kind !== "add" && (
            <CollectionEmptyItem query={memberQuery} onClear={() => setMemberQuery("")} />
          )}
        </CollectionManager>
        )}

        {section === "stacks" && (
          <SettingsSection title="Activity stack types" icon={Layers}>
            <div className="space-y-4">
              <div className="space-y-2">
                {stackTypes.map((st) => (
                  <OperationsItem
                    key={st.id}
                    title={st.label}
                    subtitle={st.key}
                    trailing={
                      <div className="flex items-center gap-2">
                        <Badge
                          tone={
                            st.color_tone === "accent" ||
                            st.color_tone === "success" ||
                            st.color_tone === "warning" ||
                            st.color_tone === "danger"
                              ? st.color_tone
                              : "neutral"
                          }
                        >
                          {st.is_default ? "Default" : "Custom"}
                        </Badge>
                        {!st.is_default && canManage && (
                          confirmDeleteTypeId === st.id ? (
                            <div className="flex items-center gap-2">
                              <Button
                                type="button"
                                action="cancel"
                                variant="ghost"
                                controlSize="compact"
                                onClick={() => setConfirmDeleteTypeId(null)}
                              >
                                Cancel
                              </Button>
                              <Button
                                type="button"
                                action="delete"
                                variant="danger"
                                controlSize="compact"
                                onClick={async () => {
                                  try {
                                    await deleteActivityStackType(channel.channel_id, st.key);
                                    setStackTypes((prev) => prev.filter((item) => item.id !== st.id));
                                    setConfirmDeleteTypeId(null);
                                  } catch (e) {
                                    toast.error(e instanceof Error ? e.message : "Unable to delete stack type. Try again.");
                                  }
                                }}
                              >
                                Confirm
                              </Button>
                            </div>
                          ) : (
                            <IconButton
                              label={`Delete ${st.label}`}
                              controlSize="compact"
                              onClick={() => setConfirmDeleteTypeId(st.id)}
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </IconButton>
                          )
                        )}
                      </div>
                    }
                  />
                ))}
              </div>

              {canManage && (
                <div className="flex flex-wrap items-center gap-2 pt-2">
                  <UiInput
                    controlSize="compact"
                    value={newStackTypeLabel}
                    onChange={(e) => setNewStackTypeLabel(e.target.value)}
                    placeholder="Custom type label (e.g. QA, Design)"
                    className="min-w-44 flex-1"
                  />
                  <div className="w-24">
                    <UiInput
                      controlSize="compact"
                      value={newStackTypeIcon}
                      onChange={(e) => setNewStackTypeIcon(e.target.value)}
                      placeholder="Emoji/icon"
                    />
                  </div>
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    align="end"
                    ariaLabel="Type icon"
                    label={newStackTypeIcon}
                    value={newStackTypeIcon}
                    onSelect={setNewStackTypeIcon}
                    options={[
                      { value: "layers", label: "Layers", leading: <Layers className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "clipboard-list", label: "Clipboard", leading: <ClipboardList className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "code-2", label: "Code", leading: <Code2 className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "message-square", label: "Discussion", leading: <MessageSquare className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "shield-check", label: "Review", leading: <ShieldCheck className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "alert-triangle", label: "Incident", leading: <AlertTriangle className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "bug", label: "Bug", leading: <Bug className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "rocket", label: "Release", leading: <Rocket className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "sparkles", label: "Feature", leading: <Sparkles className="h-3.5 w-3.5 text-content-muted" /> },
                      { value: "wrench", label: "Ops", leading: <Wrench className="h-3.5 w-3.5 text-content-muted" /> },
                    ]}
                  />
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    align="end"
                    ariaLabel="Type tone"
                    label={newStackTypeTone}
                    value={newStackTypeTone}
                    onSelect={setNewStackTypeTone}
                    options={[
                      { value: "accent", label: "Accent" },
                      { value: "success", label: "Success" },
                      { value: "warning", label: "Warning" },
                      { value: "danger", label: "Danger" },
                      { value: "neutral", label: "Neutral" },
                    ]}
                  />
                  <Button
                    type="button"
                    action="add"
                    variant="primary"
                    controlSize="compact"
                    disabled={!newStackTypeLabel.trim()}
                    onClick={async () => {
                      const label = newStackTypeLabel.trim();
                      if (!label) return;
                      const key =
                        label
                          .toLowerCase()
                          .replace(/[^a-z0-9]+/g, "_")
                          .replace(/^_|_$/g, "") || `custom_${Date.now()}`;
                      try {
                        const res = await createActivityStackType(channel.channel_id, {
                          key,
                          label,
                          color_tone: newStackTypeTone,
                          icon: newStackTypeIcon,
                        });
                        setStackTypes((prev) => [...prev, res.type]);
                        setNewStackTypeLabel("");
                      } catch (e) {
                        toast.error(e instanceof Error ? e.message : "Unable to create stack type. Try again.");
                      }
                    }}
                  >
                    <Plus className="h-3.5 w-3.5" />
                    Add Type
                  </Button>
                </div>
              )}
            </div>
          </SettingsSection>
        )}

        {/* Shareable invite links — public channels only (a link joiner enters the
            workspace + this channel). The section hides itself for non-workspace-
            admins, since links admit people into the whole workspace. */}
        {section === "links" && hasLinks && channel.workspace_id && (
          <InviteLinksSection
            workspaceId={channel.workspace_id}
            channelId={channel.channel_id}
          />
        )}

        {/* Danger zone — a two-step inline confirm (no native confirm(), whose
            Enter default runs the destructive "OK"). Cancel leads and takes
            focus; the delete action is never the keyboard default. */}
        {section === "danger" && (
          <SettingsSection title="Danger zone" icon={ShieldAlert}>
            <div className="space-y-4">
              {canManage && (
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <p className="text-regular font-medium text-content-secondary">Delete channel</p>
                    <p className="mt-1 text-compact text-content-muted">Deletes its messages and members too. This cannot be undone.</p>
                  </div>
                  {confirmingDelete ? (
                    <div className="flex shrink-0 items-center gap-2">
                      <Button
                        action="cancel"
                        variant="secondary"
                        controlSize="compact"
                        disabled={deleting}
                        onClick={() => setConfirmingDelete(false)}
                      />
                      <Button action="delete" aria-label="Delete channel" variant="destructive" controlSize="compact" loading={deleting} onClick={() => void doDelete()} />
                    </div>
                  ) : (
                    <Button content="iconText" action="delete" aria-label="Delete channel" variant="destructive" controlSize="compact" className="shrink-0" onClick={() => setConfirmingDelete(true)}>
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </div>
              )}

              {/* Leave — only for actual members (the backend blocks the last owner).
                  myRole is undefined for a global admin viewing a channel they're not in. */}
              {myRole && (
                <div className={cn("flex items-center justify-between gap-3", canManage && "border-t border-control/70 pt-4")}>
                  <div className="min-w-0">
                    <p className="text-regular font-medium text-content-secondary"><HelpLabel help="Remove yourself from this channel.">Leave channel</HelpLabel></p>
                  </div>
                  {confirmingLeave ? (
                    <div className="flex shrink-0 items-center gap-2">
                      <Button action="cancel" variant="ghost" controlSize="compact" onClick={() => setConfirmingLeave(false)} />
                      <Button action="leave" aria-label="Leave channel" variant="secondary" controlSize="compact" onClick={() => void leave()} />
                    </div>
                  ) : (
                    <Button content="iconText" action="leave" aria-label="Leave channel" variant="secondary" controlSize="compact" className="shrink-0" onClick={() => setConfirmingLeave(true)}>
                      <LogOut className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </div>
              )}
            </div>
          </SettingsSection>
        )}
      </div>
    </FloatPage>
  );
}
