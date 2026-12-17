import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Copy } from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { getMe, updateMe } from "@/api/users";
import { uploadUserAvatar } from "@/api/avatars";
import { AvatarUpload } from "@/components/ui/AvatarUpload";
import { ErrorState } from "@/components/ui/error-state";
import { Field, SectionHead } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { EntityItem, ItemList, OperationsItem } from "@/components/ui/item";
import { OverflowText } from "@/components/ui/overflow-text";
import { Separator } from "@/components/ui/separator";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import { Textarea } from "@/components/ui/textarea";
import { useAuthStore } from "@/stores/authStore";
import { queryKeys } from "@/lib/queryClient";

type Me = Awaited<ReturnType<typeof getMe>>;

function savedFields(me: Me) {
  return {
    displayName: me.display_name ?? "",
    statusEmoji: me.status_emoji ?? "",
    statusText: me.status_text ?? "",
    bio: me.bio ?? "",
  };
}

/** Merge the fresh profile into the signed-in user so it updates everywhere. */
function syncAuthUser(
  me: Me,
  setAuth: ReturnType<typeof useAuthStore.getState>["setAuth"],
  token: string | null,
) {
  if (!token) return;
  const currentUser = useAuthStore.getState().user;
  setAuth({ ...(currentUser ?? { user_id: me.user_id, display_name: null }), ...me }, token);
}

