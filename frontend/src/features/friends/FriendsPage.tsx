import { SettingsSection } from "@/components/ui/settings-card";
import { AsyncContent } from "@/components/ui/async-content";
import { Banner } from "@/components/ui/banner";
import { CollectionConfirmationItem } from "@/components/ui/collection-manager";
import { PageLayout } from "@/components/ui/page-layout";
import { EmptyState } from "@/components/ui/empty-state";
import { ErrorState } from "@/components/ui/error-state";
import { SectionNav } from "@/components/ui/section-nav";
import { useCallback, useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import {
  UserPlus,
  UserMinus,
  Check,
  Clock,
  X,
  Ban,
  Users,
  MessageSquare,
} from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Avatar } from "@/components/ui/avatar";
import { ButtonGroup } from "@/components/ui/button-group";
import { controlIconClasses } from "@/components/ui/control-size";
import { Field } from "@/components/ui/field";
import { EntityItem, ItemList, ItemSection } from "@/components/ui/item";
import { IconButton } from "@/components/ui/icon-button";
import { Button } from "@/components/ui/button";
import { SearchInput } from "@/components/ui/search-input";
import { SurfaceSpinner } from "@/components/ui/spinner";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { Badge } from "@/components/ui/badge";
import {
  listFriends,
  removeFriend,
  cancelFriendRequest,
  listFriendRequests,
  acceptFriendRequest,
  searchUsers,
  blockUser,
  unblockUser,
  listBlocks,
  type Friend,
  type FriendRequestItem,
  type UserSearchResult,
  type BlockedUser,
} from "@/api/friends";
import { createDm } from "@/api/channels";
import { useChatStore } from "@/stores/chatStore";
import { UserProfileDialog } from "@/components/user/UserProfileDialog";

type Tab = "friends" | "requests" | "add" | "blocked";

const TABS: Array<{ id: Tab; label: string; icon: typeof Users }> = [
  { id: "friends", label: "Friends", icon: Users },
  { id: "requests", label: "Requests", icon: Clock },
  { id: "add", label: "Add", icon: UserPlus },
  { id: "blocked", label: "Blocked", icon: Ban },
];

export default function FriendsPage() {
  const navigate = useNavigate();
  const params = useParams();
  const [incomingCount, setIncomingCount] = useState(0);

  const refreshIncoming = useCallback(() => {
    listFriendRequests("incoming")
      .then((r) => setIncomingCount(r.length))
      .catch(() => {});
  }, []);
  useEffect(() => {
    refreshIncoming();
  }, [refreshIncoming]);

  const requested = (params["*"] ?? "").split("/")[0];
  const tab: Tab = TABS.some((t) => t.id === requested)
    ? (requested as Tab)
    : "friends";

  const activeTab = TABS.find((t) => t.id === tab);

  return (
    <PageLayout
      title="Friends"
      icon={Users}
      description="Direct connections and member requests"
      sectionLabel={activeTab?.label}
      onRootClick={() => navigate("/friends")}
      navigation={
        <SectionNav
          ariaLabel="Friends sections"
          items={TABS.map((item) => ({
            ...item,
            badge: item.id === "requests" && incomingCount > 0 ? (
              <UnreadBadge tone="mention" contentSize="small">{incomingCount}</UnreadBadge>
            ) : undefined,
          }))}
          selected={tab}
          onSelect={(id) => navigate(id === "friends" ? "/friends" : `/friends/${id}`)}
        />
      }
    >
      <SettingsSection title={activeTab?.label ?? "Friends"} icon={activeTab?.icon}>
        {tab === "friends" && <FriendsTab />}
        {tab === "requests" && <RequestsTab onChange={refreshIncoming} />}
        {tab === "add" && <AddTab />}
        {tab === "blocked" && <BlockedTab />}
      </SettingsSection>
    </PageLayout>
  );
}

