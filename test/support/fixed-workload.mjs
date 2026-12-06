// A fixed JS workload for the counters to measure, and a worker thread that measures its own run.
import { once } from "node:events";
import { Worker } from "node:worker_threads";

const indexPath = new URL("../../index.js", import.meta.url).pathname;

/** An integer loop whose instruction count, once V8 has optimised it, depends only on `iterations`. */
export function runFixedWorkload(iterations) {
  let accumulator = 0;
  for (let index = 0; index < iterations; index++) {
    accumulator = (Math.imul(accumulator, 31) + index) | 0;
  }
  return accumulator;
}

/**
 * Starts a worker thread that runs the workload and counts it in-thread. Each thread has its own
 * JIT state, so `ownCount` is the only fair comparison for its instructions. With `waitForMessage`
 * it runs only after `worker.postMessage(...)`.
 */
export function startCountingWorker(iterations, { waitForMessage = false } = {}) {
  const source = `
    const { parentPort } = require("node:worker_threads");
    const { openCounter } = require(${JSON.stringify(indexPath)});
    ${runFixedWorkload}
    function run() {
      const counter = openCounter({ scope: "thread" });
      counter.start();
      runFixedWorkload(${iterations});
      parentPort.postMessage(counter.stop().instructions);
      counter.close();
    }
    ${waitForMessage ? `parentPort.once("message", run);` : "run();"}
  `;
  const worker = new Worker(source, { eval: true });
  const ownCount = once(worker, "message").then(([instructions]) => instructions);
  return { worker, ownCount, exited: once(worker, "exit") };
}
