import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";

const require = createRequire(import.meta.url);

export const counterApi = require("../index.js");

const capability = counterApi.checkCapability();
const pmuSkipped = process.env.IC_SKIP_PMU === "1";

if (process.env.IC_REQUIRE_PMU === "1" && !capability.available) {
  throw new Error(`IC_REQUIRE_PMU=1 but counting is unavailable: ${JSON.stringify(capability)}`);
}

/** `test()` options that skip when no PMU is usable. */
export const needsPmu = {
  skip: pmuSkipped
    ? "IC_SKIP_PMU=1"
    : capability.available
      ? false
      : `no PMU: ${capability.reason}`,
};

export function readSpinPath() {
  const path = process.env.IC_SPIN_PATH;
  if (!path) throw new Error("IC_SPIN_PATH must point at the spin test binary");
  return path;
}

/**
 * Spawns the spin helper. `ready` resolves with its pid once its counter is open and it is
 * waiting; `start()` sends the signal that makes it spin.
 */
export function spawnSpin(iterations) {
  const child = spawn(readSpinPath(), [String(iterations)], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const lines = createInterface({ input: child.stdout });
  const events = [];
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const ready = new Promise((resolve, reject) => {
    lines.on("line", (line) => {
      const event = JSON.parse(line);
      events.push(event);
      if (typeof event.pid === "number") resolve(event.pid);
    });
    child.on("error", reject);
  });
  const start = () => child.kill("SIGUSR1");
  return { child, ready, start, exited, events };
}

/** Runs the spin helper to completion and returns its pid, exit code and own count. */
export async function runSpin(iterations) {
  const spin = spawnSpin(iterations);
  const pid = await spin.ready;
  spin.start();
  const code = await spin.exited;
  return { pid, code, own: readOwnCount(spin.events) };
}

/** The instruction count spin logged for its own spin. */
export function readOwnCount(events) {
  return events.find((event) => typeof event.instructions === "number").instructions;
}

export function measureSpread(values) {
  const max = Math.max(...values);
  const min = Math.min(...values);
  return { max, min, absolute: max - min, relative: (max - min) / min };
}

/** How many values lie within `tolerance` of the median; V8 tier-ups can shift a few readings. */
export function countNearMedian(values, tolerance) {
  const sorted = [...values].sort((a, b) => a - b);
  const median = sorted[Math.floor(sorted.length / 2)];
  return values.filter((value) => Math.abs(value - median) <= tolerance).length;
}
