import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Message, TraceEvent } from "@/types";
import { BotTracePanel } from "./BotTracePanel";

const toolEvent: TraceEvent = {
  v: 1,
  id: "tool-1",
  event_id: "tool-1",
  msg_id: "message-1",
  channel_id: "channel-1",
  trace_seq: 1,
  kind: "trace",
  phase: "tool_call",
  status: "completed",
  is_terminal: true,
  created_at: "2026-08-12T07:44:00Z",
  data: {
    presentation: {
      v: 2,
      event_type: "file_read",
      family: "file",
      operation: "read",
      confidence: "explicit",
      matched_by: "test",
      path: "server/Cargo.toml",
    },
  },
};

const secondToolEvent: TraceEvent = {
  ...toolEvent,
  id: "tool-2",
  event_id: "tool-2",
  trace_seq: 2,
  data: {
    presentation: {
      v: 2,
      event_type: "shell_command",
      family: "shell",
      operation: "run",
      confidence: "explicit",
      matched_by: "test",
      command: "pnpm typecheck",
    },
  },
};

const pendingApproval: Message = {
  msg_id: "permission-1",
  sender_id: "bot-1",
  sender_type: "bot",
  msg_type: "permission",
  content: "Approval needed",
  content_data: {
    kind: "agent_bridge_permission_request",
    request_id: "request-1",
    source_msg_id: "message-1",
    title: "Publish frontend changes",
    body: "This command pushes the current branch to the remote repository.",
    tool: { title: "Git push", command: "git push origin feature" },
    bot_owner_id: "user-1",
    resolved: false,
    options: [{ option_id: "allow-once", kind: "allow_once", name: "Allow once" }],
  },
};

