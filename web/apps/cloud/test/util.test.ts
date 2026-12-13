// Small pieces: how rate limits and the audit log count addresses, CSV fields, and the
// perms a role and its grants make.
import { describe, expect, it } from "vitest";
import { csvField } from "../src/routes/orgs.ts";
import { computePerms } from "../src/teams.ts";
import { ipBucket, ipPrefix } from "../src/util.ts";

describe("ipBucket", () => {
  it("keeps IPv4 as it is and counts IPv6 by its /64", () => {
    expect(ipBucket("198.51.100.7")).toBe("198.51.100.7");
    expect(ipBucket("2001:db8:1:2::1")).toBe("2001:db8:1:2::/64");
    expect(ipBucket("2001:0db8:0001:0002:ffff:ffff:ffff:ffff")).toBe("2001:db8:1:2::/64");
    expect(ipBucket("2001:DB8:1:2:aaaa::3")).toBe("2001:db8:1:2::/64");
    expect(ipBucket("::1")).toBe("0:0:0:0::/64");
    expect(ipBucket("2001:db8::")).toBe("2001:db8:0:0::/64");
  });
});

describe("ipPrefix", () => {
  it("keeps IPv4 by its /24 and IPv6 by its /64, never a whole address", () => {
    expect(ipPrefix("198.51.100.7")).toBe("198.51.100.0/24");
    expect(ipPrefix("2001:db8:1:2::1")).toBe("2001:db8:1:2::/64");
    expect(ipPrefix("unknown")).toBeNull();
    expect(ipPrefix("1.2.3")).toBeNull();
  });
});

describe("csvField", () => {
  it("quotes what needs quoting and defuses formulas", () => {
    expect(csvField("plain")).toBe("plain");
    expect(csvField(null)).toBe("");
    expect(csvField(42)).toBe("42");
    expect(csvField('a "b", c')).toBe('"a ""b"", c"');
    expect(csvField("two\nlines")).toBe('"two\nlines"');
    expect(csvField("=HYPERLINK(1)")).toBe("'=HYPERLINK(1)");
    expect(csvField("@x,y")).toBe('"\'@x,y"');
  });
});

describe("computePerms", () => {
  const g = (target: string, permissions: string[]) => ({
    target,
    permissions: JSON.stringify(permissions),
  });

  it("gives owners and admins everything, protected, whatever their grants", () => {
    for (const role of ["owner", "admin"])
      expect(computePerms(role, [g("server:x", ["kill"])])).toEqual({
        machine: ["*"],
        protected: true,
      });
  });

  it("adds grants by target to the role's machine perms, and drops unknown names", () => {
    expect(
      computePerms("viewer", [
        g("machine", ["power", "admin", "*"]),
        g("server:a", ["kill", "nonsense"]),
        g("group:prod", ["files.read"]),
        g("bogus", ["delete"]),
      ]),
    ).toEqual({
      machine: ["status", "console.read", "power"],
      servers: { a: ["kill"] },
      groups: { prod: ["files.read"] },
      protected: false,
    });
  });

  it("is null when nothing is granted anywhere", () => {
    expect(computePerms("guest", [])).toBeNull();
    expect(computePerms("guest", [g("server:a", ["admin"])])).toBeNull();
    expect(computePerms("nobody", [])).toBeNull();
    expect(computePerms("guest", [g("server:a", ["status"])])).toEqual({
      servers: { a: ["status"] },
      protected: false,
    });
  });
});
