import assert from "node:assert/strict";
import { test } from "node:test";

import { runFixedWorkload } from "../support/fixed-workload.mjs";
import { counterApi, needsPmu } from "../support/pmu-gate.mjs";

const { openCounter, MultiplexedReadError } = counterApi;

/** More events on one thread than any PMU has counters, so the kernel must rotate them. */
const OVERSUBSCRIBED = 16;

function openOversubscribed(options) {
  const counters = Array.from({ length: OVERSUBSCRIBED }, () =>
    openCounter({ scope: "thread" }, options),
  );
  for (const counter of counters) counter.start();
  runFixedWorkload(200_000_000);
  return counters;
}

test("throws when a reading was multiplexed", needsPmu, () => {
  const counters = openOversubscribed();
  try {
    assert.throws(
      () => counters[0].read(),
      (error) =>
        error instanceof MultiplexedReadError &&
        error.reading.timeRunningNs < error.reading.timeEnabledNs,
    );
  } finally {
    for (const counter of counters) counter.close();
  }
});

test("returns a flagged reading when multiplexing is allowed", needsPmu, () => {
  const counters = openOversubscribed({ allowMultiplexed: true });
  try {
    const reading = counters[0].read();
    assert.equal(reading.multiplexed, true);
    assert.ok(reading.timeRunningNs < reading.timeEnabledNs);
  } finally {
    for (const counter of counters) counter.close();
  }
});
