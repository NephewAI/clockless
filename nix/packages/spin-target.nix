{
  perSystem =
    { cargoNix, ... }:
    {
      packages.spin-target = cargoNix.workspaceMembers.instruction-counter-spin-target.build;
    };
}
