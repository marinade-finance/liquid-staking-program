# Formal verification pilot: mSOL accounting

Two layers, because no single free tool handles both:

| Layer | Checks | Against |
| --- | --- | --- |
| Kani, `formal/kani` | fees, fee curve, `stake_delta`, virtual total, list removal | the production Rust functions |
| Z3, `formal/accounting.py` | share-price math of the instruction handlers, for integers of any size | formulas **transcribed by hand** from the handlers |

## Run

```bash
cargo install --locked kani-verifier --version 0.69.0 && cargo kani setup
```

```bash
cd formal/kani && cargo kani -Z stubbing -Z unstable-options --harness-timeout 2m -j 4 --output-format terse
```

```bash
pip install z3-solver==5.5.0.0 && python3 formal/accounting.py
```

Run both from the repository root. Kani takes about a minute, Z3 about a second. The proofs are a
separate crate that depends on the program; nothing under `programs/` is changed for them.

```bash
python3 formal/drift.py
```

`drift.py` fails when a file the Z3 formulas were transcribed from has changed (comments and whitespace are
ignored). Re-check the formulas against the code, then record the new state with `--update`.

## Proved

With V = `total_virtual_staked_lamports`, S = `msol_supply`, both nonzero:

- The mSOL price V/S does not fall on `deposit` (including swaps against the liquidity pool),
  `deposit_stake_account`, or rewards with the protocol fee minted.
- `stake_reserve`, `deactivate_stake`, `emergency_unstake`, `partial_unstake` and `claim` leave V unchanged; `merge_stakes` never lowers it.
- `total_active_balance`, validator `active_balance` and both cooling-down totals keep matching the sums of the
  stake records through every instruction that changes them, without underflow (delinquent upgrader done).
- A slash lowers V by at most the slashed amount.
- Depositing and redeeming at the resulting price never returns more than was paid.
- `withdraw_stake_account` never gives out more than the value of the mSOL supplied.
- Liquidity pool value does not fall on `liquid_unstake`; value per LP token does not fall on
  `add_liquidity` or `remove_liquidity`.
- The liquid unstake fee stays in [`lp_min_fee`, `lp_max_fee`] for every configuration `LiqPool::validate` accepts.
- `stake_delta` never orders staking of lamports owed to tickets, and never turns positive because of
  `emergency_cooling_down`.
- `List::remove` is a swap-remove that touches nothing else (lists of up to 3 two-byte records).

## Statements that turned out false

Each is kept as an expected failure, so a change in behaviour shows up.

1. **`withdraw_stake_account` can lower the price by dust.** The burned mSOL is rounded down.
   Remaining holders lose less than the value of 1 mSOL atom (V/S lamports) per call; this bound is proved.
   Rounding the burn up would remove it.
2. **`Fee::apply` can wrap for unchecked fees.** Its comment says no error is possible, but
   `max_stake_moved_per_epoch` is deliberately not limited to 100%. With 10M SOL under control the result
   exceeds u64 from 18,446,745 basis points (184,467%), so using `u32::MAX` as "unlimited" gives an arbitrary cap.
   Needs the admin key. Saturating to `u64::MAX` would remove it.
3. **A positive `stake_delta` can exceed the lamports in the reserve,** because it counts
   `delayed_unstake_cooling_down`. By reading the code, `stake_reserve` then aborts, so it delays staking and loses nothing.

## Not covered

- Whether `create_canonical_stake` can be given a record already marked `Deactivating`. It checks the stake
  account but, unlike `merge_stakes`, not the record's status. The totals proof assumes it cannot happen;
  reading the code turned up no way to get there.
- That the Z3 formulas match the handlers. `drift.py` only reports that a source file changed.
- Anchor account constraints, signers, PDAs and access control.
- CPI effects (SPL Token, System, Stake programs), which are assumed to do what they are asked.
- The delinquent upgrader, and whether the totals on mainnet match the lists today (the proof is that they stay matched).
- V = 0 or S = 0, where the program falls back to a 1:1 price.
- Multiplying functions at full width in Kani: `proportional` and `apply` are checked on 8-bit amounts;
  larger values rely on the Z3 formulas. `linear_fee` uses a stub justified by a Z3 theorem.
- The compiled SBF binary.
