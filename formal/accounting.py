#!/usr/bin/env python3
"""Z3 proofs of the mSOL share-price accounting, over unbounded integers.

The formulas below are TRANSCRIBED from the instruction handlers named in each theorem;
nothing checks the transcription automatically. See formal/README.md.

    pip install z3-solver==5.5.0.0 && python3 formal/accounting.py

V = total_virtual_staked_lamports, S = msol_supply. The mSOL price is V / S, so
"price does not fall" is  V' * S >= V * S'.
Theorems are expected to be `unsat` when negated. Entries in KNOWN_GAPS are statements
that are FALSE, kept with the exact bound that does hold.
Exit code is non-zero if any result differs from what is expected.
"""

import sys
from concurrent.futures import ProcessPoolExecutor

from z3 import And, If, Implies, Int, IntVal, Not, Solver, sat

TIMEOUT_MS = 20_000
THEOREMS, KNOWN_GAPS = [], []


def theorem(f):
    THEOREMS.append(f)
    return f


def known_gap(f):
    KNOWN_GAPS.append(f)
    return f


class Model:
    """Integer variables and the facts assumed about them."""

    def __init__(self):
        self.facts = []
        self.inputs = []
        self.n = 0

    def nat(self, name):
        v = Int(name)
        self.inputs.append(v)
        self.facts.append(v >= 0)
        return v

    def pos(self, name):
        v = Int(name)
        self.facts.append(v > 0)
        return v

    def floor_div(self, amount, num, den):
        """calc::proportional with den > 0"""
        self.n += 1
        q = self.nat(f"q{self.n}")
        self.facts += [q * den <= amount * num, amount * num < (q + 1) * den]
        return q

    def fee(self, amount):
        """Any checked fee, see checked_fee_is_bounded"""
        self.n += 1
        f = self.nat(f"fee{self.n}")
        self.facts.append(f <= amount)
        return f


def zmin(a, b):
    return If(a <= b, a, b)


def deposit(m):
    """user/deposit.rs. Returns pool and liquidity-pool deltas."""
    V, S, L, leg = m.pos("V"), m.pos("S"), m.nat("lamports"), m.nat("msol_leg")
    order = m.floor_div(L - m.fee(L), S, V)
    swapped = zmin(order, leg)
    partial = m.floor_div(swapped, V, S)
    sol_swapped = If(swapped > 0, If(order == swapped, L, partial), 0)
    return V, S, L, order, swapped, sol_swapped


# ------------------------------------------------------------------ calc.rs, fee.rs

@theorem
def proportional_of_a_part_is_bounded(m):
    """calc::proportional with numerator <= denominator (stubbed in formal/kani)"""
    amount, num, den = m.nat("amount"), m.nat("num"), m.pos("den")
    m.facts.append(num <= den)
    return m.floor_div(amount, num, den) <= amount


@theorem
def checked_fee_is_bounded(m):
    """Fee::apply and FeeCents::apply after check(). A result <= amount also means that
    the final `as u64` drops nothing."""
    amount, rate = m.nat("amount"), m.nat("rate")
    bp, cents = m.floor_div(amount, rate, IntVal(10_000)), m.floor_div(amount, rate, IntVal(1_000_000))
    return And(Implies(rate <= 10_000, bp <= amount), Implies(rate <= 1_000_000, cents <= amount))


# ------------------------------------------------------------------ price

@theorem
def deposit_price_does_not_fall(m):
    V, S, L, order, swapped, sol_swapped = deposit(m)
    V2, S2 = V + (L - sol_swapped), S + (order - swapped)
    return V2 * S >= V * S2


@theorem
def deposit_never_underflows(m):
    """`lamports - sol_swapped` in deposit.rs cannot panic"""
    V, S, L, order, swapped, sol_swapped = deposit(m)
    return And(sol_swapped <= L, swapped <= order)


@theorem
def deposit_stake_account_price_does_not_fall(m):
    V, S, stake = m.pos("V"), m.pos("S"), m.nat("stake")
    minted = m.floor_div(stake - m.fee(stake), S, V)
    return (V + stake) * S >= V * (S + minted)


@theorem
def rewards_with_protocol_fee_price_does_not_fall(m):
    """update.rs, delegation growth and UpdateDeactivated: fee minted at the old price"""
    V, S, rewards = m.pos("V"), m.pos("S"), m.nat("rewards")
    minted = m.floor_div(m.fee(rewards), S, V)
    return (V + rewards) * S >= V * (S + minted)


@theorem
def mev_rewards_with_protocol_fee_price_does_not_fall(m):
    """update.rs UpdateActive, extra_lamports: fee minted after the reserve was credited"""
    V, S, extra = m.pos("V"), m.pos("S"), m.nat("extra")
    V2 = V + extra
    minted = m.floor_div(m.fee(extra), S, V2)
    return V2 * S >= V * (S + minted)


@theorem
def bucket_moves_keep_virtual_total(m):
    """stake_reserve, deactivate_stake, emergency_unstake, partial_unstake, claim"""
    a, d, e, r, t = (m.nat(x) for x in ("active", "delayed", "emergency", "reserve", "tickets"))
    x = m.nat("x")

    def virtual(a, d, e, r, t):
        return If(a + d + e + r >= t, a + d + e + r - t, 0)

    v = virtual(a, d, e, r, t)
    return And(
        Implies(x <= r, virtual(a + x, d, e, r - x, t) == v),  # stake_reserve
        Implies(x <= a, virtual(a - x, d + x, e, r, t) == v),  # deactivate_stake
        Implies(x <= a, virtual(a - x, d, e + x, r, t) == v),  # emergency / partial unstake
        Implies(And(x <= r, x <= t), virtual(a, d, e, r - x, t - x) == v),  # claim
    )


