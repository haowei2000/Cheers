import { describe, expect, it } from "vitest";
import type { TraceEvent } from "@/types";
import { toolEventVisuals, traceEventVisual } from "./registry";

function event(overrides: Partial<TraceEvent>): TraceEvent {
  return {
    id: "trace-1",
    event_id: "trace-1",
    msg_id: "message-1",
    channel_id: "channel-1",
    phase: "tool_call",
    kind: "trace",
    ...overrides,
  } as TraceEvent;
}

describe("trace icon registry", () => {
  it("contains every supported tool event visual", () => {
    expect(Object.keys(toolEventVisuals)).toHaveLength(17);
    expect(toolEventVisuals.file_read.label).toBe("Read");
    expect(toolEventVisuals.shell_command.label).toBe("Run");
    expect(toolEventVisuals.git_commit.label).toBe("Git commit");
  });

  it("routes tool visuals only from the typed presentation event", () => {
    const visual = traceEventVisual(event({
      title: "misleading title",
      data: {
        presentation: {
          v: 2,
          event_type: "file_read",
          family: "file",
          operation: "read",
          confidence: "explicit",
          matched_by: "test",
        },
      },
    }));
    expect(visual.label).toBe("Read");
  });

  it("keeps approval and failure states visibly distinct", () => {
    expect(traceEventVisual(event({ kind: "approval", approval_kind: "pending" })).label).toBe("Approval");
    expect(traceEventVisual(event({ phase: "prompt_failed" })).label).toBe("Failed");
  });
});
