import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import toast from "react-hot-toast";
import {
  exchangeOAuthHandoff,
  getAuthCapabilities,
  loginFlowPasskeyOptions,
  passkeyFactorOptions,
  passkeyFactorVerify,
  sendTwoFactorEmail,
  sendLoginFlowEmail,
  startOAuth,
  startLoginFlow,
  verifyLoginFlowCode,
  verifyLoginFlowPassword,
  verifyTwoFactorLogin,
  verifyLoginFlowPasskey,
  type AuthCapabilities,
  type LoginResponse,
} from "@/api/auth";
import { useAuthStore } from "@/stores/authStore";
import { ServerPicker } from "@/features/desktop/ServerPicker";
import { getServerBase, isTauri } from "@/lib/serverConfig";
import { onOAuthHandoff } from "@/lib/oauthCallback";
import { getPasskey } from "@/lib/webauthn";
import { errorMessage } from "@/api/client";
import { Banner } from "@/components/ui/banner";
import { Button } from "@/components/ui/button";
import { OAUTH_PROVIDERS, oauthProviderLabel, type OAuthProviderKey } from "./oauthProviders";
import { Input } from "@/components/ui/input";
import { IconButton } from "@/components/ui/icon-button";
import { CheckboxField } from "@/components/ui/checkbox-field";
import { Field } from "@/components/ui/field";
import { Separator } from "@/components/ui/separator";
import { Eye, EyeOff, Fingerprint, Mail } from "@/components/icons/actions/action-icons";
import {
  PublicPageShell,
  publicLinkClass,
  publicPanelClass,
} from "@/components/public/PublicPageShell";

/** Which endpoint a typed second factor should be sent to. */
type FactorFamily = "authenticator" | "email" | "password";

