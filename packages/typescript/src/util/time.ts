/** The times the page gives: a `Date`, milliseconds since 1970, or the text a JSON description holds of a `Date` */

/** The time `option` is given, milliseconds since 1970; an error naming the option for what is not a date */
export const timeMs = (option: string, time: Date | number | string): number => {
  const ms = new Date(time).getTime();

  if (Number.isNaN(ms)) throw new Error(`isard: ${option}: "${time}" is not a date`);

  return ms;
};
