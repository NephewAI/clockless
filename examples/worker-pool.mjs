// Counts work a pool of worker threads does for the main thread. A thread counter only sees
// the main thread waiting; a process counter sees every thread, including workers started
// after it opened.
import { Worker } from "node:worker_threads";

import { openCounter } from "clockless";

const WORKER_SOURCE = `
  const { parentPort, workerData } = require("node:worker_threads");
  const { createHash } = require("node:crypto");
  let digest = workerData.seed;
  for (let round = 0; round < 20_000; round++) {
    digest = createHash("sha256").update(digest).digest("hex");
  }
  parentPort.postMessage(digest);
`;

function hashInWorkers(count) {
  return Promise.all(
    Array.from({ length: count }, (_, index) => {
      const worker = new Worker(WORKER_SOURCE, {
        eval: true,
        workerData: { seed: `job-${index}` },
      });
      return new Promise((resolve, reject) => {
        worker.once("message", resolve);
        worker.once("error", reject);
      });
    }),
  );
}

using mainThread = openCounter({ scope: "thread" });
using wholeProcess = openCounter({ scope: "process" });

mainThread.start();
wholeProcess.start();
await hashInWorkers(4);
const threadReading = mainThread.stop();
const processReading = wholeProcess.stop();

console.log(`main thread only: ${threadReading.instructions.toLocaleString()} instructions`);
console.log(`whole process:    ${processReading.instructions.toLocaleString()} instructions`);
