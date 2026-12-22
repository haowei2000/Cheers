-- Remove redundant `cheers_` brand prefix, align `enrollment_codes` with the
-- canonical `pairing` terminology, and normalize singular/plural `_log(s)` suffixes.
--
-- All renames are guarded with `to_regclass(...)` so this migration is safe and
-- idempotent if re-run.

DO $$
BEGIN
    IF to_regclass('public.cheers_sessions') IS NOT NULL
       AND to_regclass('public.agent_sessions') IS NULL THEN
        ALTER TABLE cheers_sessions RENAME TO agent_sessions;
    END IF;

    IF to_regclass('public.cheers_session_bindings') IS NOT NULL
       AND to_regclass('public.agent_session_bindings') IS NULL THEN
        ALTER TABLE cheers_session_bindings RENAME TO agent_session_bindings;
    END IF;

    IF to_regclass('public.enrollment_codes') IS NOT NULL
       AND to_regclass('public.host_pairing_codes') IS NULL THEN
        ALTER TABLE enrollment_codes RENAME TO host_pairing_codes;
    END IF;

    IF to_regclass('public.acp_capability_nonce_log') IS NOT NULL
       AND to_regclass('public.acp_capability_nonce_logs') IS NULL THEN
        ALTER TABLE acp_capability_nonce_log RENAME TO acp_capability_nonce_logs;
    END IF;

    IF to_regclass('public.acp_event_log') IS NOT NULL
       AND to_regclass('public.acp_event_logs') IS NULL THEN
        ALTER TABLE acp_event_log RENAME TO acp_event_logs;
    END IF;
END $$;

-- Align primary index names with the renamed tables.
ALTER INDEX IF EXISTS ix_cheers_sessions_bot RENAME TO ix_agent_sessions_bot;
ALTER INDEX IF EXISTS ix_cheers_session_bindings_lookup RENAME TO ix_agent_session_bindings_lookup;
