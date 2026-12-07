usage="usage: check-unsafe [miri|address|thread|node|kani]..., from the repository root"
jobs=${UNSAFE_CHECK_JOBS:-4}
target=x86_64-unknown-linux-gnu
kani_version=0.68.0
# Instrumentation shifts instruction counts, so tests that compare exact counts are skipped.
count_sensitive=(
  --skip workload_determinism
  --skip counts_a_workload_like_the_kernel_read
  --skip counts_threads_spawned_after_opening_the_process
)
failures=()

print_header() {
  local title steps
  title=$(gum style --bold --foreground 212 "Unsafe code checks")
  steps=$(gum format -- \
    "- **miri**: core's PMU-free tests under Miri" \
    "- **address**: core's tests, PMU ones too, under AddressSanitizer" \
    "- **thread**: core's threaded tests under ThreadSanitizer" \
    "- **node**: the Node suite against an AddressSanitizer build of the addon" \
    "- **kani**: proofs of the page arithmetic and read")
  gum style --border double --border-foreground 212 --padding "0 2" --margin "1 0" \
    "$(gum join --vertical "$title" "$steps")"
}

run_step() {
  local name=$1
  shift
  gum style --bold --foreground 212 "▸ $name"
  if "$@"; then
    gum log --structured --level info "passed" check "$name"
  else
    gum log --structured --level error "failed" check "$name"
    failures+=("$name")
  fi
}

check_miri() {
  CARGO_TARGET_DIR=target/miri PROPTEST_CASES=16 MIRIFLAGS=-Zmiri-disable-isolation \
    cargo miri test -j "$jobs" -p instruction-counter-core --test without_pmu
}

# Sanitizers are target modifiers: std must be rebuilt with the same one.
run_sanitized() {
  local sanitizer=$1 command=$2
  shift 2
  CARGO_TARGET_DIR=target/sanitize-$sanitizer RUSTFLAGS="-Zsanitizer=$sanitizer" \
    RUSTDOCFLAGS="-Zsanitizer=$sanitizer" \
    cargo "$command" -j "$jobs" -Zbuild-std --target "$target" "$@"
}

check_address() {
  IC_REQUIRE_USER_READS=1 run_sanitized address test --no-fail-fast -p instruction-counter-core -- \
    --include-ignored "${count_sensitive[@]}"
}

check_thread() {
  run_sanitized thread test -p instruction-counter-core --test without_pmu -- --skip fork
}

# Rust doesn't link the ASan runtime into a shared library, so Node preloads rustc's own.
check_node() {
  local build="$PWD/target/sanitize-node" runtime
  run_sanitized address build -p instruction-counter-addon || return 1
  mkdir -p "$build"
  runtime="$(rustc --print sysroot)/lib/rustlib/$target/lib/librustc-nightly_rt.asan.a"
  cc -shared -o "$build/librustc-asan.so" \
    -Wl,--whole-archive "$runtime" -Wl,--no-whole-archive -lpthread -ldl -lm -lrt || return 1
  cp "target/sanitize-address/$target/debug/libinstruction_counter_addon.so" "$build/addon.node"
  LD_PRELOAD="$build/librustc-asan.so" ASAN_OPTIONS=detect_leaks=0 \
    IC_ADDON_PATH="$build/addon.node" IC_SPIN_TARGET_PATH="$SPIN_TARGET" IC_REQUIRE_PMU=1 \
    node --test test/*/*.test.mjs
}

# Kani installs its own pinned toolchain, so it runs in an FHS environment with its own cache.
check_kani() {
  KANI_VERSION=$kani_version CARGO_BUILD_JOBS=$jobs "$KANI_ENVIRONMENT" "$KANI_PROOFS"
}

if [[ ! -f Cargo.toml || ! -d crates/core ]]; then
  gum log --level error "$usage"
  exit 2
fi
requested=("$@")
if [[ ${#requested[@]} -eq 0 ]]; then
  requested=(miri address thread node kani)
fi

print_header
for check in "${requested[@]}"; do
  case $check in
    miri | address | thread | node | kani) run_step "$check" "check_$check" ;;
    *)
      gum log --level error "$usage"
      exit 2
      ;;
  esac
done

if [[ ${#failures[@]} -gt 0 ]]; then
  gum log --structured --level error "some checks failed" failed "${failures[*]}"
  exit 1
fi
gum log --structured --level info "every check passed" checks "${requested[*]}"
