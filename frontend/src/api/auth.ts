import { submissionClient, applicationOutbox } from "@/lib/submissions/applicationSubmissions";
import { authSessionGeneration } from "@/stores/authStore";
import { serverConfigRevision } from "@/lib/serverConfig";
import { apiJson, currentAccessToken } from "./client";
import { getServerBase, isTauri } from "@/lib/serverConfig";
import { invokeDesktop } from "@/lib/desktop";
import { useAuthStore } from "@/stores/authStore";

export interface LoginResponse {
  status?: "authenticated" | "factor_required";
  transaction_id?: string;
  allowed_factors?: string[];
  methods?: string[];
  expires_in?: number;
  requires_2fa: boolean;
  two_factor_session_id?: string;
  access_token?: string;
  token_type?: string;
  user_id?: string;
  username?: string;
  display_name?: string | null;
  role?: string;
  /** Native/desktop only — persist and re-present to skip 2FA on trusted devices. */
  trusted_device?: string;
}

export interface AuthFlowStart {
  transaction_id: string;
  status: "method_required" | "factor_required" | "verified";
  methods: string[];
  expires_in: number;
}

export type StepUpFlowResponse = AuthFlowStart & {
  step_up_expires_at?: string;
};

function desktopStepUpContext(): { serverBase: string; accessToken: string } {
  const serverBase = getServerBase();
  const accessToken = currentAccessToken();
  if (!serverBase || !accessToken) throw new Error("The current desktop session is unavailable");
  return { serverBase, accessToken };
}

/** The desktop shell's selected gateway; desktop sign-in calls need one. */
function desktopServerBase(): string {
  const serverBase = getServerBase();
  if (!serverBase) throw new Error("Choose a Cheers server first");
  return serverBase;
}

export function startStepUpFlow(actionClass: string): Promise<StepUpFlowResponse> {
  if (isTauri()) {
    return invokeDesktop("desktop_start_step_up", {
      ...desktopStepUpContext(),
      actionClass,
    });
  }
  return apiJson("/auth/flows/start", {
    method: "POST",
    body: JSON.stringify({ purpose: "step_up", client: "web", action_class: actionClass }),
  });
}

