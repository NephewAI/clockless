// Benchmarks the calls a test runner makes around every test, to find and profile the hot path.
import { createRequire } from "node:module";
import { parseArgs } from "node:util";

const require = createRequire(import.meta.url);
const { openCounter } = require("../index.js");

// The multiplexing check runs either way; this only keeps a stray kernel time skew from aborting a run.
const BENCH_OPTIONS = { allowMultiplexed: true };

/** Each scenario opens what it needs and returns `runBatch(n)`, a tight loop of `n` operations. */
const SCENARIOS = {
  "native-call-floor": () => {
    const counter = openCounter({ scope: "thread" }, BENCH_OPTIONS);
    counter.close();
    return { runBatch: (n) => repeatClose(counter, n), close() {} };
  },
  "thread-start-stop": () => {
    const counter = openCounter({ scope: "thread" }, BENCH_OPTIONS);
    return { runBatch: (n) => repeatStartStop(counter, n), close: () => counter.close() };
  },
  "thread-read": () => {
    const counter = openCounter({ scope: "thread" }, BENCH_OPTIONS);
    counter.start();
    return { runBatch: (n) => repeatRead(counter, n), close: () => counter.close() };
  },
  "process-start-stop": () => {
    const counter = openCounter({ scope: "process" }, BENCH_OPTIONS);
    return { runBatch: (n) => repeatStartStop(counter, n), close: () => counter.close() };
  },
  "thread-open-close": () => ({ runBatch: repeatOpenClose, close() {} }),
};

function repeatClose(counter, n) {
  for (let index = 0; index < n; index++) counter.close();
}

function repeatStartStop(counter, n) {
  for (let index = 0; index < n; index++) {
    counter.start();
    counter.stop();
  }
}

function repeatRead(counter, n) {
  for (let index = 0; index < n; index++) counter.read();
}

function repeatOpenClose(n) {
  for (let index = 0; index < n; index++) openCounter({ scope: "thread" }).close();
}

const { values: options } = parseArgs({
  options: {
    scenario: { type: "string", multiple: true },
    samples: { type: "string", default: "30" },
    "batch-ms": { type: "string", default: "5" },
    json: { type: "boolean", default: false },
    profile: { type: "string" },
    seconds: { type: "string", default: "10" },
  },
});

if (options.profile) {
  runProfileLoop(options.profile, Number(options.seconds));
} else {
  const names = options.scenario ?? Object.keys(SCENARIOS);
  const results = names.map((name) =>
    measureScenario(name, Number(options.samples), Number(options["batch-ms"])),
  );
  console.log(options.json ? JSON.stringify(results, null, 2) : formatTable(results));
}

/** Loops one scenario with nothing else running, so a profiler sees only its hot path. */
function runProfileLoop(name, seconds) {
  const scenario = openScenario(name);
  const batchSize = calibrateBatchSize(scenario, 5);
  const deadline = process.hrtime.bigint() + BigInt(Math.round(seconds * 1e9));
  let operations = 0;
  while (process.hrtime.bigint() < deadline) {
    scenario.runBatch(batchSize);
    operations += batchSize;
  }
  scenario.close();
  console.error(`${name}: ${operations} operations in ${seconds} s`);
}

/**
 * Times `samples` batches of the scenario. A second thread counter wraps each batch to count
 * its user-space instructions, with the wrapper's own cost measured on empty batches and removed.
 */
function measureScenario(name, samples, batchMs) {
  const scenario = openScenario(name);
  const meter = openCounter({ scope: "thread" });
  const batchSize = calibrateBatchSize(scenario, batchMs);
  const meterOverhead = median(
    Array.from({ length: 200 }, () => meterBatch(meter, scenario, 0).instructions),
  );

  const nanoseconds = [];
  const instructions = [];
  for (let sample = 0; sample < samples; sample++) {
    const batch = meterBatch(meter, scenario, batchSize);
    nanoseconds.push(batch.nanoseconds / batchSize);
    instructions.push((batch.instructions - meterOverhead) / batchSize);
  }
  meter.close();
  scenario.close();

  return {
    scenario: name,
    batchSize,
    samples,
    nanosecondsPerOperation: summarize(nanoseconds),
    instructionsPerOperation: summarize(instructions),
  };
}

function meterBatch(meter, scenario, batchSize) {
  const started = process.hrtime.bigint();
  meter.start();
  scenario.runBatch(batchSize);
  const { instructions } = meter.stop();
  return { instructions, nanoseconds: Number(process.hrtime.bigint() - started) };
}

function openScenario(name) {
  const open = SCENARIOS[name];
  if (!open) {
    throw new Error(
      `unknown scenario ${name}; expected one of ${Object.keys(SCENARIOS).join(", ")}`,
    );
  }
  return open();
}

/** Warms the scenario up until V8 has optimised it, then sizes a batch to take about `batchMs`. */
function calibrateBatchSize(scenario, batchMs) {
  let batchSize = 64;
  for (let round = 0; round < 20; round++) {
    const started = process.hrtime.bigint();
    scenario.runBatch(batchSize);
    const elapsedMs = Number(process.hrtime.bigint() - started) / 1e6;
    batchSize = Math.max(1, Math.round((batchSize * batchMs) / Math.max(elapsedMs, 0.001)));
  }
  return batchSize;
}

function summarize(values) {
  const sorted = [...values].sort((left, right) => left - right);
  const pick = (fraction) =>
    sorted[Math.min(sorted.length - 1, Math.floor(fraction * sorted.length))];
  return { p10: pick(0.1), median: pick(0.5), p90: pick(0.9) };
}

function median(values) {
  return summarize(values).median;
}

function formatTable(results) {
  const rows = results.map((result) => [
    result.scenario,
    formatRange(result.nanosecondsPerOperation, 0),
    formatRange(result.instructionsPerOperation, 0),
    String(result.batchSize),
  ]);
  const header = ["scenario", "ns/op (p10–p90)", "user instructions/op (p10–p90)", "batch"];
  const widths = header.map((title, column) =>
    Math.max(title.length, ...rows.map((row) => row[column].length)),
  );
  return [header, ...rows]
    .map((row) => row.map((cell, column) => cell.padEnd(widths[column])).join("  "))
    .join("\n");
}

function formatRange({ p10, median: middle, p90 }, digits) {
  return `${middle.toFixed(digits)} (${p10.toFixed(digits)}–${p90.toFixed(digits)})`;
}
