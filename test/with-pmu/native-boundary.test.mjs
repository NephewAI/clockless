import assert from "node:assert/strict";
import { once } from "node:events";
import { test } from "node:test";
import { inspect } from "node:util";
import { Worker } from "node:worker_threads";

import { collectUntil, countPerfFds, loadNativeBinding } from "../support/native-boundary.mjs";
import { counterApi } from "../support/counter-api.mjs";
import { forEachRandomCase } from "../support/random-cases.mjs";

const { openCounter } = counterApi;
const indexPath = new URL("../../index.js", import.meta.url).pathname;
const OPERATIONS = ["start", "read", "stop", "close"];

/** Calls one of the raw counter functions: undefined, or the error code it threw. */
function runRaw(operation, ...args) {
  try {
    operation(...args);
    return undefined;
  } catch (error) {
    return error.code ?? inspect(error);
  }
}

test("ignores whatever the counter functions are called with", () => {
  const binding = loadNativeBinding();
  forEachRandomCase(300, (random) => {
    const counter = binding.openNativeCounter({ scope: "thread" });
    const junk = () => random.pick([[], [random.number()], [random.value(), random.value()]]);
    assert.equal(runRaw(counter.read, ...junk()), "not-started");
    assert.equal(runRaw(counter.start, ...junk()), undefined);
    assert.equal(runRaw(counter.read, ...junk()), undefined);
    runRaw(counter.close, ...junk());
    assert.equal(runRaw(counter.start), "closed");
  });
});

test("holds each function's owner where JavaScript can't remove or replace it", () => {
  const binding = loadNativeBinding();
  const counter = binding.openNativeCounter({ scope: "thread" });
  for (const name of OPERATIONS) {
    const operation = counter[name];
    const owner = operation.owner;
    assert.ok(owner !== undefined, name);
    assert.throws(() => delete operation.owner, TypeError, name);
    assert.throws(() => (operation.owner = "replaced"), TypeError, name);
    assert.throws(() => Object.defineProperty(operation, "owner", { value: 1 }), TypeError, name);
    assert.equal(operation.owner, owner, name);
  }
  counter.close();
});

test("keeps a counter alive while any one of its functions is", async () => {
  const binding = loadNativeBinding();
  const before = countPerfFds();
  const kept = OPERATIONS.map((name) => {
    const counter = binding.openNativeCounter({ scope: "thread" });
    counter.start();
    return counter[name];
  });
  await collectUntil(() => false, 300);
  assert.ok(countPerfFds() >= before + kept.length, "a kept function's counter was closed");
  for (const [index, operation] of kept.entries()) {
    assert.notEqual(runRaw(operation), "closed", OPERATIONS[index]);
  }
});

test("matches a model of the native counter functions under any operations", () => {
  const binding = loadNativeBinding();
  forEachRandomCase(100, (random) => {
    const counter = binding.openNativeCounter({ scope: "thread" });
    let phase = "idle";
    let lastCount = 0;
    let frozen;
    const history = [];

    for (let step = 0; step < 40; step++) {
      const operation = random.pick(["start", "read", "read", "stop", "start", "close"]);
      history.push(operation);
      const code = runRaw(counter[operation]);
      const slots = [...binding.reading];
      const where = `after ${history.join(", ")}`;

      if (operation === "close") {
        assert.equal(code, undefined, where);
        phase = "closed";
      } else if (phase === "closed") {
        assert.equal(code, "closed", where);
      } else if (operation === "start") {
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
        if (operation === "stop") [phase, frozen] = ["stopped", slots];
      }
    }
    counter.close();
  });
});

test("closes counters that are dropped without close() once they're collected", async () => {
  const before = countPerfFds();
  (() => {
    for (let index = 0; index < 200; index++) openCounter({ scope: "thread" }).start();
  })();
  assert.ok(countPerfFds() >= before + 200);
  const closed = await collectUntil(() => countPerfFds() <= before);
  assert.ok(closed, `${countPerfFds()} perf fds still open, ${before} before`);
});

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

test("keeps each worker's readings to itself", async () => {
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

test("closes a worker's open counters when it exits", async () => {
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
  const closed = await collectUntil(() => countPerfFds() <= before);
  assert.ok(closed, `${countPerfFds()} perf fds still open, ${before} before`);
});
