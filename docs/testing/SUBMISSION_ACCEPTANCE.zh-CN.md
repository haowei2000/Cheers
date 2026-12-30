# 消息提交验收

[English](SUBMISSION_ACCEPTANCE.md) · [跨端标准](README.zh-CN.md) · [契约](../../server/proto/cheers/chat/v2/README.zh-CN.md)

本文是 [#949](https://github.com/haowei2000/Cheers/issues/949)、[#950](https://github.com/haowei2000/Cheers/issues/950)、[#951](https://github.com/haowei2000/Cheers/issues/951) 的执行索引。测试代码存在不代表测试通过。勾选验收项前，须记录提交和成功的 CI 任务。完整 D-043.5 选路、真机和真实 Provider 需要独立证据。

## 自动化边界

| 边界 | 执行入口 | 能证明什么 |
|---|---|---|
| 四端通信结构 | [契约工具](../../packages/cheers-contracts/README.zh-CN.md)、[契约 CI](../../.github/workflows/contracts.yml) | 固定版本生成、提交的生成源码、兼容样本及 Rust/TypeScript/Swift/Kotlin ProtoJSON 解码；不证明 UI 或 Agent 行为。 |
| Gateway 事务与重试 | [提交测试](../../server/tests/unit/message_submissions.rs)、[HTTP 测试](../../server/tests/message_submissions_http.rs) | PostgreSQL 上的校验、回执生命周期、不可变标识、并发与权限。 |
| 真实 Connector 崩溃重放 | [夹具](../../server/tests/support/connector_recovery.rs)、[入口](../../server/tests/task_acceptance_ws.rs) | 实际 Rust Connector 与 Gateway 交换任务和终态确认，本地确定性 ACP 进程统计 Prompt。并发 v2 重试只有一条消息、回执、Turn、执行和接收方逻辑通知；变更 Session/权限产生冲突；撤权后拒绝访问。不调用真实模型。 |
| 浏览器恢复 | [说明](../../frontend/e2e/README.md)、[真实 Gateway 夹具](../../server/tests/browser_e2e.rs) | IndexedDB、跨标签页所有权、入口/UI 恢复，以及已认证本地协议 Agent 对应的单个真实 Gateway Turn。区分 HTTP 拦截与真实 Gateway 测试。 |
| 原生持久化/适配器 | [iOS 命令](../../apps/ios/SubmissionCore/README.md)、[Android 协调器](../../apps/android/app/src/main/java/com/cheers/android/data/submissions/README.md) | 通过实际适配器持久化原意图、原字节和回执核对。便携 Swift/JVM 测试不证明原生 UI。 |
| 原生 UI 与受控 HTTP | [Compose](../../apps/android/app/src/androidTest/java/com/cheers/android/SubmissionRecoveryUiTest.kt)、[XCTest](../../apps/ios/UITests/AuthenticationAccessibilityUITests.swift) | 实际聊天页保留新草稿、恢复持久意图，并在授权后按原字节重试。iOS 终止并重启应用；Android 重建 ViewModel、容器和磁盘 Outbox。 |
| 原生 UI → 真实 Gateway | [主机夹具](../../server/tests/native_submissions_e2e.rs)、[启动器](../../tools/run-native-submission-client.py) | 临时普通用户通过实际原生页发送。回环代理把 POST 转发给真实 Gateway，提交后丢弃响应，待测试放行才允许查回执。客户端读取实际回执与消息；本地已认证 Agent 回复；数据库核对一个回执、Turn 和执行，代理核对一次 POST。 |

原生主机夹具创建并删除独立数据库，启动源码构建的 Gateway，只管理自己拥有的子进程组。临时凭据只属于本夹具，不读取现有登录，不调用真实 Provider。代理不伪造成功回执；独立单元测试校验转发及回执查询门控。

## 重现方法

`DATABASE_URL` 必须连接隔离的 PostgreSQL，不得指向已部署数据库。本机复用共享基础设施并使用独立数据库；CI 服务仅存在于临时 Runner。

```sh
cargo build --locked --manifest-path packages/cheers-acp-connector-rs/Cargo.toml --bin cce-acp-connector
CHEERS_CONNECTOR_SMOKE_BINARY="$PWD/packages/cheers-acp-connector-rs/target/debug/cce-acp-connector" \
  cargo test --locked --manifest-path server/Cargo.toml --features integration \
  --test task_acceptance_ws v2_submission_replay_preserves_one_connector_execution -- --ignored --nocapture
cargo test --locked --manifest-path server/Cargo.toml --features integration \
  --test native_submissions_e2e fault_proxy_forwards_once_and_never_fabricates_receipt_proof
```

[Android CI](../../.github/workflows/contracts.yml) 启动 API 35 模拟器后执行 `CHEERS_NATIVE_CLIENT=android cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e -- --ignored --nocapture`。需要 Gradle、JDK 17 和 Android SDK。主机夹具提供临时 instrumentation 参数，不能脱离夹具单跑真实 Gateway UI 用例。

[iOS CI](../../.github/workflows/ci.yml) 先构建应用/测试 Bundle，再运行常规 iPhone/iPad 套件，仅排除 `SubmissionGatewayUITests`。随后通过主机夹具单独运行此类，使用 `CHEERS_NATIVE_CLIENT=ios`、`CHEERS_IPHONE_ID` 及 `RUNNER_TEMP/cheers-ios-debug` 下的既有产物。启动器将临时身份写入私有测试计划副本。截图和报告保留为 CI Artifact。本机没有 Xcode 时无法执行这些测试。

## 2026-12-30 验证

#948 已合并到 develop，提交为 [`ec363092`](https://github.com/haowei2000/Cheers/commit/ec363092d4ad136255746a74b7d66d5c1d7d4671)。合并前候选 `a3bfefa8` 的 [CI](https://github.com/haowei2000/Cheers/actions/runs/52678670588) 与 [Contracts](https://github.com/haowei2000/Cheers/actions/runs/52678670614) 均通过；iOS 摘要确认 71 例单元、六例手机、六例平板和一例真实 Gateway，零失败/跳过。#950 有限契约交付任务已关闭，D-035 仍为长期规则。

| 条件 | 已验证边界 | 剩余证据 |
|---|---|---|
| #949 / D-043.5 | 两例新增真实 Connector 测试在本地及[托管 Gateway 集成](https://github.com/haowei2000/Cheers/actions/runs/52688780553/job/163060445028)通过：受理前断线，或受理后、终态确认前断线；提升 Primary A 后恢复最初 Auto 受理到 B 的发送。冻结的回执/任务/Turn 保持 B，仅有一次本地 ACP prompt/execution。 | 各端选择/时间线/阅读锚点 UI 结果，以及真实 Provider 验收。 |
| #951 / 迟到回执 | 手机/平板 XCTest 和 Android Compose 在持有原始回执时保留后续文本。 | 真机；该文本证据不涵盖后续选择的非文本输入。 |
| #951 / 持久恢复 | iOS 终止并重启 App；Android 重建 ViewModel/container/outbox。各自夹具恢复原意图且不新增 POST。 | Android ViewModel 重建不等同进程死亡；真机生命周期验证仍待补齐。 |
| #951 / 授权 | 各原生受控套件验证取消后不授权/重发，以及成功授权后重试完全相同的原请求。 | 政策/拒绝数据变化后的 UI 重新审查，以及完整身份切换/迟到响应 UI 验证。便携隔离测试不替代这些结果。 |
| #951 / 真实 Gateway | iOS 候选的真实 Gateway 用例通过。合并版本 `ec363092` 的 [Android Contracts](https://github.com/haowei2000/Cheers/actions/runs/52685104363) 在 API 35 模拟器通过四例 Compose 测试（含真实 Gateway 恢复），零失败/错误/跳过，保留[四张截图及 XML](https://github.com/haowei2000/Cheers/actions/runs/52685104363/artifacts/18213219140)。 | 使用已认证本地脚本 Agent，不代表真实外部 Provider。 |
| #951 / iPhone 真机 | iPhone 17 / iOS 27.2.1，Xcode 27.3（27C47）、SDK 27.3。新建的获授权 Development 身份已签名独立 `app.cheers.ios.acceptance.*` App/测试 Bundle，两者签名校验通过。 | 首轮授权重试在 USB 断开前失败，随后迟到回执用例因断开中断。修复 DEBUG 夹具的取消状态缺陷后，真机重跑通过一个回归测试及三个恢复 UI 用例：4 通过、零失败/跳过，保留三张截图。真机真实 Gateway 和真实 Provider 验收仍待完成。 |
| #952 / 反馈 | [同镜像数据与 checkpoint/状态延迟](../developer/CI.zh-CN.md#2026-12-30-合并后验证) 区分下载缓存恢复、重新编译及较晚发布的检查状态；[后续精确产物命中](evidence/ci-952/product-hit-b8f17a34.json) 将生产者耗时从 265 秒降至 32 秒。 | 冷启动重复样本、已通过 checkpoint 的托管重用及未达标的反馈目标仍开放。 |

[本地 Connector 执行证据](evidence/submission-verification-20261230.json) 记录源码哈希、环境及两例通过结果（18.30 秒，零失败/跳过）。仅在现有共享 PostgreSQL 上创建唯一的 `cheers_verify_submission_acceptance_*` 数据库，结束后剩余自有临时库为零，没有修改其他服务或数据。定向编译及 `-D warnings` Clippy 通过。本地 ACP 夹具未调用外部模型或读取现有 Provider 凭据。#949、#951、#952 仍为剩余条件保持开放。

`b8f17a34` 恢复兼容产物后，单元（71）、手机（6）及真实 Gateway（1）套件通过，平板通过五例、失败一例。录屏显示模拟 Cmd+A 后光标仍在 `Original` 前，Delete 未清空，后续值变为 `Later instructionOriginal`，原有空字段和精确后续草稿断言正确失败。后续改为通过 UIKit 可见选择菜单后删除，保留原断言及 300 秒上限。Xcode 27.3 真机编译通过，交互调整仍需运行验证。这与之前的动画超时是不同失败，也不是缓存校验失败。


### 真机夹具取消状态跟进 · 2026-12-30

[证据记录](evidence/ios-physical-20261230.json) 保留首轮失败与中断结果。夹具在进程级集合中保存已取消 `URLProtocol` 的内存地址，新实例可复用旧地址：本机复现中 1,000 个新实例有 998 个继承了旧取消状态。修复后取消状态由各实例独立持有。新增回归检查遍历 1,000 个真实夹具实例，同时验证新请求可返回响应、取消后不可再次响应。同一测试方法在 Foundation 独立检查中，修复前有 1,996 次断言失败、修复后为零；该检查与 XCTest 运行验收分开记录。Xcode 已成功编译并签名 App/测试。三个既有 UI 用例断言及时间上限不变。真机 XCTest 重跑的四个选定用例全部通过（一个取消状态回归测试、三个恢复 UI 用例），零失败/跳过，保留三张截图。UI 用例执行共 42.703 秒，不含启动前锁屏等待和诊断开销。托管 iPhone/iPad 检查、真机真实 Gateway 网络适配和真实 Provider 验收仍待完成。

同一夹具还把诊断控件放在 `NavigationStack` 上方，导致聊天标题和搜索/更多按钮组整体下移。现将导航容器改为占据完整页面，诊断控件置于其内容内部。后续真机运行再次通过全部四例，新增断言确认导航栏位于测试控件上方、搜索/更多按钮可点击。三张新截图确认深色/默认字号布局。证据保留了原有的三个无效尺寸运行时警告，其来源及其他外观/字号组合尚未验证。

## 历史基线与剩余验收

以下是逐构建的历史记录，最新结果以关联 Issue 和 CI 为准。

- `f91caea1` 的[结构/生成/兼容与 Swift CI](https://github.com/haowei2000/Cheers/actions/runs/52253142712) 在重跑后通过。
- `d6c6e3cd` 的[浏览器 E2E 和两个桌面检查](https://github.com/haowei2000/Cheers/actions/runs/52263576871)通过。同次执行的三个真实 Connector 恢复用例通过；Gateway 总任务因独立图片上传用例在没有存储配置的步骤运行而失败，现已将该用例移到存储步骤。
- `d6c6e3cd` 的 [Android 模拟器 CI](https://github.com/haowei2000/Cheers/actions/runs/52263576778)通过迟到回执保留新草稿用例。两个空输入断言同时匹配了占位文本，报告显示 `EditableText = ''`。现改为明确断言可编辑内容，仍需成功的模拟器重跑证据。
- `d6c6e3cd` 的 iOS 便携 API 检查在 Intel Runner 丢失响应恢复阶段解码失败，同一检查在本机 ARM 通过。模拟器尚未运行；新增诊断须明确原因后才能完成验收。
- `d340a65f` 的原生真实 Gateway 主机夹具、代理单元测试和 Android instrumentation APK 在本机编译通过；代理单元测试、严格 Clippy、Swift 语法/工程检查和 CI 依赖图检查通过。新增模拟器集成等待 CI。

维护者明确暂缓 iPhone/Android 真机和真实 Provider 验收。#949/#951 保持打开，直到各自未验证条件有证据。脚本 ACP、脚本协议 Agent、模拟器和编译均不能代替真实 Provider 或真机证据。#950 还要求经过评审的 PR 合并，单个 Schema 任务通过不足以关闭。

[#952 的 CI 拆分](../developer/CI.zh-CN.md)定义独立的单元、iPhone、iPad 和真实 Gateway 任务，复用编译产物，以 `iOS Build` 严格汇总。托管运行验证及重跑节省实测仍待完成；迟到回执挂起继续在 #952 跟踪，以下历史结果不变。

`99c4a055` 的[拆分 CI](https://github.com/haowei2000/Cheers/actions/runs/52480638622)使用传输的测试产物通过单元、手机 UI 和平板全部六例。原生 Gateway 验收失败：Agent 的 120 秒帧期限在冷 XCTest 准备期间耗尽，主机 480 秒期限随后在 App 启动时杀死 runner。保留了原始未完成 xcresult，截图导出因缺少 Info.plist 失败。夹具就绪握手现将有界 XCTest 启动与不变的 Agent/用例执行期限分开，Android 顺序不变。此修复及显式执行数量汇总仍需新托管证据，不声称原生 Gateway 已通过或已提速。[CI 测量与评审要点](../developer/CI.zh-CN.md)。

`4b3be32b` 的 [iOS CI](https://github.com/haowei2000/Cheers/actions/runs/52439962960/job/162220438076) 通过全部 71 个单元测试和六个 iPhone UI 用例。iPad 授权与重启恢复通过，但迟到回执用例在释放响应时超出单用例 120 秒限制；无障碍自动化还报告应用终止异常。真实 Gateway 步骤被跳过。CI 现先启动并等待模拟器就绪，在各套件之间关闭前一个设备，并将单用例上限设为 300 秒、任务上限设为 90 分钟。业务行为断言不变；iPad 和原生 Gateway 验收仍需成功重跑。

`ded59805` 的 [iPhone 重跑](https://github.com/haowei2000/Cheers/actions/runs/52452951104/job/162263377291) 通过编译、全部 71 个单元测试、授权和重启恢复，但在输入后续草稿后卡住。应用日志报告主线程无响应；XCTest 导出的 spindump 只有 `No samples`。延长超时未解决该问题。CI 现额外保留模拟器应用的直接进程采样，以定位阻塞代码；失败行为仍未完成验证。

`d340a65f` 的 [Android 模拟器 CI](https://github.com/haowei2000/Cheers/actions/runs/52266297423/job/161632059921) 已通过全部四个 UI 用例，以及真实 Gateway 的一次 POST/回执/完成 Turn/执行核对。初次截图保存在应用私有外部目录，Gradle 卸载测试应用后无法再提取；现改用 [Gradle 附加测试输出目录](https://developer.android.com/topic/performance/benchmarking/benchmarking-in-ci#collect-the-results)，截图归档仍需下一轮确认。iOS Intel 的有效回执解码失败已复现，仍未进入模拟器。

`a1b03e47` 和 `7db62ee5` 连续通过 Android 四个模拟器 UI 用例；前者的[报告和四张截图](https://github.com/haowei2000/Cheers/actions/runs/52431034387/artifacts/18107561069)已归档。`7db62ee5` 的 iOS 模拟器构建、71 个单元测试、三个既有无障碍 UI 用例及提交重启恢复用例通过；授权重试和迟到回执用例发现测试夹具/输入替换问题，修正仍待完整重跑。iPad、原生 iOS → 真实 Gateway、真机和真实 Provider 不计为已通过。独立 Swift 检查需完整链接归档，以保留 Timestamp 的运行时 JSON 协议一致性；这不改变生产解码逻辑。

`c8115bfc` 的 iPhone、iPad 测试步骤通过，但原生 Gateway 验收被 Homebrew 源码编译 PostgreSQL 依赖拖延。用户提供的实时日志显示，仅 `libunistring` 就编译了 12 分钟，随后继续编译 ICU。[原生数据库准备脚本](../../tools/native-test-postgres.py)现从 Maven Central 下载固定的 Zonky PostgreSQL 16.16.0 macOS 二进制包，校验 SHA-256，仅在 GitHub macOS CI 启动临时 loopback 数据库。准备步骤上限五分钟，不回退包管理器或源码编译。本机已验证包解压和可执行文件版本，没有另起工作站数据库。托管启动及原生 Gateway 验收仍待验证。
