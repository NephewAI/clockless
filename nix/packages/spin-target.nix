{
  perSystem =
    { cargoNix, ... }:
    {
      packages.spin-target = cargoNix.workspaceMembers.clockless-spin-target.build;
    };
}
