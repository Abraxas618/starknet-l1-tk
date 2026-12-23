import { type Dispatch, type SetStateAction, useEffect, useRef, useState } from "react";

import { type FaucetApi, type FaucetInfo, PAYOUT_GONE, type Payout, faucetErrorText } from "@/lib/faucetApi";
import { type SentTransaction, withPayout } from "@/lib/sentLog";

/** One account's payout, as the Mint sheet shows it. */
interface PayoutView {
  /** As the faucet last answered; `undefined` before an answer. */
  payout?: Payout | undefined;
  /** Whether it was included before the person asked now. */
  isEarlier?: boolean;
  error?: string | undefined;
  /** Polls in a row without an answer. */
  missedPolls?: number;
  /** Whether a request for the payout waits for its answer. */
  isAsking?: boolean;
}

export interface FaucetPayout extends PayoutView {
  /** `undefined` until the faucet answers. */
  info: FaucetInfo | undefined;
  /**
   * Call when the sheet opens: reads `info`, and forgets a payout that arrived and an error, unless
   * it says that the faucet forgot the payout, which can happen while the sheet is closed.
   */
  open: () => Promise<void>;
  ask: () => Promise<void>;
}

/**
 * The payout of the account at `address` from `faucet`: asks for it, then asks once per block
 * interval how far it is until a block has it, whether or not the Mint sheet is open. `sent`, the
 * wallet's log, gets its transaction. The payout is followed after a reload too, and again when a
 * reorg takes its transaction off the chain, since the log then holds one that no block includes.
 */
export function useFaucetPayout({ faucet, address, blockIntervalSeconds, sent, setSent }: {
  faucet: FaucetApi | undefined;
  address: string | undefined;
  blockIntervalSeconds: number | undefined;
  sent: SentTransaction[];
  setSent: Dispatch<SetStateAction<SentTransaction[]>>;
}): FaucetPayout {
  const [info, setInfo] = useState<FaucetInfo>();
  // What `info` holds, for a call that runs while the page renders.
  const latestInfo = useRef<FaucetInfo>(undefined);
  const [views, setViews] = useState<ReadonlyMap<string, PayoutView>>(new Map());

  // The account the payout was last followed for, or could have been.
  const lastAddress = useRef<string>(undefined);

  const view = (address === undefined ? undefined : views.get(address)) ?? {};
  const isAsking = view.isAsking === true;
  const isOnItsWay =
    (view.payout !== undefined && view.payout.state !== "included") ||
    sent.some((entry) =>
      entry.payout === "current" && entry.transfers[0]?.to === address && entry.status?.kind !== "included");

  function update(recipient: string, change: (view: PayoutView) => PayoutView) {
    setViews((previous) => new Map(previous).set(recipient, change(previous.get(recipient) ?? {})));
  }

  async function readInfo(from: FaucetApi): Promise<FaucetInfo> {
    latestInfo.current ??= await from.info();
    setInfo(latestInfo.current);
    return latestInfo.current;
  }

  function take(recipient: string, from: FaucetInfo, payout: Payout | null, isEarlier: boolean) {
    update(recipient, () => (payout === null ? { error: PAYOUT_GONE } : { payout, isEarlier }));
    // The balance change of an earlier payout is in Activity already, as received.
    if (isEarlier) return;
    const entry = payout === null || payout.state === "queued" ? undefined : payoutEntry(recipient, from, payout);
    setSent((previous) => withPayout(previous, recipient, entry));
  }

  async function open() {
    if (faucet === undefined || address === undefined) return;
    update(address, (previous) => previous.payout?.state === "included"
      ? {}
      : { ...previous, error: previous.error === PAYOUT_GONE ? PAYOUT_GONE : undefined });
    try {
      await readInfo(faucet);
    } catch (error) {
      // An error shown meanwhile answers what the person did since.
      update(address, (previous) => ({ ...previous, error: previous.error ?? faucetErrorText(error) }));
    }
  }

  async function ask() {
    if (faucet === undefined || address === undefined) return;
    update(address, (previous) => ({ ...previous, error: undefined, isAsking: true }));
    try {
      const from = await readInfo(faucet);
      const payout = await faucet.requestPayout(address);
      take(address, from, payout, payout.state === "included" && !isOnItsWay);
    } catch (error) {
      update(address, (previous) => ({ ...previous, error: faucetErrorText(error), isAsking: false }));
    }
  }

  useEffect(() => {
    const isOtherAccount = lastAddress.current !== address;
    lastAddress.current = address;
    // A poll that ends after the person asks again would undo that answer.
    if (faucet === undefined || address === undefined || blockIntervalSeconds === undefined || !isOnItsWay || isAsking) {
      return;
    }
    let live = true;
    let reading = false;
    async function poll(from: FaucetApi, recipient: string) {
      if (reading || document.hidden) return;
      reading = true;
      try {
        const [payer, payout] = await Promise.all([readInfo(from), from.payout(recipient)]);
        if (live) take(recipient, payer, payout, false);
      } catch {
        if (live) update(recipient, (previous) => ({ ...previous, missedPolls: (previous.missedPolls ?? 0) + 1 }));
      } finally {
        reading = false;
      }
    }
    const refresh = () => void poll(faucet, address);
    // What the log says after a reload, or `view` after a visit to another account, can be out of
    // date.
    if (view.payout === undefined || isOtherAccount) refresh();
    const timer = setInterval(refresh, blockIntervalSeconds * 1_000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      live = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
    // An answer changes `view`, and must not start the interval over.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [faucet, address, blockIntervalSeconds, isOnItsWay, isAsking]);

  return { ...view, info, open, ask };
}

/** The log's entry for `payout`, which `from` pays to `recipient`. */
function payoutEntry(
  recipient: string,
  from: FaucetInfo,
  payout: Exclude<Payout, { state: "queued" }>,
): SentTransaction {
  return {
    kind: "mint",
    hash: payout.hash,
    fromLabel: "Faucet",
    from: from.address,
    nonce: payout.nonce,
    transfers: [{ to: recipient, amount: from.payout }],
    amount: from.payout,
    gas: undefined,
    maxFee: undefined,
    sentAt: Date.now(),
    signingMs: 0,
    answer: { kind: "accepted", hash: payout.hash, where: "pool" },
    status: undefined,
    payout: "current",
  };
}
