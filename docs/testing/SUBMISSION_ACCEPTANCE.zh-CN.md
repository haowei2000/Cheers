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
| #949 / D-043.5 | 真实 Connector 两个边界均通过默认本地 Agent 及明确授权的 GLM Coding Plan 验收。[GLM 证据](evidence/provider-glm-20261230.json)：两次调用，每例一个 ACP prompt/Turn/execution，Primary 改为 A 后仍保留 B。 | 各端分段验收见下文，尚未在同一个 UI 连接内跨越真实断线。 |
| #951 / 迟到回执 | iPhone 真机及 iPad 模拟器 UI 保留后续文本和后续选择的 Context，仅核销原 Context。[扩展证据](evidence/native-expanded-20261230.json)。 | 文件上传保留及 Android 文件或 Context 选择仍未验证。 |
| #951 / 持久恢复 | iPhone 真机终止/重启 App，恢复原请求且不新增 POST。Android 基线重建 ViewModel/container/outbox。 | Android 强停验证见下方真机复测。 |
| #951 / 授权 | iPhone 真机及 iPad UI 覆盖取消、原字节重试、授权后策略变化、授权请求本身返回 409 的策略变化。两个原生模型/API 测试覆盖回执/拒绝等待期间切换账号或服务器。 | Android 策略变化 UI 通过，完整 Settings/登录身份切换 UI 仍待验证。 |
| #951 / 真实 Gateway | iOS 候选的真实 Gateway 用例通过。合并版本 `ec363092` 的 [Android Contracts](https://github.com/haowei2000/Cheers/actions/runs/52685104363) 在 API 35 模拟器通过四例 Compose 测试（含真实 Gateway 恢复），零失败/错误/跳过，保留[四张截图及 XML](https://github.com/haowei2000/Cheers/actions/runs/52685104363/artifacts/18213219140)。 | 使用已认证本地脚本 Agent，不代表真实外部 Provider。 |
| #951 / iPhone 真机 | iPhone 17 / iOS 27.2.1 独立验收 App：最终 74 单元 + 六个恢复 UI 用例全部通过（80/80，零失败/跳过），含生产身份与授权修复。 | 真机 Gateway 结果见下文。 |
| #952 / 反馈 | 精确产物恢复使生产者从 265 秒降至 32 秒。[托管检查点复用](evidence/ci-952/checkpoint-reuse-52678670588.json) 保留四套有效证据及编译，worker 执行从 2026 秒降至 35 秒，重试排队 305 秒单独记录。 | 多次代表性冷/热样本和全新执行反馈目标仍未满足/验证。旧源码重试不能替代当前提交验收。 |

### D-043.5 客户端验收（2026-12-30）

[分端记录](evidence/session-targets-20261230.json)包含合成请求 ID、原始字节摘要和运行结果。Chromium、WebKit、iPhone 和 iPad 模拟器分别通过两例，魅族 20 通过三例。用 60 条消息核对切换目标时的顺序、阅读位置、草稿、指定 Session 和返回 Auto 后的请求。Android 还覆盖刷新失败与目标失效。Firefox 本机未能启动，桌面壳未验证。

从 Playwright 输出、iPhone XCTest 附件和 Android 调试测试包的 files/d043-auto.json 提取新生成的合成请求。设置 CHEERS_D043_AUTO_REQUEST 为单份文件绝对路径，在已有 Connector 测试环境执行下方命令。每份原始请求在两个隔离库运行，第二个登录客户端通过 HTTP 将 Primary 从 B 改为 A。两种断线均保留 B，只执行一次。四份请求通过 8/8。此处 UI 和真实派发分段验证，未让界面全程连接崩溃中的 Connector。未调用付费模型。

```bash
cargo test --locked --manifest-path server/Cargo.toml --features integration --test task_acceptance_ws keeps_auto_target_after_primary_promotion -- --ignored --nocapture --test-threads=1
```

