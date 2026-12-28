# Client capabilities

English · [中文](CAPABILITIES.zh-CN.md) · [Glossary](GLOSSARY.md) · [Decisions](../arch/decisions/README.md#d-017)

**Approved scope, 2026-12-27.** Product owns this matrix. The Chinese edition records the reviewed intent. For availability, check the exact release, platform permissions and server capabilities. Hosted and self-hosted teams share the same domain rules.

## Target experience

| Job | Web and PWA | Desktop | iOS and Android | When unavailable |
|---|---|---|---|---|
| <a name="identity"></a>Sign in and manage identity | Account controls | Web plus OS integration | Native account controls | Keep the user on the correct server and account. Request sign-in when required. |
| <a name="team"></a>Manage a team | Workspace, roles and administration | Web experience | Basic team, member and role controls | Offer an authorized Web route for advanced administration. |
| <a name="chat"></a>Collaborate in a channel or DM | Chat and rich workspace | Shared Web experience | Core chat, search, replies and Session selection | Preserve draft and selection. Require a new choice for a lost target. |
| <a name="activity"></a>Work through Activity | Personal queue and history | Same jobs | Approvals, invitations, claims, forms, actionable failures and history | Open the relevant review surface when a quick action is unavailable. |
| <a name="fleet"></a>Manage Bots and Hosts | Fleet and pairing | Fleet plus local Connector lifecycle | Bot creation, remote pairing and status | Explain which Host or Agent capability is needed. |
| <a name="resources"></a>Work with resources | Artifacts, Stacks, links, Add to Context | Same jobs | Browse, reference, share and perform core operations by touch | Preserve the source and offer supported actions for an inaccessible reference. |
| <a name="editing"></a>Edit content | Full Workbench and canvas | Web plus local integrations | Lightweight Markdown, forms and Kanban | Open a supported editor for complex changes. Preserve unsaved input. |
| <a name="offline"></a>Lose connectivity | Cache subject to browser storage | Cache and drafts | Cached reading and local drafts | Show offline state. Business writes normally require a connection. |
| <a name="notifications"></a>Receive notifications | Browser delivery when enabled | OS integration | Native notifications when available | Keep Activity and in-app review usable without push. |

## Baseline and gaps

At `e091c6d2`, [iOS](../../apps/ios/Sources/Views/AppShellView.swift) has five destinations. [Android](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt) has conversations, chat and settings after login, with [Artifact preview and export](../../apps/android/README.md). [Android send](../../apps/android/app/src/main/java/com/cheers/android/ui/chat/ChatViewModel.kt) still submits just the text. Verify dispatch in the [Session reply case](../testing/README.md#session-reply) before claiming parity. A prototype or DTO alone cannot establish availability.

[Web](../../frontend/) owns narrow browsers and PWA. [Tauri](../../apps/macos/src-tauri/tauri.conf.json) packages the Web experience for desktop. The [public site](../../website/) has its own publishing role. The [Connector](../../packages/cheers-acp-connector-rs/), external Agents and [extension SDK](../../packages/cheers-workbench-sdk/) are integration boundaries.

## What changes together

- **Required across clients.** Domain meaning, authorization, identifiers, delivery and error semantics, recovery and business outcomes.
- **Preferred across clients.** Terminology, information priority, semantic colors and recognizable task names.
- **Adapt per platform.** Navigation structure, keyboard, gestures, density and presentation. Native clients share the [mobile interaction contract](../../design-system/mobile/INTERACTIONS.md).
- **Local choice.** Internal state framework, cache implementation and native widgets within those guarantees.

For a new client or capability, identify its jobs, owner, required Gateway capabilities, behavior on older versions and a shared [acceptance case](../testing/README.md). Track delivery in [GitHub](../developer/TRACEABILITY.md#github-workflow).
