-- Allow native Windows desktop sessions (Tauri shell).
ALTER TABLE auth_transactions DROP CONSTRAINT IF EXISTS auth_transactions_client_type_check;
ALTER TABLE auth_transactions
  ADD CONSTRAINT auth_transactions_client_type_check
  CHECK (client_type IN ('web', 'ios', 'macos', 'windows'));

ALTER TABLE auth_sessions DROP CONSTRAINT IF EXISTS auth_sessions_client_type_check;
ALTER TABLE auth_sessions
  ADD CONSTRAINT auth_sessions_client_type_check
  CHECK (client_type IN ('web', 'ios', 'macos', 'windows'));
