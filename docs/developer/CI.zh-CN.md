# CI 反馈与原生验收

[English](CI.md) · 中文 · [D-045](../arch/decisions/README.md#d-045) · [验收证据](../testing/SUBMISSION_ACCEPTANCE.md)

[#952](https://github.com/haowei2000/Cheers/issues/952) 将快速反馈与原生验收分离，保留受保护检查名称及验收要求。工作流改造仍需托管 CI 的实际运行验证，不能据此关闭议题。

| 结果 | 工作与依赖 |
|---|---|
| Detect Changes | 测试、审计 CI 控制，并按 `.github/ci-paths.json` 选择检查。 |
| iOS Portable Recovery Checks | Linux 检查本次模拟器编译任务上 Swift 恢复和 API 检查的执行结果，缺失或非成功均失败。 |
| iOS Simulator Compile | 复用精确兼容的编译产物，或一次编译 App、单元测试和 UI 测试；上传 `Build/Products` tar 包。 |
| iOS Acceptance Worker | 一台 ARM Mac 下载一次产物，以隔离状态执行单元、手机、平板和真实 Gateway 四个套件。 |
| iOS Unit Tests | Linux 核验 worker 的 iPhone `CheersTests` 证据，至少 76 例。 |
| iOS iPhone UI Acceptance | Linux 核验手机全部十一个非 Gateway UI 用例的证据。 |
| iOS iPad UI Acceptance | Linux 核验平板同十一个 UI 用例的证据。 |
| iOS Real Gateway Acceptance | Linux 核验真实 PostgreSQL/Gateway/Agent/原生 UI 证据，至少两例（连接探测和恢复）。 |
| iOS Release Compatibility | 独立构建设备 Release 并检查元数据和隐私；仍仅在 develop/main 推送和目标为 main 的 PR 执行。 |
| iOS Build | 保留原受保护名称。所有已选择检查必须成功；失败、取消或意外跳过均不能通过。未受影响时明确报告，不声称验收通过。 |

单个 Acceptance Worker 只依赖模拟器编译。ARM Mac 申请从五次（编译加四个消费者）降为两次（编译加一个 worker）。每个套件保留 45 分钟步骤上限，用 `continue-on-error` 和显式取消条件保证失败后仍执行后续套件。worker 的 210 分钟总上限合计四个既有套件预算及准备、清理、证据，不增加单测试时间。四个 Linux 结果任务保留原检查名称，拒绝缺失、失败、取消或不完整证据；worker 和结果矩阵都成功才能通过受保护 `iOS Build`。Release 仍独立运行。

每套使用 `ios-suites/SUITE` 下独立临时目录和新建的独占模拟器，只共享编译产物及已启动的 CoreSimulator 服务；App 数据、PostgreSQL、结果和诊断仍隔离。worker 结束时再次清理其自有资源。套件日志和成功检查点随执行产生，四个独立检查在 worker 结束后发布。共享主机丢失可能中断后续套件，因此成功检查点立即上传，并在可能时保留中断证据。减少申请不能保证机器可用，也不能修复 UI 挂起。

## 路径和共享契约

iOS 沿用 `ios` 路径集合，覆盖原生源码、本地 Swift 包、动作和诊断工具、项目检查器、共享 Protobuf 契约，以及真实 Gateway 的源码、迁移、测试、Cargo 配置、本地传递依赖和嵌入夹具。仅 Gateway 变更仍触发全部四个 iOS 套件。仅 Web 使用的设计系统资产及检查器只选择 frontend；Gateway 嵌入的两个 A2UI catalog 和共享视图后缀仍触发原生验收。此前遗漏的 App 本地依赖 `cheers-a2ui-swift` 现已纳入 iOS 选择。审计发现 Xcode 本地包及 Swift 的传递字面量路径依赖，并拒绝缺失的选择规则。

PR 仍按目标分支 merge base 与整个当前分支的差异选择检查，包含多提交推送、删除和重命名，不通过只看最后一次提交或上次绿灯版本来声称未受影响。小而聚焦的 PR 减少受影响范围；精确产物复用减少编译，但测试针对当前版本执行。

`scripts/ci_tool.py audit` 从 Gateway manifest 发现依赖与嵌入文件，检查 iOS 选择以及 Protobuf Contracts 的 PR、push 两个触发流是否覆盖 Android 的真实 Gateway 依赖。Android 仍在契约工作流执行。共享契约与夹具仍覆盖 Gateway、Web、iOS、Rust/TypeScript/Swift/Kotlin 契约测试及 Android；保留生成可复现性、两个兼容基线和前一修订对比。

Protobuf Contracts 的 schema 任务使用自带 Swift 的 Ubuntu 24.04 和已固定校验和的 Linux x86_64 protoc，继续执行生成、兼容比对和 Swift 夹具。iOS 模拟器编译所在的 ARM Mac 同时执行项目检查、SubmissionChecks 和 API 验证。即使命中产物缓存也必须运行恢复检查。恢复检查保留 10 分钟上限，合并后的任务上限为 40 分钟。失败会阻止验收启动，重试可以复用已验证的编译产物。

对于同时涉及契约、Desktop 和 iOS 且目标为 develop 的 PR，首次运行申请三次 Mac（Desktop、模拟器编译和验收），原先为五次。两次 ARM 申请保持不变。减少 Intel 申请并不能保证 ARM 可用。

Swift ProtoJSON 与 SubmissionCore 恢复检查验证不同契约，不能相互替代；App 编译还检查生成 Swift 消费者。本次保留这些有意重叠，不合并两个工作流或删除消费者检查。

## 产物、缓存与重跑

Xcode 固定为 `Xcode_26.3.app`。生产者还记录模拟器 SDK 版本，所有消费者逐一核对。`tools/ios-test-simulator.py` 在与该 SDK 版本精确匹配的可用 runtime 上创建任务独占的 iPhone 16 Pro 或 iPad Pro 11-inch (M4)。runtime 缺失或不唯一时直接失败，不回退旧系统，也不下载 runtime。清理先核对运行/重试编号和设备身份，只关闭、删除该设备；保留的 `cheers-ios-simulator.json` 记录 SDK、runtime 版本/构建、型号、身份及清理结果。此操作仅限托管 macOS CI，不修改工作站模拟器。

只传输包含 `.xctestrun`、App 和测试 bundle 的 `Build/Products`。Tar 保留执行权限和符号链接。worker 一次恢复到 `cheers-ios-debug/Build`，每套隔离目录链接同一产物，用 `-xctestrun … test-without-building`，无需再次解析包或编译 App。worker 选择生产者的准确 Xcode 应用，并在套件开始前比较 Xcode 版本/构建号、SDK 及主机架构；错配时失败，不静默重编译。

编译产物名含源 SHA 和生产者运行次数，worker 在部分重试后也使用原生产者输出。产物、证据和检查点保留七天。本轮结束后选择 **Re-run failed jobs**，或执行 `gh run rerun RUN_ID --failed --repo haowei2000/Cheers`，重试 worker、失败结果任务和汇总，保留编译。只重跑 Linux 结果检查仅复核已有报告，不执行 XCTest。产物过期或 runner/Xcode 更新后需完整新运行。

`tools/ios-suite-state.py` 仅复用同一工作流运行、精确 merge SHA 和编译产物身份下，更早尝试的已证明成功。检查点包含原顶层汇总、套件及证据尝试编号，恢复和 Linux 检查都会重新核验计数。执行、自有资源清理和证据上传全部成功后才记录，并立即上传 `ios-suite-pass-SUITE-ATTEMPT`。最终 `ios-suite-status-ATTEMPT` 还记录失败/缺失结果。新源码或新工作流运行重新执行全部已选择套件；编译缓存命中不允许复用测试结果。日志明确区分当前执行与同运行保留证据；损坏、跨运行或未来检查点直接失败，缺失/过期则重新执行该套件。

共享 worker 本地运行 113 项脚本测试：111 通过，2 项既有 Helm 跳过。覆盖证据来源、跨运行/未来检查点拒绝、缺失证据、实际 shell 的套件目录隔离、严格汇总及单套失败后保留其他结果。依赖审计、版本检查、actionlint 1.7.12 和 YAML/shell 验证通过。托管执行、部分重试及排队/传输净收益仍待验证。此前 [`6ddcfcb3` 手机运行](https://github.com/haowei2000/Cheers/actions/runs/52657013516/job/162959993515) 执行了全部六例，但延迟回执用例因输入框实际为 `Later instructionOriginal`、预期为 `Later instruction` 而失败。该真实断言失败与单元/平板未获得 runner 的取消分开记录；本次合并 worker 不改 UI 行为、测试断言或测试期限。

另一个测试驱动修正针对该替换失败：原 `enter` 按观察到的字符数发送退格，假设光标位于末尾。现改用已有的全选键盘 API、删除选区，并在输入新内容前明确断言输入框为空。原来两处 `Later instruction` 断言及全部业务检查保留，不改生产 UI 和超时。本地仅通过 Swift 语法解析；语义编译及模拟器执行仍需托管 Xcode 验证，尚不能声称已验证修复本次失败或历史挂起。

[`cacfb23c` 第 2 次尝试](https://github.com/haowei2000/Cheers/actions/runs/52665456054/attempts/2)通过定向重试恢复首次 worker 未获 ARM 机器的取消，未重复编译。单元证据确认 71 通过、零失败/跳过。手机执行六例，三例通过、三例因新增空值断言把显示的 `Message #Recovery` 占位提示当作真实文本而失败。该断言错误：XCTest 提供元素为空时显示的 [placeholderValue](https://developer.apple.com/documentation/xcuiautomation/xcuielementattributes/placeholdervalue)。后续修正接受原始值为空或等于该元素真实占位提示，不硬编码占位文本，也不接受任意残留文本。全选删除和全部原有替换、回执及业务断言保留。worker 已继续执行平板/Gateway，没有因手机失败跳过。修正后的空状态检查仍待托管执行验证。

该次平板证据为两例通过、四例失败：同三例空值检查，加自定义服务器无障碍用例。后者首次点击后找不到 `server-url-field`，保留的 UI 树仍显示服务器身份按钮未展开；首次启动录像和事件日志显示交互发生在 App/SpringBoard/Dock 切换附近。测试现于原十秒预算内等待按钮存在且可点击，再执行点击；地址输入和警告断言保留，不重复点击、不补偿固定坐标、不加 sleep，也不改生产 UI。此就绪修正同样需要托管验证。

跨运行的编译产物只恢复精确匹配的 `ios-products-v1` 缓存。`python3 scripts/ci_tool.py ios-products-key` 对 `apps/ios`、所有发现的本地 Swift 包，以及 VERSION、工作流、工具链动作和规划器的 Git 跟踪文件内容、路径和权限生成指纹；还包含实际 Xcode 版本/构建号、SDK 版本/构建号、CPU 架构、macOS 构建号和托管镜像版本。本地包保守地整包计入。新增、删除或重命名输入使键失效；未知或计算式本地依赖路径、不支持的文件类型直接失败。不使用前缀回退，也不缓存 DerivedData。仅 Gateway 变更可复用 App/测试产物，同时编译、测试当前 Gateway。

生产者在保存和发布前校验归档内的 `build-inputs.json`；worker 也按当前检出和工具链独立复核。错配直接失败；未命中时正常构建。手动 `workflow_dispatch` 绕过编译产物恢复，执行全新构建。所有已选择套件必须提供本运行/SHA 的执行证据，来自当前尝试或本运行较早尝试的已证明成功；二进制命中不代表测试通过。摘要分开记录产物和 SwiftPM 命中。缓存驱逐、传输和镜像更新可能限制收益；实际节省仍需托管 CI 测量。

本轮本地验证运行 97 项脚本测试：95 项通过，2 项既有 Helm 检查跳过。依赖审计、版本检查、YAML 解析及 59 个 shell 步骤语法检查通过。产物测试用真实临时 Git 索引验证源码、资源、锁文件、构建控制、新增/删除文件、传递 Swift 依赖和各工具链维度的失效；仅 Gateway 修改保持键不变。托管缓存未命中/命中及全部套件执行仍待验证。计时工具将产物恢复、校验和保存计入传输开销。

SwiftPM 缓存只保存仓库和二进制下载，按 runner 架构、Xcode 构建号及包锁文件分键，不恢复解析工作区。准备动作只恢复，每个架构限定键只有一个写入者：实际模拟器编译成功后保存 ARM 下载，Release 兼容验证成功后保存 Intel 下载。v4 命名空间包含 `runner.arch`，不回退无架构限定的 v2/v3 键，避免 ARM 恢复 Intel 时期的二进制下载。下述旧 v2/v3 数据仍属于 Intel 观测。下载缓存命中与精确编译产物命中分开记录。原生 Rust 缓存恢复信息保留在日志，`cache-on-failure` 可在模拟器失败后保留编译依赖；工作区 crate 仍按需重编译。

每个新执行套件从自身目录上传 `ios-submission-ui-results-SUITE-ATTEMPT`，保留 xcresult、截图、锁文件及可用样本。失败后仍清理和收集，导出失败不阻止上传。后续套件继续时，原测试失败仍保留为本套件动作结果。要求零失败、零跳过，且至少单元 76、手机十一、平板十一、真实 Gateway 两例；空、缺失或减少均失败。进程采样策略、每例 300 秒及原生就绪/执行期限不变。计时工具将复合动作记为 `suite_total`，包含准备、启动和证据，不能当作纯测试时间；细分需读取嵌套步骤时间戳日志。

## 冷 XCTest 启动边界

首轮拆分暴露了旧串行任务依赖模拟器已预热的假设：脚本 Agent 的 120 秒帧期限在 XCTest 用例开始前就超时，随后主机的 480 秒子进程期限在 App 启动约一分钟时杀死 XCTest，只留下未完成的结果包。这与迟到回执挂起是不同问题。

iOS 用例现在先发送仅夹具使用的就绪请求，再启动 App。主机收到信号后启动已认证 Agent、确认频道默认目标，再释放用例。冷 XCTest 准备独立受 480 秒限制，原有 480 秒执行期限在就绪后开始。Agent 的帧 120 秒/总计 360 秒、XCTest 每用例 300 秒、业务断言及每套件 45 分钟上限不变；启动和执行因此可以在套件总上限内分别使用八分钟。这是需评审的期限归属修正，不代表冷启动已提速。Android 保留原顺序和期限。

代理单测验证就绪请求等待夹具释放、早到信号不丢失，且不转发或伪造提交/回执证明。就绪后仍必须通过真实 PostgreSQL、Gateway、UI 和 Agent 的全部断言；缺少信号或客户端提前退出均失败。

## 后续验证与仍未定位的启动挂起

`fd6d8271` 的初始就绪修改引入 Swift 局部变量 `readiness` 重名，语法解析未发现语义错误。`4a966e64` 重命名请求变量后，[完整运行](https://github.com/haowei2000/Cheers/actions/runs/52496829377/attempts/1)编译、单元、平板和真实 Gateway 验收通过。手机 UI 六例通过五例，`testGitTraceDetailFixture` 停在白色启动页，获取无障碍快照时报 `kAXErrorServerNotFound`。直接采样均在生成报告前超时，尚未确定 App 启动挂起的阻塞调用。

对完全相同编译产物的[定向重跑](https://github.com/haowei2000/Cheers/actions/runs/52496829377/attempts/2)通过手机全部六例和受保护汇总。仅手机 UI 及依赖它的汇总重新执行，成功编译、单元、平板、Gateway 等任务沿用原执行时间戳。GitHub 会为继承结果重新分配 job ID，因此不能以 ID 相同判断复用；本次仍使用原产物 `18135161726`。重跑耗时 14 分 23 秒，未重复实测 10 分 13 秒的模拟器编译步骤（生产者任务 11 分 6 秒）及其他成功阶段。并行任务的这些工作量不能相加当作端到端节省。[完整分次证据](../testing/evidence/ci-952/retry-4a966e64.json)。

相同二进制重跑通过只能证明问题间歇出现，不能证明根因已修复；启动挂起继续在 #952 跟踪。采样器现仅在 XCTest 无响应警告后运行，避免正常启动阶段的周期采样；本地烟测已生成真实栈报告，托管验证仍需完成。未放宽业务断言、最少用例数或执行超时。

[下一轮完整运行](https://github.com/haowei2000/Cheers/actions/runs/52509411856/job/162451247152)发现独立的 Gateway 测试清理失败：库测试通过 581 例，但回执生命周期的 `DROP DATABASE` 因残留一个连接而报 SQLSTATE `55006`。sqlx 的客户端关闭发送 PostgreSQL Terminate 消息，并不等待服务端进程退出。临时库清理现先等待该用例专属数据库的连接数归零，再执行 DROP；等待上限五秒，不强制断开连接。临时库名称也缩短至 PostgreSQL 的 63 字节标识符限制以内。回归用例持有连接并验证 DROP 尚未开始，修改前失败、修改后通过。本地全部 583 个库测试及随后五轮双回执用例通过。完整 `cargo test --locked --features integration` 随后通过 962 例；原有 20 个需显式启用的存储、连接器、浏览器、原生及外部服务用例保持忽略，仍需独立 CI 验收步骤验证。下述 `138ad932` 运行随后完成托管确认，回执行为及断言不变。

该轮最终仅 Gateway 清理失败。iOS 全部通过（单元 71、手机六、平板六、真实 Gateway 一例，零失败/跳过），`iOS Build` 与独立 Contracts 工作流亦通过。SwiftPM 精确 v3 键及原生 Rust 缓存均成功恢复。模拟器编译 9 分 32 秒；单元执行 4 分 5 秒、手机 12 分 35 秒、平板 9 分 23 秒、原生验收 10 分 48 秒。原生 XCTest 在 252.7 秒后就绪。手机另排队 10 分 3 秒，原生排队 5 分 4 秒；原生模拟器启动耗时 7 分 3 秒。这仅是一轮缓存恢复观测，不代表中位数或启动挂起已修复。托管 UI 正常路径未出现无响应警告，警告触发采样尚待托管挂起场景验证。[完整时间及缓存证据](../testing/evidence/ci-952/restored-d6eab9b6.json)。

推送清理修正后，按整个 PR 相对目标分支选择检查的规则自动触发了 [`138ad932` 的新一轮完整运行](https://github.com/haowei2000/Cheers/actions/runs/52517441807)。Gateway Integration 通过，包含全部 583 个库测试及两个回执用例；Contracts、模拟器编译与 iOS 单元检查亦通过。验收仍失败：手机六例通过五例，授权/重试用例在首次点击输入框后停滞，尚未发送提交 POST；平板运行器在建立连接前被杀掉；真实 Gateway 运行器在 XCTest 就绪前加载 Accessibility 超时。后两项未执行任何业务验收用例。手机内置 spindump 请求不受远端接口支持；直接采样器又漏掉了实际的事件循环未空闲警告及单数 `snapshot` 错误。采样器现已覆盖这些原始文案；日志回放回归修改前失败、修改后通过，并保留输出和退出码 65。本地 Python 测试共运行 71 例，69 例通过，两个原有 Helm 用例跳过；依赖审计通过。此诊断补丁仍待托管验证。阻塞调用及平板被杀原因尚不明确；未修改 UI 行为、断言或超时。[失败详情及耗时](../testing/evidence/ci-952/validation-138ad932.json)。

检查该产物后发现确定的配置缺陷：Xcode 26.3 使用 SDK 26.2 编译，但无版本约束的“第一台设备”选择规则使用了 iOS 18.6，尽管镜像中存在可用的 26.2 runtime。上述独占设备策略修正选择规则并明确记录 runtime，尚不能证明所有挂起的原因。八个聚焦测试覆盖 SDK 匹配不受枚举顺序影响、缺失/不可用 runtime 拒绝、新设备创建、工作站拒绝及身份校验清理，并包含 UUID 大小写。本地 Python 共运行 79 例，77 例通过，两个原有 Helm 用例跳过；依赖审计与 YAML 解析通过。仍需托管验证。此次模拟器覆盖由意外选中的 18.6 改为 SDK 匹配的 26.2；iOS 18 部署目标保留，但 26.2 通过不能证明最低系统版本的 UI 兼容性。旧 18.6 证据单独保留，不混合两种 runtime 的耗时样本。

`c0c2b262` 首轮托管运行暴露了该辅助程序新增限制过短的问题：[Gateway 准备步骤](https://github.com/haowei2000/Cheers/actions/runs/52529926166/job/162528840430) 在首次 `simctl list -j` 执行 30 秒后将其终止，尚未创建设备或执行测试。缺失结果汇总是后续错误，门禁保持失败是正确行为。首次查询需启动 CoreSimulatorService 并检查 runtime；[此前成功的平板运行](https://github.com/haowei2000/Cheers/actions/runs/52509411856/job/162457072225)中，模拟器选择步骤已耗时 63 秒。初始化现独立受 180 秒限制，准备步骤整体受五分钟限制；即使没有 xcresult，也保留耗时、失败输出及设备清单。模拟该 63 秒初始化的回归在旧限制下失败、修正后通过，另一个回归确认保留诊断且原始错误仍向上传递。本地 Python 共运行 81 例，79 例通过，两个原有 Helm 用例跳过；依赖审计与 YAML 解析通过。XCTest 每例 300 秒、原生就绪/执行限制及任务 45 分钟上限不变。这是修正新增的准备阶段回归，不代表性能提升。

该轮最终在 SDK 匹配的 26.2 runtime 上通过单元 71、手机六、平板六例，这些套件零失败/跳过。单元产物确认实际系统版本，并记录任务独占设备已删除。Gateway 因清单查询超时未进入验收，因此 `iOS Build` 正确保持失败。全部非 iOS 检查及 Contracts 通过。[已记录的结果、设备归属及耗时](../testing/evidence/ci-952/sdk-runtime-c0c2b262.json)。这些结果只验证本轮 runtime 配置，不能证明历史 18.6 挂起的原因或稳定性。

[`96b4247b`](https://github.com/haowei2000/Cheers/actions/runs/52549757594) 中 Gateway 已通过设备发现、PostgreSQL 启动及夹具编译，随后在模拟器启动期间被取消，不能算原生验收通过。手机通过五例，自定义服务器登录用例的无障碍查询失败；平板 XCTest 运行器在执行用例前加载 Accessibility 超时。连进程查询也超过两秒，直接采样超过 30 秒仍没有报告。阻塞调用尚未定位。[包含取消状态的完整 Intel 结果](../testing/evidence/ci-952/intel-96b4247b.json)。

模拟器生产者与消费者使用标准 Apple Silicon `macos-15` runner，并显式检查 arm64；仍保留 Xcode 26.3、SDK/runtime 26.2、四个套件及执行限制。[官方 ARM 镜像](https://github.com/actions/runner-images/blob/main/images/macos/macos-15-arm64-Readme.md)包含这组工具链/runtime。编译产物记录主机架构，消费者核对后才使用；模拟器编译显式指定 arm64。Rust 夹具仍在模拟器启动前编译，并以两个 Cargo 并行任务限制 7 GB 主机的内存使用。这项环境调整仍需托管证据，不能据此声称已定位或修复 App 挂起。

原生 PostgreSQL 仍使用纯二进制 Zonky 16.16.0，新增 x86_64、arm64 各自固定的归档哈希与成员路径。本地核对了 ARM 归档 CRC、arm64 slice、macOS 12.0 最低版本及版本命令，并强制 arm64 执行 `postgres --version`；没有在工作站启动数据库。未知架构在下载前拒绝。两种架构均保留校验和、安全解包、独占 loopback 数据/端口、有界启动及归属清理。八个部署辅助测试通过；脚本总计运行 84 例，82 例通过、两个原有 Helm 用例跳过；依赖审计及工作流/动作 YAML 检查通过。ARM 的 runtime、缓存和耗时数据与 Intel 基线分开；迁移本身不能证明提速或稳定性改善。

[`d0caee9b` 首轮 ARM 运行](https://github.com/haowei2000/Cheers/actions/runs/52601477729)编译成功，且真实 Gateway 验收通过：一例成功、零失败/跳过，使用原生 ARM PostgreSQL，XCTest 就绪耗时 66.2 秒，夹具执行 238.03 秒。另外四个任务没有获得 runner，未执行任何步骤；检查注解明确报告 macOS ARM 容量不足。它们是取消，不能记为通过或已执行的测试失败，受保护汇总正确保持失败。[精确结果与注解](../testing/evidence/ci-952/arm-capacity-d0caee9b.json)。

`07b9812a` 调度调整保留纯 Swift 检查及无签名设备 Release 编译的 Intel 主机，并显式指定 x86_64 工具链输入；两者都不启动模拟器。模拟器编译和四个消费者仍用 ARM，并核对产物架构。消费者每次只申请一个 worker，同时保留全部套件、独立结果及 `fail-fast: false`，前一套件失败后，后续套件仍执行。此调整减少并发 ARM 请求，但牺牲并行执行；全局 runner 容量仍由外部决定，单个任务仍可能排队。Release 原有分支条件及验证命令保留。指标工具将未获 runner 的取消标记为 `never_started`，把等待计入排队时间，执行耗时保持未测量；回归修改前失败、修改后通过，已获 runner 后取消的任务仍保留执行耗时。本地脚本共运行 86 例，84 例通过、两个原有 Helm 用例跳过；runner 角色/矩阵 YAML 验证及依赖审计通过。该并发限制已由上文单 worker 结构替代；全局 ARM 容量仍由外部决定。

## 恢复夹具的动画同步

[`657c0b75`](https://github.com/haowei2000/Cheers/actions/runs/52673537545) 的摘要确认 71 例单元、六例手机及一例真实 Gateway 验收通过，零失败/跳过。平板通过五例，延迟回执用例在编辑仍被持有的提交时，反复等待动画 60 秒，最终耗尽原有 300 秒上限，日志为 `App animations complete notification not received`。捕获的 spindump 中，App 主线程在全部 491 个样本中空闲，因此该证据不能证明主线程死锁。占位值替换及自定义服务器就绪检查在本轮通过。

恢复测试现在显式要求仅在 DEBUG 提交夹具中关闭 UIKit 动画。生产视图/模型、被持有的 HTTP 响应、原始/后续草稿断言及执行上限不变；其他夹具和正常启动保留动画。采样器也识别该精确动画告警，日志回归验证输出和退出码保持不变。本地五例采样器测试及 Swift 语法解析通过；语义编译及动画调整仍需托管验证。

本轮前端依赖审计也失败。后续调整将 minimatch 覆盖下限提高至 11.0.25，锁定 11.0.31，并移除已撤回 GHSA-fc5q-39xc-vjpf 的例外；保留 moderate 审计门槛。本地无例外审计、冻结锁文件、lint、类型检查、1,316 例测试及生产构建通过，托管结果仍待确认。

## 2026-12-30 合并后验证

[机器可读测量](../testing/evidence/ci-952/verification-20261230.json) 保留精确任务链接、结果、重跑来源及已完成 worker 的动作耗时。`cacfb23c`、`657c0b75`、`a3bfefa8` 均使用 `macos-15-arm64` 镜像 `20261215.0602.1`、Xcode 26.3（17C529），SwiftPM 下载精确命中，App/测试产物重新编译。编译步骤分别为 207、169、206 秒，中位数 206 秒，范围 169–207 秒。源码版本不同；只有 `a3bfefa8` 的整个 iOS worker 通过，失败验收不计为成功的端到端反馈。

合并版本 `ec363092` 生产者使用相同镜像和与 `a3bfefa8` 相同的产物输入键，但下载和产物缓存均未命中，编译 217 秒。缓存 API 确认 `refs/pull/948/merge` 与 `refs/heads/develop` 存在两个独立条目。这符合 [GitHub 缓存作用域隔离](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache)：相同键不代表父分支能恢复 PR 范围的缓存。该数据只有一次可比下载冷启动，未达到三次要求，也尚未观察到编译产物精确命中。采集时合并版本 worker 仍待执行/运行中，不计为成功验收样本。

成功的[运行 52678670588](https://github.com/haowei2000/Cheers/actions/runs/52678670588) 提供嵌套 `start-action`/`end-action` 的实测耗时。`endgroup` 仅关闭显示的命令头，不能作为执行结束时间。XCTest/原生命令耗时含运行器启动与结果整理，摘要区间在 JSON 中单独记录。

| 套件 | 模拟器启动 | XCTest/原生命令 | 证据动作 | 生产者完成至 checkpoint |
|---|---:|---:|---:|---:|
| 单元 | 88.9 秒 | 181.7 秒 | 7.9 秒 | 6 分 34 秒 |
| iPhone | 84.5 秒 | 386.1 秒 | 6.9 秒 | 14 分 48 秒 |
| iPad | 86.4 秒 | 396.6 秒 | 10.2 秒 | 23 分 23 秒 |
| Gateway | 93.3 秒 | 309.8 秒 | 7.4 秒 | 33 分 37 秒 |

Gateway 另有 159.8 秒 Rust 夹具编译，整个 worker 为 33 分 46 秒。单元证据较早可用，但 Linux 的 `iOS Unit Tests` 状态等待整个 worker，于生产者完成后 34 分 06 秒结束；加上 4 分 16 秒编译任务，排除调度后仍为 38 分 22 秒。因此独立单元检查的 20 分钟反馈目标未达标。平板 checkpoint 的 15 分钟、Gateway 产物就绪后的 30 分钟目标也未达标，即使单个套件本身执行较快。减少 Mac 申请次数与串行反馈存在权衡，应分开评估证据何时可用及检查何时完成。

`cacfb23c` 首轮 worker 没有获配机器，901 秒属于调度等待而非执行。第二次沿用生产者的原执行时间戳和产物，避免了 207 秒编译，但手机/平板断言仍失败。这验证容量失败重跑时的生产者复用，不证明验收成功或已通过套件 checkpoint 的托管复用。三次下载冷启动、一次精确产物命中、托管 checkpoint 重用净节省及多次反馈目标验证仍需在 #952 完成。当前结构保留全部必需套件及严格失败结果；本次数据不能作为关闭 #952 或宣称反馈达标的依据。

后续 [`b8f17a34`](https://github.com/haowei2000/Cheers/actions/runs/52688780553/job/163060445105) 生产者精确恢复 `develop` 的兼容产物、核对 manifest 后跳过编译，用时 32 秒；相同输入的全新生产者为 265 秒，本次减少 233 秒生产者任务耗时，其中避免的编译步骤为 217 秒。这不是整个 CI 的净节省。[精确产物命中证据](../testing/evidence/ci-952/product-hit-b8f17a34.json) 保留四个实际执行的套件：单元 71、手机六例及 Gateway 一例通过；平板执行六例，但因模拟 Cmd+A 未选中原文本而失败一例，严格汇总保持失败。此观测证明托管产物命中后仍执行验收，不完成冷启动/反馈/checkpoint 重用条件。后续修改 XCTest bundle 时，应按正常规则使产物键失效。

## 测量与待补证据

`ded59805d12b2cbcc4a3f9b5ef26233b27acf97f` 的[基线](https://github.com/haowei2000/Cheers/actions/runs/52452951104)仅一次观测：Swift 4 分 21 秒、模拟器编译 11 分 59 秒、手机启动 3 分 21 秒、手机单元/UI 20 分 53 秒；约 41 分钟后失败，iPad 与 Gateway 跳过。议题中的表格未建立排队和产物开销基线。

[API 基线记录](../testing/evidence/ci-952/baseline.json)补充：任务创建至启动 4 秒、任务总执行 45 分 13 秒、产物导出/上传 1 分 54 秒。总执行包含约 41 分钟时测试失败后的诊断和清理。任务日志确认 Xcode 26.3（17C529），SwiftPM 精确及前缀缓存均未命中。这是一次下载冷启动观测，不能据此建立冷/热启动中位数。

```bash
gh api --paginate --slurp 'repos/haowei2000/Cheers/actions/runs/RUN_ID/jobs?filter=all' > jobs.json
python3 scripts/ci_job_metrics.py jobs.json > timings.json
```

报告保留 job 链接、次数、结果、可获得的排队时间、执行、编译、Swift 检查、启动、测试、产物开销及其他准备。未知时间为 null，跳过步骤不计执行时间。创建至启动的 API 延迟可能包含依赖等待，不能全部解释为 runner 容量排队。部分重跑可能为继承结果分配新 job ID，但保留原执行时间戳。使用 `filter=all` 时，报告标记 `reused_from_attempt` 并排除重复时长；跳过及逆序时间戳不计执行。保留原始 JSON、缓存日志和产物字节数。并行反馈按最长依赖路径计算，总 job 时间用于比较成本。

待评审初始目标（不含排队）：Swift 反馈 6 分钟内，编译加单元测试 20 分钟内，产物就绪后单个 UI 消费者 15 分钟内、含编译/传输共 30 分钟内；产物上传加单消费者下载/恢复 2 分钟内。基线未运行到 Gateway，其 Rust 缓存恢复后的初始目标为产物就绪后 30 分钟，冷启动目标需实测建立。这些不是已达成指标或放宽门禁；更多 macOS 并行任务可能增加排队和费用。

`99c4a055` 的[首轮拆分运行](https://github.com/haowei2000/Cheers/actions/runs/52480638622)已保存[机器可读证据](../testing/evidence/ci-952/first-split.json)。与基线相同的 Xcode 构建和 SwiftPM 下载冷启动条件下，编译 12 分 28 秒，Swift 检查 4 分钟（任务 4 分 21 秒），单元任务 9 分 27 秒，手机 UI 20 分 18 秒，平板 UI 20 分 1 秒。手机排队 5 分 6 秒。两个 UI 任务通过，平板日志确认全部六例；原生任务在 40 分 54 秒后失败，其中 Rust 编译 19 分 56 秒、模拟器启动 5 分 21 秒，并出现上述期限问题。`iOS Build` 正确失败。生产者产物步骤 21 秒，成功消费者传输和诊断 57–79 秒，编译包 388,213,916 字节。旧 v2 缓存预留失败，热缓存尚未确认。

该冷运行未达到初始单元/UI 反馈目标，不能声称端到端提速：基线跳过平板/Gateway，本轮运行独立阶段并暴露原生启动边界。上述后续运行验证了就绪、覆盖汇总、缓存恢复及 Intel Schema 执行；Gateway 临时库清理修正已在 `138ad932` 通过托管验证，但原生 UI 失败仍待解决。多次统计和端到端重跑净节省继续待补。

- [ ] 至少三次下载冷启动和三次下载缓存恢复运行，附准确前后链接，使用可比 Xcode/runner，分别标记 SwiftPM、编译产物与 Rust 缓存；产物命中与全新编译分组比较。
- [x] 托管 CI 验证一次编译产物未命中及之后的精确命中，确认所有验收仍执行并测量传输成本：相同输入键下，`ec363092` 生产者 265 秒、`b8f17a34` 32 秒，四个套件均执行。独立的平板输入失败仍记失败；此项验证产物复用，不代表验收完成。
- [ ] 记录各阶段和端到端时间，比较中位数、范围与目标，不将跳过验收计为成功。
- [ ] 重跑失败消费者，链接两次运行、确认复用了原编译产物和编译执行时间戳，扣除传输成本后记录节省；验证托管环境中的 bundle 迁移。
- [x] 确认受保护 `iOS Build` 对失败验收报错，仅在所需手机、平板和 Gateway 结果通过后成功（见上述手机失败及成功重跑，以及 `d6eab9b6` 全部 iOS 通过的运行）。
- [ ] 修复延迟回执主线程挂起，或继续在 [#952](https://github.com/haowei2000/Cheers/issues/952) 跟踪失败链接及进程样本。保留 `c8115bfc` 的本地 UI 进程采样，不改 UI 行为和断言。

重点评审汇总门禁、套件选择、产物迁移与工具链检查、保留/重跑行为和原生依赖选择扩展。[#951](https://github.com/haowei2000/Cheers/issues/951) 的原生恢复验收标准仍需独立完成。本次不提议修改保护检查或验收政策。

## 托管检查点复用验证 · 2026-12-30

[精确记录](../testing/evidence/ci-952/checkpoint-reuse-52678670588.json)对比成功基线 worker 的[尝试 1](https://github.com/haowei2000/Cheers/actions/runs/52678670588/job/163031336799)与一次定向[尝试 2](https://github.com/haowei2000/Cheers/actions/runs/52678670588/job/163221002541)。四份原 71/6/6/1 检查点匹配 run/源码/产物身份并重新校验。日志明确复用四套证据，跳过模拟器创建、XCTest 和原生 Gateway 设置，编译沿用首次执行。worker 执行从 2026 秒降至 35 秒，避免 1991 秒执行；排队分别为 2 秒与 305 秒，独立记录。worker 排队加执行为 2028 秒与 340 秒。Linux 套件报告及受保护 `iOS Build` 均通过。这是原证据复用，不是当前 PR 的新测试结果或多次运行中位数。

扩展验收将当前最低数量提高为 76 单元、手机和平板各十一个 UI、两个 Gateway；回归检查会拒绝在新版本使用旧数量。旧源码重试继续使用其原规则。多次冷/热测量及全新执行反馈目标仍待补；runner 容量取消不能算测试失败或成功性能样本。