[本地 Connector 执行证据](evidence/submission-verification-20261230.json) 记录源码哈希、环境及两例通过结果（18.30 秒，零失败/跳过）。仅在现有共享 PostgreSQL 上创建唯一的 `cheers_verify_submission_acceptance_*` 数据库，结束后剩余自有临时库为零，没有修改其他服务或数据。定向编译及 `-D warnings` Clippy 通过。本地 ACP 夹具未调用外部模型或读取现有 Provider 凭据。#949、#951、#952 仍为剩余条件保持开放。

`b8f17a34` 恢复兼容产物后，单元（71）、手机（6）及真实 Gateway（1）套件通过，平板通过五例、失败一例。录屏显示模拟 Cmd+A 后光标仍在 `Original` 前，Delete 未清空，后续值变为 `Later instructionOriginal`，原有空字段和精确后续草稿断言正确失败。后续改为通过 UIKit 可见选择菜单后删除，保留原断言及 300 秒上限。Xcode 27.3 真机编译通过，交互调整仍需运行验证。这与之前的动画超时是不同失败，也不是缓存校验失败。


### 真机夹具取消状态跟进 · 2026-12-30

[证据记录](evidence/ios-physical-20261230.json) 保留首轮失败与中断结果。夹具在进程级集合中保存已取消 `URLProtocol` 的内存地址，新实例可复用旧地址：本机复现中 1,000 个新实例有 998 个继承了旧取消状态。修复后取消状态由各实例独立持有。新增回归检查遍历 1,000 个真实夹具实例，同时验证新请求可返回响应、取消后不可再次响应。同一测试方法在 Foundation 独立检查中，修复前有 1,996 次断言失败、修复后为零；该检查与 XCTest 运行验收分开记录。Xcode 已成功编译并签名 App/测试。三个既有 UI 用例断言及时间上限不变。真机 XCTest 重跑的四个选定用例全部通过（一个取消状态回归测试、三个恢复 UI 用例），零失败/跳过，保留三张截图。UI 用例执行共 42.703 秒，不含启动前锁屏等待和诊断开销。托管 iPhone/iPad 检查、真机真实 Gateway 网络适配和真实 Provider 验收仍待完成。

同一夹具还把诊断控件放在 `NavigationStack` 上方，导致聊天标题和搜索/更多按钮组整体下移。现将导航容器改为占据完整页面，诊断控件置于其内容内部。后续真机运行再次通过全部四例，新增断言确认导航栏位于测试控件上方、搜索/更多按钮可点击。三张新截图确认深色/默认字号布局。证据保留了原有的三个无效尺寸运行时警告，其来源及其他外观/字号组合尚未验证。


### Android 真机复测 · #951

魅族 20（Android 16，API 36）通过全部 15 项 Compose 测试（69.02 秒，含真实 Gateway 服务端断言 1/1）。另有 39 项 JVM 测试通过。首次合跑因 USB 授权中断，重新授权后通过。早期结果见下文。

- 发送 A 后编辑 B 或选择另一 Session，A 的迟到回执不覆盖新内容。等待期间在会话存储层切换账号或服务器，旧回执和拒绝均不影响新草稿。未操作完整设置和登录页面，也未覆盖文件或 Context 选择。
- 修复授权接口返回 409 时仍展示旧策略的问题。刷新后取消再打开仍展示新版。未确认授权时不重发，确认当前版本后按原字节重试。
- 真实 Gateway 丢失响应后，界面显示 Check send。查回回执后显示脚本 Agent 回复，服务端仅一次 POST、一条消息、一张回执和一个完成的 Turn。测试断言核对标识，未归档本次动态 ID。
- 进程重启：修复后 USB 断开，重连后通过（13.14 秒，设备和服务端各 1/1）。强停后新进程恢复相同的提交 ID、请求字节和草稿。Gateway 仅收到一次 POST，完成一个 Turn。

使用仅供测试的手机和已安装的 debug 与 androidTest 包，测试会替换登录状态。使用隔离的测试数据库，设置 CHEERS_NATIVE_CLIENT=android 和 CHEERS_ANDROID_USB_TEST=suite 或 restart，运行下方命令。restart 仅在核对检查点和进程 ID 后强停测试应用。此项不模拟系统内存不足。

```sh
cargo test --locked --manifest-path server/Cargo.toml --features integration --test native_submissions_e2e native_ui_recovers_a_real_committed_submission -- --ignored --nocapture --test-threads=1
```

