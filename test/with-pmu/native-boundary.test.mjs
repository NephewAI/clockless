import assert from "node:assert/strict";
import { once } from "node:events";
import { test } from "node:test";
import { inspect } from "node:util";
import { Worker } from "node:worker_threads";

import { collectUntil, countPerfFds, loadNativeBinding } from "../support/native-boundary.mjs";
import { counterApi, needsPmu } from "../support/pmu-gate.mjs";
import { forEachRandomCase } from "../support/random-cases.mjs";

const { openCounter } = counterApi;
const indexPath = new URL("../../index.js", import.meta.url).pathname;
const [START, READ, STOP, CLOSE] = [0, 1, 2, 3];
const OPERATIONS = new Set([START, READ, STOP, CLOSE]);

/** Calls the raw counter function: undefined, or the error code it threw. */
function runRaw(run, ...args) {
  try {
    run(...args);
    return undefined;
  } catch (error) {
    return error.code ?? inspect(error);
  }
}

test(
  "refuses anything but 0 to 3 as an operation and leaves the counter as it was",
  needsPmu,
  () => {
    const binding = loadNativeBinding();
    forEachRandomCase(300, (random) => {
      const run = binding.openNativeCounter({ scope: "thread" });
      const argument = random.pick([random.number(), random.value()]);
      if (!OPERATIONS.has(argument)) {
        assert.equal(runRaw(run, argument), "unknown-operation", inspect(argument));
        assert.equal(runRaw(run, READ), "not-started", `after ${inspect(argument)}`);
      }
      assert.equal(runRaw(run), "unknown-operation");
      runRaw(run, CLOSE);
    });
  },
);

test("matches a model of the native counter function under any operations", needsPmu, () => {
  const binding = loadNativeBinding();
  forEachRandomCase(100, (random) => {
    const run = binding.openNativeCounter({ scope: "thread" });
    let phase = "idle";
    let lastCount = 0;
    let frozen;
    const history = [];

    for (let step = 0; step < 40; step++) {
      const operation = random.pick([START, READ, READ, STOP, START, CLOSE, 7, -1, 1.5, NaN]);
      history.push(operation);
      const code = runRaw(run, operation);
      const slots = [...binding.reading];
      const where = `after ${history.join(", ")}`;

      if (!OPERATIONS.has(operation)) {
        assert.equal(code, "unknown-operation", where);
      } else if (operation === CLOSE) {
        assert.equal(code, undefined, where);
        phase = "closed";
      } else if (phase === "closed") {
        assert.equal(code, "closed", where);
      } else if (operation === START) {
        assert.equal(code, undefined, where);
        [phase, lastCount, frozen] = ["running", 0, undefined];
      } else if (phase === "idle") {
        assert.equal(code, "not-started", where);
      } else if (phase === "stopped") {
        assert.equal(code, undefined, where);
        assert.deepEqual(slots, frozen, where);
      } else {
        assert.equal(code, undefined, where);
        assert.ok(slots[0] >= lastCount, `count went from ${lastCount} to ${slots[0]} ${where}`);
        assert.ok(slots[1] >= slots[2] - 1e6 && slots[0] >= 0, where);
        lastCount = slots[0];
        if (operation === STOP) [phase, frozen] = ["stopped", slots];
      }
    }
    runRaw(run, CLOSE);
  });
});

test(
  "closes counters that are dropped without close() once they're collected",
  needsPmu,
  async () => {
    const before = countPerfFds();
    (() => {
      for (let index = 0; index < 200; index++) openCounter({ scope: "thread" }).start();
    })();
    assert.ok(countPerfFds() >= before + 200);
    const closed = await collectUntil(() => countPerfFds() === before);
    assert.ok(closed, `${countPerfFds()} perf fds still open, ${before} before`);
  },
);

/** Runs `source` in a worker with `indexPath` and `workerData`, resolving its first message. */
function runWorker(source, workerData) {
  const worker = new Worker(
    `const { parentPort, workerData } = require("node:worker_threads");
     const { openCounter } = require(${JSON.stringify(indexPath)});
     ${source}`,
    { eval: true, workerData },
  );
  return { worker, message: once(worker, "message").then(([message]) => message) };
}

// Loads the addon, says so, and only opens its counter once told to, after every worker loaded.
const SPINNING_WORKER = `
  openCounter({ scope: "thread" }).close();
  parentPort.postMessage("loaded");
  parentPort.once("message", run);
  function spin(iterations) {
    let accumulator = 0;
    for (let index = 0; index < iterations; index++) accumulator = (Math.imul(accumulator, 31) + index) | 0;
    return accumulator;
  }
  function run() {
    const counter = openCounter({ scope: "thread" }, { allowMultiplexed: true });
    const strays = [];
    const deadline = Date.now() + 1_500;
    while (Date.now() < deadline) {
      counter.start();
      spin(workerData.iterations);
      const { instructions } = counter.stop();
      if (instructions < workerData.min || instructions > workerData.max) strays.push(instructions);
    }
    counter.close();
    parentPort.postMessage(strays);
  }
`;

test("keeps each worker's readings to itself", needsPmu, async () => {
  // JIT and GC work can land in a small region, but only the large worker reaches 2 million.
  const small = runWorker(SPINNING_WORKER, { iterations: 10, min: 1, max: 1_500_000 });
  const large = runWorker(SPINNING_WORKER, { iterations: 2_000_000, min: 2_000_000, max: 1e10 });
  await Promise.all([small.message, large.message]);
  const strays = [small, large].map(({ worker }) => once(worker, "message"));
  for (const { worker } of [small, large]) worker.postMessage("open");
  const [[smallStrays], [largeStrays]] = await Promise.all(strays);
  assert.deepEqual(smallStrays, [], "the small worker saw another worker's readings");
  assert.deepEqual(largeStrays, [], "the large worker saw another worker's readings");
});

test("closes a worker's open counters when it exits", needsPmu, async () => {
  const before = countPerfFds();
  const { worker, message } = runWorker(`
    globalThis.kept = Array.from({ length: 50 }, () => openCounter({ scope: "thread" }));
    for (const counter of globalThis.kept) counter.start();
    parentPort.postMessage("opened");
    setInterval(() => {}, 1_000);
  `);
  await message;
  assert.ok(countPerfFds() >= before + 50);
  await worker.terminate();
  const closed = await collectUntil(() => countPerfFds() === before);
  assert.ok(closed, `${countPerfFds()} perf fds still open, ${before} before`);
});
