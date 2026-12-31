# Proposal: enforce auction priority for mSOL reserve allocations

**Request for maintainer review.** Should [MIP-19, section 1](https://forum.marinade.finance/t/1969)
apply to the order of individual positive stake deltas for mSOL? If so, the
program should enforce that order while keeping execution open to any caller.
This proposal changes no deployed behavior.

## Why targets alone are insufficient

A target answers “how much can this validator receive?” Priority answers
“who receives the next available stake?” They differ when the reserve cannot
fill every shortfall. [StakeReserve::process](../programs/marinade-finance/src/instructions/crank/stake_reserve.rs)
computes a target from the selected validator's score, checks its active
balance and limits the transfer using the remaining delta. Those checks do
not establish whether a higher-ranked validator is still waiting. Ordering
transactions in a single operator's queue cannot establish that invariant
across independent callers.

For example, let A rank above B after commissions. Both have a shortfall of
80 SOL and the positive delta is 100 SOL. With a 1 SOL minimum and unchanged
state, the result should always be 80 SOL to A followed by 20 SOL to B,
regardless of who submits the work, pays fees or retries.

## Suggested contract

1. **Bind the order to an epoch.** Extend the existing score publication
   process to stage the canonical auction order of eligible vote keys. Use
   the finalized commission-adjusted ranking and its tie-breaks. Neither
   target size nor a live bid is a substitute for rank. Publish the state
   address, epoch, auction identifier, list length and ordered list together.
   Validate uniqueness, coverage and membership against the corresponding
   score set before activation. Publish the list for independent verification.
   The publisher already trusted for scores would also attest to rank.
2. **Freeze the list and keep a cursor.** A state-owned, epoch-scoped
   account can store vote keys in rank order with a writable next index.
   Stage large lists in chunks. Seal the complete list before use. Bind
   membership and scores to the same revision, and prevent changes that
   invalidate the list mid-pass. Never use a mutable validator index alone
   as the identity. Access one entry per step to bound compute.
3. **Check the next vote before mutation.** Any caller can process that
   entry. For an out-of-order or stale request, leave the cursor, reserve,
   extra-run allowance and validator accounting unchanged. Preserve the
   existing rent handling for successful no-ops. A failed transaction must
   roll back all effects. Serialize the check, delegation and cursor advance
   on the same writable state. All entry points for positive reserve
   allocations must observe the same rule, including legacy calls.
4. **Make progress permissionless.** Advance only after a successful
   allocation or an on-chain proof that this entry cannot receive stake
   in the pass. Examples include an already satisfied target or a shortfall
   below the minimum after applying the existing dust rule. Require the
   correct vote and accounts even for a skip. Missing accounts, caller
   errors and transient CPI failures are never reasons to skip. A zero
   or negative delta must not consume a rank. Recompute the live delta
   and shortfall on every step and retain the existing stake safety checks.
   Apply those checks within the frozen pass limits below.
5. **Separate new liquidity from the current pass.** At pass start fix the
   positive delta budget and the total stake target used to derive individual
   targets. At each step cap the remaining budget by the live positive delta
   and each target by its live value. Neither cap can increase during the
   pass. Apply the dust rule only within that budget. New deposits cannot
   increase a lower rank's allocation or invalidate an earlier skip. Reserve
   the increase for an authorized new pass starting at the highest rank,
   rechecking all skipped entries before lower ranks can use new funds.
   This avoids cursor resets on tiny deposits. Preserve existing limits on
   repeat allocations. A retry cannot open a pass. Retire prior epochs and
   reject replay. Keep negative deltas independent.

## Acceptance example

This executable specification illustrates only ordering for a fixed positive
delta, integral SOL amounts and a 1 SOL minimum. A caller can always retry
the correct next entry. Run with `rustdoc --test Docs/Reserve-Priority.md`.

```rust
fn allocate(requests: &[usize], mut available: u64, shortfalls: [u64; 2]) -> [u64; 2] {
    let mut next = 0;
    let mut received = [0; 2];
    for &rank in requests {
        if rank != next || next >= shortfalls.len() || available == 0 {
            continue;
        }
        let amount = shortfalls[next].min(available);
        received[next] = amount;
        available -= amount;
        next += 1;
    }
    received
}

assert_eq!(allocate(&[1], 100, [80, 80]), [0, 0]);
for calls in [&[0, 1][..], &[1, 0, 1], &[1, 1, 0, 0, 1, 1]] {
    assert_eq!(allocate(calls, 100, [80, 80]), [80, 20]);
    assert_eq!(allocate(calls, 50, [80, 80]), [50, 0]);
    assert_eq!(allocate(calls, 50, [0, 80]), [0, 50]);
    assert_eq!(allocate(calls, 0, [80, 80]), [0, 0]);
}
```

For a changing-balance test, suppose the pass starts with a 4 SOL budget.
A is skipped with a 0.5 SOL shortfall below the minimum. A deposit of 2 SOL
would raise A's shortfall to 1.5 SOL under fresh targets. B can receive at
most the original 4 SOL this pass. If a new pass is authorized, A must be
considered before B for the additional 2 SOL. Conversely, if the available
delta falls to 3 SOL before B is processed, B can receive at most 3 SOL.

Before deployment, also test concurrent submissions, ties, stale and
incomplete lists, reordered validator indices, failed delegation and retry,
dust, epoch rollover, changing reserve balances, extra runs, rent refunds
and attempts to use the old instruction. Measure worst-case completion
time for a full pass, including skips, within the available stake window.

## Rollout decision

A missing or invalid list should pause positive allocations and alert
operators. This risks idle stake if publication fails. Allow recovery by
completing publication before the first allocation, without a caller-selected
fallback. Agree on the recovery authority and failure policy before activation.
Run the order in shadow mode, compare against finalized auctions and have
independent crank operators exercise retries before requiring the new
accounts at an announced epoch boundary. Program, publisher and client
changes would need separate review and audit.
