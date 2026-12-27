## 变更描述

> **语言**：中文 | [English](pull_request_template.md)

<!-- 简述本次变更内容及原因 -->

## 变更类型

- [ ] 新功能 (feat)
- [ ] Bug 修复 (fix)
- [ ] 重构 (refactor)
- [ ] 文档 (docs)
- [ ] 测试 (test)
- [ ] 其他: ___

## 测试

- [ ] 已添加/更新单元测试
- [ ] 涉及的 Rust crate 本地 `cargo test` 已通过
- [ ] 前端 `pnpm build` 无报错
- [ ] 前端 `pnpm lint` / `pnpm test` / `pnpm build` 已通过

## 数据库迁移

- [ ] 不涉及数据库变更
- [ ] 已在 `server/migrations/` 下添加顺序编号的 sqlx 迁移并本地验证（`cargo build`，再在干净的 Postgres 上运行）；未修改已应用的迁移

## 安全与发布影响

- [ ] 不包含 `.env`、日志、数据库、上传文件、私钥、token 或生产配置
- [ ] 涉及配置、部署、权限、文件上传或 Agent Bridge 时已更新文档

## 决策与验收证据

<!-- 跨端或契约变更请附决策（D-xxx）与契约链接，说明受影响终端、兼容或降级方式、
已执行用例、结果和未完成检查。无关时可删除本节。请勿在 PR 中记录凭据或私密报告。 -->

## 相关 Issue

<!-- 合到 develop 时用 Refs #<编号> 普通引用。
从 develop 合到 main 且合并即满足验收条件时，才用 Closes #<编号>。
仍待发布或真机验证的事项保留为打开状态。 -->
