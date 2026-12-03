import { useCallback, useEffect, useState } from "react";
import toast from "react-hot-toast";
import { getBotSocialPolicy, updateBotSocialPolicy } from "@/api/bots";
import { Field, SectionHead } from "@/components/ui/field";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { SurfaceSpinner } from "@/components/ui/spinner";

export function BotSocialAccessSection({ botId }: { botId: string }) {
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const [visibility, setVisibility] = useState<"public" | "friends" | "private">("public");
  const [friendPolicy, setFriendPolicy] = useState<"open" | "require_approval" | "disabled">("open");
  const [invitePolicy, setInvitePolicy] = useState<"open" | "require_approval">("require_approval");

  const load = useCallback(() => {
    setLoading(true);
    getBotSocialPolicy(botId)
      .then((p) => {
        setVisibility(p.visibility);
        setFriendPolicy(p.friend_policy);
        setInvitePolicy(p.invite_policy);
      })
      .catch((e) => toast.error(e instanceof Error ? e.message : "Unable to load social policy. Try again."))
      .finally(() => setLoading(false));
  }, [botId]);

  useEffect(() => {
    load();
  }, [load]);

  async function savePolicy(
    patch: Parameters<typeof updateBotSocialPolicy>[1],
    success: string,
    failure: string,
  ) {
    setBusy(true);
    try {
      await updateBotSocialPolicy(botId, patch);
      toast.success(success);
    } catch {
      toast.error(failure);
    } finally {
      setBusy(false);
    }
  }

  function handleVisibilityChange(next: "public" | "friends" | "private") {
    setVisibility(next);
    return savePolicy({ visibility: next }, "Discovery visibility updated", "Failed to update visibility");
  }

  function handleFriendPolicyChange(next: "open" | "require_approval" | "disabled") {
    setFriendPolicy(next);
    return savePolicy(
      { friend_policy: next },
      "Friend request policy updated",
      "Failed to update friend request policy",
    );
  }

  function handleInvitePolicyChange(next: "open" | "require_approval") {
    setInvitePolicy(next);
    return savePolicy(
      { invite_policy: next },
      "Channel invitation policy updated",
      "Failed to update invitation policy",
    );
  }

  if (loading) {
    return <SurfaceSpinner />;
  }

  return (
    <section className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <SectionHead className="mb-0" tip="Configure how other users and channels discover, interact with, and invite this bot.">
          Social Access
        </SectionHead>
      </div>

      <div className="grid gap-4 sm:grid-cols-2">
        <Field
          label="Search Discovery"
          tip="Controls who can find and view this bot in global search and member directories."
        >
          <DropdownSelect
            ariaLabel="Search Discovery"
            controlWidth="fill"
            label={
              visibility === "public"
                ? "Public (Anyone can search)"
                : visibility === "friends"
                  ? "Friends only"
                  : "Private (Hidden from search)"
            }
            value={visibility}
            options={[
              { value: "public", label: "Public (Anyone can search)" },
              { value: "friends", label: "Friends only" },
              { value: "private", label: "Private (Hidden from search)" },
            ]}
            onSelect={(next) => {
              if (!busy) void handleVisibilityChange(next as "public" | "friends" | "private");
            }}
          />
        </Field>

        <Field
          label="Friend Requests"
          tip="Controls policy when another user sends a direct friend request to this bot."
        >
          <DropdownSelect
            ariaLabel="Friend Requests"
            controlWidth="fill"
            label={
              friendPolicy === "open"
                ? "Auto-accept (Open)"
                : friendPolicy === "require_approval"
                  ? "Require approval"
                  : "Disabled (Reject requests)"
            }
            value={friendPolicy}
            options={[
              { value: "open", label: "Auto-accept (Open)" },
              { value: "require_approval", label: "Require approval" },
              { value: "disabled", label: "Disabled (Reject requests)" },
            ]}
            onSelect={(next) => {
              if (!busy) void handleFriendPolicyChange(next as "open" | "require_approval" | "disabled");
            }}
          />
        </Field>

        <Field
          label="Channel Invitations"
          tip="Controls authorization policy when members invite this bot into a group or channel."
          className="sm:col-span-2"
        >
          <DropdownSelect
            ariaLabel="Channel Invitations"
            controlWidth="fill"
            label={invitePolicy === "open" ? "Direct join (Open)" : "Require approval (Owner confirmation)"}
            value={invitePolicy}
            options={[
              { value: "open", label: "Direct join (Open)" },
              { value: "require_approval", label: "Require approval (Owner confirmation)" },
            ]}
            onSelect={(next) => {
              if (!busy) void handleInvitePolicyChange(next as "open" | "require_approval");
            }}
          />
        </Field>
      </div>
    </section>
  );
}
