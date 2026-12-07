import assert from "node:assert/strict";
import { readdirSync, readlinkSync } from "node:fs";
import { test } from "node:test";

import { countNearMedian } from "../support/count-statistics.mjs";
import { runFixedWorkload, startCountingWorker } from "../support/fixed-workload.mjs";
import { counterApi } from "../support/counter-api.mjs";

const { openCounter, CounterUsageError } = counterApi;

function countWorkload(counter, iterations) {
  counter.start();
  runFixedWorkload(iterations);
  return counter.stop();
}

test("repeats the same workload to within 0.01%", () => {
  using counter = openCounter({ scope: "thread" });
  for (let warmup = 0; warmup < 200; warmup++) countWorkload(counter, 1_000);
  const counts = Array.from({ length: 20 }, () => countWorkload(counter, 1_000_000).instructions);
  const near = countNearMedian(counts, 700);
  assert.ok(near >= 18, `${near} of 20 near the median: ${counts}`);
});

test("adds a small constant overhead to an empty region", () => {
  using counter = openCounter({ scope: "thread" });
  // V8 optimises on a background thread, which a busy machine can starve, so warm up until the
  // count stops changing rather than for a fixed number of calls.
  for (let warmup = 0, settled = 0, last; settled < 2_000 && warmup < 500_000; warmup++) {
    const count = countWorkload(counter, 0).instructions;
    settled = count === last ? settled + 1 : 0;
    last = count;
  }
  const counts = Array.from({ length: 1_000 }, () => countWorkload(counter, 0).instructions);
  const median = counts.toSorted((left, right) => left - right)[counts.length / 2];
  // GC or JIT work can land in an odd region; the near-median count bounds those to 10.
  const near = countNearMedian(counts, 64);
  assert.ok(median < 5_000, `median overhead ${median} instructions`);
  assert.ok(near >= 990, `${near} of 1000 near the median`);
});

test("returns clean readings with matching times", () => {
  using counter = openCounter({ scope: "thread" });
  const reading = countWorkload(counter, 1_000_000);
  assert.equal(reading.multiplexed, false);
  assert.equal(reading.timeEnabledNs, reading.timeRunningNs);
  assert.ok(reading.instructions > 1_000_000);
});

test("reads without stopping and freezes on stop", () => {
  using counter = openCounter({ scope: "thread" });
  counter.start();
  runFixedWorkload(100_000);
  const first = counter.read().instructions;
  runFixedWorkload(100_000);
  const second = counter.read().instructions;
  assert.ok(second > first);
  const stopped = counter.stop();
  runFixedWorkload(100_000);
  assert.deepEqual(counter.read(), stopped);
  assert.deepEqual(counter.stop(), stopped);
});

test("rejects reads before start and after close", () => {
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

test("excludes other threads from a thread counter", async () => {
  using counter = openCounter({ scope: "thread" });
  counter.start();
  const { ownCount, exited } = startCountingWorker(20_000_000);
  const workerOwn = await ownCount;
  await exited;
  const reading = counter.stop();
  assert.ok(
    reading.instructions < workerOwn / 2,
    `main ${reading.instructions} vs worker ${workerOwn}`,
  );
});

test("treats null options as none and leaves no counter open", () => {
  const countPerfFds = () =>
    readdirSync("/proc/self/fd").filter((fd) => {
      try {
        return readlinkSync(`/proc/self/fd/${fd}`).includes("perf_event");
      } catch {
        return false;
      }
    }).length;
  const before = countPerfFds();
  openCounter({ scope: "thread" }, null).close();
  assert.equal(countPerfFds(), before);
});
