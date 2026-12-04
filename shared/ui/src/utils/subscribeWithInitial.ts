type Unsubscribe = () => void;
type Subscribe<T> = (receive: (value: T) => void) => Promise<Unsubscribe>;

/** Register events before reading initial state; late reads cannot undo a newer event. */
export function subscribeWithInitial<T>(
  subscriptions: Subscribe<T>[],
  load: () => Promise<T>,
  receive: (value: T) => void,
  failed: (error: unknown) => void = () => {},
  retryInitialMs?: number,
): Unsubscribe {
  let disposed = false, revision = 0;
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  const cleanups = new Set<Unsubscribe>();
  const report = (error: unknown) => { if (!disposed) failed(error); };
  const emit = (value: T) => {
    if (!disposed) {
      clearTimeout(retryTimer);
      revision++;
      receive(value);
    }
  };
  const registered = subscriptions.map(async subscribe => {
    try {
      const cleanup = await subscribe(emit);
      if (disposed) cleanup(); else cleanups.add(cleanup);
    } catch (error) { report(error); }
  });
  const loadInitial = async () => {
    if (disposed) return;
    const initialRevision = revision;
    try {
      const initial = await load();
      if (!disposed && revision === initialRevision) receive(initial);
    } catch (error) {
      report(error);
      if (!disposed && revision === 0 && retryInitialMs !== undefined) {
        retryTimer = setTimeout(() => void loadInitial(), retryInitialMs);
      }
    }
  };
  void Promise.all(registered).then(loadInitial);
  return () => {
    disposed = true;
    clearTimeout(retryTimer);
    for (const cleanup of cleanups) cleanup();
    cleanups.clear();
  };
}
