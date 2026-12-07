{
  perSystem =
    {
      config,
      lib,
      nightlyToolchain,
      pkgs,
      ...
    }:
    let
      runKaniProofs = pkgs.writeShellApplication {
        name = "run-kani-proofs";
        text = builtins.readFile ./run-kani-proofs.sh;
      };
    in
    {
      packages = {
        kani-environment = pkgs.buildFHSEnv {
          name = "kani-environment";
          targetPkgs = targetPkgs: [
            targetPkgs.cacert
            targetPkgs.curl
            targetPkgs.gcc
            targetPkgs.git
            targetPkgs.gnutar
            targetPkgs.gzip
            targetPkgs.python3
            targetPkgs.rustup
            targetPkgs.zlib
          ];
          runScript = "bash";
        };

        check-unsafe = pkgs.writeShellApplication {
          name = "check-unsafe";
          runtimeInputs = [
            nightlyToolchain
            pkgs.gum
            pkgs.nodejs_24
            pkgs.stdenv.cc
          ];
          text = ''
            export KANI_ENVIRONMENT=${lib.getExe config.packages.kani-environment}
            export KANI_PROOFS=${lib.getExe runKaniProofs}
            export SPIN_TARGET=${config.packages.spin-target}/bin/spin-target
          ''
          + builtins.readFile ./check-unsafe.sh;
        };
      };

      apps.check-unsafe = {
        type = "app";
        program = lib.getExe config.packages.check-unsafe;
        meta.description = "Run Miri, the sanitizers and Kani over the unsafe code, from the repository root";
      };
    };
}
