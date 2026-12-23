# Verification of the mSOL program

Nothing under `programs/` is changed for any of this.

| Part | Method | What it says |
| --- | --- | --- |
| `accounting.py` | proof (Z3), integers of any size | share-price math of the handlers and stake totals |
| `kani/` | proof (Kani) on the production Rust functions | fees, fee curve, `stake_delta`, stake-move cap, list removal |
| `svm/` | tests of the compiled program with the real Stake, Token and System programs | access control, epoch transitions, long random sequences |
| `mainnet_totals.py` | read-only check of live accounts | the stored totals match the lists today |
| `drift.py` | file hashes | a file behind the formulas changed, re-check them |

The formulas in `accounting.py` are transcribed by hand. `svm/tests/sequences.rs` compares the same formulas
with every balance change of the compiled program, so a wrong transcription or a changed handler shows up there.
That is testing, not proof.

## Run

```bash
cargo install --locked kani-verifier --version 0.69.0 && cargo kani setup
```

```bash
pip install z3-solver==5.5.0.0
```

```bash
formal/check.sh
```

```bash
python3 formal/mainnet_totals.py
```

The first build of `svm/` takes about 5 minutes; after that everything together takes a few minutes.
More random work, or one seed again (from `formal/svm`):

```bash
SEEDS=400 STEPS=500 cargo test --ignore-rust-version --test sequences -- --nocapture
```

```bash
FIRST_SEED=1234 SEEDS=1 cargo test --ignore-rust-version --test sequences -- --nocapture
```

## Proved

With V = `total_virtual_staked_lamports`, S = `msol_supply`, both nonzero:

- The mSOL price V/S does not fall on `deposit` (including swaps against the liquidity pool),
  `deposit_stake_account`, or rewards with the protocol fee minted.
- `stake_reserve`, `deactivate_stake`, `emergency_unstake`, `partial_unstake` and `claim` leave V unchanged;
  `merge_stakes` never lowers it. A slash lowers V by at most the slashed amount.
- `total_active_balance`, validator `active_balance` and both cooling-down totals keep matching the sums of the
  stake records through every instruction that changes them, without underflow.
- Depositing and redeeming at the resulting price never returns more than was paid.
- `withdraw_stake_account` never gives out more than the value of the mSOL supplied.
- Liquidity pool value does not fall on `liquid_unstake`; value per LP token does not fall on
  `add_liquidity` or `remove_liquidity`.
- The liquid unstake fee stays in [`lp_min_fee`, `lp_max_fee`] for every configuration `LiqPool::validate` accepts.
- `stake_delta` never orders staking of lamports owed to tickets, and never turns positive because of
  `emergency_cooling_down`.
- The stake-move counter restarts from zero in a new epoch and adds up within one.
- `List::remove` is a swap-remove that touches nothing else (lists of up to 3 two-byte records).

## Tested on the compiled program

- **Access:** all 28 instructions. Every signer is required; replacing any account by a copy at another address is
  rejected, except for the caller's own accounts, two that are not read, and `state` where only the authority
  recorded in it matters (the exact list is in `svm/tests/access.rs`). Also rejected: accounts owned by another program, additional accounts,
  everything but configuration while paused, and a second `initialize`.
- **Epoch transitions**, one step before and after each limit: ticket wait (one epoch and 30 minutes),
  stake-move cap, the stake-delta window and its once-per-epoch rule, extra runs, unstaked SOL arriving only in the
  next epoch, stakes deactivated by others, rewards counted once, and stake instructions refused while epoch rewards
  are being paid out.
- **Random sequences** of all balance-changing instructions with epochs, rewards, tips, slashes, gifts and burns:
  every balance matches the formulas, the price holds, and real lamports back the recorded ones.

## Known gaps

None of these lets anyone take funds. The tests expect them, so a change in behaviour shows up.

1. **`withdraw_stake_account` lowers the price by dust.** The burned mSOL is rounded down. Remaining holders lose
   less than the value of 1 mSOL atom per call (proved).
2. **`Fee::apply` can wrap for unchecked fees.** `max_stake_moved_per_epoch` is deliberately not limited to 100%.
   `u32::MAX` as "unlimited" wraps from 42,950 SOL under control and can come out as a cap near zero. Needs the
   admin key; mainnet uses 100%.
3. **A gift to the reserve makes `stake_reserve` and `claim` abort** when they need the whole reserve. They look at the
   real balance but subtract from the recorded one, so one lamport sent there is enough. Any update instruction syncs
   the two, and anyone may call it.
4. **`stake_delta` can exceed the reserve,** because it counts `delayed_unstake_cooling_down`. `stake_reserve` then fails.
5. **`partial_unstake` aborts** when tickets exceed everything that is staked or in reserve.

## Program versions

`svm/tests/rent.rs` describes the rent-reduction fix (commit d4e2023) and fails on older binaries.
Set `MARINADE_SO` to test another binary, for example one fetched with `solana program dump`.

## Not covered

- Proof, rather than testing, of access control and of the effects of other programs.
- Compromised admin or manager keys, and whether configuration values are sensible.
- The delinquent upgrader. It is finished on mainnet, and no instruction can restart it.
- Whether `create_canonical_stake` can be given a record already marked `Deactivating`. It checks the stake
  account but, unlike `merge_stakes`, not the record's status. The totals proof assumes it cannot happen;
  reading the code turned up no way to get there.
- Multiplying functions at full width in Kani: `proportional` and `apply` are checked on 8-bit amounts;
  larger values rely on the Z3 formulas. `linear_fee` uses a stub justified by a Z3 theorem.
- V = 0 or S = 0 in the proofs. The random sequences include pools that start empty.
- Token-2022, transaction size, and compute limits.
