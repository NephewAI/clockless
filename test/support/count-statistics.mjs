// Summaries of repeated counts.

/** The largest and smallest count and how far apart they are. */
export function measureSpread(values) {
  const max = Math.max(...values);
  const min = Math.min(...values);
  return { max, min, absolute: max - min, relative: (max - min) / min };
}

/** How many values lie within `tolerance` of the median; V8 tier-ups can shift a few readings. */
export function countNearMedian(values, tolerance) {
  const sorted = [...values].sort((a, b) => a - b);
  const median = sorted[Math.floor(sorted.length / 2)];
  return values.filter((value) => Math.abs(value - median) <= tolerance).length;
}
