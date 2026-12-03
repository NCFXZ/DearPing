/** One command at a time; failed native writes always release the UI for retry. */
export function createAsyncActionRunner() {
  let pending = false;
  return async (
    action: () => Promise<void>,
    handlers: { onBusy: (busy: boolean) => void; onError: (error: unknown) => void },
  ): Promise<boolean> => {
    if (pending) return false;
    pending = true;
    handlers.onBusy(true);
    try { await action(); return true; }
    catch (error) { handlers.onError(error); return false; }
    finally { pending = false; handlers.onBusy(false); }
  };
}
