/** Keep autosave/Enter/blur writes ordered, coalescing only adjacent duplicates.
 * A -> B -> A must still persist the final A, even while the first A is pending. */
export function createDeviceNameQueue<T>(write: (name: string) => Promise<T>) {
  let tail = Promise.resolve(), pending = 0;
  let latestName: string | null = null, latestJob: Promise<T> | null = null;
  return {
    isPending: () => pending > 0,
    pendingName: () => pending > 0 ? latestName : null,
    whenIdle: () => tail,
    save(name: string): Promise<T> {
      if (pending > 0 && name === latestName && latestJob) return latestJob;
      pending++;
      latestName = name;
      const job = tail.then(() => write(name)).finally(() => { pending--; });
      latestJob = job;
      tail = job.then(() => {}, () => {});
      return job;
    },
  };
}
