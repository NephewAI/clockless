// Tests that fail on an instruction budget instead of a timeout, so a slow CI runner can't
// fail them and a real slowdown can't hide on a fast one. Run with `node --test`.
import assert from "node:assert/strict";
import { test } from "node:test";

import { openCounter } from "clockless";

// Opening is the slow part, so one counter serves the whole file; start/stop are cheap.
const counter = openCounter({ scope: "thread" });

/** A test whose body may retire at most `budget` user-space instructions. */
function testWithinBudget(name, budget, body) {
  test(name, () => {
    counter.start();
    body();
    const { instructions } = counter.stop();
    assert.ok(
      instructions <= budget,
      `${instructions.toLocaleString()} instructions, over the budget of ${budget.toLocaleString()}`,
    );
  });
}

const config = JSON.stringify(
  Object.fromEntries(
    Array.from({ length: 1_000 }, (_, index) => [
      `key${index}`,
      { enabled: index % 2 === 0, weight: index * 1.5, tags: ["a", "b", String(index)] },
    ]),
  ),
);
const records = Array.from({ length: 10_000 }, (_, index) => ({
  id: (index * 7_919) % 10_007,
  name: `user-${index}`,
}));

testWithinBudget("parses a 1,000-entry config", 10_000_000, () => {
  assert.equal(Object.keys(JSON.parse(config)).length, 1_000);
});

testWithinBudget("sorts 10,000 records by id", 40_000_000, () => {
  const sorted = [...records].sort((left, right) => left.id - right.id);
  assert.ok(sorted[0].id <= sorted[1].id);
});

testWithinBudget("renders 1,000 list items", 2_000_000, () => {
  const html = records
    .slice(0, 1_000)
    .map((record) => `<li data-id="${record.id}">${record.name}</li>`)
    .join("");
  assert.ok(html.startsWith("<li"));
});