function FriendsTab() {
  const navigate = useNavigate();
  const selectChannel = useChatStore((s) => s.selectChannel);
  const [friends, setFriends] = useState<Friend[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [target, setTarget] = useState<{ id: string; action: "remove" | "block" } | null>(null);
  const [busy, setBusy] = useState(false);
  const [inspectUser, setInspectUser] = useState<Friend | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    listFriends()
      .then(items => { setFriends(items); setError(null); })
      .catch(error => setError(error instanceof Error ? error.message : "Couldn't load friends"))
      .finally(() => setLoading(false));
  }, []);
  useEffect(() => {
    load();
  }, [load]);

  async function startChat(f: Friend) {
    try {
      const dm = await createDm({ target_user_id: f.friend_id });
      selectChannel(dm.channel_id);
      navigate("/chat");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to start chat. Try again.");
    }
  }

  async function confirm(f: Friend) {
    if (!target || busy) return;
    setBusy(true); setActionError(null);
    try {
      if (target.action === "block") await blockUser(f.friend_id);
      else await removeFriend(f.friend_id);
      setFriends(items => items.filter(item => item.friend_id !== f.friend_id));
      setTarget(null);
    } catch (error) { setActionError(error instanceof Error ? error.message : "Couldn't update this friendship"); }
    finally { setBusy(false); }
  }

  return (
    <div className="space-y-4">
      {actionError && <Banner severity="error" onDismiss={() => setActionError(null)}>{actionError}</Banner>}
      <AsyncContent loading={loading} error={error} onRetry={load}>
      {!friends.length ? (
        <EmptyState
          icon={Users}
          title="No friends yet"
          action={<Button action="add" content="iconText" variant="secondary" label="Add friend" onClick={() => navigate("/friends/add")}><UserPlus aria-hidden="true" /></Button>}
        />
      ) : (
        <ItemList presentationLevel="medium" controlSize="regular">
          {friends.map((f) => target?.id === f.friend_id ? (
            <CollectionConfirmationItem key={f.friendship_id} title={f.display_name || f.username} description={target.action === "block" ? "This also removes the friendship and blocks future contact." : "This person will be removed from your friends."} action={target.action} prompt={target.action === "block" ? "Block?" : "Remove?"} busy={busy} onCancel={() => { setTarget(null); setActionError(null); }} onConfirm={() => void confirm(f)} />
          ) : (
            <EntityItem
              key={f.friendship_id}
              title={f.display_name || f.username}
              status={`@${f.username}`}
              subtitle={f.bio || undefined}
              leading={<Avatar name={f.display_name || f.username} src={f.avatar_url ?? undefined} id={f.friend_id} size="regular" />}
              criticalStatus={f.is_bot ? <Badge tone="neutral">Bot</Badge> : undefined}
              actions={
                <ButtonGroup label={`Actions for ${f.display_name || f.username}`} controlSize="compact">
                  <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${f.display_name || f.username}`} controlSize="compact" onClick={() => setInspectUser(f)} />
                  <IconButton label="Send message" controlSize="compact" onClick={() => startChat(f)}>
                    <MessageSquare className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                  <IconButton label="Remove friend" tone="danger" controlSize="compact" disabled={target !== null} onClick={() => { setTarget({ id: f.friend_id, action: "remove" }); setActionError(null); }}>
                    <UserMinus className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                  <IconButton label="Block" tone="danger" controlSize="compact" disabled={target !== null} onClick={() => { setTarget({ id: f.friend_id, action: "block" }); setActionError(null); }}>
                    <Ban className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                </ButtonGroup>
              }
            />
          ))}
        </ItemList>
      )}
      </AsyncContent>

      {inspectUser && (
        <UserProfileDialog
          user={{
            user_id: inspectUser.friend_id,
            username: inspectUser.username,
            display_name: inspectUser.display_name,
            avatar_url: inspectUser.avatar_url,
            bio: inspectUser.bio,
            is_bot: inspectUser.is_bot,
            relationship_status: "friend",
            friendship_id: inspectUser.friendship_id,
          }}
          onClose={() => setInspectUser(null)}
          onRelationshipChanged={load}
        />
      )}
    </div>
  );
}

function RequestsTab({ onChange }: { onChange: () => void }) {
  const selectChannel = useChatStore((s) => s.selectChannel);
  const [incoming, setIncoming] = useState<FriendRequestItem[]>([]);
  const [outgoing, setOutgoing] = useState<FriendRequestItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [inspectUser, setInspectUser] = useState<FriendRequestItem | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    Promise.all([
      listFriendRequests("incoming"),
      listFriendRequests("outgoing"),
    ])
      .then(([i, o]) => {
        setIncoming(i);
        setOutgoing(o);
        setLoadError(null);
      })
      .catch(error => setLoadError(error instanceof Error ? error.message : "Failed to load requests"))
      .finally(() => setLoading(false));
  }, []);
  useEffect(() => {
    load();
  }, [load]);

  async function accept(u: FriendRequestItem) {
    try {
      const res = await acceptFriendRequest(u.user_id, u.target_bot_id || undefined);
      setIncoming((p) => p.filter((x) => x.friendship_id !== u.friendship_id));
      onChange();
      toast.success("Friend request accepted");
      if (res.channel_id) {
        selectChannel(res.channel_id);
      }
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to accept friend request. Try again.");
    }
  }

  async function decline(u: FriendRequestItem, incomingSide: boolean) {
    try {
      await cancelFriendRequest(u.friendship_id);
      if (incomingSide) {
        setIncoming((p) => p.filter((x) => x.friendship_id !== u.friendship_id));
        onChange();
      } else {
        setOutgoing((p) => p.filter((x) => x.friendship_id !== u.friendship_id));
      }
      toast.success(incomingSide ? "Request declined" : "Request cancelled");
    } catch (e) {
      toast.error(
        e instanceof Error
          ? e.message
          : incomingSide
            ? "Unable to decline request. Try again."
            : "Unable to cancel request. Try again.",
      );
    }
  }

  if (loading || loadError) return <AsyncContent loading={loading} error={loadError} onRetry={load}>{null}</AsyncContent>;
  if (!incoming.length && !outgoing.length)
    return <EmptyState icon={Clock} title="No pending requests." />;

  return (
    <div className="space-y-4">
      {incoming.length > 0 && (
        <ItemSection label="Incoming" presentationLevel="medium" controlSize="regular">
          {incoming.map((u) => (
            <EntityItem
              key={u.friendship_id}
              title={u.display_name || u.username}
              status={u.target_bot_name ? `@${u.username} → requesting Bot: ${u.target_bot_name}` : `@${u.username}`}
              subtitle={u.message || undefined}
              leading={<Avatar name={u.display_name || u.username} src={u.avatar_url ?? undefined} id={u.user_id} size="regular" />}
              actions={
                <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                  <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setInspectUser(u)} />
                  <IconButton label="Accept" tone="success" controlSize="compact" onClick={() => accept(u)}>
                    <Check className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                  <IconButton label="Decline" tone="danger" controlSize="compact" onClick={() => decline(u, true)}>
                    <X className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                </ButtonGroup>
              }
            />
          ))}
        </ItemSection>
      )}
      {outgoing.length > 0 && (
        <ItemSection label="Sent" presentationLevel="medium" controlSize="regular">
          {outgoing.map((u) => (
            <EntityItem
              key={u.friendship_id}
              title={u.display_name || u.username}
              status={`@${u.username}`}
              subtitle={u.message || undefined}
              leading={<Avatar name={u.display_name || u.username} src={u.avatar_url ?? undefined} id={u.user_id} size="regular" />}
              criticalStatus={
                <span className="inline-flex items-center gap-1">
                  {u.is_bot && <Badge tone="neutral">Bot</Badge>}
                  <Badge tone="neutral" indicator>Pending</Badge>
                </span>
              }
              actions={
                <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                  <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setInspectUser(u)} />
                  <IconButton label="Cancel request" tone="danger" controlSize="compact" onClick={() => decline(u, false)}>
                    <X className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                </ButtonGroup>
              }
            />
          ))}
        </ItemSection>
      )}

      {inspectUser && (
        <UserProfileDialog
          user={{
            user_id: inspectUser.user_id,
            username: inspectUser.username,
            display_name: inspectUser.display_name,
            avatar_url: inspectUser.avatar_url,
            is_bot: inspectUser.is_bot,
            relationship_status:
              inspectUser.direction === "incoming" ? "pending_incoming" : "pending_outgoing",
            friendship_id: inspectUser.friendship_id,
          }}
          onClose={() => setInspectUser(null)}
          onRelationshipChanged={() => {
            load();
            onChange();
          }}
        />
      )}
    </div>
  );
}

function AddTab() {
  const navigate = useNavigate();
  const selectChannel = useChatStore((s) => s.selectChannel);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<UserSearchResult[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [selectedUser, setSelectedUser] = useState<UserSearchResult | null>(null);

  // Debounced live search
  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setResults(null);
      setSearchError(null);
      setBusy(false);
      return;
    }
    setBusy(true);
    setSearchError(null);
    const timer = setTimeout(() => {
      searchUsers(q)
        .then((res) => {
          setResults(res);
          setSearchError(null);
        })
        .catch((err) => {
          setSearchError(err instanceof Error ? err.message : "Failed to search users");
          setResults(null);
        })
        .finally(() => {
          setBusy(false);
        });
    }, 300);
    return () => clearTimeout(timer);
  }, [query]);

  async function startChat(userId: string) {
    try {
      const dm = await createDm({ target_user_id: userId });
      selectChannel(dm.channel_id);
      navigate("/chat");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to start chat. Try again.");
    }
  }

  async function handleAccept(u: UserSearchResult) {
    try {
      const res = await acceptFriendRequest(u.user_id);
      toast.success("Friend request accepted");
      if (res.channel_id) {
        selectChannel(res.channel_id);
      }
      setResults((prev) =>
        prev
          ? prev.map((x) =>
              x.user_id === u.user_id ? { ...x, relationship_status: "friend" } : x
            )
          : null
      );
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to accept friend request. Try again.");
    }
  }

  async function handleCancelRequest(u: UserSearchResult) {
    if (!u.friendship_id) return;
    try {
      await cancelFriendRequest(u.friendship_id);
      toast.success("Request cancelled");
      setResults((prev) =>
        prev
          ? prev.map((x) =>
              x.user_id === u.user_id ? { ...x, relationship_status: "none" } : x
            )
          : null
      );
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to cancel friend request. Try again.");
    }
  }

  return (
    <div>

      <div className="mb-4">
        <Field
          label="Find people"
          htmlFor="friends-search"
          tip={<>Find people by <span className="text-content-secondary">username</span>,{" "}
          <span className="text-content-secondary">display name</span>, or exact{" "}
          <span className="text-content-secondary">user ID</span>.</>}
        >
          <SearchInput
            id="friends-search"
            aria-label="Search users"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search people..."
            controlSize="regular"
          />
        </Field>
      </div>

      {busy && <SurfaceSpinner />}

      {!busy && searchError && (
        <ErrorState title="Search failed" description={searchError} />
      )}

      {!busy && !searchError && results === null && (
        <EmptyState icon={Users} title="Type a name or ID to search for people." />
      )}

      {!busy && !searchError && results !== null && results.length === 0 && (
        <EmptyState icon={Users} title={`No users found matching "${query}".`} />
      )}

      {!busy && !searchError && results !== null && results.length > 0 && (
        <ItemList presentationLevel="medium" controlSize="regular">
          {results.map((u) => {
            const status = u.relationship_status || "none";
            return (
              <EntityItem
                key={u.user_id}
                title={u.display_name || u.username}
                status={`@${u.username}`}
                subtitle={u.bio || undefined}
                leading={<Avatar name={u.display_name || u.username} src={u.avatar_url ?? undefined} id={u.user_id} size="regular" />}
                criticalStatus={
                  status === "friend" ? (
                    <Badge tone="accent">Friend</Badge>
                  ) : status === "pending_outgoing" ? (
                    <Badge tone="neutral" indicator>Pending</Badge>
                  ) : u.is_bot ? (
                    <Badge tone="neutral">Bot</Badge>
                  ) : undefined
                }
                actions={
                  status === "friend" ? (
                    <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                      <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setSelectedUser(u)} />
                      <IconButton label="Send message" controlSize="compact" onClick={() => startChat(u.user_id)}>
                        <MessageSquare className={controlIconClasses.compact} aria-hidden="true" />
                      </IconButton>
                    </ButtonGroup>
                  ) : status === "pending_outgoing" ? (
                    <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                      <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setSelectedUser(u)} />
                      <IconButton label="Cancel request" tone="danger" controlSize="compact" onClick={() => handleCancelRequest(u)}>
                        <X className={controlIconClasses.compact} aria-hidden="true" />
                      </IconButton>
                    </ButtonGroup>
                  ) : status === "pending_incoming" ? (
                    <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                      <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setSelectedUser(u)} />
                      <IconButton label="Accept request" tone="success" controlSize="compact" onClick={() => handleAccept(u)}>
                        <Check className={controlIconClasses.compact} aria-hidden="true" />
                      </IconButton>
                      <IconButton label="Decline request" tone="danger" controlSize="compact" onClick={() => handleCancelRequest(u)}>
                        <X className={controlIconClasses.compact} aria-hidden="true" />
                      </IconButton>
                    </ButtonGroup>
                  ) : (
                    <ButtonGroup label={`Actions for ${u.display_name || u.username}`} controlSize="compact">
                      <ActionButton action="open" context="resourceCard" accessibleLabel={`View ${u.display_name || u.username}`} controlSize="compact" onClick={() => setSelectedUser(u)} />
                      <IconButton label={`Add ${u.display_name || u.username}`} tone="accent" controlSize="compact" onClick={() => setSelectedUser(u)}>
                        <UserPlus className={controlIconClasses.compact} aria-hidden="true" />
                      </IconButton>
                    </ButtonGroup>
                  )
                }
              />
            );
          })}
        </ItemList>
      )}

      {selectedUser && (
        <UserProfileDialog
          user={selectedUser}
          onClose={() => setSelectedUser(null)}
          onRelationshipChanged={() => {
            if (query.trim()) {
              searchUsers(query.trim()).then(setResults).catch(() => {});
            }
          }}
        />
      )}
    </div>
  );
}

function BlockedTab() {
  const [blocked, setBlocked] = useState<BlockedUser[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    listBlocks()
      .then(items => { setBlocked(items); setLoadError(null); })
      .catch(error => setLoadError(error instanceof Error ? error.message : "Failed to load blocked users"))
      .finally(() => setLoading(false));
  }, []);
  useEffect(() => {
    load();
  }, [load]);

  async function unblock(u: BlockedUser) {
    try {
      await unblockUser(u.user_id);
      setBlocked((p) => p.filter((x) => x.user_id !== u.user_id));
      toast.success("Unblocked");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Unable to unblock user. Try again.");
    }
  }

  if (loading || loadError) return <AsyncContent loading={loading} error={loadError} onRetry={load}>{null}</AsyncContent>;
  if (!blocked.length) return <EmptyState icon={Ban} title="No blocked users." />;

  return (
    <ItemList presentationLevel="medium" controlSize="regular">
      {blocked.map((u) => (
        <EntityItem
          key={u.user_id}
          title={u.display_name || u.username}
          status={`@${u.username}`}
          leading={<Avatar name={u.display_name || u.username} src={u.avatar_url ?? undefined} id={u.user_id} size="regular" />}
          actions={
            <Button
              variant="secondary"
              action="unblock"
              aria-label={`Unblock ${u.display_name || u.username}`}
              onClick={() => unblock(u)}
              controlSize="compact"
            />
          }
        />
      ))}
    </ItemList>
  );
}
