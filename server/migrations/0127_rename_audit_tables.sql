-- Standardize audit table names under the `audit_` prefix for clarity in schema listings.
-- Idempotent: only renames when the old table exists and the new name does not yet exist.

DO $$
BEGIN
    IF to_regclass('public.approval_audit') IS NOT NULL
       AND to_regclass('public.audit_approvals') IS NULL THEN
        ALTER TABLE approval_audit RENAME TO audit_approvals;
    END IF;

    IF to_regclass('public.bot_management_audit') IS NOT NULL
       AND to_regclass('public.audit_bot_management') IS NULL THEN
        ALTER TABLE bot_management_audit RENAME TO audit_bot_management;
    END IF;

    IF to_regclass('public.transcript_audit_events') IS NOT NULL
       AND to_regclass('public.audit_transcript_events') IS NULL THEN
        ALTER TABLE transcript_audit_events RENAME TO audit_transcript_events;
    END IF;
END $$;
