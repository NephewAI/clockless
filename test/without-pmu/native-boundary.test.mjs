import assert from "node:assert/strict";
import { test } from "node:test";
import { inspect } from "node:util";

import { counterApi } from "../support/counter-api.mjs";
import { forEachRandomCase } from "../support/random-cases.mjs";

const { openCounter, CounterOpenError, CounterUsageError } = counterApi;
const MAX_PID = 2 ** 31 - 1;
const SCOPE_NAMES = new Set(["thread", "process", "pid"]);

/** Opens and closes a counter: "opened", or the error it threw. */
function tryOpening(...args) {
  try {
    openCounter(...args).close();
    return "opened";
  } catch (error) {
    return error;
  }
}

function isInvalidScope(outcome) {
  return outcome instanceof CounterUsageError && outcome.code === "invalid-scope";
}

function isWholePid(pid) {
  return Number.isInteger(pid) && pid >= 1 && pid <= MAX_PID;
}

test("answers any value as a scope with a counter or one of its own errors", () => {
  forEachRandomCase(500, (random) => {
    const scope = random.value();
    const outcome = tryOpening(scope, random.value());
    assert.ok(
      outcome === "opened" ||
        outcome instanceof CounterUsageError ||
        outcome instanceof CounterOpenError,
      `${inspect(scope)} gave ${inspect(outcome)}`,
    );
  });
});

test("accepts exactly the whole pids from 1 to 2^31 - 1", () => {
  forEachRandomCase(500, (random) => {
    const pid = random.number();
    const outcome = tryOpening({ scope: "pid", pid });
    assert.equal(isInvalidScope(outcome), !isWholePid(pid), `pid ${pid} gave ${inspect(outcome)}`);
  });
});

test("classifies structured scopes exactly", () => {
  forEachRandomCase(500, (random) => {
    const scope = {
      scope: random.pick(["thread", "process", "pid", "threads", ""]),
      pid: random.pick([undefined, null, random.number(), process.pid, "7"]),
      children: random.pick([undefined, null, true, false, "yes", 0]),
    };
    // Like the TypeScript types, null is refused: only a missing field means "not given".
    const pidIsNumber = scope.pid === undefined || typeof scope.pid === "number";
    const childrenIsBoolean = scope.children === undefined || typeof scope.children === "boolean";
    const valid =
      SCOPE_NAMES.has(scope.scope) &&
      pidIsNumber &&
      childrenIsBoolean &&
      (scope.scope !== "pid" || isWholePid(scope.pid));

    const outcome = tryOpening(scope);
    assert.equal(isInvalidScope(outcome), !valid, `${inspect(scope)} gave ${inspect(outcome)}`);
  });
});
