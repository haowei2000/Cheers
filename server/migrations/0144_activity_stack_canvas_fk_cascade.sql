-- Deleting a canvas must remove its stacks before the composite FK rejects the delete.
-- Keep this as a new migration: 0143 may already be applied in local databases.
ALTER TABLE activity_stacks
    DROP CONSTRAINT IF EXISTS fk_activity_stacks_canvas;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'fk_activity_stacks_canvas'
    ) THEN
        ALTER TABLE activity_stacks
            ADD CONSTRAINT fk_activity_stacks_canvas
            FOREIGN KEY (channel_id, canvas_id)
            REFERENCES activity_stack_canvases (channel_id, id)
            ON DELETE CASCADE;
    END IF;
END $$;
