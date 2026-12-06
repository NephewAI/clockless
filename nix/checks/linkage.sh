# Fails if an addon needs a library outside glibc/libgcc, has an rpath, or needs a newer glibc.
# Usage: linkage <max-glibc> <addon.node>...

max_glibc=$1
shift

allowed_libraries=(
  libc.so.6
  libm.so.6
  libdl.so.2
  libpthread.so.0
  libgcc_s.so.1
  ld-linux-x86-64.so.2
  ld-linux-aarch64.so.1
)

failures=0
summary_rows=()

print_header() {
  local title rules
  title=$(gum style --bold --foreground 212 "Linkage check")
  rules=$(gum format -- \
    "- glibc **≤ $max_glibc**" \
    "- no rpath" \
    "- only: \`${allowed_libraries[*]}\`")
  gum style --border double --border-foreground 212 --padding "0 2" --margin "1 0" \
    "$(gum join --vertical "$title" "$rules")"
}

report_failure() {
  gum log --structured --level error "$@"
  failures=$((failures + 1))
}

find_unexpected_libraries() {
  patchelf --print-needed "$1" | grep -vxF -f <(printf '%s\n' "${allowed_libraries[@]}") || true
}

find_newest_glibc() {
  objdump -T "$1" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1
}

exceeds_max_glibc() {
  [ "$(printf '%s\n' "$1" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]
}

check_addon() {
  local addon=$1 name unexpected rpath newest problems=()
  name=$(basename "$addon")
  gum log --structured --level info "Checking addon" file "$name"

  unexpected=$(find_unexpected_libraries "$addon" | paste -sd ' ')
  if [ -n "$unexpected" ]; then
    report_failure "Unexpected libraries" file "$name" libraries "$unexpected"
    problems+=(libraries)
  fi

  rpath=$(patchelf --print-rpath "$addon")
  if [ -n "$rpath" ]; then
    report_failure "Has an rpath" file "$name" rpath "$rpath"
    problems+=(rpath)
  fi

  newest=$(find_newest_glibc "$addon")
  if exceeds_max_glibc "$newest"; then
    report_failure "Needs a newer glibc" file "$name" needs "$newest" max "$max_glibc"
    problems+=(glibc)
  fi

  local verdict="✓ portable"
  if [ ${#problems[@]} -gt 0 ]; then
    verdict="✗ $(IFS=,; echo "${problems[*]}")"
  fi
  summary_rows+=("$name	$(patchelf --print-needed "$addon" | paste -sd ' ')	${rpath:-none}	$newest	$verdict")
}

print_summary() {
  printf '%s\n' "${summary_rows[@]}" |
    gum table --print --separator $'\t' --border rounded --border.foreground 99 \
      --columns "Addon,Needs,Rpath,glibc,Result"
}

print_verdict() {
  if [ "$failures" -eq 0 ]; then
    gum style --bold --foreground 10 --border rounded --border-foreground 10 --padding "0 1" \
      "✓ All $# addons are portable"
  else
    gum style --bold --foreground 9 --border thick --border-foreground 9 --padding "0 1" \
      "✗ $failures linkage problem(s)"
    exit 1
  fi
}

print_header
for addon in "$@"; do
  check_addon "$addon"
done
print_summary
print_verdict "$@"
