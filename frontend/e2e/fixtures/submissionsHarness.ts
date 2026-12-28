import { encodeTextSubmission } from "../../src/api/messageSubmissionContract";
import { SubmissionOutbox, newSubmissionID } from "../../src/lib/submissions/submissionOutbox";
import { IndexedDBSubmissionStore } from "../../src/lib/submissions/indexedDBStore";
import { BrowserSubmissions } from "../../src/lib/submissions/browserSubmissions";
import { useAuthStore } from "../../src/stores/authStore";
import { setServerBase } from "../../src/lib/serverConfig";
import type { SubmissionScope } from "../../src/lib/submissions/types";

const scope: SubmissionScope = { server: `${location.origin}/cheers/api/v1/`, account: "viewer", channel: "channel" };
const messageID = "00000000-0000-4000-8000-000000000001";
const receipt = (id: string) => JSON.stringify({ submission_id: id, message_id: messageID, submission_status: "COMMITTED", accepted_at: "2026-12-28T00:00:00Z" });
const store = new IndexedDBSubmissionStore();
const outbox = new SubmissionOutbox(store);
let api: BrowserSubmissions;
let unblock: (() => void) | undefined;
let hints = 0;
let outcome: string | undefined;
let entered = false;
let posts = 0;
let lookups = 0;
let acknowledgementAbort: AbortController | undefined;
let acknowledgementOutcome: string | undefined;
function attach() { api = new BrowserSubmissions(outbox); }
function login(account = "viewer", token = "access-1") {
  useAuthStore.getState().setAuth({ user_id: account, username: account, display_name: account, role: "member" }, token);
  attach();
}
login();
const unsubscribe = outbox.subscribe(() => { hints++; });

export const harness = {
  login, attach, scope, messageID,
  receipt,
  server: setServerBase,
  status: () => ({ hints, outcome, entered, posts, lookups }),
  pending: () => api.pending(scope.channel),
  rawPending: (target = scope) => outbox.pending(target),
  send: (text = "Hello") => api.sendText(scope.channel, text),
  recover: () => api.recover(scope.channel),
  startSend: (text = "Hello") => { outcome = undefined; void api.sendText(scope.channel, text).then(() => { outcome = "committed"; }, (error) => { outcome = error.message; }); },
  startBlocked: () => {
    outcome = undefined;
    void outbox.send({ scope, draft: "  Hello  ", request: encodeTextSubmission(newSubmissionID(), "Hello") }, {
      submit: async (value) => { entered = true; posts++; await new Promise<void>((resolve) => { unblock = resolve; }); return receipt(value.id); },
      lookup: async (value) => { lookups++; return receipt(value.id); },
    }).then(() => { outcome = "committed"; }, (error) => { outcome = error.message; });
  },
  startHeldLookup: () => {
    entered = false;
    void outbox.recover(scope, {
      submit: async () => { throw new Error("A cached commit must never be resubmitted"); },
      lookup: async (value) => { entered = true; await new Promise<void>((resolve) => { unblock = resolve; }); return receipt(value.id); },
    }).catch((error) => { outcome = error.message; });
  },
  queueAcknowledgement: (id: string) => {
    acknowledgementAbort = new AbortController(); acknowledgementOutcome = undefined;
    void outbox.acknowledge(scope, id, { signal: acknowledgementAbort.signal, assertCurrent() {} })
      .then(() => { acknowledgementOutcome = "acknowledged"; }, (error) => { acknowledgementOutcome = error.name; });
  },
  abortAcknowledgement: () => acknowledgementAbort?.abort(),
  acknowledgementOutcome: () => acknowledgementOutcome,
  release: () => unblock?.(),
  coreSend: (target = scope, text = "Hello") => outbox.send({ scope: target, draft: text, request: encodeTextSubmission(newSubmissionID(), text) }, {
    submit: async (value) => { posts++; return receipt(value.id); }, lookup: async (value) => { lookups++; return receipt(value.id); },
  }),
  coreRecover: () => outbox.recover(scope, { submit: async (value) => { posts++; return receipt(value.id); }, lookup: async (value) => { lookups++; return receipt(value.id); } }),
  erase: () => outbox.eraseAccount(scope.server, scope.account),
  close: async () => { unsubscribe(); outbox.close(); await store.close(); },
};
declare global { interface Window { submissionHarness: typeof harness } }
window.submissionHarness = harness;
