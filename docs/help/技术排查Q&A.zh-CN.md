# Cheers 技术排查 Q&A

[English](技术排查Q&A.md) · 中文 · [部署指南](deployment.zh-CN.md)

## 一、基础检查

使用 [Compose 模板](../../docker-compose.yml.template)部署时，在目标部署目录运行下列命令，按实际返回的地址与端口检查。通过 Helm 或宿主机进程部署时，使用相应的服务入口和日志。

```bash
docker compose ps
docker compose port gateway 8000
docker compose port frontend 80
```

默认映射下，`curl -fsS http://127.0.0.1:8000/health` 应返回 `ok`。这只确认 HTTP 进程可响应，登录和频道访问需另行验证。接口路径见[路由表](../../server/src/router.rs)。

## 二、日志位置

```bash
docker compose logs --tail=200 gateway frontend postgres
```

按故障发生时间对照各服务的日志。分享诊断信息前去除凭据、验证码和消息正文。

## 三、常见问题

### 3.1 前端打不开

检查前端容器、宿主机端口和反向代理的 API 与 WebSocket 转发。前端默认地址为 `http://localhost`。

### 3.2 API 或健康检查失败

检查 Gateway 启动日志中的数据库连接、SQLx 迁移、JWT 密钥配置与对象存储访问情况。核对数据库配置与已初始化的 PostgreSQL 卷是否匹配，排障时保留原有数据。

### 3.3 左侧没有项目

检查当前工作区范围、搜索条件和成员身份，确认账号已加入目标工作区和频道。需要修改成员时参考[管理员指南](系统管理说明书.zh-CN.md)。

<a name="bot-reply"></a>

### 3.4 @ Bot 没有回复

1. 核对频道成员、权限和目标 Bot。显式选择的 Session 必须仍与该频道有效绑定。自动模式下，若该 Bot 在频道中从无绑定历史，[首次派发](../../server/src/domain/bot_execution/sessions.rs)可建立默认会话。已有历史且全部解绑时，需选择或恢复有效关联。
2. 在 Fleet 分别核对 Bot 开关、Host 连接和对应 Bot 的 Bridge 就绪状态。Host 离线时检查[本机 Connector 配置](本地Bot配置指南.zh-CN.md)。
3. 消息已受理时，对照[会话路由](../arch/SESSION_MODEL.md#routing)和[实际投递](../arch/TASK_DELIVERY.md)。仅凭消息入库无法确认 Agent 已收到任务。

### 3.5 文件预览失败

用有权身份验证下载，再检查 `GET /api/v1/files/:file_id/preview` 的响应。Office 文件需检查 `GOTENBERG_URL`、网络连通性和转换服务日志。普通下载也失败时，核对[对象存储](RustFS对象存储部署说明.zh-CN.md)和文件权限。

```bash
docker compose logs --tail=200 gateway gotenberg
```

## 四、数据库排查

[Gateway](../../server/src/main.rs) 在启动时读取数据库配置并运行 [SQLx 迁移](../../server/migrations/)。核对实际数据库与已应用的版本后再排查表结构。使用随附 PostgreSQL 服务时，可只读查询最近的迁移记录。

```bash
docker compose exec postgres sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "SELECT version, success FROM _sqlx_migrations ORDER BY version DESC LIMIT 10"'
```

可查阅[文件表](../../server/migrations/0134_rename_file_records_to_files.sql)、[Agent Session](../../server/migrations/0132_rename_redundant_tables.sql) 和 [Interaction](../../server/migrations/0152_interactions.sql) 对应迁移。[Context](../product/GLOSSARY.md#resources) 随消息传递，无独立数据库。

## 五、升级与回滚

涉及结构变化时使用对应版本的[升级核对步骤](../arch/BOT_EXECUTION.zh-CN.md)和[恢复验收依据](../testing/README.zh-CN.md#compatibility)。高风险迁移前验证备份可恢复。需恢复数据时，逐项核对切换后新增的写入。仅回退可执行文件无法撤销数据库迁移。
