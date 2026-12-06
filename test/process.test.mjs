import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { once } from "node:events";
import { test } from "node:test";
import { Worker } from "node:worker_threads";

import { counterApi, needsPmu, parseSpinEvents, readOwnCount, readSpinPath } from "./helpers.mjs";

const { openCounter, runCalibrationSpin } = counterApi;
const indexPath = new URL("../index.js", import.meta.url).pathname;
const SPIN_ITERATIONS = 20_000_000;

function measureSoloSpin() {
  using counter = openCounter({ scope: "thread" });
  counter.start();
  runCalibrationSpin(SPIN_ITERATIONS);
  return counter.stop().instructions;
}

function startSpinWorker(waitForMessage) {
  const source = waitForMessage
    ? `const { parentPort } = require("node:worker_threads"); const { runCalibrationSpin } = require(${JSON.stringify(indexPath)}); parentPort.once("message", () => { runCalibrationSpin(${SPIN_ITERATIONS}); process.exit(0) })`
    : `const { runCalibrationSpin } = require(${JSON.stringify(indexPath)}); runCalibrationSpin(${SPIN_ITERATIONS})`;
  return new Worker(source, { eval: true });
}

test("counts a worker thread created after opening", needsPmu, async () => {
  const solo = measureSoloSpin();
  using counter = openCounter({ scope: "process" });
  counter.start();
  await once(startSpinWorker(false), "exit");
  const reading = counter.stop();
  assert.equal(reading.multiplexed, false);
  assert.ok(reading.instructions >= solo, `process ${reading.instructions} < solo ${solo}`);
});

test("counts a worker thread that existed before opening", needsPmu, async () => {
  const solo = measureSoloSpin();
  const worker = startSpinWorker(true);
  await once(worker, "online");
  await new Promise((resolve) => setTimeout(resolve, 200));
  using counter = openCounter({ scope: "process" });
  counter.start();
  worker.postMessage("go");
  await once(worker, "exit");
  const reading = counter.stop();
  assert.ok(reading.instructions >= solo, `process ${reading.instructions} < solo ${solo}`);
});

function countChildSpin(children) {
  using counter = openCounter({ scope: "process", children });
  counter.start();
  const result = spawnSync(readSpinPath(), [String(SPIN_ITERATIONS)], { input: "\n" });
  const reading = counter.stop();
  assert.equal(result.status, 0);
  const own = readOwnCount(parseSpinEvents(result.stdout));
  return { counted: reading.instructions, own };
}

test("follows child processes by default", needsPmu, () => {
  const { counted, own } = countChildSpin(true);
  assert.ok(counted >= own, `counted ${counted} < child ${own}`);
});

test("ignores child processes when children is false", needsPmu, () => {
  const { counted, own } = countChildSpin(false);
  assert.ok(counted < own / 2, `counted ${counted} vs child ${own}`);
});
