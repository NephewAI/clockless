// Seeded random cases for property tests. A failure names its seed; CLOCKLESS_TEST_SEED=<seed> replays it.

/** Runs `check(random)` for `count` cases, each with its own seed. */
export function forEachRandomCase(count, check) {
  const firstSeed = Number(process.env.CLOCKLESS_TEST_SEED ?? Math.floor(Math.random() * 2 ** 32));
  for (let index = 0; index < count; index++) {
    const seed = (firstSeed + index) >>> 0;
    try {
      check(createRandom(seed));
    } catch (error) {
      error.message = `${error.message} (replay with CLOCKLESS_TEST_SEED=${seed})`;
      throw error;
    }
  }
}

/** The same for async checks. */
export async function forEachRandomCaseAsync(count, check) {
  const firstSeed = Number(process.env.CLOCKLESS_TEST_SEED ?? Math.floor(Math.random() * 2 ** 32));
  for (let index = 0; index < count; index++) {
    const seed = (firstSeed + index) >>> 0;
    try {
      await check(createRandom(seed));
    } catch (error) {
      error.message = `${error.message} (replay with CLOCKLESS_TEST_SEED=${seed})`;
      throw error;
    }
  }
}

/** A mulberry32 generator with helpers for the values tests need. */
export function createRandom(seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return ((value ^ (value >>> 14)) >>> 0) / 2 ** 32;
  };
  const random = {
    fraction: next,
    integer: (min, max) => min + Math.floor(next() * (max - min + 1)),
    boolean: () => next() < 0.5,
    pick: (values) => values[Math.floor(next() * values.length)],
    /** Numbers biased towards the edges that break integer handling. */
    number: () =>
      random.pick([
        () => random.integer(-5, 5),
        () => random.integer(-(2 ** 31), 2 ** 31),
        () => random.pick([2 ** 31 - 1, 2 ** 31, 2 ** 32, 2 ** 32 + 1, 2 ** 53, -(2 ** 31) - 1]),
        () => random.integer(-1000, 1000) + random.pick([0.5, 0.25, 1e-9]),
        () => random.pick([NaN, Infinity, -Infinity, -0, Number.MAX_VALUE, Number.MIN_VALUE]),
      ])(),
    /** Any JavaScript value, nested a little. */
    value: (depth = 0) =>
      random.pick([
        () => undefined,
        () => null,
        () => random.boolean(),
        () => random.number(),
        () => random.pick(["", "thread", "process", "pid", "PID", "7", "everything", "\0"]),
        () => BigInt(random.integer(-10, 10)),
        () => Symbol("value"),
        () => () => {},
        () =>
          depth > 2
            ? {}
            : Array.from({ length: random.integer(0, 3) }, () => random.value(depth + 1)),
        () => (depth > 2 ? {} : random.object(depth + 1)),
      ])(),
    object: (depth = 0) => {
      const keys = ["scope", "pid", "children", "extra", "__proto__"];
      const object = {};
      for (const key of keys) {
        if (random.boolean()) object[key] = random.value(depth);
      }
      return object;
    },
  };
  return random;
}
