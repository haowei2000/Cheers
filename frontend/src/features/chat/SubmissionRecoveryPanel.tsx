import { useState } from "react";
import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { ActionButton } from "@/components/icons";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { ControlSizeProvider, useControlSize } from "@/components/ui/control-size";
import { decodeSubmissionError } from "@/api/messageSubmissionContract";
import type { PendingSubmission } from "@/lib/submissions/types";
import type { SubmissionRecovery } from "@/lib/submissions/useSubmissionRecovery";

/** Specialized send-status surface; warnings and approval remain visible at every density. */
export function SubmissionRecoveryPanel({ recovery, allowEdit = true }: { recovery: SubmissionRecovery; allowEdit?: boolean }) {
  const controlSize = useControlSize();
  const [review, setReview] = useState<PendingSubmission>();
  const pending = recovery.pending;
  const refusal = pending?.rejection ? decodeSubmissionError(pending.rejection.status, pending.rejection.envelope) : undefined;
  const notices = review?.rejection ? decodeSubmissionError(review.rejection.status, review.rejection.envelope).envelope.error?.aiDisclosures ?? [] : [];
  const request = pending ? fromJsonString(SendMessageRequestSchema, pending.request) : undefined;
  const busy = recovery.busy || recovery.active;
  if (!pending && !recovery.error && !review) return null;
  return <ControlSizeProvider size={controlSize}>
    <section aria-label="Message send recovery" className="space-y-2 px-4 py-2">
      <p role="status" aria-live="polite" className="text-compact text-content-primary">
        {recovery.error ?? (pending?.terminalCode === "IDEMPOTENCY_CONFLICT" ? "This send conflicts with the server record. Keep it for review."
          : pending?.terminalCode === "SUBMISSION_DELETED" ? "The original message was deleted."
          : pending?.terminalCode === "SUBMISSION_EXPIRED" ? "This send has expired. Review the draft before sending again."
          : refusal?.message ?? (pending?.receipt ? "Sent. Loading the confirmed message…" : busy ? "Checking the original send…" : "Send not confirmed. Check the original send."))}
      </p>
      {pending && <p className="whitespace-pre-wrap break-words text-compact text-content-secondary">{pending.draft || (request?.body.case === "forward" ? "Forwarded messages" : "Original send")}</p>}
      {request && (request.fileIds.length > 0 || request.contextRefs.length > 0) && <p className="text-compact text-content-secondary">Original send: {request.fileIds.length} attachments · {request.contextRefs.length} Context references</p>}
      {recovery.editingID && <p className="text-compact text-content-primary">Review the current draft, attachments and destination before sending again. Retry keeps the original send unchanged.</p>}
      {pending && <div className="flex flex-wrap items-center gap-2">
        {!pending.terminalCode && <ActionButton action="check" context="recovery" accessibleLabel="Check the original send" disabled={busy} onClick={() => void recovery.controller.check()} />}
        {refusal?.code === "AI_CONSENT_REQUIRED" && <ActionButton action="review" context="recovery" accessibleLabel="Review AI sharing for the original send" disabled={busy} onClick={() => setReview(pending)} />}
        {allowEdit && pending.rejection && !pending.receipt && !pending.terminalCode && <ActionButton action="edit" context="inlineEdit" accessibleLabel="Edit a new draft after the refused send" disabled={busy} onClick={recovery.controller.edit} />}
        {(pending.terminalCode === "SUBMISSION_DELETED" || pending.terminalCode === "SUBMISSION_EXPIRED") && <ActionButton action="dismiss" context="recovery" accessibleLabel="Dismiss this deleted or expired send" disabled={busy} onClick={() => void recovery.controller.dismiss()} />}
      </div>}
    </section>
    {review && <Dialog title="Share this conversation with AI?" busy={busy} onClose={() => setReview(undefined)}>
      <p className="text-regular text-content-primary">Allow the listed providers to receive this conversation for the original send.</p>
      <div className="space-y-4 break-words py-4">{notices.map((notice) => <div key={`${notice.botId}:${notice.policyVersion}`} className="space-y-1">
        <p className="text-regular font-semibold text-content-primary">{notice.botName}</p>
        {notice.providerName && <p className="text-regular text-content-secondary">{notice.providerName}</p>}
        {notice.dataUse && <p className="text-regular text-content-secondary">{notice.dataUse}</p>}
        <p className="text-compact text-content-secondary">Policy: {notice.policyVersion}</p>
        {notice.privacyUrl?.startsWith("https://") && <a className="text-regular underline text-content-primary" href={notice.privacyUrl} target="_blank" rel="noopener noreferrer">Privacy policy</a>}
      </div>)}</div>
      <div className="flex flex-wrap gap-2">
        <ActionButton action="cancel" context="dialog" disabled={busy} onClick={() => setReview(undefined)} />
        <Button action="approve" disabled={busy || !notices.length} loading={busy} onClick={() => { void recovery.controller.approve(review).finally(() => setReview(undefined)); }} />
      </div>
    </Dialog>}
  </ControlSizeProvider>;
}
