import type { ActiveAccount } from "@/lib/accounts";
import { formatAmount } from "@/lib/amounts";
import { DELAY_SECONDS, formatDuration } from "@/lib/duration";
import { ruleSigners } from "@/lib/policyChange";
import { shortAddress } from "@/lib/recipient";
import type { SentTransfer } from "@/lib/sentLog";
import type { Triplet } from "@/lib/signer/protocol";

import { Icon } from "./Icons";

export function CancellationReview(props: {
  account: ActiveAccount;
  transfers: SentTransfer[];
  labelOf: (address: string) => string;
  rule: Triplet;
  watcherDelayLevel: number | undefined;
  replaces: boolean;
}) {
  const baseDelay = DELAY_SECONDS[props.rule.delayLevel]!;
  const delay = Math.max(baseDelay, DELAY_SECONDS[props.watcherDelayLevel ?? 0]!);
  return (
    <div className="policy-review cancellation-review">
      <header>
        <div className="title-line">
          <span className="policy-mark"><Icon name="undo" size={22} /></span>
          <div>
            <h2 id="policy-title">Cancel all waiting transfers?</h2>
            <div className="byline">{props.account.label} · {shortAddress(props.account.address)}</div>
          </div>
        </div>
      </header>
      <div className="note warn policy-warning">
        <Icon name="alert" size={17} />
        <div>
          <strong>{delay === 0
            ? "Cancellation adds no extra delay"
            : `Outgoing transfers will be blocked for ${delayDuration(delay)}`}</strong>
          <p>{delay === 0
            ? "Your usual transfer rules still apply, including any delay before funds are released."
            : "The wait starts when a block includes the cancellation. You can still receive funds."}</p>
          {props.watcherDelayLevel !== undefined && <p>
            {delay > baseDelay
              ? "A watchtower alert sets this delay. Further alerts can extend the wait."
              : "Watchtower alerts can extend the wait."}
          </p>}
          {props.replaces && <p>This also replaces your pending policy change.</p>}
        </div>
      </div>
      <p>
        Resubmitting your current policy cancels all transfers still waiting for release, including those
        sent elsewhere. It can’t reverse released transfers.
      </p>
      {props.transfers.length === 0 ? (
        <p role="alert" className="error">No transfers are still waiting in Activity. Go back to check their status.</p>
      ) : (
        <>
          <strong>Waiting transfers shown here</strong>
          <ul className="review-transfers">
            {props.transfers.map(({ to, amount }, index) => (
              <li key={index}>
                <Icon name="clock" size={16} />
                <span title={to}>{props.labelOf(to)}</span>
                <span className="spacer" />
                <strong className="num">{formatAmount(amount)}</strong>
              </li>
            ))}
          </ul>
        </>
      )}
      <div className="policy-item">
        Approval
        <strong>{!props.rule.guardianRequired && props.rule.ownerThreshold === 1 ? "Owner only" : ruleSigners(props.rule)}</strong>
      </div>
    </div>
  );
}

function delayDuration(seconds: number) {
  return formatDuration(seconds).replace(/ min$/, " minutes").replace(/ h$/, " hours");
}
