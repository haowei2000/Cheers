-- Align physical file storage table name with backend `api/files.rs`,
-- `resource/files.rs`, and `/api/v1/files` by dropping the filler `_records` suffix.
--
-- Keeps `artifacts` as the separate channel-level catalog table; Postgres
-- automatically preserves trigger `attachment_artifact_changed` across RENAME.

DO $$
BEGIN
    IF to_regclass('public.file_records') IS NOT NULL
       AND to_regclass('public.files') IS NULL THEN
        ALTER TABLE file_records RENAME TO files;
    END IF;
END $$;

ALTER INDEX IF EXISTS ix_file_records_channel RENAME TO ix_files_channel;
ALTER INDEX IF EXISTS ix_file_records_workspace RENAME TO ix_files_workspace;
ALTER INDEX IF EXISTS ix_file_records_expires RENAME TO ix_files_expires;
