"use client";

import { useEffect } from "react";

import { formatAmount } from "@/lib/amounts";
import type { Payout } from "@/lib/faucetApi";

import { CopyFull } from "./Copy";
import type { FaucetPayout } from "./useFaucetPayout";

// Polls in a row without an answer before the sheet says so.
const MAX_MISSED_POLLS = 3;

/** Mint from a faucet service, which signs and pays: the person only asks, once a day. */
export function FaucetMintSheet({ faucetPayout, accountLabel, onClose }: {
  faucetPayout: FaucetPayout;
  accountLabel: string;
  onClose: () => void;
}) {
  const { info, payout, error, isAsking } = faucetPayout;
  useEffect(() => {
    void faucetPayout.open();
    // Once, when the sheet opens. After a failure, Mint reads what it missed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const [message, detail] =
    payout === undefined || info === undefined
      ? []
      : payoutText(payout, formatAmount(info.payout), faucetPayout.isEarlier === true);
  const isSilent = (faucetPayout.missedPolls ?? 0) >= MAX_MISSED_POLLS;

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-labelledby="mint-title">
      <div className="sheet">
        <h2 id="mint-title">Mint</h2>
        <div className="step">Test tokens from the faucet, to {accountLabel}</div>
        <p>{info === undefined ? "Once a day" : `${formatAmount(info.payout)}, once a day`}</p>
        {/* Always there: a screen reader reads out what changes in it, not what comes with it. */}
        <div role="status">
          {message !== undefined && (
            <p className="note">
              <strong>{message}</strong>
              <br />
              {isSilent ? "The faucet doesn't answer. Still trying." : detail}
            </p>
          )}
        </div>
        {payout !== undefined && payout.state !== "queued" && (
          <CopyFull explore="tx" value={payout.hash} what="transaction hash" />
        )}
        {error !== undefined && <p className="error" role="alert">{error}</p>}
        <div className="sheet-actions">
          {payout === undefined ? (
            <>
              <button className="btn" onClick={onClose}>
                Cancel
              </button>
              <button className="btn primary big" onClick={faucetPayout.ask} disabled={isAsking}>
                {isAsking ? "Asking…" : "Mint"}
              </button>
            </>
          ) : (
            <button className="btn primary big" onClick={onClose}>
              Done
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

/** What the sheet says of `payout`, of `amount`, and the detail below it, as the faucet's page does. */
function payoutText({ state }: Payout, amount: string, isEarlier: boolean): [message: string, detail: string] {
  switch (state) {
    case "queued":
      return ["You're in line", "The faucet sends your STRK as soon as it can."];
    case "sent":
      return ["Sent", "Waiting for a block to include it."];
    case "included":
      return isEarlier
        ? [`You already got today's ${amount}`, "This is your latest payout. You can ask again a day after you asked for it."]
        : [`${amount} arrived`, "You can ask again tomorrow."];
  }
}
