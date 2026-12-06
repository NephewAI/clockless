{ config, ... }:
let
  inherit (config) cargoWorkspace;
in
{
  perSystem =
    {
      cargoNix,
      cargoNixArm64,
      pkgs,
      ...
    }:
    let
      packageAddon =
        { arch, crates }:
        pkgs.runCommand "${cargoWorkspace.name}-addon-${arch}-${cargoWorkspace.version}"
          {
            nativeBuildInputs = [
              pkgs.patchelf
              pkgs.removeReferencesTo
            ];
            allowedReferences = [ ];
          }
          ''
            mkdir -p $out
            cp ${crates.workspaceMembers.instruction-counter-addon.build.lib}/lib/libinstruction_counter_addon.so \
              $out/${cargoWorkspace.name}.linux-${arch}-gnu.node
            chmod u+w $out/*.node
            patchelf --remove-rpath $out/*.node
            # The old runpath string stays in .dynstr; blank every store path left in the binary.
            for reference in $(grep -aoE "$NIX_STORE/[a-z0-9]{32}-[^/:]+" $out/*.node | sort -u); do
              remove-references-to -t "$reference" $out/*.node
            done
          '';
    in
    {
      packages = {
        addon-x64 = packageAddon {
          arch = "x64";
          crates = cargoNix;
        };

        addon-arm64 = packageAddon {
          arch = "arm64";
          crates = cargoNixArm64;
        };

        spin = cargoNix.workspaceMembers.instruction-counter-spin.build;
      };
    };
}
