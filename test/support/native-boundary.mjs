// The addon loaded directly, and process-level checks for tests of the native boundary.
import { readdirSync, readlinkSync } from "node:fs";
import { createRequire } from "node:module";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";

const require = createRequire(import.meta.url);

/** The native addon itself, as index.js loads it. */
export function loadNativeBinding() {
  return require(
    process.env.IC_ADDON_PATH ??
      require.resolve(`../../instruction-counter.linux-${process.arch}-gnu.node`),
  );
}

/** How many perf event fds this process has open. */
export function countPerfFds() {
  return readdirSync("/proc/self/fd").filter((fd) => {
    try {
      return readlinkSync(`/proc/self/fd/${fd}`).includes("perf_event");
    } catch {
      return false;
    }
  }).length;
}

setFlagsFromString("--expose-gc");
const collect = runInNewContext("gc");

/** Collects garbage until `isDone()`, letting finalizers run in between; false on timeout. */
export async function collectUntil(isDone, timeoutMs = 5_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    collect();
    await new Promise((resolve) => setImmediate(resolve));
    if (isDone()) return true;
  }
  return false;
}
