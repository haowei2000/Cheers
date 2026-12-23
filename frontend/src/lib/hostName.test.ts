import { describe, expect, it } from "vitest";
import { hostDisplayName } from "./hostName";

describe("hostDisplayName", () => {
  it("preserves real names and replaces legacy placeholders with a stable identity", () => {
    expect(hostDisplayName("Studio Mac", "12345678-0000", true)).toBe("Studio Mac");
    expect(hostDisplayName("Unnamed terminal", "12345678-0000", true)).toBe("Pending host 12345678");
    expect(hostDisplayName("Unknown", "12345678-0000")).toBe("Host 12345678");
  });
});
