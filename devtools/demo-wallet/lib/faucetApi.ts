/**
 * The faucet service (`spq-faucet`) as the wallet calls it: JSON-RPC straight from the browser, as
 * the node's API. Its methods and error codes are those of `docs/DEVNET.md`, "A faucet".
 */

import { NodeApi, NodeApiError, asDecimal, asDecimalNumber, asDigest, asName, asRecord } from "./nodeApi";

const PAYOUT_STATES = ["queued", "sent", "included"] as const;

/**
 * One address's payout. Its transaction can change until a block includes it, and again if a reorg
 * removes that block.
 */
export type Payout = { state: "queued" } | { state: "sent" | "included"; hash: string; nonce: number };

export interface FaucetInfo {
  /** The account that pays. */
  address: string;
  /** What one payout pays, in base units, a decimal string. */
  payout: string;
}

/** The faucet service's API at `endpoint`. */
export class FaucetApi {
  private readonly rpc: NodeApi;

  constructor(endpoint: string, fetchImpl?: typeof fetch) {
    this.rpc = new NodeApi(endpoint, fetchImpl);
  }

  async info(): Promise<FaucetInfo> {
    const result = asRecord(await this.rpc.call("faucet_getInfo", undefined), "faucet");
    return { address: asDigest(result.address, "faucet address"), payout: asDecimal(result.payout, "payout amount") };
  }

  /** Asks for a payout to `address`. The answer is the payout it already has, if it has one. */
  async requestPayout(address: string): Promise<Payout> {
    return parsePayout(await this.rpc.call("faucet_requestPayout", { address: address.toLowerCase() }));
  }

  /** The payout of `address`, or `null` if the faucet holds none. */
  async payout(address: string): Promise<Payout | null> {
    const result = await this.rpc.call("faucet_getPayout", { address: address.toLowerCase() });
    return result === null ? null : parsePayout(result);
  }
}

/** The faucet service at `NEXT_PUBLIC_SPQ_FAUCET_URL`; `undefined` when the variable is not set. */
export function configuredFaucet(): FaucetApi | undefined {
  const url = process.env.NEXT_PUBLIC_SPQ_FAUCET_URL;
  return url ? new FaucetApi(url) : undefined;
}

function parsePayout(value: unknown): Payout {
  const record = asRecord(value, "payout");
  const state = asName(record.state, PAYOUT_STATES, "payout state");
  if (state === "queued") return { state };
  return { state, hash: asDigest(record.hash, "payout hash"), nonce: asDecimalNumber(record.nonce, "payout nonce") };
}

// These texts are those of the faucet's own page (`faucet_page.html`), whose first names the address.
export const PAYOUT_GONE = "The faucet no longer has this payout. It may have arrived or still arrive: check your balance before you ask again.";
const NO_ANSWER = "Can't reach the faucet. Try again in a minute.";
/** By the code of the faucet's error. */
const REFUSALS: ReadonlyMap<number, string> = new Map([
  [-32602, "Enter an address: 0x and 64 hex digits."],
  [1, "That is the faucet's own address. Enter yours."],
  [2, "The faucet is busy. Try again in a few minutes."],
  [3, "Your network asked for too many payouts in the last day. Try again later."],
  [4, "The faucet can't tell where your request came from."],
]);

/** Why a call to the faucet failed with `error`, for a person. */
export function faucetErrorText(error: unknown): string {
  return (error instanceof NodeApiError ? REFUSALS.get(error.code) : undefined) ?? NO_ANSWER;
}
