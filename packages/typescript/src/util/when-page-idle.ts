/** Runs `work` once the page is idle (`requestIdleCallback`, else a task of its own: Safari has none), off the work of a
 * frame */
export const whenPageIdle = (work: () => void): void => {
  const idle = (globalThis as { requestIdleCallback?: (work: () => void) => void }).requestIdleCallback;

  if (idle) idle(work);
  else setTimeout(work, 0);
};
