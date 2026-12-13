import { describe, expect, it } from "vitest";
import { ENGINES, enginesList } from "./shared";

describe("engines", () => {
  it("offers MySQL after MariaDB", () => {
    expect(ENGINES.map((e) => e.id)).toEqual(["mariadb", "mysql", "postgres", "valkey", "mongodb"]);
    expect(ENGINES.find((e) => e.id === "mysql")).toMatchObject({ name: "MySQL", memory: 512 });
  });

  it("lists the engines a plugin works with", () => {
    expect(enginesList(["mariadb", "mysql", "postgres"])).toBe("MariaDB, MySQL or PostgreSQL");
    expect(enginesList(["mariadb", "mysql"])).toBe("MariaDB or MySQL");
    expect(enginesList(["postgres"])).toBe("PostgreSQL");
    expect(enginesList(["mariadb", "mysql", "postgres", "mongodb"])).toBe(
      "MariaDB, MySQL, PostgreSQL or MongoDB",
    );
  });
});
