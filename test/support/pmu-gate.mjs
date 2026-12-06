// Loads the package and decides whether PMU-backed tests run here.
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);

export const counterApi = require("../../index.js");

const capability = counterApi.checkCapability();
const pmuSkipped = process.env.IC_SKIP_PMU === "1";

if (process.env.IC_REQUIRE_PMU === "1" && !capability.available) {
  throw new Error(`IC_REQUIRE_PMU=1 but counting is unavailable: ${JSON.stringify(capability)}`);
}

/** `test()` options that skip when no PMU is usable. */
export const needsPmu = {
  skip: pmuSkipped
    ? "IC_SKIP_PMU=1"
    : capability.available
      ? false
      : `no PMU: ${capability.reason}`,
};
