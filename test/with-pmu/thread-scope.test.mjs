import assert from "node:assert/strict";
import { once } from "node:events";
import { test } from "node:test";
import { Worker } from "node:worker_threads";

import { countNearMedian } from "../support/count-statistics.mjs";
import { counterApi, needsPmu } from "../support/pmu-gate.mjs";

const { openCounter, runCalibrationSpin, CounterUsageError } = counterApi;

function countSpin(counter, iterations) {
  counter.start();
  runCalibrationSpin(iterations);
  return counter.stop();
}

test("repeats the same native spin to within 0.01%", needsPmu, () => {
  using counter = openCounter({ scope: "thread" });
  for (let warmup = 0; warmup < 200; warmup++) countSpin(counter, 1_000);
  const counts = Array.from({ length: 20 }, () => countSpin(counter, 1_000_000).instructions);
  const near = countNearMedian(counts, 700);
  assert.ok(near >= 18, `${near} of 20 near the median: ${counts}`);
});

test("adds a small constant overhead to an empty region", needsPmu, () => {
  using counter = openCounter({ scope: "thread" });
  for (let warmup = 0; warmup < 2_000; warmup++) countSpin(counter, 0);
  const counts = Array.from({ length: 1_000 }, () => countSpin(counter, 0).instructions);
  const near = countNearMedian(counts, 64);
  assert.ok(Math.max(...counts) < 20_000, `overhead ${Math.max(...counts)} instructions`);
  assert.ok(near >= 990, `${near} of 1000 near the median`);
});

test("returns clean readings with matching times", needsPmu, () => {
  using counter = openCounter({ scope: "thread" });
  const reading = countSpin(counter, 1_000_000);
  assert.equal(reading.multiplexed, false);
  assert.equal(reading.timeEnabledNs, reading.timeRunningNs);
  assert.ok(reading.instructions > 1_000_000);
});

test("reads without stopping and freezes on stop", needsPmu, () => {
  using counter = openCounter({ scope: "thread" });
  counter.start();
  runCalibrationSpin(100_000);
  const first = counter.read().instructions;
  runCalibrationSpin(100_000);
  const second = counter.read().instructions;
  assert.ok(second > first);
  const stopped = counter.stop();
  runCalibrationSpin(100_000);
  assert.deepEqual(counter.read(), stopped);
  assert.deepEqual(counter.stop(), stopped);
});

test("rejects reads before start and after close", needsPmu, () => {
  const counter = openCounter({ scope: "thread" });
  assert.throws(
    () => counter.read(),
    (error) => error instanceof CounterUsageError && error.code === "not-started",
  );
  counter.close();
  assert.throws(
    () => counter.start(),
    (error) => error instanceof CounterUsageError && error.code === "closed",
  );
});

test("excludes other threads from a thread counter", needsPmu, async () => {
  using counter = openCounter({ scope: "thread" });
  const solo = countSpin(counter, 20_000_000).instructions;
  counter.start();
  const worker = new Worker(
    `const { runCalibrationSpin } = require(${JSON.stringify(resolveIndexPath())}); runCalibrationSpin(20_000_000)`,
    { eval: true },
  );
  await once(worker, "exit");
  const reading = counter.stop();
  assert.ok(reading.instructions < solo / 2, `main ${reading.instructions} vs solo ${solo}`);
});

function resolveIndexPath() {
  return new URL("../../index.js", import.meta.url).pathname;
}
