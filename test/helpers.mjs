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

/** Spawns the spin helper and resolves with its pid once it logs that it is ready. */
export function spawnSpin(iterations) {
  const child = spawn(readSpinPath(), [String(iterations)], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout });
  const events = [];
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const ready = new Promise((resolve, reject) => {
    lines.on("line", (line) => {
      const event = JSON.parse(line);
      events.push(event);
      if (event.message === "ready") resolve(event.pid);
    });
    child.on("error", reject);
  });
  return { child, ready, exited, events };
}

/** Parses spin's JSON log lines. */
export function parseSpinEvents(stdout) {
  return stdout
    .toString()
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
}

/** The instruction count spin logged for its own spin. */
export function readOwnCount(events) {
  return events.find((event) => event.message === "counted").instructions;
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
