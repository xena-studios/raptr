// Settings that are a yes/no choice (`true`/`false`, `1`/`0`): shown as a switch.

/** The "on" and "off" values of a yes/no setting, or null when it's another kind. */
export function toggleOf(options: string[] | undefined): { on: string; off: string } | null {
  if (options?.length !== 2) return null;
  const set = new Set(options.map((o) => o.toLowerCase()));
  if (set.has("true") && set.has("false")) return { on: "true", off: "false" };
  if (set.has("1") && set.has("0")) return { on: "1", off: "0" };
  return null;
}