@theorem
def update_deactivated_adds_exactly_the_rewards(m):
    """update.rs UpdateDeactivated with the delinquent upgrader done. The rent goes back to
    operational_sol_account, the rest of the account replaces the cooling-down amount."""
    a, cooling, r, last, bal, rent = (
        m.nat(x) for x in ("active", "cooling", "reserve", "last", "balance_wo_rent", "rent")
    )
    m.facts.append(last <= cooling)
    after = a + (cooling - last) + (r + (bal + rent) - rent)
    return after - (a + cooling + r) == bal - last


def withdraw_stake(m):
    """user/withdraw_stake_account.rs, treasury account valid"""
    V, S, msol = m.pos("V"), m.pos("S"), m.nat("msol")
    m.facts.append(msol <= S)
    value = m.floor_div(msol, V, S)
    split = value - m.fee(value)
    share = m.floor_div(split, S, V)
    fees = If(msol >= share, msol - share, 0)
    burned = msol - fees
    return V, S, msol, split, burned


@theorem
def withdraw_stake_account_user_not_overpaid(m):
    V, S, msol, split, burned = withdraw_stake(m)
    return And(split * S <= msol * V, burned <= msol, split <= V)


@theorem
def withdraw_stake_account_loss_is_below_one_msol_atom(m):
    """The bound that holds in place of the gap below: remaining holders lose less than
    the value of 1 mSOL atom (V/S lamports) per call."""
    V, S, msol, split, burned = withdraw_stake(m)
    return split * S < (burned + 1) * V


@theorem
def withdraw_stake_account_without_treasury_price_does_not_fall(m):
    V, S, msol = m.pos("V"), m.pos("S"), m.nat("msol")
    m.facts.append(msol <= S)
    value = m.floor_div(msol, V, S)
    split = value - m.fee(value)
    return (V - split) * S >= V * (S - msol)


@known_gap
def withdraw_stake_account_price_does_not_fall(m):
    V, S, msol, split, burned = withdraw_stake(m)
    m.facts += [V < 2 * S, V >= S]
    return (V - split) * S >= V * (S - burned)


# ------------------------------------------------------------------ round trips

@theorem
def deposit_then_redeem_is_not_profitable(m):
    """Mint, then value the minted mSOL at the new price: never more than was paid."""
    V, S, L = m.pos("V"), m.pos("S"), m.nat("lamports")
    minted = m.floor_div(L - m.fee(L), S, V)
    back = m.floor_div(minted, V + L, S + minted)
    return back <= L


# ------------------------------------------------------------------ liquidity pool
# Pool value as the program computes it: sol leg + floor(msol_leg * V / S)

@theorem
def liquid_unstake_lp_value_does_not_fall(m):
    V, S = m.pos("V"), m.pos("S")
    sol, leg, msol = m.nat("sol_leg"), m.nat("msol_leg"), m.nat("msol")
    fee = m.fee(msol)
    cut = m.fee(fee)
    paid = m.floor_div(msol - fee, V, S)
    m.facts.append(paid <= sol)
    before = m.floor_div(leg, V, S)
    after = m.floor_div(leg + msol - cut, V, S)
    return (sol - paid) + after >= sol + before


@theorem
def add_liquidity_lp_share_price_does_not_fall(m):
    T, LP, L = m.pos("pool_value"), m.pos("lp_supply"), m.nat("lamports")
    shares = m.floor_div(L, LP, T)
    return (T + L) * LP >= T * (LP + shares)


@theorem
def remove_liquidity_both_legs_per_share_do_not_fall(m):
    LP, tokens, sol, leg = m.pos("lp_supply"), m.nat("tokens"), m.nat("sol"), m.nat("msol_leg")
    m.facts.append(tokens <= LP)
    sol_out, msol_out = m.floor_div(tokens, sol, LP), m.floor_div(tokens, leg, LP)
    return And(
        sol_out <= sol,
        msol_out <= leg,
        (sol - sol_out) * LP >= sol * (LP - tokens),
        (leg - msol_out) * LP >= leg * (LP - tokens),
    )


# ------------------------------------------------------------------ runner

def solve(facts):
    s = Solver()
    s.set("timeout", TIMEOUT_MS)
    s.add(*facts)
    return s.check(), s


def check(job):
    name, expected = job
    m = Model()
    goal = globals()[name](m)
    # The assumptions must hold for some state with every input nonzero,
    # otherwise anything would be "proved".
    reachable, _ = solve(m.facts + [v > 0 for v in m.inputs])
    result, s = solve(m.facts + [Not(goal)])
    ok = str(result) == expected and reachable == sat
    verdict = {"sat": "counterexample", "unsat": "proved"}.get(str(result), "unknown")
    line = f"{'ok  ' if ok else 'FAIL'} {name}: {verdict}"
    if reachable != sat:
        line += f" (assumptions: {reachable})"
    if result == sat:
        model = s.model()
        line += " " + ", ".join(sorted(f"{d}={model[d]}" for d in model.decls()))
    return ok, line


def main():
    jobs = [(f.__name__, "unsat") for f in THEOREMS] + [(f.__name__, "sat") for f in KNOWN_GAPS]
    with ProcessPoolExecutor() as pool:
        results = list(pool.map(check, jobs))
    for _, line in results:
        print(line)
    return 0 if all(ok for ok, _ in results) else 1


if __name__ == "__main__":
    sys.exit(main())
