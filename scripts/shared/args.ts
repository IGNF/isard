/**
 * The command line of a script, read the same way by all: names (`basic globe`), flags (`--headed`) and options
 * (`--size=1280x800`, everything after the first `=` its value, so that `--camera='{"zoom":1}'` stays whole).
 */
export interface Args {
  /** Every argument, as given */
  all: string[];
  /** The arguments that are not flags nor options: examples, steps, pages */
  named: string[];
  /** Whether `--<name>` was given */
  has: (name: string) => boolean;
  /** The value of `--<name>=<value>`, undefined when not given */
  option: (name: string) => string | undefined;
}

export const readArgs = (all: string[] = process.argv.slice(2)): Args => ({
  all,
  named: all.filter((a) => !a.startsWith('--')),
  has: (name) => all.includes(`--${name}`),
  option: (name) => all.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3),
});

/** A `<width>x<height>` option (`--size=1280x800`), `fallback` when not given or not two numbers */
export const sizeOption = (value: string | undefined, fallback: [number, number]): [number, number] => {
  const [width, height] = (value ?? '').split('x').map(Number);

  return width && height ? [width, height] : fallback;
};
