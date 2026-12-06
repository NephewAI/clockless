targetPkgs:
targetPkgs.buildPackages.makeSetupHook {
  name = "wild-hook";
  propagatedBuildInputs = [ targetPkgs.buildPackages.wild ];
} ./wild-hook.sh
