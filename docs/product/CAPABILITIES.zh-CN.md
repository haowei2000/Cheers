# 终端能力矩阵

[English](CAPABILITIES.md) · 中文 · [术语表](GLOSSARY.md) · [决策清单](../arch/decisions/README.md#d-017)

**2026-12-27 确认的产品范围。** 产品负责人维护，中文版为评审原文。实际可用性以具体版本、平台权限和服务端能力为准。托管与自部署使用相同业务规则。

## 目标体验

| 用户任务 | Web 与 PWA | 桌面端 | iOS 与 Android | 能力受限时 |
|---|---|---|---|---|
| <a name="identity"></a>登录与身份管理 | 账号管理 | Web 加系统集成 | 原生账号管理 | 核对服务器和账号，需要时重新登录。 |
| <a name="team"></a>管理团队 | 工作区、角色及高级管理 | 同 Web | 基础团队、成员和角色管理 | 高级操作可转到有权限的 Web 入口。 |
| <a name="chat"></a>频道与私信协作 | 聊天与完整工作区 | 复用 Web | 核心聊天、搜索、回复和会话选择 | 保留草稿和选择，目标失效后提示重选。 |
| <a name="activity"></a>处理 Activity | 个人待办与历史 | 同 Web | 审批、邀请、认领、表单、可处理的失败和历史 | 快捷操作不可用时进入对应复核页面。 |
| <a name="fleet"></a>管理 Bot 和 Host | Fleet 和配对 | 另提供本机 Connector 管理 | 创建 Bot、远程配对、查看状态 | 说明所需的 Host 或 Agent 能力。 |
| <a name="resources"></a>使用资源 | 成果、Stack、链接、添加上下文 | 同 Web | 触屏完成浏览、引用、分享和核心操作 | 保留来源，引用不可访问时提供可用操作。 |
| <a name="editing"></a>编辑内容 | 完整 Workbench 和画布 | Web 加本地集成 | 轻量 Markdown、表单、看板 | 复杂操作转到支持的编辑器，保留未提交输入。 |
| <a name="offline"></a>网络断开 | 缓存受浏览器存储限制 | 缓存和草稿 | 阅读缓存和本地草稿 | 明示离线，业务写入默认在线完成。 |
| <a name="notifications"></a>接收通知 | 已启用的浏览器推送 | 系统集成 | 平台支持时使用原生通知 | 无推送时仍能在 Activity 和应用内复核。 |

## 现状与差距

在 `e091c6d2`，[iOS](../../apps/ios/Sources/Views/AppShellView.swift) 已有五个主入口。[Android](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt) 登录后已有会话列表、聊天和设置，并支持[成果预览与导出](../../apps/android/README.md)。[Android 发送流程](../../apps/android/app/src/main/java/com/cheers/android/ui/chat/ChatViewModel.kt) 仍只提交正文。宣告双端对齐前，按 [Session 回复用例](../testing/README.zh-CN.md#session-reply) 核对实际派发。原型和 DTO 只能提供部分证据。

[Web](../../frontend/) 负责窄屏浏览器和 PWA。[Tauri](../../apps/macos/src-tauri/tauri.conf.json) 在桌面封装 Web 产品。[官网](../../website/) 负责公开内容。[Connector](../../packages/cheers-acp-connector-rs/)、外部 Agent 与[扩展 SDK](../../packages/cheers-workbench-sdk/) 属于集成边界。

## 统一与差异

- **必须统一**　领域含义、授权、标识、投递与错误语义、恢复规则、业务结果。
- **建议统一**　术语、信息优先级、语义颜色和任务名称。
- **允许平台差异**　导航结构、键盘、手势、密度和呈现。双端原生应用共享[移动交互契约](../../design-system/mobile/INTERACTIONS.zh-CN.md)。
- **终端自主**　在上述约束内选择状态框架、缓存实现和原生控件。

新增终端或能力时，列出任务、责任方、依赖的 Gateway 能力、旧版降级方式和[共享验收用例](../testing/README.zh-CN.md)。交付进度留在 [GitHub](../developer/TRACEABILITY.md#zh)。
