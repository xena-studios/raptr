// Which engines this app works with: the same rule as the engine's
// `protocol::compatible` (crates/raptr-core/src/protocol/machines.rs), checked against
// its worked examples (COMPAT_EXAMPLES, from protocol.json) in test/compat.test.ts.
import { COMPAT_MINOR_SKEW } from "./gen/protocol";

/** Whether an app and an engine work together, and if not, which side should update. */
export type Compat = "ok" | "update_engine" | "update_app";

/** A version's [major, minor, patch], ignoring a leading `v` and any `-rc.1` or `+build`. */
export function parseVersion(version: string): [number, number, number] | null {
  const core = version.trim().replace(/^v+/, "").split(/[-+]/)[0] ?? "";
  const parts = core.split(".");
  if (parts.length === 0 || parts.length > 3 || parts.some((p) => !/^\d+$/.test(p))) {
    return null;
  }
  const [major = 0, minor = 0, patch = 0] = parts.map(Number);
  return [major, minor, patch];
}

/** The same major version and at most COMPAT_MINOR_SKEW minor versions apart, either way;
 * the side that's behind updates. An unreadable engine version is too old; an unreadable
 * app version (a development build) works with anything. */
export function compatible(appVersion: string, engineVersion: string): Compat {
  const engine = parseVersion(engineVersion);
  if (!engine) return "update_engine";
  const app = parseVersion(appVersion);
  if (!app) return "ok";
  const behind = (a: number[], b: number[]) =>
    (a[0] as number) < (b[0] as number) ||
    (a[0] === b[0] && (b[1] as number) - (a[1] as number) > COMPAT_MINOR_SKEW);
  if (behind(engine, app)) return "update_engine";
  if (behind(app, engine)) return "update_app";
  return "ok";
}
