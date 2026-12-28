import { accountKey, scopeKey, validatePending, validateScope, SubmissionStateError, type PendingSubmission, type SubmissionScope, type SubmissionStore } from "./types";

export const SUBMISSION_DATABASE = "cheers.message-submissions";
const RECORDS = "pending";
const ACCOUNTS = "erased-accounts";

/** A dedicated DB; never enumerates or clears other Cheers/application storage. */
export class IndexedDBSubmissionStore implements SubmissionStore {
  private connection?: Promise<IDBDatabase>;
  constructor(private readonly factory: IDBFactory | undefined = globalThis.indexedDB) {}

  private open(): Promise<IDBDatabase> {
    if (!this.factory) return Promise.reject(new SubmissionStateError("Durable browser storage is unavailable. This send was not submitted."));
    if (!this.connection) {
      const attempt = new Promise<IDBDatabase>((resolve, reject) => {
        const request = this.factory!.open(SUBMISSION_DATABASE, 1);
        let blocked = false;
        request.onupgradeneeded = () => {
          const records = request.result.createObjectStore(RECORDS);
          records.createIndex("account", "account");
          request.result.createObjectStore(ACCOUNTS);
        };
        request.onerror = () => reject(new SubmissionStateError("Could not open pending-send storage. No new send was submitted."));
        request.onblocked = () => { blocked = true; reject(new SubmissionStateError("Another tab is blocking pending-send storage. Close it and retry.")); };
        request.onsuccess = () => {
          const database = request.result;
          if (blocked) { database.close(); return; }
          database.onversionchange = () => { database.close(); this.connection = undefined; };
          database.onclose = () => { this.connection = undefined; };
          resolve(database);
        };
      });
      this.connection = attempt;
      void attempt.catch(() => { if (this.connection === attempt) this.connection = undefined; });
    }
    return this.connection;
  }

  /** Resolve only after transaction commit; request success is not durability. */
  private async transaction<T>(mode: IDBTransactionMode, action: (transaction: IDBTransaction, done: (value: T) => void, fail: (error: Error) => void) => void): Promise<T> {
    const database = await this.open();
    return new Promise<T>((resolve, reject) => {
      const transaction = database.transaction([RECORDS, ACCOUNTS], mode, mode === "readwrite" ? { durability: "strict" } : undefined);
      let value: T;
      let failure: Error | undefined;
      transaction.oncomplete = () => resolve(value);
      transaction.onabort = () => reject(failure ?? new SubmissionStateError("Could not save this send in browser storage. Keep the original draft."));
      transaction.onerror = () => { /* onabort reports the transaction failure. */ };
      const fail = (error: Error) => { failure = error; transaction.abort(); };
      try { action(transaction, (result) => { value = result; }, fail); }
      catch (error) { fail(error instanceof Error ? error : new SubmissionStateError("Pending-send storage failed.")); }
    });
  }

  async read(scope: SubmissionScope): Promise<PendingSubmission | undefined> {
    validateScope(scope);
    const result = await this.transaction<{ account: string; value: PendingSubmission } | undefined>("readonly", (transaction, done) => {
      const request = transaction.objectStore(RECORDS).get(scopeKey(scope));
      request.onsuccess = () => done(request.result);
    });
    if (result === undefined) return undefined;
    if (!result || Object.keys(result).some((key) => !["account", "value"].includes(key)) || result.account !== accountKey(scope.server, scope.account)) throw new SubmissionStateError("The saved send belongs to another account.");
    return validatePending(result.value, scope);
  }

  async write(value: PendingSubmission): Promise<void> {
    validatePending(value, value.scope);
    await this.transaction<void>("readwrite", (transaction, done, fail) => {
      const owner = accountKey(value.scope.server, value.scope.account);
      const erased = transaction.objectStore(ACCOUNTS).get(owner);
      erased.onsuccess = () => {
        if (erased.result !== undefined) { fail(new SubmissionStateError("This account was deleted. Pending sends cannot resume.")); return; }
        transaction.objectStore(RECORDS).put({ account: owner, value }, scopeKey(value.scope));
        done();
      };
    });
  }

  async remove(scope: SubmissionScope, id: string): Promise<void> {
    validateScope(scope);
    await this.transaction<void>("readwrite", (transaction, done) => {
      const records = transaction.objectStore(RECORDS);
      const request = records.get(scopeKey(scope));
      request.onsuccess = () => {
        if (request.result?.value.id === id) records.delete(scopeKey(scope));
        done();
      };
    });
  }

  async eraseAccount(server: string, account: string): Promise<void> {
    validateScope({ server, account, channel: "erasure" });
    await this.transaction<void>("readwrite", (transaction, done) => {
      const owner = accountKey(server, account);
      transaction.objectStore(ACCOUNTS).put(true, owner);
      const cursor = transaction.objectStore(RECORDS).index("account").openKeyCursor(IDBKeyRange.only(owner));
      cursor.onsuccess = () => {
        if (cursor.result) { transaction.objectStore(RECORDS).delete(cursor.result.primaryKey); cursor.result.continue(); }
        else done();
      };
    });
  }

  async close(): Promise<void> {
    const pending = this.connection; this.connection = undefined;
    (await pending)?.close();
  }
}
