# 跨端导航与入口职责

<a name="跨端导航信息架构ios--mac--web"></a>

[English](CLIENT_NAV_IA.md) · 中文 · [能力矩阵](../product/CAPABILITIES.zh-CN.md) · [移动交互](../../design-system/mobile/INTERACTIONS.zh-CN.md)

**2026-12-27 修订。** 中文版记录入口职责原文，沿用 #355 的共享名称。[D-005](decisions/README.md#d-005)、[D-019](decisions/README.md#d-019) 与 [D-040](decisions/README.md#d-040) 取代强制同层嵌套和抽屉优先的旧要求。

<a name="要点"></a>

## 一、原则

每项任务有一个主要入口。次入口指向同一操作，保持一致的权限和结果。功能范围与降级方案见[能力矩阵](../product/CAPABILITIES.zh-CN.md)。状态归属、手势、系统返回与恢复见[移动交互契约](../../design-system/mobile/INTERACTIONS.zh-CN.md)。

<a name="destinations"></a>

## 二、应用框架与主入口

[iOS](../../apps/ios/Sources/Views/AppShellView.swift) 已使用五个自适应主入口。[Android](../../apps/android/app/src/main/java/com/cheers/android/ui/CheersApp.kt) 随实际任务逐步接入。Web（含 PWA）和桌面端可使用侧栏、面板和路由。

| 主入口 | 主要职责 | 关联入口 |
|---|---|---|
| Chats | 工作区范围、频道与私信列表、会话内容 | 从外部目标返回时遵循 [D-041](decisions/README.md#d-041)。 |
| Activity | 跨频道的个人待办与历史 | 按 [D-024](decisions/README.md#d-024) 打开来源进行复核或处理。 |
| Fleet | Bot、Host、配对与就绪情况 | 待决请求进入 Activity，频道关联进入 Chats。 |
| Friends | 人员、好友申请与私聊 | 在 Chats 打开私信。 |
| Settings | 身份、安全、偏好与服务器 | 按平台能力提供操作。 |

### 共享命名

主入口沿用 Activity、Fleet、Friends 和 Settings。Notifications 或 Inbox 容易缩小 Activity 的含义。Agents 和 Bots 属于 Fleet 下的内容，Contacts、You 和 Profile 也不作为对应主入口的名称。

### 工作区范围

| 控件 | 行为 |
|---|---|
| 工作区切换 | 个人、团队工作区、创建或加入 |
| 全部会话 | 原生双端以跨工作区聚合为目标，桌面端可保留单个选中的工作区。 |
| 管理工作区 | 在工作区上下文直接提供入口，例如标题栏操作。按权限展示成员与角色管理，高级管理按 [D-022](decisions/README.md#d-022) 转到 Web。 |

## 三、设置中的任务分组

[Web 设置](../../frontend/src/features/settings/SettingsPage.tsx)维护 URL 分区和账号页签。[iOS 设置](../../apps/ios/Sources/Views/SettingsView.swift)使用分组列表和弹窗。原生应用可以独立组织任务，无需沿用 Web 的路由编号。

### 3.1 共享任务

| 分组 | 能力可用时的典型入口 |
|---|---|
| 个人资料 | 修改显示名、状态、简介和头像 |
| 账号 | 密码、双因素认证、通行密钥、身份绑定、设备会话、外部 AI 权限、退出与删除账号 |
| 偏好 | 外观、推送状态和必要时前往系统设置的入口 |
| 服务器 | 查看当前服务器，切换时进入相应登录流程 |
| 法律与支持 | 隐私、条款、帮助、账号删除说明及远程操作安全 |

### 3.2 Bot 管理

Fleet 负责目录、创建与接入。设置中的快捷入口可以跳转到 Fleet。频道设置负责 Bot 在该频道中的成员关系与权限模式。

### 3.3 平台与管理员工具

Tauri 可以提供本机 Connector 管理、应用更新和开机启动。全局成员、语音转写、运行时设置、安全报告等高级管理由授权的 Web 或桌面入口提供。手机远程配对 Host 的职责另见 [D-023](decisions/README.md#d-023)。

## 四、频道内入口

从频道标题栏或工具进入成员、邀请、设置、文件、成果和支持的编辑器。频道工具管理 Session 关联。输入区按 [D-011](decisions/README.md#d-011) 选择发送目标。

频道提供 [Stacks 直接入口](decisions/README.md#d-014)。Stack 是[资源](../product/GLOSSARY.md#resources)。Add to Context 为补充 Prompt 选择引用。[移动交互契约](../../design-system/mobile/INTERACTIONS.zh-CN.md)区分直接访问与暂缓的 M17 编辑提案。

## 五、Activity 与 Fleet

同一 Bot 的待决请求可能同时出现在 Fleet、聊天卡和 Activity。个人待办归 Activity，Fleet 展示就绪状态并链接到请求，决定由来源领域处理。通知入口与快捷批准条件遵循 [D-044](decisions/README.md#d-044)。

<a name="history-355"></a>

## 六、历史核对清单

[#355 原始清单](CLIENT_NAV_IA.md#history-355)保留当时的完成记录。各端当前版本按[跨端验收用例](../testing/README.zh-CN.md)核对。

## 七、非目标

页面尺寸、页签顺序和面板层级由各端决定。具体版本已开放哪些入口仍需按构建核实。
