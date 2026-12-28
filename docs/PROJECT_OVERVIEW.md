# Cheers — Project Overview

English · [中文](PROJECT_OVERVIEW.zh-CN.md) · [User guide](help/普通用户使用说明.md) · [Product roadmap](ROADMAP.md)

Cheers helps small and midsize teams work with external AI Agents in shared channels and direct messages. People can see who is handling a request, when someone needs to act and where to find the result. Hosted and self-hosted deployments follow the same business rules.

## How a team works in Cheers

1. **Bring a Bot into the conversation.** A Bot has a Cheers identity and permissions. Its owner pairs a Host running the Connector with an external Agent such as OpenCode, Claude or Codex. The team manages Bots and Hosts in Fleet.
2. **Hand off work.** Mention a Bot and attach the relevant files or links. A Bot can have several Agent Sessions. Choose the [target Session](arch/SESSION_MODEL.md#routing) in the composer. Authorized changes to a Session’s settings can affect later turns in that Session. The channel keeps one timeline visible according to each member’s permissions.
3. **Review a request.** While the Agent works, it may need permission or a form response. Activity brings personal tasks together across channels. A recorded approval, delivery of that approval and completion of the work are separate events.
4. **Use the result.** Follow the streamed reply, expand **Agent steps** when available or open a deliverable in the Workbench. An Artifact holds a deliverable. A channel’s Activity Stack organizes references to related work. **Add to Context** supplements an Agent prompt with text and selected references. Reading a linked resource still requires access.

The [product glossary](product/GLOSSARY.md) explains the objects in this flow. The [client matrix](product/CAPABILITIES.md) separates the intended experience from current gaps. Availability depends on the client build, Gateway, Agent and your permissions.

On Web, [Web Push](../frontend/src/sw.ts) can bring you back to a mention or approval when enabled. The [file preview](../frontend/src/features/chat/FilePreviewModal.tsx) opens supported documents inline. Office previews depend on a PDF conversion service such as Gotenberg.

## What runs where

- **Clients.** [Web and PWA](../frontend/) use React, TypeScript, Vite and Tailwind. [Desktop](../apps/macos/) packages the Web experience with Tauri and adds local Connector management. [iOS](../apps/ios/) uses SwiftUI and [Android](../apps/android/) uses Kotlin and Jetpack Compose. Both follow the [mobile interaction contract](../design-system/mobile/INTERACTIONS.md).
- **Collaboration.** The [Rust Gateway](../server/) handles permissions, routing and shared state. PostgreSQL stores messages and execution records. S3-compatible storage such as RustFS holds file content. The current single-instance Gateway handles live updates in process.
- **Execution.** The [Rust Connector](../packages/cheers-acp-connector-rs/) links a paired Host to the Gateway over Agent Bridge and talks to the external Agent over ACP. Agents can use Gateway tools through HTTP MCP and OAuth. Each Agent manages its own history, context window and memory.

## Where to go next

- [Help and operations](help/README.md) · [Connect a local Bot](help/本地Bot配置指南.md) · [Deployment options](help/deployment.md) · [Helm chart](../deploy/helm/cheers/)
- [Architecture overview](arch/ARCHITECTURE_OVERVIEW.md) · [Bot execution](arch/BOT_EXECUTION.md) · [Contract index](arch/README.md#contracts)
- [Approved decisions](arch/decisions/README.md) · [Cross-client acceptance](testing/README.md)

The [Chinese edition](PROJECT_OVERVIEW.zh-CN.md) records the reviewed product intent. The linked contracts and release evidence cover individual behaviors and versions.
