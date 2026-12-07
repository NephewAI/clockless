scenario=${1:-thread-start-stop}
seconds=${2:-10}
# With perf_event_paranoid <= 1, HOT_PATH_EVENT=cycles also samples the kernel (the read() calls).
event=${HOT_PATH_EVENT:-cycles:u}
output=$(mktemp -d -t hot-path-profile.XXXXXX)

print_header() {
  local title details
  title=$(gum style --bold --foreground 212 "Hot path profile")
  details=$(gum format -- \
    "- scenario **$scenario**" \
    "- **$seconds s** of \`$event\`, with user call chains")
  gum style --border double --border-foreground 212 --padding "0 2" --margin "1 0" \
    "$(gum join --vertical "$title" "$details")"
}

# V8's JIT frames are named through the /tmp/perf-<pid>.map file --perf-basic-prof writes. It
# also writes isolate-*.log files to the working directory, so node runs in the output dir.
record_profile() {
  cd "$output"
  gum spin --show-error --title "Recording $scenario for $seconds s" -- \
    perf record -q -e "$event" -g --user-callchains -o "$output/perf.data" -- \
    node --perf-basic-prof "$HOT_PATH_BENCH" --profile "$scenario" --seconds "$seconds"
}

# Self time per symbol, as tab-separated share, library and (shortened) symbol.
list_hot_symbols() {
  perf report -i "$output/perf.data" --no-children --sort dso,sym -g none --stdio \
    --percent-limit 1 2>/dev/null |
    awk '/^ +[0-9.]+%/ {
      share = $1; library = $2
      $1 = ""; $2 = ""; $3 = ""
      symbol = substr($0, 4)
      if (length(symbol) > 100) symbol = substr(symbol, 1, 97) "..."
      printf "%s\t%s\t%s\n", share, library, symbol
    }'
}

print_header
record_profile
list_hot_symbols >"$output/hot-symbols.tsv"
gum table --print --separator $'\t' --columns "self,library,symbol" --border.foreground 212 \
  <"$output/hot-symbols.tsv"
gum log --structured --level info "Saved the profile" \
  data "$output/perf.data" \
  explore "perf report -i $output/perf.data"
