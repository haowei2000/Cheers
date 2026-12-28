# Cheers Troubleshooting Q&A

English · [中文](技术排查Q&A.zh-CN.md) · [Deployment guide](deployment.md)

## Basic Checks

For a deployment using the [Compose template](../../docker-compose.yml.template), run the following in the deployment directory. Use the actual host and ports reported by Compose. For Helm or a host process, use the corresponding endpoints and logs.

```bash
docker compose ps
docker compose port gateway 8000
docker compose port frontend 80
```

With the default bindings, `curl -fsS http://127.0.0.1:8000/health` returns `ok`. This checks the HTTP process. Test login and channel access separately. The [router](../../server/src/router.rs) defines the HTTP paths.

## Logs

```bash
docker compose logs --tail=200 gateway frontend postgres
```

Use the time of the failure to correlate the relevant service logs. Redact credentials, verification codes and message contents before sharing diagnostics.

## Frontend Does Not Open

Check the frontend container, its published port and the reverse proxy routes for API and WebSocket traffic. The default frontend address is `http://localhost`.

## API or Health Check Fails

Check the Gateway startup logs for database connectivity, SQLx migration errors, required JWT key configuration and object storage access. Compare the configured database with the existing PostgreSQL volume. Keep existing data while diagnosing configuration issues.

## No Projects in Sidebar

Check the selected workspace, search filter and membership. Verify that the account belongs to the expected workspace and channel. Use the [admin guide](系统管理说明书.md) for membership changes.

<a name="bot-reply"></a>

## Bot Does Not Reply

1. Check membership, access and the target Bot. An explicit Session needs a live channel binding. In Auto, the [first dispatch](../../server/src/domain/bot_execution/sessions.rs) can establish a primary for a Bot with no binding history in this channel. If all prior bindings were detached, select or restore a valid association.
2. In Fleet, check the Bot switch, Host connectivity and the Bot's Bridge readiness separately. Review the [local Connector setup](本地Bot配置指南.md) when the Host is offline.
3. For an accepted message, compare the [selected route](../arch/SESSION_MODEL.md#routing) and [actual delivery](../arch/TASK_DELIVERY.md). A stored message alone does not establish that an Agent received it.

## File Preview Fails

Verify an authenticated download and inspect the response to `GET /api/v1/files/:file_id/preview`. For Office files check `GOTENBERG_URL`, connectivity and the converter logs. If download also fails, inspect [object storage](RustFS对象存储部署说明.md) and access to the file.

```bash
docker compose logs --tail=200 gateway gotenberg
```

## Database Inspection

The [Gateway](../../server/src/main.rs) reads the database configuration and runs [SQLx migrations](../../server/migrations/) on startup. Check the target database and applied migration versions before comparing tables. A read-only check for the packaged PostgreSQL service is

```bash
docker compose exec postgres sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "SELECT version, success FROM _sqlx_migrations ORDER BY version DESC LIMIT 10"'
```

Current reference points include [files](../../server/migrations/0134_rename_file_records_to_files.sql), [Agent Sessions](../../server/migrations/0132_rename_redundant_tables.sql) and [Interactions](../../server/migrations/0152_interactions.sql). [Context](../product/GLOSSARY.md#resources) travels with the message and has no separate database.

## Upgrade and recovery

For schema-changing upgrades follow the version-specific [upgrade checks](../arch/BOT_EXECUTION.md) and [recovery criteria](../testing/README.md#compatibility). Verify backups before a high-risk migration. If a rollback requires data restoration, account for writes made after the cutover. Reverting the executable alone cannot undo a migration.
