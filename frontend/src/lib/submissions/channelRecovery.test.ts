import { beforeEach, expect, test, vi } from "vitest";
import type { PendingSubmission } from "./types";

const client = vi.hoisted(() => ({
  pending: vi.fn(), recover: vi.fn(), subscribe: vi.fn(() => () => {}),
  scope: vi.fn(() => ({ server: "https://cheers.test/api/v1/", account: "viewer", channel: "channel" })),
}));
vi.mock("./applicationSubmissions", () => ({
  submissionClient: () => client, submissionActive: () => false,
  onSubmissionConfirmed: () => () => {}, publishConfirmation: vi.fn(),
}));
import { ChannelRecovery } from "./channelRecovery";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}
const saved: PendingSubmission = {
  version: 1, scope: { server: "https://cheers.test/api/v1/", account: "viewer", channel: "channel" },
  id: "01900000-0000-7000-8000-000000000001", request: "{}", draft: "Original instruction",
};
beforeEach(() => { vi.clearAllMocks(); client.pending.mockReset(); client.recover.mockResolvedValue(undefined); });

test("reconnect during the initial read still checks the saved original ID", async () => {
  const first = deferred<PendingSubmission>(); const reconnect = deferred<PendingSubmission>();
  client.pending.mockReturnValueOnce(first.promise).mockReturnValueOnce(reconnect.promise).mockResolvedValue(saved);
  const recovery = new ChannelRecovery("channel"); const stop = recovery.start();
  try {
    recovery.reconnect();
    first.resolve(saved);
    await Promise.resolve(); await Promise.resolve();
    reconnect.resolve(saved);
    await vi.waitFor(() => expect(client.recover).toHaveBeenCalledWith("channel", { reviewed: false, expectedID: saved.id }));
    expect(client.recover).toHaveBeenCalledTimes(1);
  } finally { stop(); }
});

test("leaving during the initial read never starts recovery", async () => {
  const first = deferred<PendingSubmission>(); client.pending.mockReturnValueOnce(first.promise);
  const recovery = new ChannelRecovery("channel"); const stop = recovery.start(); stop(); first.resolve(saved);
  await Promise.resolve(); await Promise.resolve();
  expect(client.recover).not.toHaveBeenCalled();
});
