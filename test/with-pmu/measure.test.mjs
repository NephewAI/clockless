import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { setImmediate as nextTurn } from "node:timers/promises";

import { counterApi } from "../support/counter-api.mjs";
import { runFixedWorkload } from "../support/fixed-workload.mjs";
import { forEachRandomCase } from "../support/random-cases.mjs";

const { openCounter, CounterUsageError } = counterApi;

function isUsageError(code) {
  return (error) => error instanceof CounterUsageError && error.code === code;
}

test("returns what the work returned, with its reading", () => {
  using counter = openCounter({ scope: "thread" });
  const { result, reading } = counter.measure(() => runFixedWorkload(1_000));
  assert.equal(result, runFixedWorkload(1_000));
  assert.ok(reading.instructions > 0);
  assert.equal(reading.multiplexed, false);
});

// Hashing runs in native OpenSSL, whose cost grows with the bytes, unlike a JS loop's, which
// depends on whether V8 has optimised it yet. The bytes are allocated once: allocating them per
// call would trigger garbage collections inside the measured regions.
const BYTES = Buffer.alloc(600_000, 7);

function hashBytes(length) {
  return createHash("sha256").update(BYTES.subarray(0, length)).digest("hex");
}

test("counts more for longer work, whatever the sizes", () => {
  using counter = openCounter({ scope: "thread" });
  // The first hashes pay one-time setup in OpenSSL and Node.
  for (let warmup = 0; warmup < 200; warmup++) counter.measure(() => hashBytes(1_000));
  forEachRandomCase(50, (random) => {
    const short = random.integer(0, 50_000);
    const long = short + random.integer(100_000, 500_000);
    const shortCount = counter.measure(() => hashBytes(short)).reading.instructions;
    const longCount = counter.measure(() => hashBytes(long)).reading.instructions;
    assert.ok(longCount > shortCount, `${long} bytes: ${longCount}, ${short}: ${shortCount}`);
  });
});

test("counts the same as start and stop around the work", () => {
  using counter = openCounter({ scope: "thread" });
  const byHand = () => {
    counter.start();
    runFixedWorkload(1_000_000);
    return counter.stop().instructions;
  };
  const measured = () => counter.measure(() => runFixedWorkload(1_000_000)).reading.instructions;
  for (let warmup = 0; warmup < 50; warmup++) [byHand(), measured()];
  // Medians, since V8 occasionally deoptimises the loop for a run, multiplying its count.
  const median = (count) =>
    Array.from({ length: 15 }, count).toSorted((left, right) => left - right)[7];
  const [byHandMedian, measuredMedian] = [median(byHand), median(measured)];
  assert.ok(
    Math.abs(byHandMedian - measuredMedian) < 2_000,
    `by hand ${byHandMedian}, measured ${measuredMedian}`,
  );
});

test("passes on the work's error and stays usable", () => {
  using counter = openCounter({ scope: "thread" });
  const failure = new Error("work failed");
  assert.throws(
    () =>
      counter.measure(() => {
        throw failure;
      }),
    (error) => error === failure,
  );
  assert.ok(counter.measure(() => runFixedWorkload(1_000)).reading.instructions > 0);
});

test("refuses work that returns a promise, pointing at measureAsync", async () => {
  using counter = openCounter({ scope: "thread" });
  assert.throws(() => counter.measure(async () => 1), isUsageError("async-work"));
  assert.ok(counter.measure(() => 1).reading.instructions >= 0);
});

test("measureAsync counts work done after an await", async () => {
  using counter = openCounter({ scope: "thread" });
  const before = await counter.measureAsync(async () => {
    await nextTurn();
    return runFixedWorkload(10);
  });
  const after = await counter.measureAsync(async () => {
    await nextTurn();
    return runFixedWorkload(5_000_000);
  });
  assert.equal(after.result, runFixedWorkload(5_000_000));
  assert.ok(after.reading.instructions > before.reading.instructions + 5_000_000);
});

test("refuses to overlap measurements on one counter", async () => {
  using counter = openCounter({ scope: "thread" });
  let release;
  const first = counter.measureAsync(() => new Promise((resolve) => (release = resolve)));
  await assert.rejects(
    counter.measureAsync(async () => 1),
    isUsageError("busy"),
  );
  assert.throws(() => counter.measure(() => 1), isUsageError("busy"));
  assert.throws(() => counter.start(), isUsageError("busy"));
  assert.throws(() => counter.stop(), isUsageError("busy"));
  assert.ok(counter.read().instructions >= 0);
  release("done");
  assert.equal((await first).result, "done");
  assert.equal((await counter.measureAsync(async () => 2)).result, 2);
});

test("refuses to measure after close", async () => {
  const counter = openCounter({ scope: "thread" });
  counter.close();
  assert.throws(() => counter.measure(() => 1), isUsageError("closed"));
  await assert.rejects(
    counter.measureAsync(async () => 1),
    isUsageError("closed"),
  );
});
