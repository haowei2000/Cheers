import { PairingState } from "@/api/hosts";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { preferredAgent, type HostPairing } from "@/api/bots";
import { queryClient } from "@/lib/queryClient";
import { CreateHostWizard, ConnectionStep } from "./CreateHostWizard";
import { initialPairingState } from "./useHostPairing";

vi.mock("react-router-dom", () => ({ useNavigate: () => vi.fn() }));
vi.mock("@/lib/serverConfig", () => ({
  isTauri: () => true,
  serverOrigin: () => "https://cheers.example.com",
}));

const bot = { bot_id: "bot-123", username: "helper-bot", bridge_provider: "claude" };
const code = "cp_live_48392019";

function renderConnection(overrides: Partial<HostPairing> = {}, failed = false) {
  const pairing: HostPairing = {
    pairing_code: code, pairing_id: "p", device_name: "Mac", status: PairingState.Pending,
    expires_at: new Date(Date.now() + 900_000).toISOString(), ttl_secs: 900,
    bot_id: bot.bot_id, host_id: "new", agent_type: "claude", live_pairings: 1,
    redeem_path: "/hosts/redeem", control_url: "wss://cheers.example.com",
    reachability: { configured: true, public_base: "https://cheers.example.com" },
    ...overrides,
  };
  queryClient.setQueryData(["hosts", "guidance"], {
    pairing_code_placeholder: "{{code}}", prompt_template: "Pair {{code}}",
  });
  const flow = { ...initialPairingState(pairing), checkFailed: failed, change: vi.fn() };
  return renderToStaticMarkup(
    <ConnectionStep bot={bot} agent="claude" flow={flow} mint={vi.fn()} finish={vi.fn()} back={vi.fn()} />,
  );
}

afterEach(() => queryClient.clear());

describe("CreateHostWizard", () => {
  it("prioritizes agent and project setup on this Mac", () => {
    const markup = renderToStaticMarkup(<CreateHostWizard bots={[bot]} onDone={vi.fn()} onClose={vi.fn()} />);
    expect(markup).toContain("Project folder");
    expect(markup).toContain("Set up on another computer");
    expect(markup).not.toContain("Run installer");
  });

  it("defaults to the registered agent and preserves registry IDs", () => {
    expect(preferredAgent(bot)).toBe("claude");
    expect(preferredAgent({ ...bot, bridge_provider: "gemini" })).toBe("gemini");
    expect(preferredAgent({ ...bot, bridge_provider: "generic" })).toBe("codex");
  });

  it("hides stale codes for other bots, other agents, expiry and failed status checks", () => {
    for (const markup of [
      renderConnection({ expires_at: "2000-01-01T00:00:00Z" }),
      renderConnection({ bot_id: "other-bot" }),
      renderConnection({ agent_type: "codex" }),
      renderConnection({}, true),
    ]) {
      expect(markup).not.toContain(code);
      expect(markup).not.toContain("Copy command");
      expect(markup).not.toContain("Copy prompt");
    }
    expect(renderConnection({ expires_at: "2000-01-01T00:00:00Z" })).toContain("Code expired");
    expect(renderConnection({}, true)).toContain("Retrying automatically");
  });

  it("shows one connection method at a time with the prompt separated from its instructions", () => {
    const markup = renderConnection();
    expect(markup).toContain("Manual setup");
    expect(markup).toContain("Run in terminal");
    expect(markup).toContain("Ask your agent");
    expect(markup).toContain('aria-label="Connection method"');
    expect(markup).toContain('<pre class="rounded-sm bg-control');
    expect(markup.indexOf("Pair cp_live_48392019</pre>")).toBeLessThan(markup.indexOf("On the other computer, paste this prompt"));
    expect(markup).not.toContain("CHEERS_PAIRING_CODE");
    expect(markup).toMatch(/<button[^>]*bg-control [^>]*aria-label="Replace pairing code"/);
    expect(markup).toMatch(/<button[^>]*bg-content-strong [^>]*title="Copy prompt"/);
    expect(markup).toContain('title="Copy prompt"');
    expect(markup).toContain("cp_live_48392019");
  });
});
