-- Align the Bot entity table name with `users`, `hosts`, `channels`,
-- `workspaces`, backend `api/bots.rs`, and frontend `api/bots.ts` by dropping
-- the redundant `_accounts` suffix.
--
-- Guarded with `to_regclass(...)` so this migration is safe and idempotent.

DO $$
BEGIN
    IF to_regclass('public.bot_accounts') IS NOT NULL
       AND to_regclass('public.bots') IS NULL THEN
        ALTER TABLE bot_accounts RENAME TO bots;
    END IF;
END $$;
