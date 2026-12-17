export {
  AgentGlyph,
  acpAgentBrandKeys,
  agentBrandIcons,
  agentIconFor,
  brandIcon,
  type AgentIcon,
  type AgentBrandKey,
} from "./agent-brands";
export {
  AppleMark,
  GitHubMark,
  GoogleMark,
  providerBrandKeys,
  type ProviderBrandKey,
} from "./provider-marks";

import type { AgentBrandKey } from "./agent-brands";
import type { LoginProviderBrandKey } from "./login-provider-marks";
import type { OpenerBrandKey } from "./opener-marks";
export type BrandKey = AgentBrandKey | LoginProviderBrandKey | OpenerBrandKey;
export {
  LoginProviderMark,
  iconOnlyLoginProviderBrandKeys,
  loginProviderBrandDefinitions,
  supportedLoginProviderBrandKeys,
  type LoginProviderBrandKey,
} from "./login-provider-marks";
export {
  OpenerGlyph,
  isOpenerBrandKey,
  openerBrandKeys,
  type OpenerBrandKey,
} from "./opener-marks";
export {
  AnthropicMark,
  BrandIcon,
  ClaudeMark,
  DiscordMark,
  DockerMark,
  GeminiMark,
  LinearMark,
  LinuxMark,
  MacOSMark,
  NotionMark,
  PythonMark,
  RustMark,
  TypeScriptMark,
  type BrandIconName,
} from "./service-brands";
