import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import {
  AgentGlyph,
  AppleMark,
  GitHubMark,
  GoogleMark,
  LoginProviderMark,
  OpenerGlyph,
  acpAgentBrandKeys,
  agentBrandIcons,
  agentIconFor,
  brandIcon,
  iconOnlyLoginProviderBrandKeys,
  loginProviderBrandDefinitions,
  openerBrandKeys,
  supportedLoginProviderBrandKeys,
} from "./index";

describe("third-party brand registry", () => {
  it("keeps official sign-in marks as SVG artwork", () => {
    for (const Mark of [AppleMark, GoogleMark, GitHubMark]) {
      expect(renderToStaticMarkup(<Mark />)).toContain('viewBox="0 0 24 24"');
    }
  });

  it("resolves common agent aliases through one ordered registry", () => {
    expect(agentIconFor("Claude Sonnet")?.title).toBe("Claude");
    expect(agentIconFor("OpenAI Codex")?.title).toBe("OpenAI");
    expect(agentIconFor("Gemini")?.title).toBe("Gemini");
    expect(agentIconFor("DeepSeek coder")?.key).toBe("deepseek");
    expect(agentIconFor("Mistral Large")?.key).toBe("mistral");
    expect(agentIconFor("opencode acp")?.key).toBe("openCode");
    expect(agentIconFor("qwen code")?.key).toBe("qwen");
    expect(agentIconFor("unknown agent")).toBeNull();
  });

  it("resolves stable brand keys independently of display names", () => {
    expect(brandIcon("githubCopilot").title).toBe("Copilot");
    expect(brandIcon("perplexity").title).toBe("Perplexity");
    expect(new Set(agentBrandIcons.map((icon) => icon.key)).size).toBe(agentBrandIcons.length);
    expect(acpAgentBrandKeys.has("cline")).toBe(true);
    expect(acpAgentBrandKeys.has("dockerAgent")).toBe(true);
  });

  it("registers common login marks without claiming unsupported OAuth providers", () => {
    expect(supportedLoginProviderBrandKeys).toEqual(["apple", "google", "github"]);
    expect(iconOnlyLoginProviderBrandKeys).toContain("microsoft");
    expect(loginProviderBrandDefinitions).toHaveLength(11);
    for (const provider of loginProviderBrandDefinitions) {
      const markup = renderToStaticMarkup(<LoginProviderMark provider={provider.key} />);
      expect(markup).toContain('viewBox="0 0 24 24"');
      expect(markup).toContain('aria-hidden="true"');
    }
  });

  it("renders every registered agent mark with an accessible name", () => {
    for (const icon of agentBrandIcons) {
      const markup = renderToStaticMarkup(<AgentGlyph icon={icon} />);
      expect(markup).toContain(`aria-label="${icon.title}"`);
      expect(markup).toContain('role="img"');
    }
  });

  it("keeps desktop opener marks in the shared brand adapter", () => {
    for (const key of openerBrandKeys) {
      expect(renderToStaticMarkup(<OpenerGlyph k={key} />)).toContain('viewBox="0 0 24 24"');
    }
    expect(renderToStaticMarkup(<OpenerGlyph k="future-editor" />)).toContain("#3F3F46");
  });
});
