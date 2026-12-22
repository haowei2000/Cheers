import { useEffect, useState } from "react";
import { Fingerprint, KeyRound, Mail, ShieldCheck } from "@/components/icons/actions/action-icons";
import { errorMessage } from "@/api/client";
import {
  cancelStepUpFlow,
  sendStepUpEmail,
  startStepUpFlow,
  stepUpPasskeyOptions,
  verifyStepUpCode,
  verifyStepUpPasskey,
  verifyStepUpPassword,
  type StepUpFlowResponse,
} from "@/api/auth";
import { Banner } from "@/components/ui/banner";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Separator } from "@/components/ui/separator";
import {
  cancelStepUp,
  completeStepUp,
  pendingStepUpActionClass,
  StepUpCancelledError,
  usePendingStepUpId,
} from "@/lib/stepUpCoordinator";
import { getPasskey } from "@/lib/webauthn";
import type { ActionKey } from "@/components/icons";

type FlowResponse = StepUpFlowResponse;

type Method = "password" | "email" | "totp" | "recovery_code";

function defaultMethod(methods: string[]): Method | null {
  if (methods.includes("password")) return "password";
  if (methods.includes("totp")) return "totp";
  if (methods.includes("email")) return "email";
  if (methods.includes("recovery_code")) return "recovery_code";
  return null;
}

export function StepUpDialog() {
  const requestId = usePendingStepUpId();
  const [flow, setFlow] = useState<FlowResponse | null>(null);
  const [method, setMethod] = useState<Method | null>(null);
  const [value, setValue] = useState("");
  const [emailSent, setEmailSent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (requestId === null) return;
    let active = true;
    setFlow(null);
    setMethod(null);
    setValue("");
    setEmailSent(false);
    setError("");
    void startStepUpFlow(pendingStepUpActionClass()).then((next) => {
      if (!active) return;
      setFlow(next);
      setMethod(defaultMethod(next.methods ?? []));
    }).catch((reason) => {
      if (!active) return;
      cancelStepUp(new StepUpCancelledError(errorMessage(reason, "Could not start identity confirmation")));
    });
    return () => { active = false; };
  }, [requestId]);

  if (requestId === null) return null;

  const close = () => {
    if (busy) return;
    if (flow?.transaction_id) {
      void cancelStepUpFlow(flow.transaction_id).catch(() => undefined);
    }
    cancelStepUp();
  };

  const finish = (response: FlowResponse) => {
    if (response.status === "verified") completeStepUp();
    else {
      setFlow(response);
      setMethod(response.methods?.includes("totp") ? "totp" : "recovery_code");
      setValue("");
    }
  };

  const run = async (work: () => Promise<FlowResponse>) => {
    setBusy(true);
    setError("");
    try {
      finish(await work());
    } catch (reason) {
      setError(errorMessage(reason, "Identity confirmation failed"));
    } finally {
      setBusy(false);
    }
  };

  const usePasskey = () => void run(async () => {
    const options = await stepUpPasskeyOptions(flow!.transaction_id);
    const credential = await getPasskey(options);
    return verifyStepUpPasskey(flow!.transaction_id, credential);
  });

  const submitCode = () => void run(() => method === "password"
    ? verifyStepUpPassword(flow!.transaction_id, value)
    : verifyStepUpCode(flow!.transaction_id, method!, value));

  const sendEmail = () => {
    setBusy(true);
    setError("");
    void sendStepUpEmail(flow!.transaction_id).then(() => {
      setEmailSent(true);
      setValue("");
    }).catch((reason) => {
      setError(errorMessage(reason, "Could not send a verification code"));
    }).finally(() => setBusy(false));
  };

  const selectMethod = (next: Method) => {
    setMethod(next);
    setValue("");
    setEmailSent(false);
    setError("");
  };

  const methods = flow?.methods ?? [];
  const otherMethods: Array<{ key: Method; icon: typeof KeyRound; action: ActionKey }> = [
    ...(methods.includes("password") && method !== "password"
      ? [{ key: "password" as const, icon: KeyRound, action: "usePassword" as const }]
      : []),
    ...(methods.includes("totp") && method !== "totp"
      ? [{ key: "totp" as const, icon: ShieldCheck, action: "authenticator" as const }]
      : []),
    ...(methods.includes("email") && method !== "email"
      ? [{ key: "email" as const, icon: Mail, action: "emailCode" as const }]
      : []),
    ...(methods.includes("recovery_code") && method !== "recovery_code"
      ? [{ key: "recovery_code" as const, icon: KeyRound, action: "recoveryCode" as const }]
      : []),
  ];
  const hasPasskey = methods.includes("passkey");
  const hasAlternatives = hasPasskey || otherMethods.length > 0;

  return (
    <Dialog title="Confirm it's you" onClose={close} maxWidth="max-w-sm">
      <p className="text-regular text-content-secondary">
        Confirm your identity to continue this sensitive action. Your session and current work stay open.
      </p>

      {!flow && <p className="text-regular text-content-muted">Preparing verification…</p>}

      {flow && method && (
        <form className="space-y-3" onSubmit={(event) => { event.preventDefault(); submitCode(); }}>
          {method === "email" && !emailSent ? (
            <Button action="sendCode" type="button" variant="primary" controlWidth="fill" onClick={sendEmail} loading={busy} />
          ) : (
            <>
              <Field
                label={
                  method === "password"
                    ? "Password"
                    : method === "email"
                      ? "Email verification code"
                      : method === "recovery_code"
                        ? "Recovery code"
                        : "Authenticator or recovery code"
                }
                htmlFor="step-up-code"
              >
                <Input
                  id="step-up-code"
                  type={method === "password" ? "password" : "text"}
                  inputMode={method === "totp" || method === "email" ? "numeric" : undefined}
                  autoComplete={method === "password" ? "current-password" : "one-time-code"}
                  placeholder={
                    method === "password"
                      ? "Password"
                      : method === "email"
                        ? "6-digit code"
                        : method === "recovery_code"
                          ? "Recovery code"
                          : "Verification or recovery code"
                  }
                  value={value}
                  onChange={(event) => setValue(event.target.value)}
                  disabled={busy}
                />
              </Field>
              <Button action="continue" type="submit" variant="primary" controlWidth="fill" disabled={!value.trim()} loading={busy} />
            </>
          )}
        </form>
      )}

      {flow && hasAlternatives && (
        <div className="space-y-2 pt-1">
          {method && (
            <div className="flex items-center gap-3" aria-hidden="true">
              <Separator className="flex-1" />
              <span className="text-compact text-content-muted">or</span>
              <Separator className="flex-1" />
            </div>
          )}
          {hasPasskey && (
            <Button
              action="usePasskey"
              variant={method ? "secondary" : "primary"}
              controlWidth="fill"
              content="iconText"
              onClick={usePasskey}
              loading={busy}
            >
              <Fingerprint className="h-4 w-4" />
            </Button>
          )}
          {otherMethods.map((item) => (
            <MethodButton
              key={item.key}
              icon={item.icon}
              action={item.action}
              disabled={busy}
              onClick={() => selectMethod(item.key)}
            />
          ))}
        </div>
      )}

      {error && <Banner severity="error">{error}</Banner>}
    </Dialog>
  );
}

function MethodButton({ icon: Icon, action, disabled, onClick }: {
  icon: typeof KeyRound;
  action: ActionKey;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Button action={action} variant="secondary" controlWidth="fill" content="iconText" disabled={disabled} onClick={onClick}>
      <Icon className="h-4 w-4" />
    </Button>
  );
}
