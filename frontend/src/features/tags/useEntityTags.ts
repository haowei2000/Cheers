import { useEffect, useMemo, useState } from "react";
import { listTagsByTargets, type Tag } from "@/api/tags";
import { clientSessionGeneration } from "@/lib/clientSession";

const BATCH_LIMIT = 200;
const listeners = new Set<() => void>();
let cacheVersion = 0;
const tagCache = new Map<string, Tag[]>();
let cacheGeneration = clientSessionGeneration();

function syncSession(notify = true) {
  if (cacheGeneration === clientSessionGeneration()) return;
  cacheGeneration = clientSessionGeneration();
  tagCache.clear();
  if (notify) notifyListeners();
  else cacheVersion += 1;
}

if (typeof window !== "undefined") window.addEventListener("cheers:session-cleared", () => syncSession());

function notifyListeners() {
  cacheVersion += 1;
  for (const listener of listeners) listener();
}

/** Update the shared entity-tag cache immediately after attaching/detaching tags. */
export function setCachedEntityTags(targetUri: string, tags: Tag[]): void {
  syncSession();
  tagCache.set(targetUri, tags);
  notifyListeners();
}

/** Invalidate cached tags for one or more entities so mounted lists re-fetch. */
export function invalidateEntityTags(targetUris?: string[]): void {
  syncSession();
  if (!targetUris) {
    tagCache.clear();
  } else {
    for (const uri of targetUris) tagCache.delete(uri);
  }
  notifyListeners();
}

/**
 * Batch-load visible tags for a list of CheersUris without N+1 requests.
 * Returns a map from `target_uri` to its attached `Tag[]`.
 */
export function useEntityTags(targetUris: string[]): Record<string, Tag[]> {
  syncSession(false);
  const sessionGeneration = clientSessionGeneration();
  const key = useMemo(
    () => [...new Set(targetUris.filter(Boolean))].sort().join("\n"),
    [targetUris],
  );
  const [version, setVersion] = useState(cacheVersion);
  const [loadedTick, setLoadedTick] = useState(0);

  useEffect(() => {
    const listener = () => setVersion(cacheVersion);
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  useEffect(() => {
    if (!key) return;
    const missing = key.split("\n").filter((uri) => !tagCache.has(uri));
    if (missing.length === 0) return;
    let active = true;
    const requestGeneration = clientSessionGeneration();
    const chunks: string[][] = [];
    for (let i = 0; i < missing.length; i += BATCH_LIMIT) {
      chunks.push(missing.slice(i, i + BATCH_LIMIT));
    }
    Promise.all(chunks.map((chunk) => listTagsByTargets(chunk)))
      .then((results) => {
        if (!active || requestGeneration !== clientSessionGeneration()) return;
        for (let i = 0; i < chunks.length; i++) {
          const map = results[i] ?? {};
          for (const uri of chunks[i]) {
            tagCache.set(uri, map[uri] ?? []);
          }
        }
        setLoadedTick((tick) => tick + 1);
      })
      .catch(() => {
        // Keep previously cached tags usable if batch fetch fails.
      });
    return () => {
      active = false;
    };
  }, [key, version, sessionGeneration]);

  return useMemo(() => {
    if (!key) return {};
    const out: Record<string, Tag[]> = {};
    for (const uri of key.split("\n")) {
      const cached = tagCache.get(uri);
      if (cached && cached.length > 0) out[uri] = cached;
    }
    return out;
  }, [key, version, loadedTick, sessionGeneration]);
}
