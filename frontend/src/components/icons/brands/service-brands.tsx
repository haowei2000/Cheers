import {
  siAnthropic,
  siApple,
  siClaude,
  siDiscord,
  siDocker,
  siGithub,
  siGooglegemini,
  siLinear,
  siLinux,
  siMacos,
  siNotion,
  siPython,
  siRust,
  siTypescript,
  type SimpleIcon,
} from "simple-icons";
import { cn } from "@/lib/cn";

function SimpleBrandSvg({ icon, className }: { icon: SimpleIcon; className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
      className={cn("shrink-0", className)}
    >
      <path d={icon.path} />
    </svg>
  );
}

/** Official 4-color Google mark (cannot use currentColor per Google branding rules). */
export function GoogleMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className={cn("shrink-0", className)}>
      <path fill="#4285F4" d="M23.06 12.25c0-.85-.08-1.67-.22-2.45H12v4.64h6.2a5.3 5.3 0 0 1-2.3 3.48v2.9h3.72c2.18-2 3.44-4.96 3.44-8.57z" />
      <path fill="#34A853" d="M12 23.5c3.11 0 5.72-1.03 7.62-2.79l-3.72-2.89c-1.03.69-2.35 1.1-3.9 1.1-3 0-5.54-2.03-6.45-4.75H1.7v2.98A11.5 11.5 0 0 0 12 23.5z" />
      <path fill="#FBBC05" d="M5.55 14.17a6.9 6.9 0 0 1 0-4.34V6.85H1.7a11.5 11.5 0 0 0 0 10.3l3.85-2.98z" />
      <path fill="#EA4335" d="M12 4.75c1.69 0 3.21.58 4.4 1.72l3.3-3.3C17.71 1.27 15.1.5 12 .5A11.5 11.5 0 0 0 1.7 6.85l3.85 2.98C6.46 7.11 9 4.75 12 4.75z" />
    </svg>
  );
}

export const AppleMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siApple} className={className} />;
export const GitHubMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siGithub} className={className} />;
export const AnthropicMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siAnthropic} className={className} />;
export const ClaudeMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siClaude} className={className} />;
export const GeminiMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siGooglegemini} className={className} />;
export const DockerMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siDocker} className={className} />;
export const RustMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siRust} className={className} />;
export const TypeScriptMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siTypescript} className={className} />;
export const PythonMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siPython} className={className} />;
export const LinuxMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siLinux} className={className} />;
export const MacOSMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siMacos} className={className} />;
export const DiscordMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siDiscord} className={className} />;
export const NotionMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siNotion} className={className} />;
export const LinearMark = ({ className }: { className?: string }) => <SimpleBrandSvg icon={siLinear} className={className} />;

const BRAND_ICONS: Record<string, SimpleIcon> = {
  apple: siApple,
  github: siGithub,
  anthropic: siAnthropic,
  claude: siClaude,
  "claude-code": siClaude,
  gemini: siGooglegemini,
  docker: siDocker,
  rust: siRust,
  typescript: siTypescript,
  ts: siTypescript,
  python: siPython,
  py: siPython,
  linux: siLinux,
  macos: siMacos,
  darwin: siMacos,
  mac: siMacos,
  discord: siDiscord,
  notion: siNotion,
  linear: siLinear,
};

export type BrandIconName = keyof typeof BRAND_ICONS | "google";

/**
 * Resolve a known platform/AI/dev trademark icon by semantic key (e.g. "claude", "github", "docker").
 * Returns `null` for unknown keys so callers can fall back cleanly.
 */
export function BrandIcon({ name, className }: { name: string; className?: string }) {
  const key = name.trim().toLowerCase();
  if (key === "google") return <GoogleMark className={className} />;
  const icon = BRAND_ICONS[key];
  return icon ? <SimpleBrandSvg icon={icon} className={className} /> : null;
}
