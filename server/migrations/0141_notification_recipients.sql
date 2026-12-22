-- Keep public notification IDs stable. The recipient and the original event
-- time distinguish concurrent deliveries and subsequent re-invitations.
CREATE OR REPLACE VIEW pending_notification_deliveries AS
SELECT COALESCE(b.created_by, f.friend_id) AS user_id,
       'friend:' || f.friendship_id AS notification_id, 'friend_request' AS kind,
       'cheers:user/' || f.user_id AS target_uri, 'cheers:user/' || f.user_id AS actor_uri,
       f.created_at AS invitation_at
FROM friendships f LEFT JOIN bots b ON b.bot_id = f.friend_id
WHERE f.status = 'pending' AND (b.bot_id IS NULL OR b.friend_policy = 'require_approval')
UNION ALL
SELECT user_id, 'workspace:' || workspace_id, 'workspace_invite',
       'cheers:workspace/' || workspace_id, 'cheers:user/' || invited_by, COALESCE(invited_at, joined_at)
FROM workspace_memberships WHERE status = 'pending'
UNION ALL
SELECT ci.user_id, 'channel:' || ci.channel_id, 'channel_invite',
       'cheers:channel/' || ci.channel_id, 'cheers:user/' || ci.invited_by, ci.invited_at
FROM channel_invites ci JOIN channels c USING (channel_id)
JOIN workspace_memberships wm ON wm.workspace_id = c.workspace_id
    AND wm.user_id = ci.user_id AND wm.status = 'active'
UNION ALL
SELECT owner_user_id, 'bot-channel:' || channel_id || ':' || bot_id, 'bot_channel_invite',
       'cheers:channel/' || channel_id || '?bot=' || bot_id, 'cheers:user/' || invited_by, invited_at
FROM bot_channel_invites;

ALTER TABLE notifications ADD COLUMN IF NOT EXISTS invitation_at TIMESTAMPTZ;
-- Never carry a read receipt forward to an invitation issued after delivery.
UPDATE notifications n SET invitation_at = d.invitation_at
FROM pending_notification_deliveries d
WHERE n.invitation_at IS NULL AND n.user_id = d.user_id AND n.notification_id = d.notification_id
  AND d.invitation_at <= n.created_at;
UPDATE notifications SET invitation_at = created_at WHERE invitation_at IS NULL;
ALTER TABLE notifications ALTER COLUMN invitation_at SET NOT NULL;
ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_pkey;
ALTER TABLE notifications ADD PRIMARY KEY (user_id, notification_id, invitation_at);

INSERT INTO notifications (user_id, notification_id, kind, target_uri, actor_uri, invitation_at, created_at)
SELECT d.user_id, d.notification_id, d.kind, d.target_uri, d.actor_uri, d.invitation_at, d.invitation_at
FROM pending_notification_deliveries d JOIN users u ON u.user_id = d.user_id
ON CONFLICT (user_id, notification_id, invitation_at) DO NOTHING;
