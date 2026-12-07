import type { SVGProps } from "react";
import { AppleMark, GitHubMark, GoogleMark } from "./provider-marks";
import { brandIcon } from "./agent-brands";

export const supportedLoginProviderBrandKeys = ["apple", "google", "github"] as const;

export const iconOnlyLoginProviderBrandKeys = [
  "microsoft",
  "gitlab",
  "discord",
  "facebook",
  "meta",
  "x",
  "okta",
  "auth0",
] as const;

export type LoginProviderBrandKey =
  | (typeof supportedLoginProviderBrandKeys)[number]
  | (typeof iconOnlyLoginProviderBrandKeys)[number];

export const loginProviderBrandDefinitions: ReadonlyArray<{
  key: LoginProviderBrandKey;
  label: string;
  availability: "supported" | "iconOnly";
}> = [
  { key: "apple", label: "Apple", availability: "supported" },
  { key: "google", label: "Google", availability: "supported" },
  { key: "github", label: "GitHub", availability: "supported" },
  { key: "microsoft", label: "Microsoft", availability: "iconOnly" },
  { key: "gitlab", label: "GitLab", availability: "iconOnly" },
  { key: "discord", label: "Discord", availability: "iconOnly" },
  { key: "facebook", label: "Facebook", availability: "iconOnly" },
  { key: "meta", label: "Meta", availability: "iconOnly" },
  { key: "x", label: "X", availability: "iconOnly" },
  { key: "okta", label: "Okta", availability: "iconOnly" },
  { key: "auth0", label: "Auth0", availability: "iconOnly" },
];

const simpleLoginMarks = {
  facebook: { color: "#0866FF", path: "M9.101 23.691v-7.98H6.627v-3.667h2.474v-1.58c0-4.085 1.848-5.978 5.858-5.978.401 0 .955.042 1.468.103a8.68 8.68 0 0 1 1.141.195v3.325a8.623 8.623 0 0 0-.653-.036 26.805 26.805 0 0 0-.733-.009c-.707 0-1.259.096-1.675.309a1.686 1.686 0 0 0-.679.622c-.258.42-.374.995-.374 1.752v1.297h3.919l-.386 2.103-.287 1.564h-3.246v8.245C19.396 23.238 24 18.179 24 12.044c0-6.627-5.373-12-12-12s-12 5.373-12 12c0 5.628 3.874 10.35 9.101 11.647Z" },
  meta: { color: "#0467DF", path: "M6.915 4.03c-1.968 0-3.683 1.28-4.871 3.113C.704 9.208 0 11.883 0 14.449c0 .706.07 1.369.21 1.973a6.624 6.624 0 0 0 .265.86 5.297 5.297 0 0 0 .371.761c.696 1.159 1.818 1.927 3.593 1.927 1.497 0 2.633-.671 3.965-2.444.76-1.012 1.144-1.626 2.663-4.32l.756-1.339.186-.325c.061.1.121.196.183.3l2.152 3.595c.724 1.21 1.665 2.556 2.47 3.314 1.046.987 1.992 1.22 3.06 1.22 1.075 0 1.876-.355 2.455-.843a3.743 3.743 0 0 0 .81-.973c.542-.939.861-2.127.861-3.745 0-2.72-.681-5.357-2.084-7.45-1.282-1.912-2.957-2.93-4.716-2.93-1.047 0-2.088.467-3.053 1.308-.652.57-1.257 1.29-1.82 2.05-.69-.875-1.335-1.547-1.958-2.056-1.182-.966-2.315-1.303-3.454-1.303zm10.16 2.053c1.147 0 2.188.758 2.992 1.999 1.132 1.748 1.647 4.195 1.647 6.4 0 1.548-.368 2.9-1.839 2.9-.58 0-1.027-.23-1.664-1.004-.496-.601-1.343-1.878-2.832-4.358l-.617-1.028a44.908 44.908 0 0 0-1.255-1.98c.07-.109.141-.224.211-.327 1.12-1.667 2.118-2.602 3.358-2.602zm-10.201.553c1.265 0 2.058.791 2.675 1.446.307.327.737.871 1.234 1.579l-1.02 1.566c-.757 1.163-1.882 3.017-2.837 4.338-1.191 1.649-1.81 1.817-2.486 1.817-.524 0-1.038-.237-1.383-.794-.263-.426-.464-1.13-.464-2.046 0-2.221.63-4.535 1.66-6.088.454-.687.964-1.226 1.533-1.533a2.264 2.264 0 0 1 1.088-.285z" },
  x: { color: "currentColor", path: "M14.234 10.162 22.977 0h-2.072l-7.591 8.824L7.251 0H.258l9.168 13.343L.258 24H2.33l8.016-9.318L16.749 24h6.993zm-2.837 3.299-.929-1.329L3.076 1.56h3.182l5.965 8.532.929 1.329 7.754 11.09h-3.182z" },
  okta: { color: "#007DC1", path: "M12 0C5.389 0 0 5.35 0 12s5.35 12 12 12 12-5.35 12-12S18.611 0 12 0zm0 18c-3.325 0-6-2.675-6-6s2.675-6 6-6 6 2.675 6 6-2.675 6-6 6z" },
  auth0: { color: "#EB5424", path: "M21.98 7.448L19.62 0H4.347L2.02 7.448c-1.352 4.312.03 9.206 3.815 12.015L12.007 24l6.157-4.552c3.755-2.81 5.182-7.688 3.815-12.015l-6.16 4.58 2.343 7.45-6.157-4.597-6.158 4.58 2.358-7.433-6.188-4.55 7.63-.045L12.008 0l2.356 7.404 7.615.044z" },
} as const;

type Props = SVGProps<SVGSVGElement> & { provider: LoginProviderBrandKey };

/** Decorative provider mark. The surrounding login control owns the accessible name. */
export function LoginProviderMark({ provider, ...props }: Props) {
  if (provider === "apple") return <AppleMark {...props} />;
  if (provider === "google") return <GoogleMark {...props} />;
  if (provider === "github") return <GitHubMark {...props} />;
  if (provider === "microsoft") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true" {...props}>
        <path fill="#F25022" d="M1 1h10v10H1z" />
        <path fill="#7FBA00" d="M13 1h10v10H13z" />
        <path fill="#00A4EF" d="M1 13h10v10H1z" />
        <path fill="#FFB900" d="M13 13h10v10H13z" />
      </svg>
    );
  }
  if (provider === "gitlab" || provider === "discord") {
    const icon = brandIcon(provider);
    return (
      <svg viewBox="0 0 24 24" fill={icon.bg} aria-hidden="true" {...props}>
        {icon.paths.map((path) => <path key={path} d={path} />)}
      </svg>
    );
  }
  const mark = simpleLoginMarks[provider];
  return (
    <svg viewBox="0 0 24 24" fill={mark.color} aria-hidden="true" {...props}>
      <path d={mark.path} />
    </svg>
  );
}
