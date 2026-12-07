// A measurement helper for a library that runs everywhere: instructions where Linux allows
// counting them, wall-clock time otherwise, with the reason. Node 24 runs this TypeScript as is.
import { CounterOpenError, openCounter, type InstructionCounter } from "clockless";

type Measurement =
  | { unit: "instructions"; value: number }
  | { unit: "milliseconds"; value: number; reason: string };

/** Why counting isn't possible here, from `CounterOpenError`'s code. */
function explainUnavailable(error: CounterOpenError): string {
  switch (error.code) {
    case "not-linux":
      return "not Linux";
    case "addon-missing":
      return "no prebuilt binary for this platform";
    case "EACCES":
    case "EPERM":
      return "blocked: kernel.perf_event_paranoid is above 2, or a seccomp filter (Docker's default)";
    case "ENOENT":
    case "ENODEV":
    case "EOPNOTSUPP":
      return "no hardware PMU here, as in many VMs and containers";
    default:
      return `counting failed: ${error.message}`;
  }
}

function openCounterIfPossible(): InstructionCounter | string {
  try {
    return openCounter({ scope: "thread" });
  } catch (error) {
    if (error instanceof CounterOpenError) return explainUnavailable(error);
    throw error;
  }
}

const counter = openCounterIfPossible();

export function measure(work: () => void): Measurement {
  if (typeof counter === "string") {
    const started = performance.now();
    work();
    return { unit: "milliseconds", value: performance.now() - started, reason: counter };
  }
  counter.start();
  work();
  return { unit: "instructions", value: counter.stop().instructions };
}

const result = measure(() => {
  JSON.stringify(Array.from({ length: 10_000 }, (_, index) => ({ index })));
});
console.log(result);
