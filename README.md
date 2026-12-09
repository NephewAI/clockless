# clockless

Count retired user-space CPU instructions from Node.js with Linux `perf_event_open`: for the
calling thread, for every thread of this process, or for another process by pid. Counts for the
same work and binaries are nearly identical across machines.

Prebuilt binaries ship as optional dependencies, so installation never compiles. On macOS,
Windows and other platforms, `openCounter` throws `CounterOpenError` with code `not-linux`.

## Usage

```js
const { openCounter, CounterOpenError } = require("clockless");

try {
  using counter = openCounter({ scope: "thread" });
  const { result, reading } = counter.measure(() => doWork());
  console.log(`${reading.instructions} instructions`);
} catch (error) {
  if (!(error instanceof CounterOpenError)) throw error;
  console.log(`no instruction counts here: ${error.message}`);
}
```

`measure` runs the work between `start()` and `stop()`. Call `start()` and `stop()` yourself,
for example to read a running count. `measureAsync` does the same for async work, but it counts
everything the thread (or process) runs until the work settles, other callbacks included. It is
exact only when nothing else runs alongside. One measurement runs at a time per counter;
overlapping ones throw `CounterUsageError` with code `busy`.

### Scopes

| Scope                   | Counts                                                         |
| :---------------------- | :------------------------------------------------------------- |
| `{ scope: "thread" }`   | The calling thread only. Use the counter from that thread.     |
| `{ scope: "process" }`  | Every thread of this process, including threads created later. |
| `{ scope: "pid", pid }` | Every thread of another process (same user), until `close()`.  |

`process` and `pid` take `children` (default `true`): also count processes forked after the
counter opened. `children: false` follows new threads only.

Attaching by pid works unprivileged at `perf_event_paranoid` 2, with Yama `ptrace_scope` 1, for
processes of the same user.

### Readings

`read()` returns the count since `start()` without stopping; `stop()` freezes it.

```ts
{ instructions: number, timeEnabledNs: number, timeRunningNs: number, multiplexed: boolean }
```

Only user-space instructions are counted (kernel and hypervisor excluded). Counts are never
scaled. If the kernel multiplexed the counter (`timeRunningNs < timeEnabledNs`), `read()` and
`stop()` throw `MultiplexedReadError`. Running can be a few microseconds either side of enabled;
that is the kernel reading two clocks a moment apart, not multiplexing, so a gap of up to 100 µs
is not flagged. Pass `{ allowMultiplexed: true }` as `openCounter`'s
options to get the flagged reading instead.

Each counter takes one hardware counter per thread (one per core type on hybrid CPUs). A thread
with more open counters than the PMU has (often 4–6) gets multiplexed.

`start()` and `read()` add a small, constant number of instructions. Thread counters read with
`rdpmc` on x86-64 where the kernel and hypervisor allow it (StarSling's KVM doesn't), with no
syscall: about 250 ns per `start()` and `stop()` on a Zen 5, 3–4 times faster than `read()`.

## Repeatable counts

For counts that repeat across runs and machines, use the same binaries. Set the V8 seeds and
heap sizes (`--hash-seed`, `--random-seed`, `--max-semi-space-size`, `--max-old-space-size`),
and set the locale and timezone. Run Node with `--single-threaded` too; V8 otherwise compiles
and collects garbage on background threads, and their timing changes the count. JIT warm-up is
real work: the first runs of a function cost more than later ones.

## When counting is not possible

`openCounter` throws `CounterOpenError`. Its `code` is the OS errno name when the kernel refused,
and otherwise one of ours:

| `code`               | Meaning                                                        |
| :------------------- | :------------------------------------------------------------- |
| `not-linux`          | Not Linux; fall back to wall clock.                            |
| `addon-missing`      | No prebuilt binary for this platform, or it failed to load.    |
| `unstable-threads`   | The process kept creating threads while counters were opening. |
| `EACCES`, `EPERM`, … | The kernel refused; see below.                                 |

Common kernel errors:

- `EACCES`/`EPERM`: `kernel.perf_event_paranoid` refuses unprivileged counting (4 on Ubuntu, its
  default; 3 on Debian), a seccomp filter blocks the call (Docker's default profile does), or the
  pid belongs to another user.
- `ENOENT`: the machine (often a VM or container, GitHub's hosted runners included) has no
  hardware PMU.
- `ESRCH`: the pid is gone.

A refusal comes before the PMU check, so paranoid 4 reports `EACCES` even without a PMU.

## Requirements

- Linux x64 or arm64 with glibc 2.34 or newer (Ubuntu 22.04+, Debian 12+, RHEL 9+).
- Node.js 20 or newer.
- A hardware PMU visible to the process and `perf_event_paranoid` at 2 or below
  (`sudo sysctl kernel.perf_event_paranoid=2`; Ubuntu defaults to 4).

The binaries link only against glibc and `libgcc_s.so.1`, with no rpath, so they load into any
Node build on NixOS without patching. Tested on AMD Zen 5; Intel hybrid CPUs and arm64 PMUs are
supported in code but untested on hardware.

## Development

Everything builds with Nix (`direnv allow` or `nix develop` for a shell).

```sh
nix flake check        # format, clippy, linkage, and every Rust and Node test; needs a PMU
nix build              # the npm packages, in result/
nix fmt
crate2nix generate     # after changing Cargo.toml or Cargo.lock; Cargo.nix is checked in
```

Unsafe code checks, as steps `miri`, `address` and `thread` (sanitizers), `node` (an ASan addon
under Node) and `kani`:

```sh
nix run .#check-unsafe                 # every step, from the repository root
nix run .#check-unsafe -- miri node    # just these
```

Benchmarks and profiles:

```sh
nix run .#bench-hot-path
nix run .#bench-hot-path -- --json > before.json
nix run .#profile-hot-path -- thread-start-stop 10
```

Scenarios: `native-call-floor`, `thread-start-stop`, `thread-read`, `process-start-stop`,
and `thread-open-close`.
