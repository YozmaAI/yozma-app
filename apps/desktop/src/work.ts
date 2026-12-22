import { useSyncExternalStore } from "react";

interface Work {
  /** What is being worked on; null when nothing is. */
  doing: string | null;
  /** What the last one failed with. */
  problem: unknown;
}

const IDLE: Work = { doing: null, problem: null };
const works = new Map<string, Work>();
const listeners = new Set<() => void>();

function set(key: string, work: Work) {
  works.set(key, work);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Work that goes on whatever page is open meanwhile: whoever comes back sees how it stands. One at a time for each key. */
export function useWork(key: string) {
  const work = useSyncExternalStore(subscribe, () => works.get(key) ?? IDLE);
  const run = async (doing: string, job: () => Promise<unknown>) => {
    if (works.get(key)?.doing != null) return;
    set(key, { doing, problem: null });
    try {
      await job();
      set(key, IDLE);
    } catch (problem) {
      set(key, { doing: null, problem });
    }
  };
  return { ...work, run };
}