describe("BotTracePanel disclosure labels", () => {
  it("shows the tool name and summary instead of the Expand action label", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[toolEvent]}
        expanded
        showToggle={false}
      />,
    );

    expect(markup).toContain(">Read<");
    expect(markup).toContain("server/Cargo.toml");
    expect(markup).toContain("Completed");
    expect(markup).not.toContain(">Expand<");
  });

  it("keeps Agent steps as the visible panel disclosure label", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[toolEvent]}
        expanded={false}
      />,
    );

    expect(markup).toContain("Agent steps");
    expect(markup).not.toContain(">Expand<");
  });

  it("keeps completed history out of the inline message surface", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[toolEvent, secondToolEvent]}
        expanded
        showToggle={false}
        view="inline"
      />,
    );

    expect(markup).not.toContain("server/Cargo.toml");
    expect(markup).not.toContain("npm run typecheck");
  });

  it("shows only the latest live step inline while streaming", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[toolEvent, secondToolEvent]}
        streaming
        expanded
        showToggle={false}
        view="inline"
      />,
    );

    expect(markup).not.toContain("server/Cargo.toml");
    expect(markup).toContain("pnpm typecheck");
  });

  it.each(["prompt_started", "prompt_finished", "prompt_failed"])("leaves %s status to the run overview", phase => {
    const markup = renderToStaticMarkup(
      <BotTracePanel channelId="channel-1" msgId="message-1"
        liveEvents={[{ ...toolEvent, phase, title: "Lifecycle status", data: null }]}
        streaming expanded showToggle={false} view="inline" />,
    );
    expect(markup).not.toContain("Lifecycle status");
  });

  it("shows the tool status only once when no preview is available", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel channelId="channel-1" msgId="message-1"
        liveEvents={[{ ...toolEvent, status: "in_progress", is_terminal: false, title: "Checking types", data: null }]}
        streaming expanded showToggle={false} view="inline" />,
    );
    expect(markup.match(/In progress/g)).toHaveLength(1);
  });

  it("prioritizes approval over the tool row that repeats the same command", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel channelId="channel-1" msgId="message-1"
        liveEvents={[{ ...secondToolEvent, data: { command: "git push origin feature" } }]}
        pendingApprovals={[pendingApproval]} currentUserId="user-1"
        streaming expanded showToggle={false} view="inline" />,
    );
    expect(markup.match(/id="trace-source-/g)).toHaveLength(1);
    expect(markup).toContain("Publish frontend changes");
    expect(markup).toContain("Needs approval");
    expect(markup).toContain(">Allow once<");
    expect(markup.match(/Needs approval/g)).toHaveLength(1);
  });

  it("renders an inline approval without a duplicate trace header", () => {
    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        pendingApprovals={[pendingApproval]}
        currentUserId="user-1"
        expanded
        showToggle={false}
        view="inline"
      />,
    );

    expect(markup.match(/Publish frontend changes/g)).toHaveLength(1);
    expect(markup).toContain("Needs approval");
  });

  it("renders MCP startup failure with terminal login command hint", () => {
    const mcpStartupEvent: TraceEvent = {
      v: 1,
      id: "mcp-err-1",
      event_id: "mcp-err-1",
      msg_id: "message-1",
      channel_id: "channel-1",
      trace_seq: 1,
      kind: "trace",
      phase: "tool_call",
      tool_call_id: "mcp_startup.cheers-channel1",
      status: "failed",
      is_terminal: true,
      created_at: "2026-08-17T03:39:46Z",
      data: {
        content: [
          {
            content: {
              text: "[codex-acp forwarded startup error] MCP server `cheers-channel1` failed to start: MCP client for `cheers-channel1` failed to start",
            },
          },
        ],
      },
    };

    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[mcpStartupEvent]}
        expanded
        showToggle={false}
      />,
    );

    expect(markup).toContain("MCP login required");
    expect(markup).toContain("mcp login cheers-channel1");
    // A bot may be running Claude Code, Gemini or any other ACP agent, so the
    // row must not prescribe one vendor's CLI.
    expect(markup).not.toContain("codex mcp login");
    expect(markup).not.toContain("rmcp::transport");
  });

  it("omits the server name when the trace does not carry one", () => {
    // Each channel gets its own Cheers MCP server name, so there is no fixed
    // name to fall back on — printing a guessed one would hand the operator a
    // login command for a server their agent does not have.
    const unnamed: TraceEvent = {
      v: 1,
      id: "mcp-err-2",
      event_id: "mcp-err-2",
      msg_id: "message-1",
      channel_id: "channel-1",
      trace_seq: 1,
      kind: "trace",
      phase: "tool_call",
      status: "failed",
      is_terminal: true,
      created_at: "2026-08-17T03:39:46Z",
      data: { content: [{ content: { text: "mcp_startup failure with no server named" } }] },
    };

    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[unnamed]}
        expanded
        showToggle={false}
      />,
    );

    expect(markup).toContain("MCP login required");
    expect(markup).toContain("Log in to the Cheers MCP server");
    expect(markup).not.toContain("mcp login cheers");
  });

  it("strips trailing call/turn uuid suffix from mcp_startup tool_call_id", () => {
    const withSuffix: TraceEvent = {
      v: 1,
      id: "mcp-err-3",
      event_id: "mcp-err-3",
      msg_id: "message-1",
      channel_id: "channel-1",
      trace_seq: 1,
      kind: "trace",
      phase: "tool_call",
      tool_call_id: "mcp_startup.cheers-8b78a0231c4b454abf4fe49e83fba1ec.cf5456fa-a113-4b0a-adde-667adc9d5c14",
      status: "failed",
      is_terminal: true,
      created_at: "2026-08-17T03:39:46Z",
      data: { content: [{ content: { text: "mcp_startup failed" } }] },
    };

    const markup = renderToStaticMarkup(
      <BotTracePanel
        channelId="channel-1"
        msgId="message-1"
        liveEvents={[withSuffix]}
        expanded
        showToggle={false}
      />,
    );

    expect(markup).toContain("mcp login cheers-8b78a0231c4b454abf4fe49e83fba1ec");
    expect(markup).not.toContain("cf5456fa-a113-4b0a-adde-667adc9d5c14");
  });
});