## 扩展原生、Provider 与重试验证 · 2026-12-30

[原生证据](evidence/native-expanded-20261230.json)、[真实 GLM 证据](evidence/provider-glm-20261230.json)及[托管检查点复用](evidence/ci-952/checkpoint-reuse-52678670588.json)在各自明确边界内更新了此前缺私钥、未验证真实 Provider/检查点的状态。

验收先复现再修复两个生产缺陷：授权请求返回 409 后仍显示旧条款；普通发送在账号/服务器变化后仍应用旧回执或拒绝。授权冲突现通过原请求恢复获取最新拒绝，再要求重新审核。发送、恢复、授权路径在结果应用前校验发起时的服务器和账号。模型/API 回归覆盖两种响应及两种身份变化，但不替代完整 Settings/登录 UI 流程。没有兼容占位或放宽超时/断言。

最终 iPhone 真机通过 74 单元 + 六个恢复 UI 用例（80/80），iPad 模拟器通过 74 单元 + 九个 UI 用例（83/83）。最终 iPad 构建还通过真实隔离 Gateway/本地 Agent 验收，核对一个 POST、回执和完成的 Turn/execution。既有 Chromium/WebKit 受控 HTTP 套件通过 50/50。环境为 Xcode 27.3（27C47）、真机 iOS 27.2.1、模拟器 iOS 27.3（24C64）；托管 Xcode 26.3 验证独立跟踪。无效尺寸运行时警告继续保留。

明确授权的 GLM Coding Plan 验收使用真实 Rust Connector，覆盖 D-043.5 两个崩溃边界。每个合成 Bot 均标记外部处理方，测试用户提交前授权策略 1。恰好两次 Provider 调用成功，每例一次，共 187 tokens；恢复未增加调用。仅发送合成代码评审任务和测试标记，临时凭据已移除，仓库及 CI 未加入密钥。两次调用不代表一般模型质量、负载或其他 Provider 验收。

默认 CI 继续使用确定性 ACP 夹具。重现明确授权的外部验收时，仅选择两个 `keeps_auto_target_after_primary_promotion` 测试，并将 `CHEERS_CONNECTOR_RECOVERY_AGENT_SCRIPT` 指向经审查的本地 ACP 脚本、`CHEERS_CONNECTOR_RECOVERY_PROVIDER_NAME` 设为披露名称。脚本须实现既有 initialize/new/prompt 协议，在 `sys.argv[1]` 记录每次 prompt，并自行约束显式凭据、合成输入及请求预算。缺少脚本/披露名直接失败，不自动回退外部服务。

CI 最低执行数量提高为 76 单元、手机和平板各十一个 UI、两个 Gateway。旧 71/6/6/1 结果只保留为原版本历史证据。检查点实验仅复用同一 run/SHA/产物身份，不把保留结果冒充新执行。#949/#951/#952 因矩阵剩余条件继续开放。

### 真机 Gateway 验收（2026-12-30）

以下结果取代早期的真机待验证记录。两端均使用隔离 Gateway 和脚本 Agent。丢弃已提交的响应后，服务端确认只有一次 POST、一份回执、一次已完成的 Turn，执行 ID 一致且最终回复完整。

- iPhone 17（iOS 27.2.1）通过连接探测和恢复两项 XCTest，服务端 1/1。修复 IPv6 地址括号丢失后模拟器单元测试 76/76。仅 DEBUG 验收可设置 CHEERS_NATIVE_TLS_BIND，使用私网地址、临时路径和固定证书，错误指纹被拒绝。默认模拟器仍使用回环 HTTP。该真机结果早于下述登录修复。
- 魅族 20（Android 16）三项受控 UI 测试通过。测试程序现显式指定原生登录类型，防止按网页端登录时缺少刷新令牌。使用临时 adb reverse 和已安装测试包单跑真实 Gateway，UI 1/1、服务端 1/1（13.43 秒）。四项合跑曾出现 UI 错误，最后一次因 ADB 断连中止。未验证进程死亡。临时 USB 驱动未纳入 CI。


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
