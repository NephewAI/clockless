{
  perSystem =
    { config, pkgs, ... }:
    {
      # Store references are already ruled out by the addons' allowedReferences.
      checks.linkage =
        pkgs.runCommand "instruction-counter-linkage"
          {
            nativeBuildInputs = [ pkgs.binutils ];
            maxGlibc = "2.34";
          }
          ''
            check_addon() {
              local addon=$1
              local needed
              needed=$(readelf -d "$addon" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' | sort)
              echo "$addon needs: $needed"
              for library in $needed; do
                case "$library" in
                  libc.so.6 | libgcc_s.so.1 | libm.so.6 | libpthread.so.0 | libdl.so.2) ;;
                  ld-linux-x86-64.so.2 | ld-linux-aarch64.so.1) ;;
                  *) echo "unexpected dependency $library in $addon"; exit 1 ;;
                esac
              done
              if readelf -d "$addon" | grep -E 'RPATH|RUNPATH'; then
                echo "$addon has an rpath"; exit 1
              fi
              local newest
              newest=$(readelf --dyn-syms -W "$addon" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)
              echo "$addon newest glibc symbol: $newest"
              if [ "$(printf '%s\n%s\n' "$newest" "$maxGlibc" | sort -V | tail -1)" != "$maxGlibc" ]; then
                echo "$addon needs glibc $newest, above the $maxGlibc baseline"; exit 1
              fi
            }
            check_addon ${config.packages.addon-x64}/instruction-counter.linux-x64-gnu.node
            check_addon ${config.packages.addon-arm64}/instruction-counter.linux-arm64-gnu.node
            touch $out
          '';
    };
}
