import { BotHostBindingStatus, PairingState } from "@/api/hosts";
import type { HostPairing } from "@/api/bots";
import { initialPairingState, pairingReducer } from "./useHostPairing";

import { describe, expect, it } from "vitest";
import { formatCountdown, secondsUntil } from "./PairingInstructions";

const NOW = Date.parse("2026-08-16T10:00:00Z");

describe("pairing code clock", () => {
  it("counts down to the code's own expiry", () => {
    expect(secondsUntil("2026-08-16T10:15:00Z", NOW)).toBe(900);
    expect(secondsUntil("2026-08-16T10:00:30Z", NOW)).toBe(30);
  });

  it("reads a past or unusable deadline as expired, never as time remaining", () => {
    expect(secondsUntil("2026-08-16T09:59:00Z", NOW)).toBe(0);
    expect(secondsUntil(undefined, NOW)).toBe(0);
    expect(secondsUntil("not a timestamp", NOW)).toBe(0);
  });

  it("formats as m:ss", () => {
    expect(formatCountdown(900)).toBe("15:00");
    expect(formatCountdown(61)).toBe("1:01");
    expect(formatCountdown(9)).toBe("0:09");
    expect(formatCountdown(-5)).toBe("0:00");
  });
});

describe("pairing one specific device", () => {
  const a = { host_id: "A", status: BotHostBindingStatus.Active, online: true } as const;
  const b = { host_id: "B", status: BotHostBindingStatus.Active, online: false } as const;
  const current = initialPairingState({ host_id: "B" } as HostPairing);
  const event = { type: "observe", hostId: "B" } as const;
  it("does not claim that a new host is paired just because A is online", () => {
    expect(pairingReducer(current, { ...event, hosts: [a], pairingState: PairingState.Pending }).phase).toBe("pending");
    expect(pairingReducer(current, { ...event, hosts: [a], pairingState: PairingState.Expired }).phase).toBe("expired");
    expect(pairingReducer(current, { ...event, hosts: [a], pairingState: PairingState.Revoked }).phase).toBe("revoked");
    expect(pairingReducer(current, { ...event, hosts: [a] }).phase).toBe("missing");
  });
  it("distinguishes connecting, active, standby and revoked on B", () => {
    const active = { ...a, host_id: "B" };
    const connecting = pairingReducer(current, { ...event, hosts: [{ ...active, online: false }] });
    expect(connecting.phase).toBe("connecting");
    const online = pairingReducer(connecting, { ...event, hosts: [active] });
    expect(online.phase).toBe("online");
    const standby = pairingReducer(online, { ...event, hosts: [{ ...active, status: BotHostBindingStatus.Standby }] });
    expect(standby.phase).toBe("standby");
    expect(pairingReducer(standby, { ...event, hosts: [{ ...active, revoked_at: "now" }] }).phase).toBe("revoked");
  });
  it("only reports offline after verifying the data channel was online", () => {
    const host = { ...b, status: BotHostBindingStatus.Active, connected_at: "control-only" } as const;
    const check = { ...event, hosts: [host] };
    expect(pairingReducer(current, check).phase).toBe("connecting");
    const online = pairingReducer(current, { ...event, hosts: [{ ...host, online: true }] });
    const offline = pairingReducer(online, check);
    expect(offline.phase).toBe("offline");
    expect(pairingReducer(offline, check).phase).toBe("offline");
    expect(pairingReducer(offline, { ...event, hosts: [{ ...host, online: true }] }).phase).toBe("online");
  });
  it("never treats an unknown status as a live device", () => {
    const future = JSON.parse('{"host_id":"B","status":"online","online":true}');
    expect(pairingReducer(current, { ...event, hosts: [future] }).phase).toBe("unknown");
  });
  it("rejects stale reads after replacement, cancellation or during a mutation", () => {
    const stale = { ...event, hostId: "A", hosts: [a] };
    expect(pairingReducer(current, stale)).toBe(current);
    const busy = pairingReducer(current, { type: "begin" });
    const check = { ...event, hosts: [b] };
    expect(pairingReducer(busy, check)).toBe(busy);
    const cleared = pairingReducer(busy, { type: "reset", pairing: null });
    expect(pairingReducer(cleared, check)).toBe(cleared);
    expect(cleared.pairing).toBeNull();
  });
  it("keeps the previous code on cancellation failure and recovers after a failed poll", () => {
    const failed = pairingReducer(current, { type: "error", message: "Failed to cancel" });
    expect(failed.pairing).toBe(current.pairing);
    const retrying = pairingReducer(failed, { ...event, hosts: null });
    expect(retrying.checkFailed).toBe(true);
    expect(pairingReducer(retrying, { ...event, hosts: [b] }).checkFailed).toBe(false);
  });
});