export function verifyStepUpPassword(
  transactionId: string,
  password: string
): Promise<StepUpFlowResponse> {
  if (isTauri()) {
    return invokeDesktop("desktop_step_up_password", {
      ...desktopStepUpContext(),
      transactionId,
      password,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/password`, {
    method: "POST",
    body: JSON.stringify({ password }),
  });
}

export function verifyStepUpCode(
  transactionId: string,
  method: string,
  code: string
): Promise<StepUpFlowResponse> {
  if (isTauri()) {
    return invokeDesktop("desktop_step_up_code", {
      ...desktopStepUpContext(),
      transactionId,
      method,
      code,
    });
  }
  const suffix = method === "email" ? "email/verify" : "totp/verify";
  return apiJson(`/auth/flows/${transactionId}/${suffix}`, {
    method: "POST",
    body: JSON.stringify({ code }),
  });
}

export function sendStepUpEmail(transactionId: string): Promise<Record<string, unknown>> {
  if (isTauri()) {
    return invokeDesktop("desktop_step_up_email_send", {
      ...desktopStepUpContext(),
      transactionId,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/email/send`, { method: "POST", body: "{}" });
}

export function stepUpPasskeyOptions(transactionId: string): Promise<Record<string, unknown>> {
  if (isTauri()) {
    return invokeDesktop("desktop_step_up_passkey_options", {
      ...desktopStepUpContext(),
      transactionId,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/passkey/options`, { method: "POST", body: "{}" });
}

export function verifyStepUpPasskey(
  transactionId: string,
  credential: Record<string, unknown>
): Promise<StepUpFlowResponse> {
  if (isTauri()) {
    return invokeDesktop("desktop_step_up_passkey_verify", {
      ...desktopStepUpContext(),
      transactionId,
      credential,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/passkey/verify`, {
    method: "POST",
    body: JSON.stringify({ credential }),
  });
}

export function cancelStepUpFlow(transactionId: string): Promise<Record<string, unknown>> {
  if (isTauri()) {
    return invokeDesktop("desktop_cancel_step_up", {
      ...desktopStepUpContext(),
      transactionId,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/cancel`, { method: "POST", body: "{}" });
}

export function startLoginFlow(identifier: string): Promise<AuthFlowStart> {
  return apiJson("/auth/flows/start", {
    method: "POST",
    body: JSON.stringify({
      purpose: "login",
      identifier,
      client: isTauri() ? "macos" : "web",
      device_name: isTauri() ? "Mac" : undefined,
    }),
  });
}

export function loginFlowPasskeyOptions(transactionId: string): Promise<Record<string, unknown>> {
  return apiJson(`/auth/flows/${transactionId}/passkey/options`, {
    method: "POST",
    body: "{}",
  });
}

export async function verifyLoginFlowPassword(
  transactionId: string,
  password: string,
  rememberDevice = true
): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop("desktop_login_flow_password", { serverBase, transactionId, password, rememberDevice });
  }
  return apiJson(`/auth/flows/${transactionId}/password`, {
    method: "POST",
    body: JSON.stringify({ password, remember_device: rememberDevice }),
  });
}

export async function sendLoginFlowEmail(transactionId: string): Promise<Record<string, unknown>> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop("desktop_login_flow_email_send", { serverBase, transactionId });
  }
  return apiJson(`/auth/flows/${transactionId}/email/send`, { method: "POST", body: "{}" });
}

export async function verifyLoginFlowCode(
  transactionId: string,
  method: "email" | "totp" | "recovery_code",
  code: string,
  rememberDevice = true
): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop("desktop_login_flow_code", { serverBase, transactionId, method, code, rememberDevice });
  }
  const suffix = method === "email" ? "email/verify" : "totp/verify";
  return apiJson(`/auth/flows/${transactionId}/${suffix}`, {
    method: "POST",
    body: JSON.stringify({ code, remember_device: rememberDevice }),
  });
}

export async function verifyLoginFlowPasskey(
  transactionId: string,
  credential: Record<string, unknown>,
  rememberDevice = true
): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop<LoginResponse>("desktop_login_flow_passkey_verify", {
      serverBase,
      transactionId,
      credential,
      rememberDevice,
    });
  }
  return apiJson(`/auth/flows/${transactionId}/passkey/verify`, {
    method: "POST",
    body: JSON.stringify({ credential, remember_device: rememberDevice }),
  });
}

export async function login(credentials: {
  login: string;
  password: string;
  client?: "web" | "ios" | "macos";
  device_name?: string;
}): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop<LoginResponse>("desktop_password_login", {
      serverBase,
      login: credentials.login,
      password: credentials.password,
    });
  }
  return apiJson<LoginResponse>("/auth/login", {
    method: "POST",
    body: JSON.stringify(credentials),
  });
}

export interface TwoFactorVerifyRequest {
  transaction_id: string;
  code: string;
  method?: "code" | "password";
  remember_device?: boolean;
}

export async function verifyTwoFactorLogin(
  body: TwoFactorVerifyRequest
): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop<LoginResponse>("desktop_verify_factor", {
      serverBase,
      transactionId: body.transaction_id,
      code: body.code,
      method: body.method,
      rememberDevice: body.remember_device ?? true,
    });
  }
  return apiJson<LoginResponse>("/auth/2fa/login", {
    method: "POST",
    body: JSON.stringify(body),
  });
}

export async function sendTwoFactorEmail(transactionId: string): Promise<{
  ok: boolean;
  email_hint?: string;
}> {
  return apiJson("/auth/2fa/email/send", {
    method: "POST",
    body: JSON.stringify({ transaction_id: transactionId }),
  });
}

export interface AuthCapabilities {
  client: "web" | "ios" | "macos";
  providers: { password: boolean; apple: boolean; google: boolean; github: boolean };
  self_service_registration: boolean;
  passkey?: boolean;
  passkey_rp_id?: string | null;
}

export async function getAuthCapabilities(): Promise<AuthCapabilities> {
  const client = isTauri() ? "macos" : "web";
  return apiJson<AuthCapabilities>(`/auth/capabilities?client=${client}`);
}

// ─── Two-step verification management ─────────────────────────────────────

/** Second factors an account can arm. 2FA is on when any one of them is. */
export interface TwoFactorMethods {
  /** Authenticator app (TOTP). */
  totp: boolean;
  /** At least one passkey is registered; armed automatically. */
  passkey: boolean;
  /** Emailed one-time codes, opted into explicitly. */
  email: boolean;
  /** The account password, opted into as a second step. Only meaningful behind
   * an OAuth or passkey first step — a password can't be both halves. */
  password: boolean;
}

export interface TwoFactorStatus {
  enabled: boolean;
  methods: TwoFactorMethods;
  recovery_codes_remaining: number;
  /** Whether email codes could be armed (address on file + another first step). */
  email_available: boolean;
  /** Whether the password could be armed (one is set + a passkey or provider). */
  password_available: boolean;
}

export async function twoFactorStatus(): Promise<TwoFactorStatus> {
  return apiJson("/auth/2fa/status");
}

export async function setEmailTwoFactor(
  enabled: boolean,
  code?: string
): Promise<{
  enabled: boolean;
  methods: TwoFactorMethods;
  backup_codes: string[];
}> {
  return apiJson(
    "/auth/2fa/methods/email",
    { method: "POST", body: JSON.stringify({ enabled, code }) },
    {
      recentAuth: "auto",
      actionClass: enabled ? "email_factor_enrollment" : "email_factor_removal",
    }
  );
}

export async function setPasswordTwoFactor(
  enabled: boolean,
  password?: string
): Promise<{
  enabled: boolean;
  methods: TwoFactorMethods;
  backup_codes: string[];
}> {
  return apiJson(
    "/auth/2fa/methods/password",
    { method: "POST", body: JSON.stringify({ enabled, password }) },
    {
      recentAuth: "auto",
      actionClass: enabled ? "password_factor_enrollment" : "password_factor_removal",
    }
  );
}

export async function sendEmail2FaEnrollCode(): Promise<{
  ok: boolean;
  sent: boolean;
  email_hint: string;
}> {
  return apiJson("/auth/2fa/methods/email/send-code", {
    method: "POST",
    body: "{}",
  });
}

/** Devices that skip the second step at sign-in for up to 30 days. */
export interface TrustedDevice {
  trusted_device_id: string;
  device_name?: string | null;
  created_at: string;
  last_used_at?: string | null;
  expires_at: string;
  current: boolean;
}

export async function listTrustedDevices(): Promise<TrustedDevice[]> {
  return apiJson("/auth/trusted-devices");
}

export async function revokeTrustedDevice(trustedDeviceId: string): Promise<{ ok: boolean }> {
  return apiJson(`/auth/trusted-devices/${encodeURIComponent(trustedDeviceId)}`, {
    method: "DELETE",
  });
}

export async function revokeAllTrustedDevices(): Promise<{ ok: boolean; revoked: number }> {
  return apiJson("/auth/trusted-devices", { method: "DELETE" });
}

export async function regenerateRecoveryCodes(): Promise<{ backup_codes: string[] }> {
  return apiJson(
    "/auth/2fa/recovery-codes",
    { method: "POST", body: "{}" },
    { recentAuth: "auto", actionClass: "recovery_code_regeneration" }
  );
}

export async function setupTwoFactor(): Promise<{
  secret: string;
  provisioning_uri: string;
}> {
  return apiJson("/auth/2fa/setup", { method: "POST", body: "{}" }, { recentAuth: "auto", actionClass: "authenticator_enrollment" });
}

export async function enableTwoFactor(code: string): Promise<{ backup_codes: string[] }> {
  return apiJson("/auth/2fa/enable", {
    method: "POST",
    body: JSON.stringify({ code }),
  });
}

export async function disableTwoFactor(code: string): Promise<{ ok: boolean }> {
  return apiJson("/auth/2fa/disable", {
    method: "POST",
    body: JSON.stringify({ code }),
  });
}

// ─── Passkeys ──────────────────────────────────────────────────────────────

export interface PasskeyCredential {
  credential_pk: string;
  credential_id: string;
  name: string;
  created_at: string;
  last_used_at?: string | null;
  backup_eligible?: boolean;
  backup_state?: boolean;
}

export async function passkeyRegisterOptions(name?: string): Promise<Record<string, unknown>> {
  return apiJson("/auth/passkey/register/options", {
    method: "POST",
    body: JSON.stringify({ name: name || undefined }),
  }, { recentAuth: "auto", actionClass: "passkey_enrollment" });
}

export async function passkeyRegisterFinish(
  transactionId: string,
  credential: Record<string, unknown>
): Promise<PasskeyCredential & { backup_codes: string[] }> {
  // A passkey arms two-step verification on its own; when it is the first
  // factor the server mints recovery codes and returns them here, once.
  return apiJson("/auth/passkey/register/finish", {
    method: "POST",
    body: JSON.stringify({ transaction_id: transactionId, credential }),
  });
}

export async function listPasskeys(): Promise<PasskeyCredential[]> {
  return apiJson("/auth/passkey/credentials");
}

export async function deletePasskey(credentialPk: string): Promise<{ ok: boolean }> {
  return apiJson(`/auth/passkey/credentials/${encodeURIComponent(credentialPk)}`, {
    method: "DELETE",
  }, { recentAuth: "auto", actionClass: "strong_factor_removal" });
}

export async function passkeyFactorOptions(
  transactionId: string
): Promise<Record<string, unknown>> {
  return apiJson("/auth/2fa/passkey/options", {
    method: "POST",
    body: JSON.stringify({ transaction_id: transactionId }),
  });
}

export async function passkeyFactorVerify(input: {
  transaction_id: string;
  credential: Record<string, unknown>;
  remember_device?: boolean;
}): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop("desktop_verify_passkey_factor", {
      serverBase,
      transactionId: input.transaction_id,
      credential: input.credential,
      rememberDevice: input.remember_device ?? false,
    });
  }
  return apiJson("/auth/2fa/passkey/verify", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

export async function startOAuth(provider: "apple" | "google" | "github"): Promise<void> {
  const client = isTauri() ? "macos" : "web";
  const response = await apiJson<{ authorization_url: string }>(
    `/auth/oauth/${provider}/start`,
    {
      method: "POST",
      body: JSON.stringify({ client, device_name: isTauri() ? "Mac" : undefined }),
    }
  );
  if (isTauri()) {
    await invokeDesktop("desktop_open_oauth_url", { url: response.authorization_url });
  } else {
    window.location.assign(response.authorization_url);
  }
}

export async function exchangeOAuthHandoff(code: string): Promise<LoginResponse> {
  if (isTauri()) {
    const serverBase = desktopServerBase();
    return invokeDesktop<LoginResponse>("desktop_oauth_handoff", { serverBase, code });
  }
  return apiJson<LoginResponse>("/auth/oauth/handoff", {
    method: "POST",
    body: JSON.stringify({ code, client: "web" }),
  });
}

export interface ExternalIdentityStatus {
  provider: "apple" | "google" | "github";
  linked: boolean;
  display_name: string | null;
  email: string | null;
  has_password: boolean;
  can_unlink: boolean;
  recent_authentication: boolean;
}

export async function getExternalIdentity(
  provider: "apple" | "google" | "github"
): Promise<ExternalIdentityStatus> {
  return apiJson(`/users/me/external-identities/${provider}`);
}

export async function unlinkExternalIdentity(
  provider: "apple" | "google" | "github"
): Promise<{ provider: string; linked: false }> {
  return apiJson(`/users/me/external-identities/${provider}`, { method: "DELETE" },
    { recentAuth: "auto", actionClass: "identity_unlink" });
}

/** Authenticated Google link: starts OAuth that returns `?linked=google` on success. */
export async function startExternalIdentityOAuthLink(
  provider: "google" | "github",
  client: "web" | "macos" | "ios" = isTauri() ? "macos" : "web"
): Promise<{ authorization_url: string }> {
  return apiJson(`/users/me/external-identities/${provider}/oauth-start`, {
    method: "POST",
    body: JSON.stringify({
      client,
      device_name: isTauri() ? "Mac" : undefined,
    }),
  }, { recentAuth: "auto", actionClass: "identity_link" });
}

export async function deleteAccount(input: {
  confirmation: string;
  current_password?: string;
}): Promise<{ deleted: true; localCleanupFailed?: true; identityChanged?: true }> {
  // Capture the requested account before awaiting deletion; never erase a later login.
  const identity = authSessionGeneration(); const server = serverConfigRevision();
  const scope = submissionClient().scope("account-deletion");
  const result = await apiJson<{ deleted: true }>("/users/me/delete", {
    method: "POST",
    body: JSON.stringify(input),
  });
  if (!result.deleted) throw new Error("Account deletion was not confirmed.");
  let localCleanupFailed: true | undefined;
  try { await applicationOutbox().eraseAccount(scope.server, scope.account); }
  catch { localCleanupFailed = true; }
  return { deleted: true, ...(localCleanupFailed ? { localCleanupFailed } : {}),
    ...(identity !== authSessionGeneration() || server !== serverConfigRevision() ? { identityChanged: true as const } : {}) };

}

/** Request a one-time email verification code for self-service sign-up. Rejects an
 *  email that's already registered (409). A live invite-link token substitutes for
 *  open registration when the instance has sign-ups disabled. */
export async function requestRegisterCode(
  email: string,
  inviteToken?: string
): Promise<{ ok: boolean }> {
  return apiJson("/auth/register/request-code", {
    method: "POST",
    body: JSON.stringify({ email, invite_token: inviteToken }),
  });
}

/** Self-service sign-up. Requires the verification code from `requestRegisterCode`.
 *  Creates a `member` account and returns a token (auto-login). */
export async function register(input: {
  username: string;
  password: string;
  email: string;
  code: string;
  display_name?: string;
  /** Invite-link token — lets sign-up through when open registration is off. */
  invite_token?: string;
}): Promise<LoginResponse> {
  return apiJson<LoginResponse>("/auth/register", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

/** Rotate the current user's password. Returns a fresh token (the server revokes
 *  every other session); swap it into the store so THIS session stays signed in. */
export async function changePassword(input: {
  current_password?: string;
  new_password: string;
  two_factor_code?: string;
}): Promise<{ access_token: string }> {
  return apiJson("/auth/change-password", {
    method: "POST",
    body: JSON.stringify(input),
  }, { recentAuth: "auto", actionClass: "password_change" });
}

/** Set an initial password for accounts without one (e.g. OAuth-only). */
export async function setPassword(input: {
  new_password: string;
}): Promise<{ access_token: string }> {
  return apiJson("/auth/set-password", {
    method: "POST",
    body: JSON.stringify(input),
  }, { recentAuth: "auto", actionClass: "password_set" });
}

/** Request a verification code to set or change account email. */
export async function requestEmailUpdateCode(
  email: string
): Promise<{ ok: boolean; sent?: boolean }> {
  return apiJson("/auth/email/request-code", {
    method: "POST",
    body: JSON.stringify({ email }),
  });
}

/** Confirm email update or initial email link with verification code. */
export async function updateEmail(input: {
  email: string;
  code: string;
}): Promise<{ ok: boolean; email: string }> {
  return apiJson("/auth/email/update", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

/** Server-side logout: revokes all of the user's tokens (this + other devices). */
export async function logout(): Promise<{ ok: boolean }> {
  if (isTauri()) {
    const serverBase = getServerBase();
    if (serverBase) {
      await invokeDesktop("desktop_logout_session", {
        serverBase,
        accessToken: useAuthStore.getState().token,
      });
    }
    return { ok: true };
  }
  return apiJson("/auth/logout", { method: "POST" });
}

/** Request a one-time password-reset code by email. Always resolves (never reveals
 *  whether the email exists). */
export async function forgotPassword(email: string): Promise<{ ok: boolean }> {
  return apiJson("/auth/forgot-password", {
    method: "POST",
    body: JSON.stringify({ email }),
  });
}

/** Consume a reset code and set a new password (revokes all existing sessions). */
export async function resetPassword(input: {
  email: string;
  code: string;
  new_password: string;
}): Promise<{ ok: boolean }> {
  return apiJson("/auth/reset-password", {
    method: "POST",
    body: JSON.stringify(input),
  });
}
