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

export type UnavailableReason =
  | "not-linux"
  | "addon-missing"
  | "no-pmu"
  | "paranoid"
  | "seccomp"
  | "multiplexed"
  | "permission"
  | "resource-limit"
  | "unknown";

export type OpenFailureReason = UnavailableReason | "no-such-process";

export type CapabilityReport =
  | { available: true; hybrid: boolean; paranoid: number }
  | {
      available: false;
      reason: UnavailableReason;
      detail: string;
      paranoid?: number;
      errno?: string;
    };

/** Probes once (cached) whether this thread can count its own user-space instructions. */
export function checkCapability(): CapabilityReport;

/** Opens a counter. Thread counters must be used from the thread that opened them. */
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

export class CounterOpenError extends Error {
  readonly reason: OpenFailureReason;
  readonly errno?: string;
}

export class MultiplexedReadError extends Error {
  readonly reading: CounterReading;
}

export class WrongThreadError extends Error {}

export class CounterUsageError extends Error {
  readonly code: "invalid-scope" | "not-started" | "closed" | "read-failed" | "precision" | string;
}

/** @internal Fixed native workload used by the tests. */
export function runCalibrationSpin(iterations: number): number;
