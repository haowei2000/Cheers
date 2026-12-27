# Cheers Roadmap

English · [中文](ROADMAP.zh-CN.md) · [Project overview](PROJECT_OVERVIEW.md) · [Client capabilities](product/CAPABILITIES.md)

**Product direction reviewed on 2026-12-27.** The [Chinese edition](ROADMAP.zh-CN.md) records the reviewed intent. The [decision register](arch/decisions/README.md) defines the agreed scope. Follow the [GitHub workflow](developer/TRACEABILITY.md#github-workflow) for delivery evidence tied to a specific build.

## Strategic direction

A team should be able to give work to an external Agent in a channel, see who is responsible, resolve requests for human input and find the result later. When several Bots work at once, members should still know which conversation each reply continues and which actions they have authorized. This applies to small and midsize teams on hosted and self-hosted deployments.

## First shared outcome

**Reply to the intended Agent Session.** Imagine that the same Bot has Sessions A and B in one channel, with B as the default. In Auto, replying to a message clearly from A should continue A. If you explicitly select B, the reply should go to B while retaining its link to A’s message. If the selected Session becomes unavailable, preserve the draft and ask for a new choice. Switching targets leaves the channel timeline and reading position intact.

[Decision D-043](arch/decisions/README.md#d-043) sets the rule. Use the [shared reply cases](testing/README.md#session-reply) on Web, iOS and Android to verify which Session actually receives the work. The [capability matrix](product/CAPABILITIES.md) notes the current Android send limitation.

## Client strategy and boundaries

### Mobile collaboration

Resume native Android feature development in Kotlin and Jetpack Compose alongside SwiftUI on iOS. Start from the iOS flows, verify corresponding components in each platform’s Gallery and align task outcomes through the [mobile interaction contract](../design-system/mobile/INTERACTIONS.md). The [mobile strategy](arch/MOBILE_CLIENT_STRATEGY.md) explains the cost of supporting two implementations.

A phone should cover basic team setup, Bot creation, remote Host pairing, chat, decisions and lightweight editing. Activity brings personal tasks together across channels. Fleet manages Bots and Hosts. A channel gives direct access to its Stacks.

### Add to Context

Let people choose resources by touch without dragging. An Artifact and a Stack both provide references. **Add to Context** supplements the Agent prompt with text and selected references. Access checks still apply. The Agent manages memory. Detailed Stack graph editing and shared ordering remain open for review. See [resource terms](product/GLOSSARY.md#resources) and the [reference format](design/RESOURCE_CONTEXT.md).

### Web and desktop

React Web covers browsers, including narrow screens and PWA. Web and desktop support advanced administration and complex Workbench editing. The Tauri desktop client reuses Web on macOS and Windows, with local Connector controls and OS integration where supported. Messages and permission decisions go through the Gateway even when the Agent runs on the same machine.

## Cross-client priorities

These priorities guide future implementation. [D-057](arch/decisions/README.md#d-057) limits the first round to documentation. Code, CI and database changes need separate implementation work.

| Priority | Outcome and entry criterion |
|---|---|
| P0 | Resolve conflicting guidance. Establish Android checks and [shared acceptance](testing/README.md), starting with Session replies. Verify permissions, precise read state with older clients, retries and release recovery before relying on those guarantees. |
| P1 | Build out Galleries and mobile flows. Derive stable shared types where useful. Cover version differences, localization, accessibility and performance. |
| P2 | Expand generation, multi-device testing or separate worker deployments when repeated maintenance cost, load or isolation needs justify them. |
| P3 | Defer service decomposition, a shared client runtime, protocol replacement and general offline writes. |

Two compatibility decisions matter before release. Older clients must preserve an account’s precise reading position in a channel once enabled. An existing task-claim authorization must never silently acquire permission to edit a Stack. See [D-055](arch/decisions/README.md#d-055), [D-056](arch/decisions/README.md#d-056) and the [compatibility cases](testing/README.md#compatibility).

## Related documentation

- [Help and operations](help/README.md) · [User manual](help/使用说明书.md)
- [Design responsibilities](arch/README.md#layers) · [System architecture](arch/ARCHITECTURE_OVERVIEW.md) · [Bot execution](arch/BOT_EXECUTION.md)
- [Engineering execution roadmap](arch/ROADMAP.md) covers earlier milestones and refactor items. Its implementation snapshots are dated.

## Earlier plans and proposals

<details>
<summary>Prior work on clients, integrations and multi-agent governance</summary>

The [July mobile strategy](arch/MOBILE_CLIENT_STRATEGY.md) and this roadmap at commit `e091c6d2` preserve the detailed 2026 plans. Check each issue and release for actual progress.

- **iOS hardening** [#318](https://github.com/haowei2000/Cheers/issues/318) covered spacing and dense lists, localization, diagnostics for login, push, reconnect and approval links, privacy disclosures, consent and trusted devices.
- **macOS security and policy** [#319](https://github.com/haowei2000/Cheers/issues/319) covered policy links, account deletion, updater signing and least-privilege Connector defaults.
- **Workbench and extensions** [#320](https://github.com/haowei2000/Cheers/issues/320) covered installation, file access, save and reload, access denials, large boards, recovery and examples for third-party authors.
- **Desktop integration** considered sidecar start and recovery, tray and hotkey controls, logs, local editors and direct access to local files or streams. The proposed local path was limited to data. Authorization and message persistence stay with the Gateway.
- **Governance** included [Bot handoffs](design/BOT_DISPATCH.md), compact channel rosters, approval filters, review previews, cost limits, audit retention and export. Earlier research also explored Slack, Discord and DingTalk bridges. See [competitive analysis](COMPARISON.md).
- **Other proposals** covered workspace isolation, remote Bot working directories and cleanup, queue ownership, backup and recovery exercises, search, threads and human review of multi-step tasks.

</details>

<a name="early-milestones"></a>

<details>
<summary>Early chat, multi-Agent and portal milestones</summary>

The [original Chinese milestone notes](ROADMAP.zh-CN.md#early-milestones) preserve the earlier chat, file upload, routing, public data and discovery plans. Their completion markers refer to that period. The built-in Coordinator and platform-managed memory belonged to the earlier design. Today Cheers connects external Agents, which manage their own memory.

</details>
