/** The calls a WebAssembly module is running: at a trap its instance is made again, and the former one never ends them */
export class CallsInFlight {
  readonly #fails = new Set<(error: Error) => void>();

  /** The result of `call`, or the failure `failAll` gives it meanwhile */
  async run<T>(call: () => T | Promise<T>): Promise<T> {
    let fail: (error: Error) => void = () => undefined;

    try {
      return await new Promise<T>((resolve, reject) => {
        fail = reject;
        this.#fails.add(fail);
        // A call that throws at once rejects the promise too (a promise's executor)
        Promise.resolve(call()).then(resolve, reject);
      });
    } finally {
      this.#fails.delete(fail);
    }
  }

  failAll(message: string): void {
    const fails = [...this.#fails];

    this.#fails.clear();
    fails.forEach((fail) => {
      fail(new Error(message));
    });
  }
}
