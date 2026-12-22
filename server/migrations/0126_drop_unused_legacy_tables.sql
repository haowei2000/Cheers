-- Drop 17 legacy/unused tables that have zero references across server/src,
-- server/tests, and scripts. Use CASCADE defensively for any leftover FKs from
-- older databases while staying completely idempotent.

DROP TABLE IF EXISTS document_set_exclusions CASCADE;
DROP TABLE IF EXISTS document_set_items CASCADE;
DROP TABLE IF EXISTS document_sets CASCADE;
DROP TABLE IF EXISTS history_pages CASCADE;
DROP TABLE IF EXISTS bulletin_issues CASCADE;
DROP TABLE IF EXISTS todo_items CASCADE;
DROP TABLE IF EXISTS memory_entries CASCADE;
DROP TABLE IF EXISTS memory_files CASCADE;
DROP TABLE IF EXISTS keychain_items CASCADE;
DROP TABLE IF EXISTS agent_tasks CASCADE;
DROP TABLE IF EXISTS file_scope_links CASCADE;
DROP TABLE IF EXISTS workbench_official_plugin_state CASCADE;
DROP TABLE IF EXISTS workbench_plugins CASCADE;
DROP TABLE IF EXISTS workbench_official_template_state CASCADE;
DROP TABLE IF EXISTS workbench_templates CASCADE;
DROP TABLE IF EXISTS workbench_official_extension_state CASCADE;
DROP TABLE IF EXISTS agent_bridge_events CASCADE;
