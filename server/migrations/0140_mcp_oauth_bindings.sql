-- Persist the principal chosen at consent. A host credential alone cannot
-- identify a bot on a shared device. Reject mismatched host/binding pairs.
CREATE UNIQUE INDEX IF NOT EXISTS uq_binding_host
    ON bot_host_bindings (host_id, binding_id);

ALTER TABLE mcp_oauth_authorization_codes ADD COLUMN IF NOT EXISTS binding_id VARCHAR(36);
ALTER TABLE mcp_oauth_refresh_tokens ADD COLUMN IF NOT EXISTS binding_id VARCHAR(36);

-- Only recover a grant when there is exactly one historical binding and
-- it already existed at issuance. Never infer a principal by update order.
UPDATE mcp_oauth_authorization_codes g SET binding_id = b.binding_id
FROM bot_host_bindings b
WHERE g.host_id = b.host_id AND g.binding_id IS NULL AND b.created_at <= g.created_at
  AND NOT EXISTS (SELECT FROM bot_host_bindings x
                  WHERE x.host_id = b.host_id AND x.binding_id <> b.binding_id);
UPDATE mcp_oauth_refresh_tokens g SET binding_id = b.binding_id
FROM bot_host_bindings b
WHERE g.host_id = b.host_id AND g.binding_id IS NULL AND b.created_at <= g.created_at
  AND NOT EXISTS (SELECT FROM bot_host_bindings x
                  WHERE x.host_id = b.host_id AND x.binding_id <> b.binding_id);

-- Invalidate ambiguous grants, including every generation of a refresh family.
DELETE FROM mcp_oauth_authorization_codes WHERE binding_id IS NULL;
DELETE FROM mcp_oauth_refresh_tokens
WHERE family_id IN (SELECT family_id FROM mcp_oauth_refresh_tokens WHERE binding_id IS NULL);

ALTER TABLE mcp_oauth_authorization_codes ALTER COLUMN binding_id SET NOT NULL;
ALTER TABLE mcp_oauth_refresh_tokens ALTER COLUMN binding_id SET NOT NULL;
DO $$
DECLARE
    t regclass;
BEGIN
    FOREACH t IN ARRAY ARRAY['mcp_oauth_authorization_codes'::regclass,
                              'mcp_oauth_refresh_tokens'::regclass] LOOP
        IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid = t AND conname = 'fk_oauth_binding') THEN
            EXECUTE format('ALTER TABLE %s ADD CONSTRAINT fk_oauth_binding
                FOREIGN KEY (host_id, binding_id) REFERENCES bot_host_bindings(host_id, binding_id)
                ON DELETE CASCADE', t);
        END IF;
    END LOOP;
END $$;
