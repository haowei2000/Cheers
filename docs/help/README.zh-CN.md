# Cheers 帮助文档

> **语言**：中文 | [English](README.md)

按角色选择手册。产品与架构决策见[主题索引](../INDEX.zh-CN.md)。功能可用性以使用中的版本为准。

## 按角色阅读

| 读者 | 推荐文档 | 解决的问题 |
|------|----------|------------|
| 任何要部署的人 | [部署指南](deployment.zh-CN.md) | 三种方式 —— 源码、Docker Compose、Helm/Kubernetes —— 及各自适用场景 |
| 想快速跑起来（Compose） | [Docker Compose 部署指南](docker-compose-deploy.zh-CN.md) | 单机 Compose 栈：JWT 密钥、`.env`、核心栈、TLS、运维 |
| 普通用户 | [普通用户使用说明](普通用户使用说明.zh-CN.md) | 进入项目、发消息、@ Bot、上传文件、常见问题 |
| 界面操作人员 | [前端操作手册](<Cheers 前端操作手册.zh-CN.md>) | 常用入口、控件与操作 |
| 交互评审人员 | [界面交互指南](<Cheers 界面交互指南.zh-CN.md>) | 布局、交互规则与使用建议 |
| 系统管理员 | [系统管理说明书](系统管理说明书.zh-CN.md) | 创建工作空间/项目、添加成员、创建 Bot、接入 Agent Bridge |
| 提示词配置人员 | [提示词模板操作文档](prompt-template-operations.zh-CN.md) | 提示词模板变量、生效优先级、Bot 绑定、覆盖与排障 |
| ACP Agent 接入方 | [AgentBridge接入指南](AgentBridge接入指南.zh-CN.md) | 注册 Agent Bridge Bot、配置 WebSocket、连接支持 ACP 的本地 Agent；OpenClaw 链接已标记为废弃/遗留 |
| 本地接 ACP Agent（开发者） | [本地 Bot 配置指南](本地Bot配置指南.zh-CN.md) | 配对 Host、运行 Rust Connector、排查配置问题 |
| 想搞懂「Bot 是什么」 | [MCP Cheers：Bot 与普通用户的异同](mcp-bot-vs-user.zh-CN.md) | MCP 工具面、bot 鉴权链路，以及 Bot 与普通用户的相同与不同 |
| 对象存储部署者 | [RustFS 对象存储部署说明](RustFS对象存储部署说明.zh-CN.md) | S3 兼容存储、桶和访问密钥配置 |
| CI/CD 维护者 | [CI 变更影响检查](CI_CD_TOOL.md) | 选择检查范围、分析工作流与运行结果 |
| 排查问题 | [技术排查Q&A](技术排查Q&A.zh-CN.md) | 健康检查、日志、数据库、Bot 无回复、文件预览失败 |

- [交互资源](INTERACTIVE_RESOURCES.zh-CN.md)涵盖 Workbench 卡片、MCP 发现、ACP 请求与 Mac 文件打开。
- [频道批注](annotations.zh-CN.md)：统一管理并持久化文件与 Agent 事件批注。

## 当前默认口径

- [Compose 模板](../../docker-compose.yml.template)的 Web 默认入口为 `http://localhost`，Gateway 默认入口为 `http://127.0.0.1:8000`。实际映射请用 `docker compose ps` 和 `docker compose port gateway 8000` 核对。
- PostgreSQL 存储业务数据和频道历史。[添加上下文](../product/GLOSSARY.md#resources)把文字或选中的引用补充到 Agent 的提示词中。
- Redis、RustFS、Gotenberg（office→PDF 预览）由 Docker Compose 一并启动。
- 生产环境必须替换 `.env` 中所有 `change-me` 和本地开发密钥。
- 生产部署建议使用 `docker-compose.production.tls.yml`（Caddy + HTTPS + 限定 CORS）并在 `.env` 中配置 `APP_DOMAIN`、`CORS_ALLOWED_ORIGINS` 和 `TLS_*`。

## 相关入口

- [使用说明书](使用说明书.zh-CN.md) · [历史安装说明](安装部署说明.zh-CN.md)（早于 Rust Gateway）
- [按任务查找](../README.zh-CN.md) · [按主题浏览](../INDEX.zh-CN.md)
- [发布说明](../release/notes/README.zh-CN.md)：封版与版本变更记录
