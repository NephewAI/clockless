# clockless

Count **retired user-space CPU instructions** from Node.js with Linux `perf_event_open`:
for the calling thread, for every thread of this process, or for another process by pid.
Instruction counts for the same work and binaries are nearly identical across machines,
unlike wall or CPU time.

Prebuilt binaries ship as optional dependencies, so installing never compiles anything.
On macOS, Windows and other platforms the package installs cleanly, and `openCounter` throws
`CounterOpenError` with code `not-linux`.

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

`measure` runs the work between `start()` and `stop()`, which you can also call yourself, for
example to read a running count. `measureAsync` does the same for async work, but it counts
everything the thread (or process) runs until the work settles, other callbacks included, so it's
exact only when nothing else runs alongside, as with tests run one at a time. One measurement runs
at a time per counter; overlapping ones throw `CounterUsageError` with code `busy`.

### Scopes

| Scope                   | Counts                                                         |
| :---------------------- | :------------------------------------------------------------- |
| `{ scope: "thread" }`   | The calling thread only. Use the counter from that thread.     |
| `{ scope: "process" }`  | Every thread of this process, including threads created later. |
| `{ scope: "pid", pid }` | Every thread of another process (same user), until `close()`.  |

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
scaled. If the kernel multiplexed the counter (`timeRunningNs < timeEnabledNs`, the count is
incomplete), `read()` and `stop()` throw `MultiplexedReadError`. Running can come out a few
microseconds ahead of enabled, because the kernel reads the two clocks a moment apart; that isn't
multiplexing and isn't flagged. Pass
`openCounter(scope, { allowMultiplexed: true })` to get the flagged reading instead.

Each counter uses one hardware counter per thread, or one per core type on hybrid CPUs such
as Intel's P-core/E-core chips or ARM big.LITTLE. A thread with more open counters than the
PMU has (often 4–6) gets multiplexed.

### When counting isn't possible

`openCounter` throws `CounterOpenError`, whose message says why. Like Node's own errors, its
`code` is the OS errno name when the kernel refused, and otherwise one of ours:

| `code`               | Meaning                                                        |
| :------------------- | :------------------------------------------------------------- |
| `not-linux`          | Not Linux; fall back to wall clock.                            |
| `addon-missing`      | No prebuilt binary for this platform, or it failed to load.    |
| `unstable-threads`   | The process kept creating threads while counters were opening. |
| `EACCES`, `EPERM`, … | The kernel refused; see below.                                 |

Common kernel errors: `EACCES`/`EPERM` when `kernel.perf_event_paranoid` refuses unprivileged
counting (4 on Ubuntu, its default; 3 on Debian), a seccomp filter blocks the call (Docker's
default profile does), or the pid belongs to another user; `ENOENT` when the machine (often a VM
or container, GitHub's hosted runners included) has no hardware PMU; `ESRCH` when the pid is gone.
A refusal comes before the PMU check, so a machine at paranoid 4 reports `EACCES` whether or not
it has a PMU.

## How it counts

- Counting runs from `openCounter`; `start()` takes a baseline and `read()` reads the counters
  again, so starting and reading add a small, constant number of instructions. There is no
  helper process and no `/proc` access inside a counted region.
- A `thread` counter is read in user space with `rdpmc` on x86-64 where the kernel allows it
  (the default), with no syscall: a `start()` and `stop()` pair takes about 250 ns on a Zen 5.
  Otherwise, and for `process` and `pid`, each read is one `read(2)` per thread.
- `process` and `pid` open one `inherit` counter per existing thread. Threads created later
  inherit their creator's counter. The thread list is read again after opening, and if
  anything appeared the counters are reopened, so no thread is missed or counted twice.

For counts that repeat across runs and machines, pin what the program does as well: the
same binaries, fixed V8 seeds and heap sizes (`--hash-seed`, `--random-seed`,
`--max-semi-space-size`, `--max-old-space-size`), and a fixed locale and timezone. Run Node
with `--single-threaded` too: V8 otherwise compiles and collects garbage on background
threads, and whether that work has finished by the time a region runs changes its count from
one process to the next. With both, a `Map`-heavy workload that varied by up to 17% between
processes repeats within 0.002%. JIT warm-up is real work: the first runs of a function cost
more than later ones.

## Requirements

- Linux x64 or arm64 with glibc 2.34 or newer (Ubuntu 22.04+, Debian 12+, RHEL 9+).
- Node.js 20 or newer.
- A hardware PMU visible to the process and `perf_event_paranoid` at 2 or below (`sudo sysctl
  kernel.perf_event_paranoid=2`; Ubuntu defaults to 4).

The binaries link only against glibc (`libc.so.6`, `ld-linux`) and `libgcc_s.so.1`, with no
rpath. Node itself loads all of them, so on NixOS the addon loads into any Node build
without patching.

Tested on AMD Zen 5 (bare metal and KVM). Intel hybrid CPUs and arm64 PMUs are supported
in code but haven't been tested on hardware.

## Development

Everything builds with Nix (`direnv allow` or `nix develop` for a shell).

```sh
nix flake check        # format, clippy, linkage, and every Rust and Node test; needs a PMU
nix build              # the npm packages, in result/
nix fmt
crate2nix generate     # after changing Cargo.toml or Cargo.lock; Cargo.nix is checked in
```

To find and profile the per-test hot path:

```sh
nix run .#bench-hot-path                               # ns and user-space instructions per call, per scenario
nix run .#bench-hot-path -- --json > before.json       # the same, to compare runs
nix run .#profile-hot-path -- thread-start-stop 10     # perf profile of one scenario, symbolized
```

Scenarios: `native-call-floor` (a native call that does nothing), `thread-start-stop`,
`thread-read`, `process-start-stop` and `thread-open-close`. Instructions per call are counted
by a second thread counter, so they stay steady across runs and machine load; ns per call
includes the kernel's `read()` time. The profile samples user space only unless
`HOT_PATH_EVENT=cycles` is set on a machine with `perf_event_paranoid` at 1 or below.

To check the unsafe code harder, from the repository root (each step can also run alone):

```sh
nix run .#check-unsafe                 # miri, address, thread, node and kani in turn
nix run .#check-unsafe -- miri node    # just these
```

- `miri`: core's PMU-free tests, including the page reader over fake pages, under Miri.
- `address`: every core test, PMU ones too, under AddressSanitizer (exact-count tests skipped).
- `thread`: core's threaded tests, including a writer racing the page reader, under
  ThreadSanitizer.
- `node`: the whole Node suite against an AddressSanitizer build of the addon.
- `kani`: proofs, for every input, that the page read returns exactly what the page holds, that
  sign extension is right, and that the clock conversion never panics. Kani installs its own
  toolchain into `~/.cache/clockless/kani` the first time.

Every `unsafe` block carries a `SAFETY:` comment; clippy rejects one without.

## License

MIT
