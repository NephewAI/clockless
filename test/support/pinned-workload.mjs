// A fixed JS workload, run in a fresh Node process; prints the instructions it took in-thread.
import { createRequire } from "node:module";

const { openCounter } = createRequire(import.meta.url)("../../index.js");

function runFixedWorkload() {
  const records = [];
  for (let index = 0; index < 20_000; index++) {
    records.push({ id: index, name: `record-${index}`, tags: [index % 7, index % 11] });
  }
  const encoded = JSON.stringify(records);
  const decoded = JSON.parse(encoded);
  let checksum = 0;
  for (const record of decoded)
    checksum = (checksum * 31 + record.name.length + record.tags[0]) >>> 0;
  return checksum;
}

const counter = openCounter({ scope: "thread" });
counter.start();
runFixedWorkload();
process.stdout.write(`${counter.stop().instructions}\n`);
