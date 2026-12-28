# Cheers 项目概览

[English](PROJECT_OVERVIEW.md) · 中文 · [用户指南](help/普通用户使用说明.zh-CN.md) · [产品路线图](ROADMAP.zh-CN.md)

Cheers 帮助中小团队在频道和私信中与外部 AI Agent 协作。成员能看出谁在处理请求、何时需要自己介入，以及去哪里查看成果。托管和自部署遵循同一套业务规则。

## 团队如何完成一次协作

1. **邀请 Bot 进频道。** Bot 在 Cheers 中拥有身份和权限。负责人配对运行 Connector 的 Host，接入 OpenCode、Claude 或 Codex 等外部 Agent。团队在 Fleet 管理 Bot 和 Host。
2. **交代任务。** 提及 Bot，附上相关文件或链接。同一个 Bot 可以有多个 Agent Session。在输入区[选择发送目标](arch/SESSION_MODEL.md#routing)。经授权修改的会话配置可影响同一会话随后的执行。频道保留一条时间线，成员按各自权限查看。
3. **处理请求。** Agent 执行期间可能需要授权或填写表单。Activity 汇集跨频道的个人待办。系统分别记录审批决定、决定是否送达以及实际执行结果。
4. **使用成果。** 在对话中跟进流式回复，有执行记录时可以展开 **Agent steps**，也可以在 Workbench 打开交付内容。Artifact 承载成果，频道内的 Activity Stack 组织相关引用。使用**添加上下文**，可把文字和选中的引用补充到 Agent 的提示词中。读取引用目标仍需权限。

[产品术语表](product/GLOSSARY.md)解释这些协作对象。[终端能力矩阵](product/CAPABILITIES.zh-CN.md)区分目标体验和现有差距。实际可用性取决于客户端版本、Gateway、Agent 和当前权限。

Web 端启用[浏览器推送](../frontend/src/sw.ts)后，可从通知返回提及自己的消息或审批请求。[文件预览](../frontend/src/features/chat/FilePreviewModal.tsx)支持在应用内查看部分文档。Office 预览依赖 Gotenberg 等 PDF 转换服务。

## 各部分如何配合

- **客户端。** [Web 和 PWA](../frontend/) 使用 React、TypeScript、Vite 和 Tailwind。[桌面端](../apps/macos/) 用 Tauri 封装 Web 体验，并提供本机 Connector 管理。[iOS](../apps/ios/) 使用 SwiftUI，[Android](../apps/android/) 使用 Kotlin 和 Jetpack Compose。双端遵循[移动交互契约](../design-system/mobile/INTERACTIONS.zh-CN.md)。
- **协作。** [Rust Gateway](../server/) 负责权限、路由和共享状态。PostgreSQL 保存消息和执行记录，RustFS 等兼容 S3 的对象存储保存文件内容。当前单实例 Gateway 在进程内分发实时更新。
- **执行。** [Rust Connector](../packages/cheers-acp-connector-rs/) 通过 Agent Bridge 将已配对的 Host 接入 Gateway，并通过 ACP 与外部 Agent 交互。Agent 可通过 HTTP MCP 和 OAuth 使用 Gateway 工具，自行管理历史、上下文窗口和记忆。

## 继续阅读

- [帮助与运维](help/README.zh-CN.md) · [接入本地 Bot](help/本地Bot配置指南.zh-CN.md) · [部署方式](help/deployment.zh-CN.md) · [Helm Chart](../deploy/helm/cheers/)
- [架构总览](arch/ARCHITECTURE_OVERVIEW.md) · [Bot 执行模型](arch/BOT_EXECUTION.zh-CN.md) · [契约索引](arch/README.zh-CN.md#contracts)
- [已确认决策](arch/decisions/README.md) · [跨端验收](testing/README.zh-CN.md)

中文版记录评审确认的产品意图。各项行为的具体约束和交付版本请查对应契约与发布证据。
