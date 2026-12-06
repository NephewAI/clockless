# Fails if an addon needs a library outside glibc/libgcc, has an rpath, or needs a newer glibc.
# Usage: linkage <max-glibc> <addon.node>...

max_glibc=$1
shift

allowed_libraries="
libc.so.6
libm.so.6
libdl.so.2
libpthread.so.0
libgcc_s.so.1
ld-linux-x86-64.so.2
ld-linux-aarch64.so.1
"

check_libraries() {
  local unexpected
  unexpected=$(patchelf --print-needed "$1" | grep -vxF "$allowed_libraries" || true)
  if [ -n "$unexpected" ]; then
    echo "$1 needs unexpected libraries: $unexpected"
    return 1
  fi
}

check_no_rpath() {
  if [ -n "$(patchelf --print-rpath "$1")" ]; then
    echo "$1 has an rpath"
    return 1
  fi
}

find_newest_glibc() {
  objdump -T "$1" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1
}

check_glibc_version() {
  local newest
  newest=$(find_newest_glibc "$1")
  echo "$1 needs glibc $newest"
  if [ "$(printf '%s\n' "$newest" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
    echo "$1 needs glibc $newest, above $max_glibc"
    return 1
  fi
}

for addon in "$@"; do
  check_libraries "$addon"
  check_no_rpath "$addon"
  check_glibc_version "$addon"
done
