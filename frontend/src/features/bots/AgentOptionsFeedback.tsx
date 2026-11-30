import { Banner } from "@/components/ui/banner";
import { messageOf } from "@/lib/notify";

/** Shared discovery feedback for bot defaults and per-session controls. */
export function AgentOptionsFeedback({ loading = false, error, onRetry }: {
  loading?: boolean;
  error?: unknown;
  onRetry: () => void;
}) {
  const text = error
    ? `Could not load agent options. ${messageOf(error)}`
    : loading
      ? "Loading agent options…"
      : "No agent options available yet. They appear when the agent starts a session.";
  return (
    <Banner
      severity={error ? "error" : "info"}
      action={!loading ? { label: "Retry", onClick: onRetry } : undefined}
      aria-busy={loading}
    >
      {text}
    </Banner>
  );
}
