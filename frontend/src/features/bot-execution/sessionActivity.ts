// Snake-case values are the JSON contract with the gateway.
export enum ActivityState {
  Unknown = "unknown",
  Idle = "idle",
  Running = "running",
  RequiresAction = "requires_action",
}

export enum RuntimeSessionStatus {
  Active = "active",
  Busy = "busy",
  Idle = "idle",
  Paused = "paused",
  Terminated = "terminated",
  Revoked = "revoked",
  Expired = "expired",
  Error = "error",
}

// Compatibility field computed from the binding rank.
export enum SessionRole {
  Primary = "primary",
  Other = "other",
}

const presentation = {
  [ActivityState.Unknown]: { label: "Unknown", dot: "bg-zinc-600" },
  [ActivityState.Idle]: { label: "Idle", dot: "bg-zinc-600" },
  [ActivityState.Running]: { label: "Running", dot: "bg-emerald-500" },
  [ActivityState.RequiresAction]: { label: "Needs attention", dot: "bg-amber-400" },
} satisfies Record<ActivityState, { label: string; dot: string }>;

export function sessionActivity(
  status: RuntimeSessionStatus | ActivityState | undefined,
  observed?: ActivityState,
) {
  // Old gateways only sent status. Keep diagnostic labels when activity is unknown.
  const diagnostic = status === RuntimeSessionStatus.Paused || status === RuntimeSessionStatus.Error;
  const value = observed === ActivityState.Unknown && diagnostic ? status : observed ?? status;
  let state = ActivityState.Unknown;
  switch (value) {
    case RuntimeSessionStatus.Busy:
    case ActivityState.Running:
      state = ActivityState.Running;
      break;
    case ActivityState.Idle:
      state = ActivityState.Idle;
      break;
    case ActivityState.RequiresAction:
      state = ActivityState.RequiresAction;
      break;
    case RuntimeSessionStatus.Paused:
      return { state, label: "Paused", dot: "bg-amber-400" };
    case RuntimeSessionStatus.Error:
      return { state, label: "Error", dot: "bg-red-400" };
  }
  return { state, ...presentation[state] };
}
