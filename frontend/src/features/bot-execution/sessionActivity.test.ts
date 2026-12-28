import { describe, expect, it } from "vitest";
import { ActivityState, RuntimeSessionStatus, SessionRole, sessionActivity } from "./sessionActivity";

describe("sessionActivity", () => {
  it.each([
    [RuntimeSessionStatus.Busy, ActivityState.Running, "Running"],
    [ActivityState.Running, ActivityState.Running, "Running"],
    [RuntimeSessionStatus.Idle, ActivityState.Idle, "Idle"],
    [ActivityState.RequiresAction, ActivityState.RequiresAction, "Needs attention"],
    [ActivityState.Unknown, ActivityState.Unknown, "Unknown"],
    [RuntimeSessionStatus.Active, ActivityState.Unknown, "Unknown"],
    [RuntimeSessionStatus.Paused, ActivityState.Unknown, "Paused"],
    [RuntimeSessionStatus.Error, ActivityState.Unknown, "Error"],
    [undefined, ActivityState.Unknown, "Unknown"],
  ] as const)("interprets %s without guessing foreground work", (status, state, label) => {
    expect(sessionActivity(status)).toMatchObject({ state, label });
  });

  it("uses the gateway activity when the connector still reports busy", () => {
    expect(sessionActivity(RuntimeSessionStatus.Busy, ActivityState.RequiresAction).state)
      .toBe(ActivityState.RequiresAction);
    expect(sessionActivity(RuntimeSessionStatus.Busy, ActivityState.Unknown).state)
      .toBe(ActivityState.Unknown);
    expect(sessionActivity(RuntimeSessionStatus.Error, ActivityState.Unknown).label).toBe("Error");
  });

  it("preserves the gateway JSON labels", () => {
    expect(Object.values(ActivityState)).toEqual(["unknown", "idle", "running", "requires_action"]);
    expect(Object.values(RuntimeSessionStatus)).toEqual([
      "active", "busy", "idle", "paused", "terminated", "revoked", "expired", "error",
    ]);
    expect(Object.values(SessionRole)).toEqual(["primary", "other"]);
  });
});