/** Self-service editor for display name, status line (emoji + text), and bio. */
export function ProfileEditCard() {
  const user = useAuthStore((s) => s.user);
  const setAuth = useAuthStore((s) => s.setAuth);
  const token = useAuthStore((s) => s.token);
  const queryClient = useQueryClient();
  const profile = useQuery({ queryKey: queryKeys.currentUser, queryFn: getMe });
  const [displayName, setDisplayName] = useState("");
  const [statusEmoji, setStatusEmoji] = useState("");
  const [statusText, setStatusText] = useState("");
  const [bio, setBio] = useState("");
  const [avatarUrl, setAvatarUrl] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState(false);
  const [savedProfile, setSavedProfile] = useState({
    displayName: "",
    statusEmoji: "",
    statusText: "",
    bio: "",
  });

  const initializedRef = useRef(false);
  const savedProfileRef = useRef(savedProfile);
  savedProfileRef.current = savedProfile;

  useEffect(() => {
    const me = profile.data;
    if (!me) return;
    const nextSaved = savedFields(me);
    const prevSaved = savedProfileRef.current;
    if (!initializedRef.current) {
      initializedRef.current = true;
      setDisplayName(nextSaved.displayName);
      setStatusEmoji(nextSaved.statusEmoji);
      setStatusText(nextSaved.statusText);
      setBio(nextSaved.bio);
    } else {
      setDisplayName((cur) => (cur === prevSaved.displayName ? nextSaved.displayName : cur));
      setStatusEmoji((cur) => (cur === prevSaved.statusEmoji ? nextSaved.statusEmoji : cur));
      setStatusText((cur) => (cur === prevSaved.statusText ? nextSaved.statusText : cur));
      setBio((cur) => (cur === prevSaved.bio ? nextSaved.bio : cur));
    }
    setSavedProfile(nextSaved);
    setAvatarUrl(me.avatar_url ?? null);
    syncAuthUser(me, setAuth, token);
  }, [profile.data, setAuth, token]);

  const saveProfile = useMutation({
    mutationFn: updateMe,
    onSuccess: (me) => {
      queryClient.setQueryData(queryKeys.currentUser, me);
      syncAuthUser(me, setAuth, token);
    },
  });

  async function save() {
    if (!profile.isSuccess || saveProfile.isPending) return;
    const next = {
      display_name: displayName.trim(),
      status_emoji: statusEmoji.trim(),
      status_text: statusText.trim(),
      bio: bio.trim(),
    };
    if (
      next.display_name === savedProfile.displayName &&
      next.status_emoji === savedProfile.statusEmoji &&
      next.status_text === savedProfile.statusText &&
      next.bio === savedProfile.bio
    ) {
      return;
    }
    setSaveState("saving");
    setSaveError(null);
    try {
      const me = await saveProfile.mutateAsync(next);
      setSavedProfile(savedFields(me));
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to save profile");
      setSaveState("error");
    }
  }

  async function handleAvatarUpload(file: File) {
    const url = await uploadUserAvatar(file);
    setAvatarUrl(url);
    queryClient.setQueryData(queryKeys.currentUser, (current: Me | undefined) =>
      current ? { ...current, avatar_url: url } : current,
    );
    // Hydrate the store so the avatar updates everywhere it's shown.
    if (token) setAuth({ ...(user ?? { user_id: "", display_name: null }), avatar_url: url }, token);
    return url;
  }

  // Load failed: don't render the editable form. Saving an empty form over a
  // profile that never hydrated would silently wipe the user's real details.
  if (profile.isError) {
    return (
      <ErrorState
        title="Couldn't load your profile"
        description="Editing is disabled until it loads so your saved details aren't overwritten. Check your connection and try again."
        action={{ label: "Retry", onClick: () => void profile.refetch() }}
      />
    );
  }

  const handle = user?.username ?? user?.user_id?.slice(0, 8);

  async function copyUserId() {
    if (!user?.user_id) return;
    try {
      await navigator.clipboard.writeText(user.user_id);
      setCopiedId(true);
      window.setTimeout(() => setCopiedId(false), 1500);
    } catch {
      toast.error("Clipboard unavailable — select and copy manually");
    }
  }

  return (
    <div className="space-y-6">
      <div className="space-y-2">
        <EntityItem
          leading={
            <AvatarUpload
              name={displayName || user?.username}
              id={user?.user_id}
              src={avatarUrl}
              size="regular"
              onUpload={handleAvatarUpload}
            />
          }
          title={
            <>
              {statusEmoji && <span className="mr-1">{statusEmoji}</span>}
              {displayName || user?.username || "Unknown"}
            </>
          }
          subtitle={`@${handle}${statusText ? ` · ${statusText}` : ""}`}
        />
        <Separator />
      </div>

      <AutoSaveSection title="Profile details" saveState={saveState} error={saveError}>
        <div className="space-y-4">
          <Field label="Display name" htmlFor="pf-name">
            <Input
              id="pf-name"
              value={displayName}
              disabled={!profile.isSuccess}
              onChange={(e) => setDisplayName(e.target.value)}
              onBlur={() => void save()}
              placeholder="Your name"
            />
          </Field>

          <Field label="Status">
            <div className="grid grid-cols-[minmax(0,7rem)_minmax(0,1fr)] gap-2 max-sm:grid-cols-1">
              <Input
                value={statusEmoji}
                disabled={!profile.isSuccess}
                onChange={(e) => setStatusEmoji(e.target.value)}
                onBlur={() => void save()}
                placeholder="Emoji"
                maxLength={8}
                aria-label="Status emoji"
              />
              <Input
                value={statusText}
                disabled={!profile.isSuccess}
                onChange={(e) => setStatusText(e.target.value)}
                onBlur={() => void save()}
                placeholder="What you're up to"
                maxLength={140}
                aria-label="Status text"
              />
            </div>
          </Field>

          <Field label="Bio" htmlFor="pf-bio">
            <Textarea
              id="pf-bio"
              value={bio}
              disabled={!profile.isSuccess}
              onChange={(e) => setBio(e.target.value)}
              onBlur={() => void save()}
              placeholder="A little about you"
              rows={3}
              className="resize-y"
            />
          </Field>
        </div>
      </AutoSaveSection>

      <div>
        <SectionHead className="mb-2">Details</SectionHead>
        <ItemList presentationLevel="medium" controlSize="regular">
          <OperationsItem
            title={
              <OverflowText fullText={`User ID: ${user?.user_id ?? "—"}`} className="w-full">
                <span className="block truncate">
                  <span className="text-content-muted">User ID</span>
                  <span className="ml-3 font-code text-compact font-normal text-content-secondary">
                    {user?.user_id ?? "—"}
                  </span>
                </span>
              </OverflowText>
            }
            actions={user?.user_id ? (
              <IconButton label="Copy user ID" controlSize="regular" onClick={() => void copyUserId()}>
                {copiedId ? <Check className="h-4 w-4 text-success-400" /> : <Copy className="h-4 w-4" />}
              </IconButton>
            ) : undefined}
          />
          <OperationsItem
            title={
              <span>
                <span className="text-content-muted">Role</span>
                <span className="ml-3 capitalize text-content-secondary">{user?.role ?? "user"}</span>
              </span>
            }
          />
        </ItemList>
      </div>
    </div>
  );
}