export default function LoginPage() {
  const navigate = useNavigate();
  const [params] = useSearchParams();
  // Post-login destination (e.g. an invite landing page that bounced here).
  // Same-app paths only — an absolute URL would be an open redirect.
  const rawRedirect = params.get("redirect") ?? "";
  const redirect =
    rawRedirect.startsWith("/") && !rawRedirect.startsWith("//") ? rawRedirect : "/chat";
  const rawLink = params.get("account_link") ?? "";
  const accountLinkProvider = OAUTH_PROVIDERS.some((p) => p.id === rawLink)
    ? (rawLink as OAuthProviderKey)
    : null;
  const accountLinkLabel = accountLinkProvider ? oauthProviderLabel(accountLinkProvider) : "Apple";
  const authenticatedUser = useAuthStore((s) => s.user);
  const setAuth = useAuthStore((s) => s.setAuth);
  const [form, setForm] = useState({ login: "", password: "" });
  const [showPassword, setShowPassword] = useState(false);
  const [showFactorPassword, setShowFactorPassword] = useState(false);
  const [loading, setLoading] = useState(false);
  const [choosingServer, setChoosingServer] = useState(false);
  const server = isTauri() ? getServerBase() : null;
  const [rememberDevice, setRememberDevice] = useState(() => {
    try { return sessionStorage.getItem("cheers.remember_device") !== "false"; }
    catch { return true; }
  });
  function chooseDeviceTrust(checked: boolean) {
    setRememberDevice(checked);
    try { sessionStorage.setItem("cheers.remember_device", String(checked)); }
    catch { /* The preference still applies when storage is unavailable. */ }
  }
  const [transactionId, setTransactionId] = useState<string | null>(
    params.get("factor_transaction")
  );
  const [allowedFactors, setAllowedFactors] = useState<string[]>(() => {
    const raw = params.get("allowed_factors");
    if (raw) return raw.split(",").map((s) => s.trim()).filter(Boolean);
    // Deep-link / OAuth resume without factors: offer the common code factors.
    return params.get("factor_transaction")
      ? ["totp", "recovery_code", "email"]
      : [];
  });
  const [factorCode, setFactorCode] = useState("");
  // Authenticator, recovery and email codes all look like digits, so the account
  // that armed several of them has to say which one it is typing — guessing sent
  // authenticator codes to the email endpoint and burned login attempts.
  const [codeSource, setCodeSource] = useState<FactorFamily | null>(null);
  const [emailHint, setEmailHint] = useState<string | null>(null);
  const [emailSent, setEmailSent] = useState(false);
  const [unifiedFlow, setUnifiedFlow] = useState(false);
  const [capabilities, setCapabilities] = useState<AuthCapabilities | null>(null);

  // Each family answers a different endpoint: "totp" and "recovery_code" both go
  // to the authenticator endpoint, "email" and "password" to their own. They all
  // look like one text box, so the account that armed several has to say which
  // it is using — guessing burns attempts against the five-try lockout.
  const hasAuthenticatorCodes =
    allowedFactors.includes("totp") || allowedFactors.includes("recovery_code");
  const hasEmailCodes = allowedFactors.includes("email");
  const hasPasswordFactor = allowedFactors.includes("password");
  const factorFamilies: FactorFamily[] = [
    hasAuthenticatorCodes ? ("authenticator" as const) : null,
    hasEmailCodes ? ("email" as const) : null,
    hasPasswordFactor ? ("password" as const) : null,
  ].filter((family): family is FactorFamily => family !== null);
  const activeCodeSource: FactorFamily = codeSource ?? factorFamilies[0] ?? "authenticator";
  const usePasswordFactor = activeCodeSource === "password";
  const otherFamilies = factorFamilies.filter((family) => family !== activeCodeSource);

  // App restores the cookie-backed session before rendering routes. If a failed
  // refresh previously sent the browser here, a later successful restore must
  // take the user back to the preserved destination instead of still showing a
  // login form for an already-authenticated session.
  useEffect(() => {
    if (authenticatedUser) navigate(redirect, { replace: true });
  }, [authenticatedUser, navigate, redirect]);

  useEffect(() => {
    void getAuthCapabilities().then(setCapabilities).catch(() => setCapabilities(null));
  }, []);

  useEffect(() => onOAuthHandoff((code) => {
    setLoading(true);
    void exchangeOAuthHandoff(code)
      .then(completeOutcome)
      .catch((error) => toast.error(errorMessage(error, "OAuth login failed")))
      .finally(() => setLoading(false));
  // completeOutcome only reads stable router/store bindings.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }), []);

  function completeOutcome(res: LoginResponse) {
    if (res.status === "factor_required" || res.requires_2fa) {
      if (!res.transaction_id) throw new Error("Authentication transaction is missing");
      setTransactionId(res.transaction_id);
      setAllowedFactors(res.methods ?? res.allowed_factors ?? ["totp", "recovery_code"]);
      setEmailHint(null);
      setEmailSent(false);
      setFactorCode("");
      setCodeSource(null);
      return;
    }
    if (!res.access_token || !res.user_id) throw new Error("Login response is incomplete");
    setAuth(
      {
        user_id: res.user_id,
        display_name: res.display_name ?? null,
        username: res.username ?? form.login,
        role: res.role,
      },
      res.access_token
    );
    navigate(redirect, { replace: true });
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    if (!form.login || !form.password) return;
    setLoading(true);
    try {
      const flow = await startLoginFlow(form.login);
      setUnifiedFlow(true);
      completeOutcome(await verifyLoginFlowPassword(flow.transaction_id, form.password, rememberDevice));
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Login failed");
    } finally {
      setLoading(false);
    }
  }

  async function handleFactorSubmit(e: FormEvent) {
    e.preventDefault();
    if (!transactionId || !factorCode) return;
    setLoading(true);
    try {
      const res = unifiedFlow
        ? usePasswordFactor
          ? await verifyLoginFlowPassword(transactionId, factorCode, rememberDevice)
          : await verifyLoginFlowCode(
              transactionId,
              activeCodeSource === "email" ? "email" : "totp",
              factorCode,
              rememberDevice
            )
        : await verifyTwoFactorLogin({
            transaction_id: transactionId,
            code: factorCode,
            method: usePasswordFactor ? "password" : "code",
            remember_device: rememberDevice,
          });
      completeOutcome(res);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Verification failed");
    } finally {
      setLoading(false);
    }
  }

  async function handleSendEmailCode() {
    if (!transactionId) return;
    setLoading(true);
    try {
      const res = unifiedFlow
        ? await sendLoginFlowEmail(transactionId)
        : await sendTwoFactorEmail(transactionId);
      setEmailHint(typeof res.email_hint === "string" ? res.email_hint : null);
      setEmailSent(true);
      setCodeSource("email");
      toast.success(
        res.email_hint
          ? `Code sent to ${res.email_hint}`
          : "Code sent to your email"
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Could not send email code");
    } finally {
      setLoading(false);
    }
  }

  async function handlePasskey() {
    if (!transactionId) return;
    setLoading(true);
    try {
      const options = unifiedFlow
        ? await loginFlowPasskeyOptions(transactionId)
        : await passkeyFactorOptions(transactionId);
      const credential = await getPasskey(options);
      const res = unifiedFlow
        ? await verifyLoginFlowPasskey(transactionId, credential, rememberDevice)
        : await passkeyFactorVerify({
            transaction_id: transactionId,
            credential,
            remember_device: rememberDevice,
          });
      completeOutcome(res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Passkey verification failed";
      if (/cancel|abort/i.test(msg)) return;
      toast.error(msg);
    } finally {
      setLoading(false);
    }
  }

  async function handlePrimaryPasskey() {
    if (!form.login.trim()) {
      toast.error("Enter your username or email first");
      return;
    }
    setLoading(true);
    try {
      const flow = await startLoginFlow(form.login);
      if (!flow.methods.includes("passkey")) {
        throw new Error("No passkey is registered for this account");
      }
      const options = await loginFlowPasskeyOptions(flow.transaction_id);
      const credential = await getPasskey(options);
      setUnifiedFlow(true);
      completeOutcome(await verifyLoginFlowPasskey(flow.transaction_id, credential, rememberDevice));
    } catch (err) {
      const message = errorMessage(err, "Passkey sign-in failed");
      if (!/cancel|abort/i.test(message)) toast.error(message);
    } finally {
      setLoading(false);
    }
  }

  async function handlePrimaryEmail() {
    if (!form.login.trim()) {
      toast.error("Enter your username or email first");
      return;
    }
    setLoading(true);
    try {
      const flow = await startLoginFlow(form.login);
      await sendLoginFlowEmail(flow.transaction_id);
      setUnifiedFlow(true);
      setTransactionId(flow.transaction_id);
      setAllowedFactors(["email"]);
      setEmailHint(null);
      setEmailSent(true);
      setFactorCode("");
    } catch (err) {
      toast.error(errorMessage(err, "Could not send a sign-in code"));
    } finally {
      setLoading(false);
    }
  }

  function beginOAuth(provider: "apple" | "google" | "github", label: string) {
    sessionStorage.setItem("cheers.oauth_redirect", redirect);
    setLoading(true);
    void startOAuth(provider).catch((error) => {
      setLoading(false);
      toast.error(errorMessage(error, `${label} sign-in failed`));
    });
  }

  const factorHelp = (() => {
    const parts: string[] = [];
    if (allowedFactors.includes("totp")) parts.push("authenticator app");
    if (allowedFactors.includes("recovery_code")) parts.push("backup code");
    if (allowedFactors.includes("email")) parts.push("email");
    if (allowedFactors.includes("passkey")) parts.push("Passkey");
    if (allowedFactors.includes("password")) parts.push("password");
    if (parts.length === 0) return "Verify your identity to finish signing in.";
    if (parts.length === 1) return `Continue with your ${parts[0]}.`;
    if (parts.length === 2) return `Continue with your ${parts[0]} or ${parts[1]}.`;
    return `Continue with your ${parts.slice(0, -1).join(", ")}, or ${parts[parts.length - 1]}.`;
  })();

  return (
    // h-full + internal scroll (the app root is overflow-hidden); my-auto centers the
    // card when it fits and lets it scroll when the on-screen keyboard shrinks the
    // viewport, instead of clipping the top.
    <PublicPageShell
      title={transactionId ? "Verify your identity" : "Welcome back"}
      description={transactionId ? factorHelp : "Sign in to continue to your Cheers workspace."}
    >
        {server && (
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-compact text-content-muted">
            <span className="min-w-0 break-all">{server}</span>
            <Button
              action="switch"
              type="button"
              variant="plain"
              controlSize="compact"
              controlWidth="content"
              disabled={loading}
              onClick={() => setChoosingServer(true)}
            >
              Switch server
            </Button>
            {choosingServer && <ServerPicker onCancel={() => setChoosingServer(false)} />}
          </div>
        )}
        {transactionId ? <form
          onSubmit={handleFactorSubmit}
          className={publicPanelClass}
        >
          <Field hint={<>{activeCodeSource === "email"
                  ? "Using the code emailed to you."
                  : activeCodeSource === "password"
                    ? "Using your account password."
                    : "Using your authenticator app or a backup code."}</>} label={usePasswordFactor ? "Password" : "Verification code"} htmlFor="factor-code">
            <div className="flex items-center gap-1">
              <Input
                id="factor-code"
                type={usePasswordFactor ? (showFactorPassword ? "text" : "password") : "text"}
                autoComplete={usePasswordFactor ? "current-password" : "one-time-code"}
                value={factorCode}
                onChange={(e) => setFactorCode(e.target.value)}
                placeholder={usePasswordFactor ? "Your password" : "123456"}
              />
              {usePasswordFactor && (
                <IconButton
                  label={showFactorPassword ? "Hide password" : "Show password"}
                  controlSize="compact"
                  onClick={() => setShowFactorPassword((v) => !v)}
                >
                  {showFactorPassword ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
                </IconButton>
              )}
            </div>
          </Field>
          {otherFamilies.length > 0 && (
            <div className="space-y-2">

              {otherFamilies.map((family) => (
                <Button
                  key={family}
                  action={
                    family === "email"
                      ? "emailCode"
                      : family === "password"
                        ? "usePassword"
                        : "authenticator"
                  }
                  controlWidth="fill"
                  type="button"
                  variant="plain"
                  disabled={loading}
                  onClick={() => {
                    setCodeSource(family);
                    setFactorCode("");
                  }}
                />
              ))}
            </div>
          )}
          <CheckboxField
            checked={rememberDevice}
            onChange={(event) => chooseDeviceTrust(event.target.checked)}
            disabled={loading}
            label="Trust this device for 30 days"
            hint="Use this on your own device. Signing out or revoking the device removes its trust."
          />
          <Button action="send" controlWidth="fill" type="submit" loading={loading} disabled={!factorCode}>
            Verify
          </Button>
          {activeCodeSource === "email" && (
            <Button action="send" controlWidth="fill"
              type="button"
              variant="secondary"
              disabled={loading}
              onClick={() => void handleSendEmailCode()}
            >
              {emailSent
                ? emailHint
                  ? `Resend code to ${emailHint}`
                  : "Resend email code"
                : emailHint
                  ? `Send code to ${emailHint}`
                  : "Send email code"}
            </Button>
          )}
          {allowedFactors.includes("passkey") && (
            <Button action="choose" controlWidth="fill"
              type="button"
              variant="secondary"
              disabled={loading}
              onClick={() => void handlePasskey()}
            >
              Use Passkey
            </Button>
          )}
          <Button action="signIn" controlWidth="fill" variant="plain"
            type="button"
            className={` ${publicLinkClass}`}
            onClick={() => {
              setTransactionId(null);
              setAllowedFactors([]);
              setEmailHint(null);
              setEmailSent(false);
              setFactorCode("");
              setCodeSource(null);
              setUnifiedFlow(false);
            }}
          >
            Back to sign in
          </Button>
        </form> : <form
          onSubmit={handleSubmit}
          className={publicPanelClass}
        >
          {accountLinkProvider && (
            <Banner severity="info">
              Sign in with a method already connected to your account. You&apos;ll link {accountLinkLabel} next.
            </Banner>
          )}
          {OAUTH_PROVIDERS.some((provider) => capabilities?.providers[provider.id]) && (
            <div className="space-y-3 pt-1">
              {OAUTH_PROVIDERS.filter((provider) => capabilities?.providers[provider.id]).map(
                ({ id, label, continueAction, Mark }) => (
                  <Button
                    key={id}
                    action={continueAction}
                    content="iconText"
                    controlWidth="fill"
                    type="button"
                    variant="secondary"
                    disabled={loading || accountLinkProvider === id}
                    title={
                      accountLinkProvider === id
                        ? `Sign in with an existing method before linking ${label}`
                        : undefined
                    }
                    onClick={() => beginOAuth(id, label)}
                  >
                    <Mark className="h-4 w-4" />
                  </Button>
                ),
              )}
              <div className="flex items-center gap-3" aria-hidden="true">
                <Separator className="flex-1" />
                <span className="text-compact text-content-muted">or</span>
                <Separator className="flex-1" />
              </div>
            </div>
          )}

          <Field label="Username or Email" htmlFor="login">
            <Input
              id="login"
              type="text"
              placeholder="you@example.com"
              autoComplete="username"
              required
              value={form.login}
              onChange={(e) => setForm((f) => ({ ...f, login: e.target.value }))}
            />
          </Field>

          {capabilities?.passkey && (
            <Button action="usePasskey" content="iconText" controlWidth="fill"
              type="button"
              variant="emphasis"
              disabled={loading || !form.login.trim()}
              onClick={() => void handlePrimaryPasskey()}
            >
              <Fingerprint className="h-4 w-4" />
            </Button>
          )}

          {capabilities?.passkey && (
            <div className="flex items-center gap-3" aria-hidden="true">
              <Separator className="flex-1" />
              <span className="text-compact text-content-muted">Try another method</span>
              <Separator className="flex-1" />
            </div>
          )}

          <Field label="Password" htmlFor="password">
            <div className="flex items-center gap-1">
              <Input
                id="password"
                type={showPassword ? "text" : "password"}
                placeholder="••••••••"
                autoComplete="current-password"
                required
                value={form.password}
                onChange={(e) =>
                  setForm((f) => ({ ...f, password: e.target.value }))
                }
              />
              <IconButton
                label={showPassword ? "Hide password" : "Show password"}
                controlSize="compact"
                onClick={() => setShowPassword((v) => !v)}
              >
                {showPassword ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
              </IconButton>
            </div>
          </Field>

          <CheckboxField
            checked={rememberDevice}
            onChange={(event) => chooseDeviceTrust(event.target.checked)}
            disabled={loading}
            label="Trust this device for 30 days"
            hint="Use this on your own device. Signing out or revoking the device removes its trust."
          />
          <Button action="signIn" controlWidth="fill"
            type="submit"
            className="mt-2"
            loading={loading}
          >
            Sign in
          </Button>

          <Button
            action="emailCode"
            content="iconText"
            controlWidth="fill"
            type="button"
            variant="secondary"
            disabled={loading || !form.login.trim()}
            onClick={() => void handlePrimaryEmail()}
          >
            <Mail className="h-4 w-4" />
          </Button>



          <div className="flex items-center justify-between text-compact text-content-muted">
            <Link to="/register" className={publicLinkClass}>
              Create account
            </Link>
            <Link to="/forgot" className={publicLinkClass}>
              Forgot password?
            </Link>
          </div>
        </form>}
    </PublicPageShell>
  );
}
