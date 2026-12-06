import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

import { counterApi } from "../support/pmu-gate.mjs";

const require = createRequire(import.meta.url);
const indexPath = require.resolve("../../index.js");
const REASONS = new Set([
  "not-linux",
  "addon-missing",
  "no-pmu",
  "paranoid",
  "seccomp",
  "multiplexed",
  "permission",
  "resource-limit",
  "unknown",
]);

/** Runs `body` with a fresh copy of index.js while `process[key]` is overridden. */
function runWithProcessOverride(key, value, body) {
  const original = Object.getOwnPropertyDescriptor(process, key);
  Object.defineProperty(process, key, { value, configurable: true });
  delete require.cache[indexPath];
  try {
    return body(require(indexPath));
  } finally {
    Object.defineProperty(process, key, original);
    delete require.cache[indexPath];
  }
}

test("reports a well-formed capability", () => {
  const report = counterApi.checkCapability();
  assert.equal(typeof report.available, "boolean");
  if (report.available) {
    assert.equal(typeof report.hybrid, "boolean");
    assert.equal(typeof report.paranoid, "number");
  } else {
    assert.ok(REASONS.has(report.reason), report.reason);
    assert.equal(typeof report.detail, "string");
    assert.ok(report.detail.length > 0);
  }
});

test("caches the capability report", () => {
  assert.equal(counterApi.checkCapability(), counterApi.checkCapability());
});

test("reports not-linux without loading the addon", () => {
  runWithProcessOverride("platform", "darwin", (api) => {
    assert.deepEqual(api.checkCapability(), {
      available: false,
      reason: "not-linux",
      detail: "platform is darwin",
    });
    assert.throws(
      () => api.openCounter({ scope: "thread" }),
      (error) => error instanceof api.CounterOpenError && error.reason === "not-linux",
    );
  });
});

test("reports addon-missing for unsupported architectures", () => {
  runWithProcessOverride("arch", "ia32", (api) => {
    const report = api.checkCapability();
    assert.equal(report.available, false);
    assert.equal(report.reason, "addon-missing");
  });
});

test("rejects invalid scopes before touching the addon", () => {
  const invalid = [
    undefined,
    {},
    { scope: "everything" },
    { scope: "pid" },
    { scope: "pid", pid: 0 },
    { scope: "pid", pid: 1.5 },
    { scope: "process", children: "yes" },
  ];
  for (const scope of invalid) {
    assert.throws(
      () => counterApi.openCounter(scope),
      (error) => error instanceof counterApi.CounterUsageError && error.code === "invalid-scope",
      JSON.stringify(scope),
    );
  }
});
