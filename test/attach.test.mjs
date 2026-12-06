import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";

import { counterApi, needsPmu, readOwnCount, readSpinPath, spawnSpin } from "./helpers.mjs";

const { openCounter, CounterOpenError } = counterApi;

test("matches an attached process's own count within 0.1%", needsPmu, async () => {
  const spin = spawnSpin(50_000_000);
  const pid = await spin.ready;
  using counter = openCounter({ scope: "pid", pid });
  counter.start();
  spin.child.stdin.end("\n");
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
  const spin = spawnSpin(1_000_000);
  const pid = await spin.ready;
  using counter = openCounter({ scope: "pid", pid });
  counter.start();
  spin.child.stdin.end("\n");
  await spin.exited;
  const first = counter.read().instructions;
  const second = counter.read().instructions;
  assert.equal(first, second);
  assert.ok(first > 1_000_000);
});

test("reports a process that no longer exists", needsPmu, () => {
  const done = spawnSync(readSpinPath(), ["1"], { input: "\n" });
  assert.equal(done.status, 0);
  assert.throws(
    () => openCounter({ scope: "pid", pid: done.pid }),
    (error) => error instanceof CounterOpenError && error.reason === "no-such-process",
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
      (error) => error instanceof CounterOpenError && error.reason === "permission",
    );
  },
);
