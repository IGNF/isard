/** Reports an error without throwing it here: the console shows it, as an uncaught one */
export const report = (error: unknown): void => {
  if (typeof reportError === 'function') reportError(error);
  else
    queueMicrotask(() => {
      throw error;
    });
};
