// Counts the instructions of another process by pid, like a build step or a CLI under test.
// The child waits on stdin, so the counter is attached before it starts working, and the
// counter keeps the final count after the child exits.
import { spawn } from "node:child_process";
import { once } from "node:events";

import { openCounter } from "clockless";

const CHILD_SOURCE = `
  process.stdin.once("data", () => {
    let total = 0;
    for (let index = 0; index < 50_000_000; index++) total = (total + index * index) % 1_000_003;
    console.log("child computed", total);
  });
`;

const child = spawn(process.execPath, ["-e", CHILD_SOURCE], {
  stdio: ["pipe", "inherit", "inherit"],
});
using counter = openCounter({ scope: "pid", pid: child.pid });

const { reading } = await counter.measureAsync(async () => {
  child.stdin.end("go\n");
  await once(child, "exit");
});

console.log(
  `pid ${child.pid} retired ${reading.instructions.toLocaleString()} user-space instructions`,
);
