// Compares three ways to deduplicate an array by instruction count. Unlike timing, the numbers
// barely move between runs or machines, so small differences are real.
import { openCounter } from "clockless";

const implementations = {
  "new Set": (values) => [...new Set(values)],
  "filter + indexOf": (values) => values.filter((value, index) => values.indexOf(value) === index),
  "object lookup": (values) => {
    const seen = Object.create(null);
    return values.filter((value) => (seen[value] ? false : (seen[value] = true)));
  },
};

/** Median instructions of `run(input)` over `rounds`, after warm-up so the JIT has settled. */
function measureMedian(counter, run, input, rounds = 15) {
  for (let warmup = 0; warmup < 50; warmup++) run(input);
  const counts = Array.from({ length: rounds }, () => {
    counter.start();
    run(input);
    return counter.stop().instructions;
  });
  return counts.sort((left, right) => left - right)[Math.floor(rounds / 2)];
}

// `using` closes the counter's fds when this block ends.
using counter = openCounter({ scope: "thread" });

for (const size of [100, 1_000, 10_000]) {
  const input = Array.from({ length: size }, (_, index) => (index * 31) % (size / 2));
  console.log(`\n${size.toLocaleString()} values, half of them duplicates`);
  for (const [name, run] of Object.entries(implementations)) {
    const instructions = measureMedian(counter, run, input);
    console.log(`  ${name.padEnd(18)} ${instructions.toLocaleString().padStart(14)} instructions`);
  }
}
