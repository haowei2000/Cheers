## Change description

> **Language**: English | [中文](pull_request_template.zh-CN.md)

<!-- 简述本次变更内容及原因 -->

## Change type

- [ ] New features (feat)
- [ ] Bug fix (fix)
- [ ] Refactor
- [ ] Documentation (docs)
- [ ] test
- [ ] Others: ___

## Test

- [ ] Unit tests added/updated
- [ ] Local `cargo test` passed for the touched Rust crates
- [ ] Front-end `pnpm build` no error reported
- [ ] Front-end `pnpm lint` / `pnpm test` / `pnpm build` passed

## Database migration

- [ ] Does not involve database changes
- [ ] New sequential sqlx migration added under `server/migrations/` and verified locally (`cargo build`, then run against a clean Postgres); no edits to already-applied migrations

## Security and Release Impact

- [ ] Does not contain `.env`, logs, databases, uploaded files, private keys, tokens or production configurations
- [ ] Updated documentation when it comes to configuration, deployment, permissions, file uploads, or Agent Bridge

## Decisions and evidence

<!-- For cross-client or contract changes, link the reviewed decision (D-xxx) and contract.
Name affected clients, compatibility or fallback, cases run, results and remaining checks.
Omit this section when unrelated. Keep credentials and private reports out of the PR. -->

## Related issues

<!-- Into develop, use Refs #<issue> for a reference.
Into main from develop, use Closes #<issue> only when the merge meets the acceptance criteria.
For release or device checks still pending, keep the issue open. -->
