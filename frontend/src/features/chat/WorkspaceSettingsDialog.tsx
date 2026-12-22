import { Input as UiInput } from "@/components/ui/input";
import { HelpLabel } from "@/components/ui/help-text";
import { Select as UiSelect } from "@/components/ui/select";
import { useEffect, useMemo, useState } from "react";
import toast from "react-hot-toast";
import { Building2, Link2, LogOut, Settings, ShieldAlert, Trash2, Users } from "@/components/icons/actions/action-icons";
import { BotIcon } from "@/components/icons/features/editorial-icons";
import { Dialog } from "@/components/ui/dialog";
import { FloatPage } from "@/components/ui/float-page";
import { SectionNav, type SectionNavItem } from "@/components/ui/section-nav";
import { Banner } from "@/components/ui/banner";
import { Button } from "@/components/ui/button";
import { SettingsSection } from "@/components/ui/settings-card";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import { Avatar } from "@/components/ui/avatar";
import { EntityItem, OperationsItem } from "@/components/ui/item";
import { IconButton } from "@/components/ui/icon-button";
import { controlIconClasses } from "@/components/ui/control-size";
import {
  CollectionDeleteItem,
  CollectionEmptyItem,
  CollectionManager,
  CollectionPickerItem,
  type CollectionMode,
} from "@/components/ui/collection-manager";
import {
  listWorkspaceMembers,
  addWorkspaceMember,
  removeWorkspaceMember,
  searchWorkspaceInvitable,
  updateWorkspace,
  deleteWorkspace,
  setWorkspaceMemberRole,
  leaveWorkspace,
  type WorkspaceInvitable,
  type WorkspaceMember,
} from "@/api/workspaces";
import { useChatStore } from "@/stores/chatStore";
import { useAuthStore } from "@/stores/authStore";
import { InviteLinksSection } from "./InviteLinksSection";
import type { Workspace } from "@/types";

const ROLES = ["member", "admin", "owner"] as const;

