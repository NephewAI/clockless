import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";

import { measureSpread } from "../support/count-statistics.mjs";

const workload = new URL("../support/pinned-workload.mjs", import.meta.url).pathname;
const PINNED_FLAGS = [
  "--single-threaded",
  "--hash-seed=1",
  "--random-seed=1",
  "--max-semi-space-size=16",
  "--max-old-space-size=4096",
];

function countWorkloadRun() {
  const output = execFileSync(process.execPath, [...PINNED_FLAGS, workload], {
    env: { ...process.env, LANG: "C", TZ: "UTC" },
    encoding: "utf8",
  });
  assert.match(output, /^\d+\n$/, `the workload printed ${JSON.stringify(output)}`);
  return Number(output);
}

test("repeats a pinned JS workload to within 0.2%", () => {
  const counts = Array.from({ length: 5 }, countWorkloadRun);
  const spread = measureSpread(counts);
  assert.ok(spread.relative < 2e-3, JSON.stringify({ spread, counts }));
});
