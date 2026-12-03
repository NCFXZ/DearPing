/** Serialize user patches; a failed write does not cancel later changes. */
export function createPreferenceQueue<T extends object, S extends { preferences: T }>(
  initial: T,
  write: (patch: Partial<T>) => Promise<S>,
) {
  let current = { ...initial }, observed = { ...initial };
  const revisions = new Map<keyof T, number>();
  let tail = Promise.resolve();
  return {
    observe(next: T) {
      for (const key of Object.keys(next) as (keyof T)[]) {
        if (!Object.is(next[key], observed[key]) && !Object.is(next[key], current[key])) {
          current[key] = next[key];
          revisions.set(key, (revisions.get(key) ?? 0) + 1);
        }
      }
      observed = { ...next };
    },
    save(patch: Partial<T>): Promise<S> {
      const requested = { ...patch };
      const job = tail.then(async () => {
        const started = new Map(revisions);
        // Send only changed fields. The core merges them under its state lock.
        const result = await write(requested);
        for (const key of Object.keys(result.preferences) as (keyof T)[]) {
          if (revisions.get(key) === started.get(key)) current[key] = result.preferences[key];
        }
        return { ...result, preferences: { ...current } };
      });
      tail = job.then(() => {}, () => {});
      return job;
    },
  };
}
