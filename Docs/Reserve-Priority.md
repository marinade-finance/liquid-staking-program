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
   allocation or an on-chain proof that the current target is satisfied
   or the amount is below the minimum after applying the existing dust
   rule. A repeat-allocation limit alone never justifies a skip. Require the
   correct vote and accounts even for a skip. Missing accounts, caller
   errors and transient CPI failures are never reasons to skip. A zero
   or negative delta must not consume a rank. Recompute the live delta
   and shortfall on every step and retain the existing stake safety checks.
   A skip is valid only while its eligibility checks hold. Apply the pass
   limits in step 5 and invalidate stale skips as described in step 6.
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
6. **Recheck earlier ranks after balance decreases.** A
   [stake withdrawal](../programs/marinade-finance/src/instructions/user/withdraw_stake_account.rs)
   can reduce a validator's active balance without adding anything to the
   reserve. Every path that reduces active balance, including unstaking
   and slash accounting, must invalidate the affected rank in the same
   transaction. Record the earliest affected rank on shared writable state
   using the sealed vote-to-rank mapping. If the rank is unavailable, mark
   the list for recheck from rank zero. Withdrawals must remain available.
   Before validating the next vote, use the earlier of the cursor and that
   recorded rank. A request for a later rank cannot clear the invalidation.
   Consume it only when the correct step commits, then continue in order,
   checking live eligibility again. Apply the same rule from rank zero for
   a global change that could make an earlier skip eligible.

   Rechecking does not replenish the budget, start a new pass or authorize
   a second payment. Retain the record of funded ranks across rewinds.
   An allocation that committed before the withdrawal stands.
7. **Stop the pass if the repeat limit blocks a higher rank.** Compute
   the eligible amount first, including live targets, the budget and dust
   rules. If positive and the rank cannot be funded again, atomically
   mark the pass blocked at that rank. Leave the cursor there and preserve
   the remaining reserve and extra-run allowance. No further allocation
   can occur in this pass, even on a retry or another invalidation. Only
   an independently authorized new pass may resume from the top, computing
   its budget from the live delta once and respecting epoch-wide repeat
   limits. If no extra pass is authorized, leave the stake in reserve for
   the next epoch. This can leave stake idle after a withdrawal. Monitor
   blocked passes and measure that cost before enabling this policy.

## Acceptance examples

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

For a withdrawal, suppose A was skipped at its 100 SOL target. B is short
10 SOL and the pass has 4 SOL left. A withdrawal reduces A's active balance
to 90 SOL before B is processed. Assume A's live target, after applying
the pass limits, is still at least 94 SOL. B's request must leave all 4 SOL
available for A.

Now consider a withdrawal from a **funded** rank.
A receives 80 SOL out of 100 SOL, then loses 10 SOL of active stake.
If A is eligible for another 10 SOL but cannot be funded again, neither
A nor B may receive the remaining 20 SOL in this pass. These examples
use fixed targets to isolate ordering. The program must recompute actual
targets at execution.

```rust
#[derive(Default)]
struct Pass {
    active: [u64; 2],
    remaining: u64,
    next: usize,
    funded: [bool; 2],
    blocked: bool,
}

impl Pass {
    fn withdraw(&mut self, rank: usize, amount: u64) {
        self.active[rank] -= amount;
        // Equivalent to applying the earliest invalidation before the next step.
        if !self.blocked {
            self.next = self.next.min(rank);
        }
    }

    fn step(&mut self, rank: usize) -> u64 {
        if self.blocked || rank != self.next || rank >= self.active.len() || self.remaining == 0 {
            return 0;
        }
        let targets = [100_u64, 20];
        let amount = targets[rank].saturating_sub(self.active[rank]).min(self.remaining);
        if amount > 0 && self.funded[rank] {
            self.blocked = true;
            return 0;
        }
        self.active[rank] += amount;
        self.remaining -= amount;
        self.funded[rank] |= amount > 0;
        self.next += 1;
        amount
    }
}

let mut skipped = Pass { active: [100, 10], remaining: 4, ..Pass::default() };
assert_eq!(skipped.step(0), 0);
skipped.withdraw(0, 10);
assert_eq!(skipped.step(1), 0);
assert_eq!(skipped.step(0), 4);
assert_eq!(skipped.step(1), 0);
assert_eq!(skipped.active, [94, 10]);

let mut paid = Pass { active: [20, 0], remaining: 100, ..Pass::default() };
assert_eq!(paid.step(0), 80);
paid.withdraw(0, 10);
assert_eq!(paid.step(1), 0); // B cannot bypass the recheck
assert_eq!(paid.step(0), 0); // A cannot be paid twice
assert!(paid.blocked);
for rank in [1, 0, 1] {
    assert_eq!(paid.step(rank), 0);
}
assert_eq!((paid.next, paid.remaining, paid.active), (0, 20, [90, 0]));
paid.withdraw(0, 1); // further withdrawals still work and cannot reopen this pass
assert_eq!(paid.active[0], 89);
assert!(paid.blocked);
assert_eq!(paid.step(1), 0);
assert_eq!(paid.remaining, 20);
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
and attempts to use the old instruction. Test withdrawals from skipped
and funded validators, multiple active-balance decreases in reverse rank
order, rollback of a withdrawal, and a reduced live target that still
justifies a skip. Verify that the earliest affected rank wins and no
rewind permits double funding. Measure completion time under repeated
invalidations as well as ordinary skips. If rechecks prevent completion
within the stake window, alert operators and carry unallocated stake
forward without bypassing priority.

## Rollout decision

A missing or invalid list should pause positive allocations and alert
operators. This risks idle stake if publication fails. Allow recovery by
completing publication before the first allocation, without a caller-selected
fallback. Agree on the recovery authority and failure policy before activation.
Run the order in shadow mode, compare against finalized auctions and have
independent crank operators exercise retries before requiring the new
accounts at an announced epoch boundary. Program, publisher and client
changes would need separate review and audit.
