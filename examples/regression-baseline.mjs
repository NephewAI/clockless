// Records instruction counts for named workloads, then fails when one grows past a tolerance:
// a performance check that's stable enough to run in CI.
//
//   node examples/regression-baseline.mjs --update   # record examples/baseline.json
//   node examples/regression-baseline.mjs            # compare against it; exit 1 on regression
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

import { openCounter } from "clockless";

// V8's background compiler and GC threads, and its random hash seeds, change JavaScript's
// instruction counts from one process to the next, so the script reruns itself without them.
const DETERMINISTIC_FLAGS = ["--single-threaded", "--hash-seed=1", "--random-seed=1"];
if (!DETERMINISTIC_FLAGS.every((flag) => process.execArgv.includes(flag))) {
  const rerun = [...DETERMINISTIC_FLAGS, ...process.execArgv, ...process.argv.slice(1)];
  process.exit(spawnSync(process.execPath, rerun, { stdio: "inherit" }).status ?? 1);
}

const BASELINE_PATH = new URL("baseline.json", import.meta.url);
const TOLERANCE = 0.02;

const text = "the quick brown fox jumps over the lazy dog ".repeat(2_000);
const workloads = {
  "count words": () => text.split(/\s+/).filter(Boolean).length,
  "title case": () => text.replace(/\b\w/g, (letter) => letter.toUpperCase()),
  "word frequencies": () => {
    const counts = new Map();
    for (const word of text.split(" ")) counts.set(word, (counts.get(word) ?? 0) + 1);
    return counts;
  },
};

/** The lowest count over a few runs after warm-up: the least disturbed measurement. */
function measureWorkload(counter, workload) {
  for (let warmup = 0; warmup < 20; warmup++) workload();
  let lowest = Infinity;
  for (let round = 0; round < 10; round++) {
    counter.start();
    workload();
    lowest = Math.min(lowest, counter.stop().instructions);
  }
  return lowest;
}

using counter = openCounter({ scope: "thread" });
const measured = Object.fromEntries(
  Object.entries(workloads).map(([name, workload]) => [name, measureWorkload(counter, workload)]),
);

if (process.argv.includes("--update")) {
  writeFileSync(BASELINE_PATH, `${JSON.stringify(measured, null, 2)}\n`);
  console.log(`recorded ${Object.keys(measured).length} workloads in ${BASELINE_PATH.pathname}`);
} else {
  const baseline = JSON.parse(readFileSync(BASELINE_PATH, "utf8"));
  let regressions = 0;
  for (const [name, instructions] of Object.entries(measured)) {
    const change = instructions / baseline[name] - 1;
    const verdict = change > TOLERANCE ? "REGRESSION" : "ok";
    if (verdict !== "ok") regressions++;
    console.log(
      `${verdict.padEnd(10)} ${name.padEnd(18)} ${(change * 100).toFixed(2).padStart(7)}%`,
    );
  }
  process.exitCode = regressions > 0 ? 1 : 0;
}
