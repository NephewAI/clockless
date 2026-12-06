# instruction-counter

Count **retired user-space CPU instructions** from Node.js with Linux `perf_event_open`:
for the calling thread, for every thread of this process, or for another process by pid.
Instruction counts for the same work and binaries are nearly identical across machines,
unlike wall or CPU time.

Prebuilt binaries ship as optional dependencies, so installing never compiles anything.
On macOS, Windows and other platforms the package installs cleanly and
`checkCapability()` reports `not-linux`.

## Usage

```js
const { checkCapability, openCounter } = require("instruction-counter")

const capability = checkCapability()
if (!capability.available) {
  console.log(`no instruction counts: ${capability.reason} (${capability.detail})`)
} else {
  using counter = openCounter({ scope: "thread" })
  counter.start()
  doWork()
  const { instructions } = counter.stop()
}
```

### Scopes

| Scope                                 | Counts                                                                  |
| :------------------------------------ | :---------------------------------------------------------------------- |
| `{ scope: "thread" }`                 | The calling thread only. Use the counter from that thread.              |
| `{ scope: "process" }`                | Every thread of this process, including threads created later.          |
| `{ scope: "pid", pid }`               | Every thread of another process (same user), until `close()`.           |

`process` and `pid` take `children` (default `true`): also count processes forked after the
counter opened. `children: false` follows new threads only.

Attaching by pid works unprivileged at `perf_event_paranoid` 2, with Yama `ptrace_scope`
1, for processes of the same user, e.g. a Postgres backend from `pg_backend_pid()`.

### Readings

`read()` returns the count since `start()` without stopping; `stop()` freezes it.

```ts
{ instructions: number, timeEnabledNs: number, timeRunningNs: number, multiplexed: boolean }
```

Only user-space instructions are counted (kernel and hypervisor excluded). Counts are never
scaled. If the kernel multiplexed the counter (`timeRunningNs !== timeEnabledNs`, the count
is incomplete), `read()` and `stop()` throw `MultiplexedReadError`. Pass
`openCounter(scope, { allowMultiplexed: true })` to get the flagged reading instead.

Each counter uses one hardware counter per thread (two on Intel hybrid CPUs, one per core
type). A thread with more open counters than the PMU has (often 4–6) gets multiplexed.

### Capability check

`checkCapability()` opens a counter, counts a fixed loop, and caches the result.

| `reason`         | Meaning                                                                    |
| :--------------- | :------------------------------------------------------------------------- |
| `not-linux`      | Not Linux. Use wall clock instead.                                         |
| `addon-missing`  | No prebuilt binary for this platform, or it failed to load (see `detail`). |
| `no-pmu`         | No usable hardware PMU, e.g. a VM or container without a virtual PMU.      |
| `paranoid`       | `kernel.perf_event_paranoid` is above 2.                                   |
| `seccomp`        | A seccomp filter blocks `perf_event_open` (Docker's default profile does). |
| `permission`     | Denied for another reason (LSM, capabilities).                             |
| `multiplexed`    | The probe counter was multiplexed: something else holds the PMU.           |

`openCounter` throws `CounterOpenError` with the same reasons, plus `no-such-process` for a
pid that is gone.

## How it counts

- Counting runs from `openCounter`; `start()` takes a baseline and `read()` is one `read(2)`
  per thread fd, so starting and reading add a small, constant number of instructions.
  There is no helper process and no `/proc` access inside a counted region.
- `process` and `pid` open one `inherit` counter per existing thread. Threads created later
  inherit their creator's counter. The thread list is read again after opening, and if
  anything appeared the counters are reopened, so no thread is missed or counted twice.

For counts that repeat across runs and machines, pin what the program does as well: the
same binaries, fixed V8 seeds and heap sizes (`--hash-seed`, `--random-seed`,
`--max-semi-space-size`, `--max-old-space-size`), and a fixed locale and timezone. JIT
warm-up is real work: the first runs of a function cost more than later ones.

## Requirements

- Linux x64 or arm64 with glibc 2.34 or newer (Ubuntu 22.04+, Debian 12+, RHEL 9+).
- Node.js 20 or newer.
- A hardware PMU visible to the process and `perf_event_paranoid` ≤ 2.

The binaries link only against glibc (`libc.so.6`, `ld-linux`) and `libgcc_s.so.1`, with no
rpath. Node itself loads all of them, so on NixOS the addon loads into any Node build
without patching.

Tested on AMD Zen 5 (bare metal and KVM). Intel hybrid CPUs and arm64 PMUs are supported
in code but haven't been tested on hardware.

## Development

Everything builds with Nix (`direnv allow` or `nix develop` for a shell).

```sh
nix flake check        # format, clippy, Rust unit + property tests, linkage, Node tests (no PMU)
nix run .#test-pmu     # every test, including those that need a PMU, on this machine
nix build              # the npm packages, in result/
nix fmt
crate2nix generate     # after changing Cargo.toml or Cargo.lock; Cargo.nix is checked in
```

## License

MIT
