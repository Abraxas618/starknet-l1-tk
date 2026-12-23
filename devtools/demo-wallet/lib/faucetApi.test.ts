import { afterEach, describe, expect, it, vi } from "vitest";

import { FaucetApi, configuredFaucet, faucetErrorText } from "./faucetApi";
import { NodeApiError, TIMED_OUT } from "./nodeApi";

const address = "0x" + "ab".repeat(32);
const hash = "0x" + "cd".repeat(32);

/** A faucet that answers every call with `answer`, and the calls it got. */
function fakeFaucet(answer: { result: unknown } | { error: { code: number; message: string } }) {
  const calls: { url: string; method: string; params: unknown }[] = [];
  const fetchImpl = (async (url: string | URL | Request, init?: RequestInit) => {
    const [call] = JSON.parse(String(init?.body)) as [{ id: number; method: string; params?: unknown }];
    calls.push({ url: String(url), method: call.method, params: call.params });
    return new Response(JSON.stringify([{ jsonrpc: "2.0", id: call.id, ...answer }]));
  }) as typeof fetch;
  return { calls, faucet: new FaucetApi("https://faucet.test/v0", fetchImpl) };
}

afterEach(() => vi.unstubAllEnvs());

describe("configuredFaucet", () => {
  it("is absent unless the variable names a URL", () => {
    vi.stubEnv("NEXT_PUBLIC_SPQ_FAUCET_URL", undefined);
    expect(configuredFaucet()).toBeUndefined();
    vi.stubEnv("NEXT_PUBLIC_SPQ_FAUCET_URL", "");
    expect(configuredFaucet()).toBeUndefined();
    vi.stubEnv("NEXT_PUBLIC_SPQ_FAUCET_URL", "https://faucet.test/v0");
    expect(configuredFaucet()).toBeInstanceOf(FaucetApi);
  });
});

describe("FaucetApi", () => {
  it("reads what a payout pays and from which account", async () => {
    const { calls, faucet } = fakeFaucet({
      result: { address, payout: "10000000000000000000", payout_interval_seconds: "86400" },
    });
    expect(await faucet.info()).toEqual({ address, payout: "10000000000000000000" });
    expect(calls).toEqual([{ url: "https://faucet.test/v0", method: "faucet_getInfo", params: undefined }]);
  });

  it("asks for a payout and reads one with the address in lower case", async () => {
    const { calls, faucet } = fakeFaucet({ result: { state: "sent", hash, nonce: "7" } });
    const upperCase = "0x" + "AB".repeat(32);
    expect(await faucet.requestPayout(upperCase)).toEqual({ state: "sent", hash, nonce: 7 });
    expect(await faucet.payout(upperCase)).toEqual({ state: "sent", hash, nonce: 7 });
    expect(calls.map(({ method, params }) => [method, params])).toEqual([
      ["faucet_requestPayout", { address }],
      ["faucet_getPayout", { address }],
    ]);
  });

  it("reads a queued payout, which has no transaction, and no payout", async () => {
    const queued = fakeFaucet({ result: { state: "queued", hash: null, nonce: null } });
    expect(await queued.faucet.requestPayout(address)).toEqual({ state: "queued" });
    expect(await fakeFaucet({ result: null }).faucet.payout(address)).toBeNull();
  });

  it.each([
    [{ state: "paid", hash, nonce: "7" }, "state is not one the wallet knows: paid"],
    [{ state: "sent", hash: null, nonce: "7" }, "payout hash is not 0x hex"],
    [{ state: "sent", hash: "0x", nonce: "7" }, "payout hash is not 32 bytes"],
    [{ state: "sent", hash: hash.slice(0, -2), nonce: "7" }, "payout hash is not 32 bytes"],
    [{ state: "included", hash, nonce: null }, "payout nonce is not a whole number"],
    [null, "payout is not an object"],
  ])("refuses the malformed payout %j", async (result, problem) => {
    await expect(fakeFaucet({ result }).faucet.requestPayout(address)).rejects.toThrow(problem);
  });

  it("refuses an amount that is no decimal string", async () => {
    await expect(fakeFaucet({ result: { address, payout: 10 } }).faucet.info()).rejects.toThrow(
      "payout amount is not a decimal amount",
    );
  });
});

describe("faucetErrorText", () => {
  it.each([
    [-32602, "Enter an address: 0x and 64 hex digits."],
    [1, "That is the faucet's own address. Enter yours."],
    [2, "The faucet is busy. Try again in a few minutes."],
    [3, "Your network asked for too many payouts in the last day. Try again later."],
    [4, "The faucet can't tell where your request came from."],
  ])("explains the faucet's refusal %i", async (code, text) => {
    const { faucet } = fakeFaucet({ error: { code, message: "REFUSED" } });
    const error = await faucet.requestPayout(address).catch((thrown: unknown) => thrown);
    expect(faucetErrorText(error)).toBe(text);
  });

  it.each([
    new TypeError("Failed to fetch"),
    new NodeApiError(TIMED_OUT, "no answer", undefined),
    new NodeApiError(-32603, "Internal error", undefined),
  ])("says that the faucet is out of reach after %s", (error) => {
    expect(faucetErrorText(error)).toBe("Can't reach the faucet. Try again in a minute.");
  });
});
