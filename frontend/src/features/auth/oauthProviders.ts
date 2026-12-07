import type { ComponentType } from "react";
import type { ActionKey } from "@/components/icons/actions/action-labels";
import { AppleMark, GitHubMark, GoogleMark } from "@/components/icons/brands/provider-marks";

export type OAuthProviderKey = "apple" | "google" | "github";

export interface OAuthProviderDef {
  id: OAuthProviderKey;
  label: string;
  continueAction: Extract<
    ActionKey,
    "continueWithApple" | "continueWithGoogle" | "continueWithGitHub"
  >;
  Mark: ComponentType<{ className?: string }>;
  supportsWebLink: boolean;
}

/** Shared registry of external OAuth identity providers used by both Login and Account Link settings. */
export const OAUTH_PROVIDERS: readonly OAuthProviderDef[] = [
  {
    id: "apple",
    label: "Apple",
    continueAction: "continueWithApple",
    Mark: AppleMark,
    supportsWebLink: false,
  },
  {
    id: "google",
    label: "Google",
    continueAction: "continueWithGoogle",
    Mark: GoogleMark,
    supportsWebLink: true,
  },
  {
    id: "github",
    label: "GitHub",
    continueAction: "continueWithGitHub",
    Mark: GitHubMark,
    supportsWebLink: true,
  },
] as const;

export function oauthProviderLabel(id: OAuthProviderKey): string {
  return OAUTH_PROVIDERS.find((provider) => provider.id === id)?.label ?? id;
}
