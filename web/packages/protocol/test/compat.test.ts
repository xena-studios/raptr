import { describe, expect, it } from "vitest";
import { COMPAT_EXAMPLES, compatible, LOCAL_ONLY, PERMISSIONS, parseVersion } from "../src";

describe("compatible", () => {
  it("agrees with the engine's examples", () => {
    for (const [app, engine, want] of COMPAT_EXAMPLES) {
      expect(compatible(app, engine), `app ${app}, engine ${engine}`).toBe(want);
    }
  });

  it("parses versions", () => {
    expect(parseVersion("v1.2.3")).toEqual([1, 2, 3]);
    expect(parseVersion("0.2")).toEqual([0, 2, 0]);
    expect(parseVersion("0.2.0-rc.1")).toEqual([0, 2, 0]);
    expect(parseVersion("x.1")).toBeNull();
  });
});

describe("method table", () => {
  it("says what each method needs and what's local only", () => {
    expect(PERMISSIONS.delete_server).toBe("delete");
    expect(PERMISSIONS.machine_add).toBe("admin");
    expect(LOCAL_ONLY.has("open_path")).toBe(true);
    expect(LOCAL_ONLY.has("list_servers")).toBe(false);
  });
});
