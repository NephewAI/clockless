# Examples

Each one is a small, realistic use of `clockless`, written as a user would: importing
`clockless` by name.

| Example                        | What it shows                                                                |
| :----------------------------- | :--------------------------------------------------------------------------- |
| `instruction-budgets.test.mjs` | `node:test` tests that fail on an instruction budget instead of a timeout    |
| `compare-implementations.mjs`  | Choosing between implementations by instruction count, with `using`          |
| `regression-baseline.mjs`      | Recording a baseline and failing CI when a workload grows more than 2%       |
| `worker-pool.mjs`              | Process scope counting worker threads, next to a thread counter that doesn't |
| `measure-child-process.mjs`    | Attaching to another process by pid, like a build step or CLI under test     |
| `portable-measurement.mts`     | Falling back to wall-clock time where counting isn't possible, in TypeScript |

They need Linux with a usable PMU (see the main README). From the repository root, point the
package at the addon Nix builds, then run them with Node 24:

```sh
export CLOCKLESS_ADDON_PATH=$(nix build --print-out-paths .#addon-x64)/clockless.linux-x64-gnu.node
node --test examples/instruction-budgets.test.mjs
node examples/compare-implementations.mjs
node examples/regression-baseline.mjs --update && node examples/regression-baseline.mjs
node examples/worker-pool.mjs
node examples/measure-child-process.mjs
node examples/portable-measurement.mts
```

`regression-baseline.mjs` reruns itself with `--single-threaded --hash-seed=1 --random-seed=1`,
without which JavaScript's counts drift between processes; the main README explains why.
