---
status: active
date: 2026-12-27
---

# From a discussion to verified behavior

[中文速览](#zh) · [Decision register](../arch/decisions/README.md) · [Acceptance plan](../testing/README.md) · [Contributing](../community/CONTRIBUTING.md)

<a name="github-workflow"></a>

## How to track work on GitHub

The repository holds the approved meaning and its verification criteria. GitHub tracks questions, work, review and delivery evidence. The [earlier catalog proposal](#proposal) is archived.

| Question | Where to work | What to keep |
|---|---|---|
| What problem should we solve? | [Ideas](https://github.com/haowei2000/Cheers/discussions/categories/ideas) for options, [Q&A](https://github.com/haowei2000/Cheers/discussions/categories/q-a) for supported behavior | Context, alternatives, costs, unresolved points and the maintainer's conclusion. Poll results are advisory. |
| What did we decide? | [Decision register](../arch/decisions/README.md) and the [owning contract](../arch/README.md#contracts) | Stable `D-xxx` link, rationale, human approval and a reference back to the public conversation when available. Preserve old IDs on replacement. |
| What can we deliver? | [Issues](https://github.com/haowei2000/Cheers/issues) and [milestones](https://github.com/haowei2000/Cheers/milestones) | One user outcome per issue. Reuse an existing issue before creating one. Split separately deliverable work into sub-issues and mark actual dependencies. |
| What changed and what was checked? | [Pull requests](https://github.com/haowei2000/Cheers/pulls) and [Actions](https://github.com/haowei2000/Cheers/actions) | Decision and case IDs, affected producers and consumers, compatible versions, concrete results and skips. Use a commit permalink for the reviewed contract. |
| What shipped? | [Releases](https://github.com/haowei2000/Cheers/releases) and release issues | Version, commit, verified artifact digest, migration and recovery notes, outstanding limitations. |

Use [General](https://github.com/haowei2000/Cheers/discussions/categories/general) for open topics and [Announcements](https://github.com/haowei2000/Cheers/discussions/categories/announcements) for maintainer updates. Keep customer data, private conversations, credentials and suspected vulnerabilities out of public threads. Follow the [security policy](../governance/SECURITY.md) for private reporting.

### Discussion outline

Use this short outline for a new [Ideas discussion](https://github.com/haowei2000/Cheers/discussions/new?category=ideas). Link an existing decision when revisiting it. If the behavior is already approved, start with the delivery issue.

```markdown
## User scenario and observed behavior
## Existing decision or contract
## Options, cost and compatibility
## Proposed outcome and acceptance case
## Maintainer conclusion and links
```

Record only the public summary. Link the decision and follow-up issue in the closing comment. Keep the approved rationale in Git so it travels with the release.

### Example using D-043

Start from [D-043](../arch/decisions/README.md#d-043), the [mobile rule](../../design-system/mobile/INTERACTIONS.md#mobile-rules) and [acceptance cases](../testing/README.md#session-reply). This sample issue describes the expected outcome. Record actual results in the implementation PR.

```markdown
[D-043] Preserve the intended Agent Session on reply

A user replying to A in Auto expects A to receive the prompt even when B is primary.

- Cover Gateway, Web, iOS and Android.
- Run D-043.1 through D-043.5. Verify the dispatched Turn and the draft after target loss.
- Attach the tested revision, build and result for each affected client.
```

Search [existing D-043 issues and PRs](https://github.com/haowei2000/Cheers/issues?q=%22D-043%22) first. Use the existing [feature form](https://github.com/haowei2000/Cheers/issues/new?template=feature_request.yml) or [create an issue from a discussion](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/creating-an-issue#creating-an-issue-from-discussion). Review the copied text and link the accepted record. Separate the Gateway check, affected clients and cross-client verification only when each can be assigned independently. Mark verification [blocked by](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/creating-issue-dependencies) the builds it requires.

### Branches and evidence

- For a working PR into `develop`, write `Refs #<issue>` as an ordinary reference. Include the relevant `D-xxx` link and results. The [Development sidebar](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/linking-a-pull-request-to-an-issue) can create a formal link. Closing keywords in a non-default branch PR description are ignored.
- For a `develop` → `main` PR, use `Closes #<issue>` only for outcomes complete at that merge. If the criterion is deployment or device verification, leave the issue open until that evidence exists. Use ordinary references in intermediate commit messages too.
- Copy a [permanent link](https://docs.github.com/en/repositories/working-with-files/using-files/getting-permanent-links-to-files) to the reviewed Markdown at a commit. Append an anchor such as `#d-043`. Use branch-relative links inside the repository to follow current guidance.

### Maintainer planning

Maintainers use **Cheers Roadmap**, a private project linked under [Projects](https://github.com/haowei2000/Cheers/projects). Contributors can use public Discussions, issues and PRs without project access. Keep the decision ID, acceptance criteria and shareable evidence in public work items so readers can follow them independently.

Search for an existing issue before publishing a draft. Reuse the issue, assignees and thematic milestone when available. Review the draft for private material and confirm the scope for publication before creating a public issue. A draft priority carries no release commitment.

Separate work from reference material. Use `Record` to distinguish a delivery task, decision, capability or mobile case. Link back to the original definition. Reuse an existing entry when the scope matches.

- A decision can be a standing constraint, linked to delivery, or deferred. A change to the meaning needs review in Git. Keep deferred proposals out of current acceptance.
- A capability or scenario records evidence per platform. Code inspection establishes a baseline. To mark a platform verified, include its build, environment, case and observed outcome.
- A work item has a primary `Decision`, one or more areas, priority, `Status` and `Evidence`. Record missing dependencies when blocked. Keep view filters and daily progress in the project.

For [channel replies](../product/CAPABILITIES.md#chat), [M09](../../design-system/mobile/INTERACTIONS.md#m09) describes the inspected iOS behavior. The expected target comes from [D-043](../arch/decisions/README.md#d-043). Attach the decision, applicable [D-043.1–5 cases](../testing/README.md#session-reply) and [build evidence](../testing/README.md#evidence) to the result. A successful send alone cannot establish [recovery after dispatch](../testing/README.md#d-043-5).

Keep an issue open while acceptance evidence is missing. A closed sub-issue proves only its own scope. For a growing team, consider [CODEOWNERS](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners) for sensitive paths and [rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets) for review and checks. Confirm reviewer availability and test required checks on affected and unaffected paths before enforcing them.

<a name="zh"></a>

## 中文速览

上面的讨论提纲和 D-043 示例可直接复用。已有结论沿用决策清单，新议题先写用户场景、现状、受影响契约、备选方案、成本、兼容性与验收标准，再由维护者补充结论和链接。

1. [Ideas](https://github.com/haowei2000/Cheers/discussions/categories/ideas) 讨论问题、方案与成本，[Q&A](https://github.com/haowei2000/Cheers/discussions/categories/q-a) 回答使用问题。投票供参考。公开讨论只放可分享的摘要，敏感报告走[私下渠道](../governance/SECURITY.zh-CN.md)。
2. 人工确认后，将原因、选项、影响、验收和公开讨论链接写入[决策清单](../arch/decisions/README.md)或重要 ADR。讨论结论回链到决策。已有结论沿用编号，有变化时保留新旧链接。
3. 按可交付结果建 Issue，先搜索去重。以 [D-043](../arch/decisions/README.md#d-043) 为例，父项追踪回复目标，独立子项负责服务端、各客户端和[联合验收](../testing/README.zh-CN.md#session-reply)。用依赖关系指出验收所缺的构建。一个决定可对应多个任务，已满足的决定无需补建工单。
4. 工作 PR 进入 `develop`，正文用 `Refs #<编号>` 普通引用，附决策永久链接、用例、版本、结果与跳过项。需要正式关联时用 Development 侧栏。默认分支为 `main`，只有在合入时即满足验收的事项才在 `develop` → `main` 的 PR 中写 `Closes #<编号>`。等待发布或真机验证的事项在证据齐备后再关闭。
5. 维护者通过仓库 [Projects](https://github.com/haowei2000/Cheers/projects) 中的私有看板 **Cheers Roadmap** 规划工作。公开贡献只需使用 Discussions、Issue 和 PR。公开条目应独立说明决策编号、验收条件和可分享的证据。优先复用现有 Issue、负责人和主题里程碑，发布新条目前先去除私有内容并确认公开范围。草稿优先级不承诺发布日期。
6. 用 `Record` 区分交付工作、决策、终端能力和移动场景。持续约束按变更复核，已关联的决策查看对应工作，暂缓的提案不进入当前验收。工作项用 `Decision` 记录主要决策，用 `Area` 选择范围。`Status` 跟踪工作进度，`Evidence` 跟踪验收，阻塞时注明缺少的构建或评审。
7. 能力和场景按端记录证据。静态核查只建立基线，标为通过前需有构建、环境、用例和实际结果。以[频道回复](../product/CAPABILITIES.zh-CN.md#chat)为例，[M09](../../design-system/mobile/INTERACTIONS.zh-CN.md#m09) 记录 iOS 现状，[D-043](../arch/decisions/README.md#d-043) 定义预期目标。结果附决策、适用的 [D-043.1～5 用例](../testing/README.zh-CN.md#session-reply)和[构建证据](../testing/README.zh-CN.md#evidence)。单次发送成功还需另测[派发后的恢复](../testing/README.zh-CN.md#d-043-5)。发布记录保留版本、提交、产物摘要与恢复说明。

<a name="proposal"></a>

## Earlier proposal · 历史提案

The [2026-11-03 feature catalog proposal](../archive/notes/2026-11-03-feature-catalog.md) preserves the original trade-offs and rollout options. 早期提案保留在存档中，便于追溯取舍。
