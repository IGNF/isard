/** The operators of MapLibre isard does not know, said once each in this thread, whichever style meets them: their
 * expressions give no value */

/** Operators already warned about */
const warned = new Set<string>();

/** Warns of the operators of a style's expressions that were not warned about yet (what a style compiled in Rust gives
 * as `unsupported()`) */
export const warnOfUnsupported = (operators: readonly string[]): void => {
  operators
    .filter((op) => !warned.has(op))
    .forEach((op) => {
      warned.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
};
