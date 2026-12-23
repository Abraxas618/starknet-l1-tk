import { describe, expect, it } from "vitest";

import { parseRecipient, shortAddress } from "./recipient";

const address = "0x" + "Ab".repeat(32);

describe("parseRecipient", () => {
  it("reads a demo index, with or without #", () => {
    expect(parseRecipient("451", true)).toEqual({ kind: "index", index: 451 });
    expect(parseRecipient(" #0 ", true)).toEqual({ kind: "index", index: 0 });
  });

  it("refuses an index outside the demo range", () => {
    expect(parseRecipient("512", true)).toEqual({ kind: "invalid", reason: "Enter a full account address." });
  });

  it("refuses every number on a network without demo accounts", () => {
    for (const text of ["0", " #0 ", "511", "512"]) {
      expect(parseRecipient(text, false)).toEqual({ kind: "invalid", reason: "Enter an address." });
    }
  });

  it("reads an address in either case and lowers it, with or without demo accounts", () => {
    for (const hasDemoAccounts of [true, false]) {
      expect(parseRecipient(address, hasDemoAccounts)).toEqual({ kind: "address", address: address.toLowerCase() });
    }
  });

  it("refuses what is neither", () => {
    expect(parseRecipient("", true).kind).toBe("invalid");
    expect(parseRecipient("0x1234", true)).toEqual({ kind: "invalid", reason: "An address is 0x and 64 hex digits." });
    expect(parseRecipient("bob", true).kind).toBe("invalid");
    expect(parseRecipient("-3", true).kind).toBe("invalid");
  });
});

describe("shortAddress", () => {
  it("keeps the prefix, four digits and the last four", () => {
    expect(shortAddress("0x9e9e145e840ca3d8bbade52673dad2a9d3c94d7fa82aa5f914acdc8fe35f29dc")).toBe("0x9e9e…29dc");
  });
});
