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
  /** Closes the perf fds. */
  close(): void;
  [Symbol.dispose](): void;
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

/** Counting isn't possible: `code` says where it failed, the message says why. */
export class CounterOpenError extends Error {
  readonly code: "not-linux" | "addon-missing" | "open-failed";
  /** The OS error, e.g. `EACCES`, when `perf_event_open` failed. */
  readonly errno?: string;
}

export class MultiplexedReadError extends Error {
  readonly reading: CounterReading;
}

export class CounterUsageError extends Error {
  readonly code:
    | "invalid-scope"
    | "not-started"
    | "closed"
    | "wrong-thread"
    | "read-failed"
    | "precision";
}
