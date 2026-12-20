-- Widen `notifications.notification_id` so deterministic composite IDs
-- (`friend:<uuid>`, `workspace:<uuid>`, `channel:<uuid>`,
-- `bot-channel:<uuid>:<uuid>` — up to 85 chars) match `NotificationDto.id` 1:1.

ALTER TABLE notifications
    ALTER COLUMN notification_id TYPE VARCHAR(128);
