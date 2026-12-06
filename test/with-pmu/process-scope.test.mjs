import assert from "node:assert/strict";
import { once } from "node:events";
import { test } from "node:test";

import { startCountingWorker } from "../support/fixed-workload.mjs";
import { counterApi, needsPmu } from "../support/pmu-gate.mjs";
import { runSpinTarget } from "../support/spin-target.mjs";

const { openCounter } = counterApi;
const WORKLOAD_ITERATIONS = 20_000_000;

test("counts a worker thread created after opening", needsPmu, async () => {
  using counter = openCounter({ scope: "process" });
  counter.start();
  const { ownCount, exited } = startCountingWorker(WORKLOAD_ITERATIONS);
  const workerOwn = await ownCount;
  await exited;
  const reading = counter.stop();
  assert.equal(reading.multiplexed, false);
  assert.ok(
    reading.instructions >= workerOwn,
    `process ${reading.instructions} < worker ${workerOwn}`,
  );
});

test("counts a worker thread that existed before opening", needsPmu, async () => {
  const { worker, ownCount, exited } = startCountingWorker(WORKLOAD_ITERATIONS, {
    waitForMessage: true,
  });
  await once(worker, "online");
  await new Promise((resolve) => setTimeout(resolve, 200));
  using counter = openCounter({ scope: "process" });
  counter.start();
  worker.postMessage("go");
  const workerOwn = await ownCount;
  await exited;
  const reading = counter.stop();
  assert.ok(
    reading.instructions >= workerOwn,
    `process ${reading.instructions} < worker ${workerOwn}`,
  );
});

async function countSpinTargetChild(children) {
  using counter = openCounter({ scope: "process", children });
  counter.start();
  const { code, own } = await runSpinTarget(WORKLOAD_ITERATIONS);
  const reading = counter.stop();
  assert.equal(code, 0);
  return { counted: reading.instructions, own };
}

test("follows child processes by default", needsPmu, async () => {
  const { counted, own } = await countSpinTargetChild(true);
  assert.ok(counted >= own, `counted ${counted} < child ${own}`);
});

test("ignores child processes when children is false", needsPmu, async () => {
  const { counted, own } = await countSpinTargetChild(false);
  assert.ok(counted < own / 2, `counted ${counted} vs child ${own}`);
});
