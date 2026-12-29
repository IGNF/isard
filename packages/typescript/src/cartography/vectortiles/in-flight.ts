/** The tasks the engine started and has not had the answer of, by the number it gave each: aborted if it cancels one
 * (`companions.ts`, a vector layer's tiles; `models.ts`, what is placed in them) */
export class InFlight {
  private readonly tasks = new Map<number, AbortController>();

  /** A task started, in place of the one of the same number */
  start(id: number): AbortController {
    const controller = new AbortController();

    this.abort(id);
    this.tasks.set(id, controller);

    return controller;
  }

  /** Forgets a task that ended, unless another took its number */
  ended(id: number, controller: AbortController): void {
    if (this.tasks.get(id) === controller) this.tasks.delete(id);
  }

  abort(id: number): void {
    this.tasks.get(id)?.abort();
    this.tasks.delete(id);
  }

  abortAll(): void {
    this.tasks.forEach((controller) => {
      controller.abort();
    });
    this.tasks.clear();
  }
}
