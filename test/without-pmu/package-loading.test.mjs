import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

import { counterApi } from "../support/pmu-gate.mjs";

const require = createRequire(import.meta.url);
const indexPath = require.resolve("../../index.js");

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

test("loads without the addon on other platforms and fails to open with not-linux", () => {
  runWithProcessOverride("platform", "darwin", (api) => {
    assert.throws(
      () => api.openCounter({ scope: "thread" }),
      (error) =>
        error instanceof api.CounterOpenError &&
        error.code === "not-linux" &&
        error.message === "platform is darwin",
    );
  });
});

test("fails to open with addon-missing on unsupported architectures", () => {
  runWithProcessOverride("arch", "ia32", (api) => {
    assert.throws(
      () => api.openCounter({ scope: "thread" }),
      (error) => error instanceof api.CounterOpenError && error.code === "addon-missing",
    );
  });
});

test("rejects invalid scopes as usage errors", () => {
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

test("rejects pids beyond the 32-bit range instead of wrapping them to another process", () => {
  for (const pid of [2 ** 31, 2 ** 32 + process.pid]) {
    assert.throws(
      () => counterApi.openCounter({ scope: "pid", pid }),
      (error) => error instanceof counterApi.CounterUsageError && error.code === "invalid-scope",
      String(pid),
    );
  }
});

test("rejects pids the addon would wrap even when it's called directly", () => {
  const addonPath =
    process.env.IC_ADDON_PATH ??
    require.resolve(`../../instruction-counter.linux-${process.arch}-gnu.node`);
  const binding = require(addonPath);
  for (const pid of [0, 1.5, 2 ** 31, 2 ** 32 + process.pid]) {
    assert.throws(
      () => binding.openNativeCounter({ scope: "pid", pid }).closeCounter(),
      (error) => error.code === "invalid-scope",
      String(pid),
    );
  }
});

test("rejects a pid on scopes that don't take one", () => {
  for (const scope of ["thread", "process"]) {
    assert.throws(
      () => counterApi.openCounter({ scope, pid: "7" }).close(),
      (error) => error instanceof counterApi.CounterUsageError && error.code === "invalid-scope",
      scope,
    );
  }
});
