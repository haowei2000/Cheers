import { beforeEach, describe, expect, it, vi } from "vitest";
import { connectPairedHost, prepareLocalHost, startLocalHost, type PairingProgress } from "./localHostConnection";
import { invokeDesktop } from "@/lib/desktop";
import { cancelHostPairing, createHost, listConnectorHosts, redeemHostPairing, revokeConnectorHost } from "@/api/bots";

vi.mock("@/lib/desktop", () => ({ invokeDesktop: vi.fn() }));
vi.mock("@/api/bots", () => ({ cancelHostPairing: vi.fn(), createHost: vi.fn(), listConnectorHosts: vi.fn(), redeemHostPairing: vi.fn(), revokeConnectorHost: vi.fn() }));

describe("local host connection", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(createHost).mockResolvedValue({ host_id: "new-host", pairing_code: "single-use" } as never);
    vi.mocked(redeemHostPairing).mockResolvedValue({ bot_id: "bot", host_id: "new-host", agent_type: "codex", account_id: "helper", config_toml: "config", credential: "secret", credential_file: "secrets/host" } as never);
    vi.mocked(invokeDesktop).mockImplementation(async (command) => {
      if (command === "detect_agents") return [{ key: "codex", label: "Codex", installed: true, installable: true }] as never;
      if (command === "connector_write_onboarded") return "/config.toml" as never;
      if (command === "connector_list") return [] as never;
      return undefined as never;
    });
  });

  it("does not retry a rejected code or advance to setup", async () => {
    const checkpoint = vi.fn();
    vi.mocked(redeemHostPairing).mockRejectedValueOnce(new Error("expired"));
    await expect(connectPairedHost("bad", checkpoint)).rejects.toThrow("expired");
    expect(checkpoint).not.toHaveBeenCalled();
    expect(invokeDesktop).not.toHaveBeenCalled();
  });

  it.each(["install_agent", "connector_write_onboarded", "connector_start"])(
    "resumes after %s fails without another redemption", async failure => {
      const steps: PairingProgress[] = [];
      const save = (step: PairingProgress) => steps.push(step);
      const desktop = vi.mocked(invokeDesktop);
      const defaultCommand = desktop.getMockImplementation()!;
      let interrupted = false;
      desktop.mockImplementation(async (command, args) => {
        if (command === failure && !interrupted) {
          interrupted = true;
          throw new Error("temporary failure");
        }
        if (command === "detect_agents" && !interrupted) {
          return [{ key: "codex", installed: false, installable: true }] as never;
        }
        return defaultCommand(command, args);
      });
      await expect(connectPairedHost("code", save)).rejects.toThrow("temporary failure");
      const resume = steps[steps.length - 1];
      expect(resume.stage).toBe(failure === "connector_start" ? "start" : "save");
      await connectPairedHost(resume, save);
      expect(steps.map(step => step.stage)).toEqual(["save", "start"]);
      expect(redeemHostPairing).toHaveBeenCalledTimes(1);
      expect(desktop.mock.calls.filter(([cmd]) => cmd === "connector_write_onboarded"))
        .toHaveLength(failure === "connector_write_onboarded" ? 2 : 1);
      expect(invokeDesktop).toHaveBeenCalledWith("connector_start", { name: "helper-new-host", configPath: "/config.toml" });
      expect(listConnectorHosts).not.toHaveBeenCalled();
      expect(revokeConnectorHost).not.toHaveBeenCalled();
    },
  );

  it("does not allocate a host when agent detection fails", async () => {
    vi.mocked(invokeDesktop).mockRejectedValueOnce(new Error("offline registry"));
    await expect(prepareLocalHost("bot", "codex", "/project")).rejects.toThrow("offline registry");
    expect(createHost).not.toHaveBeenCalled();
  });

  it("saves the selected project with credentials before starting", async () => {
    const host = await prepareLocalHost("bot", "codex", "/project");
    expect(invokeDesktop).toHaveBeenCalledWith("connector_write_onboarded", expect.objectContaining({ workspacePath: "/project", instanceName: "helper-new-host" }));
    expect(invokeDesktop).not.toHaveBeenCalledWith("connector_start", expect.anything());
    vi.mocked(listConnectorHosts).mockResolvedValue([{ host_id: "new-host", online: true, status: "active" }] as never);
    await startLocalHost(host);
    expect(createHost).toHaveBeenCalledTimes(1);
  });

  it("only cancels the code if the redemption response is lost", async () => {
    vi.mocked(redeemHostPairing).mockRejectedValueOnce(new Error("network error"));
    vi.mocked(cancelHostPairing).mockRejectedValueOnce(new Error("already redeemed"));
    await expect(prepareLocalHost("bot", "codex", "/project")).rejects.toThrow("network error");
    expect(cancelHostPairing).toHaveBeenCalledWith("bot", "new-host");
    expect(revokeConnectorHost).not.toHaveBeenCalled();
  });

  it("revokes an allocated host if saving its configuration fails", async () => {
    vi.mocked(invokeDesktop).mockImplementation(async (command) => {
      if (command === "detect_agents") return [{ key: "codex", installed: true }] as never;
      throw new Error("folder no longer exists");
    });
    await expect(prepareLocalHost("bot", "codex", "/project")).rejects.toThrow("folder no longer exists");
    expect(revokeConnectorHost).toHaveBeenCalledWith("bot", "new-host");
  });

  it("reuses a running saved host on retry and reports standby", async () => {
    vi.mocked(invokeDesktop).mockResolvedValueOnce([{ name: "helper-new-host", running: true }] as never);
    vi.mocked(listConnectorHosts).mockResolvedValue([{ host_id: "new-host", online: false, status: "standby" }] as never);
    await expect(startLocalHost({ botId: "bot", hostId: "new-host", name: "helper-new-host", configPath: "/config.toml" })).resolves.toBe("standby");
    expect(invokeDesktop).not.toHaveBeenCalledWith("connector_start", expect.anything());
    expect(createHost).not.toHaveBeenCalled();
  });

  it("checks the new host rather than an already online host for the same bot", async () => {
    vi.useFakeTimers();
    try {
      vi.mocked(listConnectorHosts)
        .mockResolvedValueOnce([
          { host_id: "other-host", online: true, status: "active" },
          { host_id: "new-host", online: false, status: "standby", revoked_at: "2026-01-01" },
        ] as never)
        .mockResolvedValueOnce([{ host_id: "new-host", online: true, status: "active" }] as never);
      const started = startLocalHost({ botId: "bot", hostId: "new-host", name: "helper", configPath: "/config.toml" });
      await vi.runAllTimersAsync();
      expect(await started).toBe("active");
      expect(listConnectorHosts).toHaveBeenCalledTimes(2);
    } finally { vi.useRealTimers(); }
  });
});
