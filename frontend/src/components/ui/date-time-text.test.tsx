import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DateTimeText, formatDateTime } from "./date-time-text";

describe("DateTimeText", () => {
  it("shows a concise local date and preserves the exact timestamp", () => {
    const html = renderToStaticMarkup(<DateTimeText value="2026-12-23T06:04:30Z" />);
    expect(html).toContain('<time dateTime="2026-12-23T06:04:30Z"');
    expect(html.match(/>([^<]*)<\/time>/)?.[1]).not.toMatch(/:\d{2}:\d{2}/);
    expect(formatDateTime("invalid")).toBe("Date unavailable");
  });
});
