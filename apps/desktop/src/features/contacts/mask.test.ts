import { describe, expect, it } from "vitest";
import { MASKED_DATE, maskEmail, maskPhone } from "./mask";

describe("maskPhone", () => {
  it("keeps three and two digits of a mobile number", () => {
    expect(maskPhone("13612345678")).toBe("136******78");
    expect(maskPhone("136 1234 5678")).toBe("136******78");
  });

  it("keeps two and two of a landline", () => {
    expect(maskPhone("58123412")).toBe("58****12");
  });

  it("does the same for numbers of other lengths", () => {
    expect(maskPhone("+49 30 5550199")).toBe("49*******99");
    expect(maskPhone("12345")).toBe("12*45");
    expect(maskPhone("")).toBe("");
  });
});

describe("maskEmail", () => {
  it("puts five stars on either side of the @, whatever the lengths", () => {
    expect(maskEmail("a@example.com")).toBe("a*****@*****.com");
    expect(maskEmail("albertxu@freelamp.com")).toBe("a*****@*****.com");
    // A subdomain keeps only the last part, so the masked address stays readable as one.
    expect(maskEmail("kim@mail.example.co.uk")).toBe("k*****@*****.uk");
  });

  it("hides what is not an address at all", () => {
    expect(maskEmail("not-an-address")).toBe("*****");
    expect(maskEmail("")).toBe("");
  });
});

describe("MASKED_DATE", () => {
  it("says nothing about the day", () => {
    expect(MASKED_DATE).toBe("****-**-**");
  });
});
