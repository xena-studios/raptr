// Small pieces: how rate limits count addresses.
import { describe, expect, it } from "vitest";
import { ipBucket } from "../src/util.ts";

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
