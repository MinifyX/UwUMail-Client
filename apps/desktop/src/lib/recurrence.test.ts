import { expect, it } from "vitest";
import { weekdayOf } from "./recurrence";

it("names weekdays like the rule does", () => {
  expect(weekdayOf("2026-09-23")).toBe("we");
  expect(weekdayOf("2026-09-27")).toBe("su");
});
