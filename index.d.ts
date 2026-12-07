/// <reference lib="esnext.disposable" />

/**
 * Opens a counter. Throws `CounterOpenError` if counting isn't possible here, with the OS's
 * reason in its message. Thread counters must be used from the thread that opened them.
 */
export function openCounter(scope: CounterScope, options?: CounterOptions): InstructionCounter;

export class InstructionCounter {
  private constructor();
  /** Takes the baseline. Counting itself runs from open. */
  start(): void;
  /** Instructions since `start()`; after `stop()`, the frozen final reading. */
  read(): CounterReading;
  /** Freezes and returns the reading since `start()`. */
  stop(): CounterReading;
  /**
   * Runs `work` between `start()` and `stop()`, returning its result and reading. Throws
   * `CounterUsageError` `async-work` if `work` returns a promise; use `measureAsync` for that.
   */
  measure<T>(work: () => T): CounterMeasurement<T>;
  /**
   * The same for async work. Everything the counted thread or process runs until `work` settles is
   * counted, other callbacks included, so it's exact only when nothing else runs alongside.
   */
  measureAsync<T>(work: () => T | PromiseLike<T>): Promise<CounterMeasurement<Awaited<T>>>;
  /** Closes the perf fds. */
  close(): void;
  [Symbol.dispose](): void;
}

/** What `measure` and `measureAsync` return. */
export interface CounterMeasurement<T> {
  result: T;
  reading: CounterReading;
}

/** What to count. `children` (default true) also follows processes forked after opening. */
export type CounterScope =
  | { scope: "thread" }
  | { scope: "process"; children?: boolean }
  | { scope: "pid"; pid: number; children?: boolean };

export interface CounterOptions {
  /** Return multiplexed readings flagged instead of throwing `MultiplexedReadError`. */
  allowMultiplexed?: boolean;
}

/** Retired user-space instructions since `start()`, with the PMU times behind them. */
export interface CounterReading {
  instructions: number;
  timeEnabledNs: number;
  timeRunningNs: number;
  /** True when `timeRunningNs !== timeEnabledNs`: the count is incomplete. */
  multiplexed: boolean;
}

/**
 * Counting isn't possible here. `code` is the OS errno name when the kernel refused (e.g.
 * `EPERM`, `ESRCH`, `ENOENT`), like Node's own errors, or one of ours.
 */
export class CounterOpenError extends Error {
  readonly code: "not-linux" | "addon-missing" | "unstable-threads" | (string & {});
}

export class MultiplexedReadError extends Error {
  readonly reading: CounterReading;
}

export class CounterUsageError extends Error {
  readonly code:
    | "invalid-scope"
    | "not-started"
    | "closed"
    | "busy"
    | "async-work"
    | "wrong-thread"
    | "invalid-reading"
    | "precision"
    | (string & {});
}
