# CI 反馈与原生验收

[English](CI.md) · 中文 · [D-045](../arch/decisions/README.md#d-045) · [验收证据](../testing/SUBMISSION_ACCEPTANCE.md)

[#952](https://github.com/haowei2000/Cheers/issues/952) 将快速反馈与原生验收分离，保留受保护检查名称及验收要求。工作流改造仍需托管 CI 的实际运行验证，不能据此关闭议题。

| 结果 | 工作与依赖 |
|---|---|
| Detect Changes | 测试、审计 CI 控制，并按 `.github/ci-paths.json` 选择检查。 |
| iOS Portable Recovery Checks | 独立检查项目文件、Swift 提交恢复和 API。 |
| iOS Simulator Compile | 一次编译 App、单元测试和 UI 测试，上传 `Build/Products` tar 包。 |
| iOS Unit Tests | 下载编译产物，在 iPhone 上运行 `CheersTests`。 |
| iOS iPhone UI Acceptance | 下载产物，运行手机端全部非 Gateway UI 用例。 |
| iOS iPad UI Acceptance | 下载产物，在 iPad 上运行同一 UI 用例集。 |
| iOS Real Gateway Acceptance | 下载产物，编译 Rust 夹具，用独立 PostgreSQL、真实 Gateway 和本地脚本 Agent 验证恢复。 |
| iOS Release Compatibility | 独立构建设备 Release 并检查元数据和隐私；仍仅在 develop/main 推送和目标为 main 的 PR 执行。 |
| iOS Build | 保留原受保护名称。所有已选择检查必须成功；失败、取消或意外跳过均不能通过。未受影响时明确报告，不声称验收通过。 |

四个测试消费者只依赖模拟器编译，矩阵关闭 fail-fast。手机挂起不再取消平板、单元测试或真实 Gateway 验收；独立 Swift 检查和 Release 失败也不阻止它们执行。其他 Gateway、浏览器、前端、桌面、Connector 检查名称不变，无需修改分支保护。

## 路径和共享契约

iOS 沿用 `ios` 路径集合，覆盖原生源码、动作和诊断工具、项目检查器、设计系统、共享 Protobuf 契约，以及真实 Gateway 的源码、迁移、测试、Cargo 配置、本地传递依赖和嵌入夹具。仅 Gateway 变更现在也触发 iOS 验收；相比旧的覆盖缺口，此保守规则会增加 macOS 工作量，后续缩窄需证明覆盖完整。

`scripts/ci_tool.py audit` 从 Gateway manifest 发现依赖与嵌入文件，检查 iOS 选择以及 Protobuf Contracts 的 PR、push 两个触发流是否覆盖 Android 的真实 Gateway 依赖。Android 仍在契约工作流执行。共享契约与夹具仍覆盖 Gateway、Web、iOS、Rust/TypeScript/Swift/Kotlin 契约测试及 Android；保留生成可复现性、两个兼容基线和前一修订对比。

Schema/Swift 任务改用与 iOS 相同的 `macos-15-intel`。首轮拆分验证中，旧 ARM 任务在全部 Linux 契约及 Android 套件通过后仍排队；这是一次观测，不是已建立的中位数。检查名称和兼容命令不变。

Swift ProtoJSON 与 SubmissionCore 恢复检查验证不同契约，不能相互替代；App 编译还检查生成 Swift 消费者。本次保留这些有意重叠，不合并两个工作流或删除消费者检查。

## 产物、缓存与重跑

只传输包含 `.xctestrun`、App 和测试 bundle 的 `Build/Products`。Tar 保留执行权限和符号链接。消费者恢复到 `cheers-ios-debug/Build` 后用 `-xctestrun … test-without-building`，无需再次解析包或编译 App。原生 Gateway 夹具已使用同一目录。消费者选择生产者的准确 Xcode 应用并比较版本/构建号；工具链缺失或变化时失败，不静默重编译。

产物名含源 SHA 和生产者运行次数，消费者使用生产者输出。产物及分套件证据保留七天。在 GitHub 选择 **Re-run failed jobs**，或执行 `gh run rerun RUN_ID --failed --repo haowei2000/Cheers`，重跑失败消费者和汇总检查，保留成功的编译及其他套件。全部重跑会重新构建；产物过期或 runner/Xcode 更新后需完整新运行。必须以托管 CI 验证该行为再声称节省时间。

SwiftPM 缓存只保存仓库和二进制下载，按 Xcode 与包锁定文件分键，不恢复解析工作区。 拆分后准备动作只恢复缓存，由模拟器编译成功后显式保存一次；Release 兼容任务不写同一缓存。v3 写入命名空间隔离旧 v2 写入者及预留项，仍可回退恢复兼容的 v2 下载。首轮拆分运行 v2 未命中且保存时预留失败，不能据编译成功声称已建立热缓存；后续必须核对保存/恢复日志。无 DerivedData 缓存，不跨不兼容工具链共享编译产物。编译摘要记录 SwiftPM 精确缓存命中；Rust 缓存信息保留在日志。下载命中不代表 App 增量编译。 原生 Gateway 任务启用 [rust-cache 的 `cache-on-failure`](https://github.com/Swatinem/rust-cache#usage)，后续模拟器失败时仍可保留已编译依赖；工作区 crate 按需重编译，不声称重跑完全没有 Rust 编译。

各套件上传独立 `ios-submission-ui-results-SUITE-ATTEMPT`，保留 xcresult、截图、包锁定文件及可用进程样本。各消费者在测试后关闭自己的模拟器，失败路径也执行，再收集结果。失败后仍收集，截图导出失败不阻止上传；测试退出码保留。每个测试任务导出 xcresult 顶层汇总，要求零失败、零跳过，并至少保留既有基线：单元 71、手机 UI 六、平板 UI 六、真实 Gateway UI 一。结果缺失、空白或减少均失败；失败时仍上传汇总。复合动作内截图导出也明确在先前步骤失败后运行。每用例 300 秒上限不变，增加超时不是本次性能方案。Rust 夹具编译单列步骤以便计时。

## 冷 XCTest 启动边界

首轮拆分暴露了旧串行任务依赖模拟器已预热的假设：脚本 Agent 的 120 秒帧期限在 XCTest 用例开始前就超时，随后主机的 480 秒子进程期限在 App 启动约一分钟时杀死 XCTest，只留下未完成的结果包。这与迟到回执挂起是不同问题。

iOS 用例现在先发送仅夹具使用的就绪请求，再启动 App。主机收到信号后启动已认证 Agent、确认频道默认目标，再释放用例。冷 XCTest 准备独立受 480 秒限制，原有 480 秒执行期限在就绪后开始。Agent 的帧 120 秒/总计 360 秒、XCTest 每用例 300 秒、业务断言及 CI 任务 45 分钟上限不变；启动和执行因此可以在任务总上限内分别使用八分钟。这是需评审的期限归属修正，不代表冷启动已提速。Android 保留原顺序和期限。

代理单测验证就绪请求等待夹具释放、早到信号不丢失，且不转发或伪造提交/回执证明。就绪后仍必须通过真实 PostgreSQL、Gateway、UI 和 Agent 的全部断言；缺少信号或客户端提前退出均失败。

## 测量与待补证据

`ded59805d12b2cbcc4a3f9b5ef26233b27acf97f` 的[基线](https://github.com/haowei2000/Cheers/actions/runs/52452951104)仅一次观测：Swift 4 分 21 秒、模拟器编译 11 分 59 秒、手机启动 3 分 21 秒、手机单元/UI 20 分 53 秒；约 41 分钟后失败，iPad 与 Gateway 跳过。议题中的表格未建立排队和产物开销基线。

[API 基线记录](../testing/evidence/ci-952/baseline.json)补充：任务创建至启动 4 秒、任务总执行 45 分 13 秒、产物导出/上传 1 分 54 秒。总执行包含约 41 分钟时测试失败后的诊断和清理。任务日志确认 Xcode 26.3（17C529），SwiftPM 精确及前缀缓存均未命中。这是一次下载冷启动观测，不能据此建立冷/热启动中位数。

```bash
gh api --paginate --slurp 'repos/haowei2000/Cheers/actions/runs/RUN_ID/jobs?filter=all' > jobs.json
python3 scripts/ci_job_metrics.py jobs.json > timings.json
```

报告保留 job 链接、次数、结果、可获得的排队时间、执行、编译、Swift 检查、启动、测试、产物开销及其他准备。未知时间为 null，跳过步骤不计执行时间。创建至启动的 API 延迟可能包含依赖等待，不能全部解释为 runner 容量排队。保留原始 JSON、缓存日志和产物字节数。并行反馈按最长依赖路径计算，总 job 时间用于比较成本。

待评审初始目标（不含排队）：Swift 反馈 6 分钟内，编译加单元测试 20 分钟内，产物就绪后单个 UI 消费者 15 分钟内、含编译/传输共 30 分钟内；产物上传加单消费者下载/恢复 2 分钟内。基线未运行到 Gateway，其 Rust 缓存恢复后的初始目标为产物就绪后 30 分钟，冷启动目标需实测建立。这些不是已达成指标或放宽门禁；更多 macOS 并行任务可能增加排队和费用。

`99c4a055` 的[首轮拆分运行](https://github.com/haowei2000/Cheers/actions/runs/52480638622)已保存[机器可读证据](../testing/evidence/ci-952/first-split.json)。与基线相同的 Xcode 构建和 SwiftPM 下载冷启动条件下，编译 12 分 28 秒，Swift 检查 4 分钟（任务 4 分 21 秒），单元任务 9 分 27 秒，手机 UI 20 分 18 秒，平板 UI 20 分 1 秒。手机排队 5 分 6 秒。两个 UI 任务通过，平板日志确认全部六例；原生任务在 40 分 54 秒后失败，其中 Rust 编译 19 分 56 秒、模拟器启动 5 分 21 秒，并出现上述期限问题。`iOS Build` 正确失败。生产者产物步骤 21 秒，成功消费者传输和诊断 57–79 秒，编译包 388,213,916 字节。旧 v2 缓存预留失败，热缓存尚未确认。

该冷运行未达到初始单元/UI 反馈目标，不能声称端到端提速：基线跳过平板/Gateway，本轮运行独立阶段并暴露原生启动边界。就绪、清理、覆盖汇总、缓存归属和 Intel Schema 后续修改仍需新的托管运行。多次统计和重跑节省继续待补。

- [ ] 至少三次下载冷启动和三次下载缓存恢复运行，附准确前后链接，使用可比 Xcode/runner，分别标记 SwiftPM 与 Rust 缓存；两组 App 编译均为冷构建。
- [ ] 记录各阶段和端到端时间，比较中位数、范围与目标，不将跳过验收计为成功。
- [ ] 重跑失败消费者，链接两次运行、确认编译 job ID 未变，扣除传输成本后记录节省；验证托管环境中的 bundle 迁移。
- [ ] 确认受保护 `iOS Build` 对失败验收报错，仅在所需手机、平板和 Gateway 结果通过后成功。
- [ ] 修复延迟回执主线程挂起，或继续在 [#952](https://github.com/haowei2000/Cheers/issues/952) 跟踪失败链接及进程样本。保留 `c8115bfc` 的本地 UI 进程采样，不改 UI 行为和断言。

重点评审汇总门禁、套件选择、产物迁移与工具链检查、保留/重跑行为和原生依赖选择扩展。[#951](https://github.com/haowei2000/Cheers/issues/951) 的原生恢复验收标准仍需独立完成。本次不提议修改保护检查或验收政策。
