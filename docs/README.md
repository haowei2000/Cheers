# Cheers documentation

English · [中文](README.zh-CN.md) · [Browse by topic](INDEX.md) · [Project home](../README.md)

## Quick entry

| I want to… | Start here | Next |
|---|---|---|
| Understand the product | [Project overview](PROJECT_OVERVIEW.md) | [Roadmap](ROADMAP.md) · [Client capabilities](product/CAPABILITIES.md) |
| Use or deploy Cheers | [Help by role](help/README.md) | [Deployment](help/deployment.md) · [Operations](ops/README.md) |
| Change a feature | [Glossary](product/GLOSSARY.md) · [Decisions](arch/decisions/README.md) | [Owners and contracts](arch/README.md#contracts) · [Developer guides](developer/README.md) |
| Design a client flow | [Navigation](arch/CLIENT_NAV_IA.md) | [Design system](../design-system/README.md) · [Mobile interactions](../design-system/mobile/INTERACTIONS.md) |
| Verify or ship a change | [Acceptance cases](testing/README.md) | [GitHub workflow](developer/TRACEABILITY.md#github-workflow) · [Releases](release/notes/README.md) |
| Contribute or report a problem | [Contributing](community/CONTRIBUTING.md) | [Private security reporting](governance/SECURITY.md) |

## Which source answers the question?

- **Released behavior.** Check the target version, its code, [user documentation](help/README.md) and release evidence.
- **Approved behavior.** Read the relevant decision and the [owning definition](arch/README.md#layers). Record any gap against the affected build.
- **Work in progress.** Track delivery in GitHub. [Proposals and archives](INDEX.md#history) explain earlier choices.

For example, trace [Session replies](arch/decisions/README.md#d-043) through the [mobile rule](../design-system/mobile/INTERACTIONS.md#mobile-rules) and [dispatch checks](testing/README.md#session-reply).
