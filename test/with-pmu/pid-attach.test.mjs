import assert from "node:assert/strict";
import { test } from "node:test";

import { counterApi, needsPmu } from "../support/pmu-gate.mjs";
import { readOwnCount, runSpinTarget, spawnSpinTarget } from "../support/spin-target.mjs";

const { openCounter, CounterOpenError } = counterApi;

test("matches an attached process's own count within 0.1%", needsPmu, async () => {
  const spin = spawnSpinTarget(50_000_000);
  const pid = await spin.ready;
  using counter = openCounter({ scope: "pid", pid });
  counter.start();
  spin.start();
  assert.equal(await spin.exited, 0);
  const reading = counter.stop();
  const own = readOwnCount(spin.events);
  assert.equal(reading.multiplexed, false);
  assert.ok(reading.instructions >= own, `attached ${reading.instructions} < own ${own}`);
  assert.ok(
    (reading.instructions - own) / own < 1e-3,
    `attached ${reading.instructions} vs own ${own}`,
  );
});

test("keeps the final count after the target exits", needsPmu, async () => {
  const spin = spawnSpinTarget(1_000_000);
  const pid = await spin.ready;
  using counter = openCounter({ scope: "pid", pid });
  counter.start();
  spin.start();
  await spin.exited;
  const first = counter.read().instructions;
  const second = counter.read().instructions;
  assert.equal(first, second);
  assert.ok(first > 1_000_000);
});

test("reports a process that no longer exists", needsPmu, async () => {
  const { pid, code } = await runSpinTarget(1);
  assert.equal(code, 0);
  assert.throws(
    () => openCounter({ scope: "pid", pid }),
    (error) => error instanceof CounterOpenError && error.errno === "ESRCH",
  );
});

test(
  "reports permission for another user's process",
  {
    skip: needsPmu.skip || (process.getuid() === 0 && "running as root"),
  },
  () => {
    assert.throws(
      () => openCounter({ scope: "pid", pid: 1 }),
      (error) => error instanceof CounterOpenError && ["EACCES", "EPERM"].includes(error.errno),
    );
  },
);
