/** Runs `task` one at a time. Requests made while it runs collapse into a single further run, so a burst of events costs at most two runs. */
export function coalesced(task: () => Promise<unknown>, report: (error: unknown) => void): () => void {
  let running = false,
    again = false;
  const run = async () => {
    running = true;
    try {
      do {
        again = false;
        await task();
      } while (again);
    } catch (error) {
      report(error);
    } finally {
      running = false;
      again = false;
    }
  };
  return () => {
    if (running) again = true;
    else void run();
  };
}