// Workspace admin panel: rename, member management (add active / invite pending /
// remove + roles), and delete. Listing members is admin-gated server-side, so a
// successful members load is what unlocks the management controls.
export function WorkspaceSettingsDialog({
  workspace,
  onClose,
}: {
  workspace: Workspace;
  onClose: () => void;
}) {
  const me = useAuthStore((s) => s.user);
  const workspaces = useChatStore((s) => s.workspaces);
  const setWorkspaces = useChatStore((s) => s.setWorkspaces);
  const selectWorkspace = useChatStore((s) => s.selectWorkspace);
  const personalWorkspace = useChatStore((s) => s.personalWorkspace);

  const [name, setName] = useState(workspace.name);
  const [savedName, setSavedName] = useState(workspace.name);
  const [members, setMembers] = useState<WorkspaceMember[]>([]);
  const [canManage, setCanManage] = useState(false);
  const [savingMeta, setSavingMeta] = useState(false);
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);

  const [query, setQuery] = useState("");
  const [memberQuery, setMemberQuery] = useState("");
  const [memberMode, setMemberMode] = useState<CollectionMode>({ kind: "browse" });
  const [role, setRole] = useState<(typeof ROLES)[number]>("member");
  const [results, setResults] = useState<WorkspaceInvitable[]>([]);
  const [searching, setSearching] = useState(false);

  // In-app confirmation for destructive actions (remove member / delete / leave) —
  // replaces native confirm(), whose OK is the reflexive Enter default. Initial focus
  // lands on the dialog's Close (X) button, so a reflexive Enter dismisses rather than
  // firing the destructive action; the destructive button is never the keyboard default.
  const [confirmState, setConfirmState] = useState<{
    title: string;
    message: string;
    confirmLabel: string;
    onConfirm: () => Promise<void>;
  } | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);
  const visibleMembers = useMemo(() => {
    const normalized = memberQuery.trim().toLocaleLowerCase();
    if (!normalized) return members;
    return members.filter((member) => (
      `${member.display_name ?? ""} ${member.username ?? ""} ${member.role} ${member.status}`
        .toLocaleLowerCase()
        .includes(normalized)
    ));
  }, [memberQuery, members]);

  async function refreshMembers() {
    try {
      setMembers(await listWorkspaceMembers(workspace.workspace_id));
      setCanManage(true);
    } catch {
      setCanManage(false);
    }
  }

  useEffect(() => {
    void refreshMembers();
  }, [workspace.workspace_id]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setName(workspace.name);
    setSavedName(workspace.name);
  }, [workspace.workspace_id, workspace.name]);

  // Candidate search: friends by substring, anyone by exact username/email — the
  // dedicated workspace endpoint. (The old code hit /friends/search, which only
  // matches an exact UUID, so typing a name always found nobody.)
  useEffect(() => {
    const q = query.trim();
    if (q.length < 2) {
      setResults([]);
      return;
    }
    setSearching(true);
    const t = setTimeout(() => {
      searchWorkspaceInvitable(workspace.workspace_id, q)
        .then(setResults)
        .catch(() => setResults([]))
        .finally(() => setSearching(false));
    }, 250);
    return () => clearTimeout(t);
  }, [query, workspace.workspace_id]);

  async function saveMeta() {
    const trimmed = name.trim();
    if (!trimmed) { setName(savedName); return; }
    if (trimmed === savedName || savingMeta) return;
    setSavingMeta(true);
    setSaveState("saving");
    setSaveError(null);
    try {
      const updated = await updateWorkspace(workspace.workspace_id, { name: trimmed });
      setWorkspaces(
        workspaces.map((w) => (w.workspace_id === workspace.workspace_id ? { ...w, ...updated } : w))
      );
      setSavedName(trimmed);
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to save");
      setSaveState("error");
    } finally {
      setSavingMeta(false);
    }
  }

  // Every membership requires the invitee's consent — there is no consent-free
  // People receive a pending invitation; bots join immediately under the same
  // polymorphic member contract.
  async function invite(u: WorkspaceInvitable) {
    try {
      const res = await addWorkspaceMember(workspace.workspace_id, {
        member_id: u.member_id,
        member_type: u.member_type,
        role: u.member_type === "bot" ? "member" : role,
      });
      toast.success(
        res.status === "exists"
          ? "Already a member"
          : u.member_type === "bot"
            ? "Bot added to workspace"
            : "Invite sent"
      );
      setQuery("");
      setResults([]);
      setMemberMode({ kind: "browse" });
      await refreshMembers();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Operation failed");
    }
  }

  async function removeMember(m: WorkspaceMember) {
    try {
      await removeWorkspaceMember(workspace.workspace_id, m.member_id);
      await refreshMembers();
      setMemberMode({ kind: "browse" });
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Failed to remove");
    }
  }

  // This workspace is gone for the caller: drop it locally and fall back to Personal.
  function forgetWorkspace(message: string) {
    setWorkspaces(workspaces.filter((w) => w.workspace_id !== workspace.workspace_id));
    selectWorkspace(personalWorkspace?.workspace_id ?? null);
    toast.success(message);
    onClose();
  }

  async function doDelete() {
    try {
      await deleteWorkspace(workspace.workspace_id);
      forgetWorkspace("Workspace deleted");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Failed to delete");
    }
  }

  async function changeRole(m: WorkspaceMember, role: string) {
    try {
      await setWorkspaceMemberRole(workspace.workspace_id, m.member_id, role);
      await refreshMembers();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Failed to change role");
    }
  }

  async function leave() {
    try {
      await leaveWorkspace(workspace.workspace_id);
      forgetWorkspace("Left workspace");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Failed to leave");
    }
  }

  type WorkspaceSettingsSection = "general" | "members" | "links" | "danger";
  const [section, setSection] = useState<WorkspaceSettingsSection>("general");
  const canLeave = !canManage || members.some((m) => m.member_type === "user" && m.member_id === me?.user_id);
  const hasDanger = canManage || canLeave;

  const navItems: SectionNavItem<WorkspaceSettingsSection>[] = useMemo(() => {
    const items: SectionNavItem<WorkspaceSettingsSection>[] = [
      { id: "general", label: "General", icon: Settings },
    ];
    if (canManage) {
      items.push({ id: "members", label: "Members", icon: Users, badge: members.length });
      items.push({ id: "links", label: "Links", icon: Link2 });
    }
    if (hasDanger) {
      items.push({ id: "danger", label: "Danger zone", icon: ShieldAlert });
    }
    return items;
  }, [canManage, members.length, hasDanger]);

  return (
    <>
    <FloatPage
      title={`Workspace settings · ${workspace.name}`}
      icon={Building2}
      storageKey="cheers.workspace-settings"
      onClose={onClose}
      navigation={
        <SectionNav
          ariaLabel="Workspace settings sections"
          items={navItems}
          selected={section}
          onSelect={setSection}
        />
      }
    >
      <div className="space-y-6">
        {section === "general" && (
          <div className="space-y-4">
            {!canManage && (
              <Banner severity="warning">
                You are not an admin of this workspace, so you can only view its name.
              </Banner>
            )}

            <AutoSaveSection
              title="Name"
              saveState={saveState}
              error={saveError}
            >
              {canManage ? (
                <UiInput
                  id="workspace-settings-name"
                  aria-label="Workspace name"
                  value={name}
                  disabled={savingMeta}
                  onChange={(e) => setName(e.target.value)}
                  onBlur={() => void saveMeta()}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") { e.currentTarget.blur(); }
                    if (e.key === "Escape") { setName(savedName); e.currentTarget.blur(); }
                  }}
                  controlSize="regular"
                />
              ) : (
                <p className="flex min-h-9 min-w-0 items-center rounded-sm bg-control/60 px-3 font-utility text-regular text-content-secondary">
                  <span className="truncate">{savedName}</span>
                </p>
              )}
            </AutoSaveSection>
          </div>
        )}

        {section === "members" && canManage && (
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
                setRole("member");
                setMemberMode({ kind: "add" });
              }}
              addDisabled={memberMode.kind !== "browse"}
              searchDisabled={memberMode.kind !== "browse"}
              presentationLevel="medium"
              controlSize="regular"
            >
              {memberMode.kind === "add" && (
                <CollectionPickerItem
                  title="Invite workspace member"
                  query={query}
                  onQueryChange={setQuery}
                  placeholder="Search people or your bots…"
                  onCancel={() => setMemberMode({ kind: "browse" })}
                >
                  <div className="flex items-center gap-3 pt-1">
                    <span className="font-utility text-compact text-content-muted">Invite role</span>
                    <UiSelect
                      aria-label="Role for new workspace member"
                      value={role}
                      onChange={(event) => setRole(event.target.value as (typeof ROLES)[number])}
                      controlSize="compact"
                    >
                      {ROLES.map((candidateRole) => (
                        <option key={candidateRole} value={candidateRole}>{candidateRole}</option>
                      ))}
                    </UiSelect>
                  </div>
                  {searching && (
                    <p className="pt-1 font-utility text-compact text-content-muted">Searching…</p>
                  )}
                  {!searching && query.trim().length < 2 && (
                    <p className="pt-1 font-utility text-compact text-content-muted">Type at least 2 characters to search.</p>
                  )}
                  {!searching && query.trim().length >= 2 && results.length === 0 && (
                    <p className="pt-1 font-utility text-compact text-content-muted">No matching members.</p>
                  )}
                  {!searching && results.map((candidate) => (
                    <EntityItem
                      key={`${candidate.member_type}:${candidate.member_id}`}
                      disabled={Boolean(candidate.membership)}
                      onClick={() => void invite(candidate)}
                      title={candidate.display_name || candidate.username}
                      leading={candidate.member_type === "bot"
                        ? <BotIcon className="text-accent-300" />
                        : <Avatar name={candidate.display_name || candidate.username} id={candidate.member_id} size="regular" />}
                      status={candidate.membership ? (
                        <span className="font-utility text-compact uppercase text-content-muted">
                          {candidate.membership === "pending" ? "Invited" : "Member"}
                        </span>
                      ) : candidate.member_type === "bot" ? (
                        <span className="font-utility text-compact uppercase text-accent-300">Bot</span>
                      ) : undefined}
                    />
                  ))}
                </CollectionPickerItem>
              )}

              {visibleMembers.map((member) => {
                if (memberMode.kind === "delete" && memberMode.id === member.member_id) {
                  return (
                    <CollectionDeleteItem
                      key={`${member.member_type}:${member.member_id}`}
                      title={`Remove ${member.display_name || member.username}?`}
                      description={member.member_type === "bot"
                        ? "The bot will also be removed from every channel in this workspace."
                        : "They must accept a new invite to rejoin."}
                      onCancel={() => setMemberMode({ kind: "browse" })}
                      onConfirm={() => void removeMember(member)}
                    />
                  );
                }
                const isSelf = member.member_type === "user" && member.member_id === me?.user_id;
                const removable = !isSelf && member.role !== "owner";
                return (
                  <EntityItem
                    key={`${member.member_type}:${member.member_id}`}
                    title={member.display_name || member.username}
                    leading={member.member_type === "bot"
                      ? <BotIcon className="text-accent-300" />
                      : <Avatar name={member.display_name || member.username} id={member.member_id} size="regular" />}
                    status={isSelf ? <span className="font-utility text-compact uppercase text-content-muted">{member.role}</span> : undefined}
                    criticalStatus={member.status === "pending" ? <span className="font-utility text-compact uppercase text-warning-400">Pending</span> : undefined}
                    actions={!isSelf ? (
                      <>
                        <UiSelect
                          aria-label={`Role for ${member.display_name || member.username}`}
                          value={member.role}
                          onChange={(event) => void changeRole(member, event.target.value)}
                          controlSize="compact"
                        >
                          {(member.member_type === "bot" ? ["member", "readonly"] : ROLES).map((candidateRole) => (
                            <option key={candidateRole} value={candidateRole}>{candidateRole}</option>
                          ))}
                        </UiSelect>
                        {removable && (
                          <IconButton
                            label={`Remove ${member.display_name || member.username}`}
                            tone="danger"
                            controlSize="compact"
                            onClick={() => setMemberMode({ kind: "delete", id: member.member_id })}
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

        {section === "links" && canManage && (
          <InviteLinksSection workspaceId={workspace.workspace_id} />
        )}

        {section === "danger" && hasDanger && (
          <SettingsSection title="Danger zone" icon={ShieldAlert}>
            <div className="space-y-4">
              {canManage && (
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <p className="text-regular font-medium text-content-secondary">Delete workspace</p>
                    <p className="mt-1 text-compact text-content-muted">Deletes its channels too. This cannot be undone.</p>
                  </div>
                  <Button action="delete" content="iconText"
                    variant="destructive"
                    controlSize="compact"
                    onClick={() =>
                      setConfirmState({
                        title: "Delete workspace",
                        message: `Delete "${workspace.name}"? Its channels are deleted too. This cannot be undone.`,
                        confirmLabel: "Delete",
                        onConfirm: doDelete,
                      })
                    }
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </Button>
                </div>
              )}

              {/* Leave — only for actual members (the backend blocks the last owner).
                  Non-admins can't list members but reached this from their own workspace,
                  so they're members; a global admin viewing a workspace they're not in has
                  the member list loaded without themselves in it → hide. */}
              {canLeave && (
                <div className={canManage ? "flex items-center justify-between gap-3 border-t border-control/70 pt-4" : "flex items-center justify-between gap-3"}>
                  <div>
                    <p className="text-regular font-medium text-content-secondary"><HelpLabel help="Remove yourself from this workspace.">Leave workspace</HelpLabel></p>
                  </div>
                  <Button action="leave" content="iconText"
                    variant="secondary"
                    controlSize="compact"
                    onClick={() =>
                      setConfirmState({
                        title: "Leave workspace",
                        message: `Leave "${workspace.name}"? You'll need a new invite to rejoin.`,
                        confirmLabel: "Leave",
                        onConfirm: leave,
                      })
                    }
                  >
                    <LogOut className="h-3.5 w-3.5" />
                  </Button>
                </div>
              )}
            </div>
          </SettingsSection>
        )}
      </div>
    </FloatPage>

    {confirmState && (
      <Dialog
        title={confirmState.title}
        onClose={() => {
          if (!confirmBusy) setConfirmState(null);
        }}
        maxWidth="max-w-sm"
      >
        <p className="text-regular text-content-secondary">{confirmState.message}</p>
        <div className="flex justify-end gap-2 pt-1">
          <Button action="cancel"
            variant="secondary"
            controlSize="compact"
            disabled={confirmBusy}
            onClick={() => setConfirmState(null)}
          >
            Cancel
          </Button>
          <Button
            action={confirmState.confirmLabel === "Delete" ? "delete" : "leave"}
            variant="danger"
            controlSize="compact"
            loading={confirmBusy}
            onClick={async () => {
              setConfirmBusy(true);
              try {
                await confirmState.onConfirm();
                setConfirmState(null);
              } finally {
                setConfirmBusy(false);
              }
            }}
          >
            {confirmState.confirmLabel}
          </Button>
        </div>
      </Dialog>
    )}
    </>
  );
}
