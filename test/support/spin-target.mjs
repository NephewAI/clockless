// Drives `spin-target`, the process the attach tests count by pid.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

/**
 * Spawns spin-target. `ready` resolves with its pid once its counter is open and it is waiting;
 * `start()` sends the signal that makes it spin.
 */
export function spawnSpinTarget(iterations) {
  const child = spawn(readSpinTargetPath(), [String(iterations)], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const lines = createInterface({ input: child.stdout });
  const events = [];
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  const ready = new Promise((resolve, reject) => {
    lines.on("line", (line) => {
      const event = JSON.parse(line);
      events.push(event);
      if (typeof event.pid === "number") resolve(event.pid);
    });
    child.on("error", reject);
  });
  const start = () => child.kill("SIGUSR1");
  return { child, ready, start, exited, events };
}

/** Runs spin-target to completion and returns its pid, exit code and own count. */
export async function runSpinTarget(iterations) {
  const spin = spawnSpinTarget(iterations);
  const pid = await spin.ready;
  spin.start();
  const code = await spin.exited;
  return { pid, code, own: readOwnCount(spin.events) };
}

/** The instruction count spin-target logged for its own spin. */
export function readOwnCount(events) {
  return events.find((event) => typeof event.instructions === "number").instructions;
}

function readSpinTargetPath() {
  const path = process.env.CLOCKLESS_SPIN_TARGET_PATH;
  if (!path) throw new Error("CLOCKLESS_SPIN_TARGET_PATH must point at the spin-target binary");
  return path;
}
