# Cheers Protobuf 契约

[English](README.md) · 中文 · [契约索引](../../docs/arch/README.zh-CN.md#contracts)

本包落实已确认的 Protobuf 定义、ProtoJSON 编码、生成源码入库和共享验证工具链。详细命令、版本与限制由[英文说明](README.md)维护。

## 当前范围

- 业务定义贴近模块，首个结构为 [消息发送请求](../../server/proto/cheers/chat/v1/messages.proto)。测试专用类型留在本包中。
- 生成 Rust、TypeScript、Swift 和 Java/Kotlin 源码，使用同一份 ProtoJSON 输入与预期结果验证。
- Gateway 测试对照既有请求解码器，验证 Session、回复、附件、上下文与 Turn 权限保持一致。
- 既有 v1 HTTP 入口保持原解码；新增 [v2 提交与回执](../../server/proto/cheers/chat/v2/README.zh-CN.md) 使用生成类型与 ProtoJSON。客户端发送流程尚未迁移。

## 实测后的工具选择

Rust 采用 `prost` 与 `prost-reflect`。原候选 `pbjson` 0.9 未通过 UTC 输出规范化样例，生成的枚举序列化也会拒绝未知数值。TypeScript 使用 Protobuf-ES，Swift 使用 SwiftProtobuf。Kotlin 使用官方 Java/Kotlin 生成器及完整 Java 运行时，在 JsonFormat 前按描述符检查字符串和布尔值，避免数字被隐式转成字符串。

## 维护方式

手工维护 `.proto`，通过根配置索引模块。统一命令生成源码，锁定生成器、依赖和编译器下载摘要。生成校验在临时目录运行，对比完整文件集，覆盖新增、删除与内容漂移。

SQL 迁移继续维护数据库结构。领域和原生界面状态通过显式映射使用传输类型。结构有效不代表权限有效，也不保证任务已发给正确的 Agent。

## 兼容与验收

保留原字段名称及 Bridge 中的大小写例外。缺省、空值、空串、空数组、枚举、64 位数和时间按共同样例验证。普通消息请求的未知字段处理与严格 ProtoJSON 存在差异，空 UUID 字符串也需要业务检查，样例中的 `legacy_accept` 明确记录当前入口是否接受。

v1 权限对象用 Struct 保持“未指定”和“显式空对象”的区别，由 Gateway 验证具体权限。v1 Context 与 content_data 用 Value 保持现有动态 JSON，Context 仍是补充 Prompt。

CI 检查定义、兼容基线、生成漂移、四端序列化和 Android 编译及单元测试。现有 Gateway 集成任务继续核对业务，D-043 联合验收仍需真实发送、派发及恢复证据。

最终范围包括全部接口。当前已建立工具链、v1 请求兼容基线，以及 v2 请求、回执和错误契约。其他响应、实时事件、Bridge、MCP 和组件数据按责任模块继续迁移。iOS、Android 已通过各自持久队列接入 v2；Android 以 included JVM build 复用本包。响应允许新增字段，请求保持严格校验。APK 体积评估、真机验证与线上切换尚未完成。

Web 通过 `@cheers/contracts/chat/v2` 导出入口复用已提交生成源码和锁定的 Protobuf-ES 运行库；浏览器构建不执行生成器。当前适配器已测试，线上入口保持 v1，直到浏览器持久恢复接入。
