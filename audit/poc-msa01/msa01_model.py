#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
MSA-01 exact-arithmetic model for Marinade liq_pool.

IMPORTANT — READ THIS FIRST:
This is an ARITHMETIC MODEL that mirrors the integer semantics of the real code
(floor division on u128 intermediates, u64 results, exact branch conditions),
transcribed VERBATIM from:
  - programs/marinade-finance/src/calc.rs            (proportional / shares_from_value / value_from_shares)
  - programs/marinade-finance/src/instructions/liq_pool/add_liquidity.rs
  - programs/marinade-finance/src/instructions/liq_pool/remove_liquidity.rs
  - programs/marinade-finance/src/state/liq_pool.rs  (check_liquidity_cap)
  - programs/marinade-finance/src/instructions/admin/initialize.rs (initial values)

It is NOT an Anchor integration test, NOT an on-chain test, and NOT executed on a
validator.  The real program could not be built in this environment (no Rust
toolchain; crates.io and release assets blocked) - see the Phase 2 report.
Outputs of this script are labeled "MODEL" everywhere.
"""

U64_MAX = 2**64 - 1

# ---------------- calc.rs (verbatim semantics) ----------------

def proportional(amount, numerator, denominator):
    """calc.rs:11-18: if denominator == 0 { Ok(amount) } else {
         u64::try_from((amount as u128)*(num as u128)/(den as u128)) }  [floor]"""
    if denominator == 0:
        return amount
    r = (amount * numerator) // denominator
    if r > U64_MAX:
        raise OverflowError("CalculationFailure")  # u64::try_from fails
    return r


def value_from_shares(shares, total_value, total_shares):
    """calc.rs:20-22"""
    return proportional(shares, total_value, total_shares)


def shares_from_value(value, total_value, total_shares):
    """calc.rs:24-31: if total_shares == 0 { Ok(value) } else { proportional(value, total_shares, total_value) }"""
    if total_shares == 0:
        return value
    return proportional(value, total_shares, total_value)


# ---------------- pool model ----------------

class DepositTooLow(Exception): pass
class WithdrawTooLow(Exception): pass
class LiquidityCapped(Exception): pass
class UnregisteredLPMinted(Exception): pass
class NotEnoughUserFunds(Exception): pass


class Pool:
    """Mirrors add_liquidity / remove_liquidity / check_liquidity_cap exactly."""
    # initialize.rs: rent_exempt_for_token_acc = Rent::minimum_balance(165) == 2_039_280
    # at the rent schedule used when the program was written (6960 lam/byte-year * 2y * (128+165))
    R = 2_039_280

    def __init__(self, liquidity_sol_cap=U64_MAX, min_deposit=1, min_withdraw=1,
                 tv=0, ms=0):
        self.sol_leg = self.R          # initialize: check_sol_leg requires == R
        self.msol_leg = 0
        self.lp_supply_virtual = 0     # LiqPool.lp_supply, starts 0 (initialize.rs)
        self.lp_mint_supply = 0        # real SPL LP mint supply
        self.cap = liquidity_sol_cap   # liq_pool.liquidity_sol_cap (default u64::MAX)
        self.min_deposit = min_deposit
        self.min_withdraw = min_withdraw
        self.tv = tv                   # state.total_virtual_staked_lamports (for msol_to_sol)
        self.ms = ms                   # state.msol_supply

    def msol_to_sol(self, msol_amount):
        """state/mod.rs msol_to_sol == value_from_shares(msol_amount, tv, ms)."""
        return value_from_shares(msol_amount, self.tv, self.ms)

    # add_liquidity.rs:60-152 exact order
    def add_liquidity(self, lamports):
        if lamports < self.min_deposit:                       # line 70
            raise DepositTooLow(f"DepositAmountIsTooLow({lamports}<{self.min_deposit})")
        # liq_pool.rs:87-97 check_liquidity_cap(lamports, sol_leg.lamports())
        if self.sol_leg + lamports > self.cap:                # line 81 -> liq_pool.rs:93
            raise LiquidityCapped(f"LiquidityIsCapped({self.sol_leg}+{lamports}>{self.cap})")
        if self.lp_mint_supply > self.lp_supply_virtual:      # line 88 UnregisteredLPMinted
            raise UnregisteredLPMinted
        self.lp_supply_virtual = self.lp_mint_supply          # line 92 sync real -> virtual
        sol_leg_available = self.sol_leg - self.R             # line 103 (plain subtraction)
        msol_leg_value = self.msol_to_sol(self.msol_leg)      # line 104
        total_value = sol_leg_available + msol_leg_value      # line 105
        shares = shares_from_value(lamports, total_value, self.lp_supply_virtual)  # line 114
        self.sol_leg += lamports                              # line 120 transfer
        self.lp_mint_supply += shares                         # line 133/147 mint_to(shares)
        self.lp_supply_virtual += shares                      # line 149 on_lp_mint
        return shares, total_value

    # remove_liquidity.rs:54-160 exact order
    def remove_liquidity(self, tokens):
        if tokens > self.lp_mint_supply:
            raise NotEnoughUserFunds("NotEnoughUserFunds")
        lps = self.lp_mint_supply                             # line 81
        if lps > self.lp_supply_virtual:                      # lines 83-86 "bug found" -> keep virtual
            pass
        else:
            self.lp_supply_virtual = lps                      # line 88
        sol_out = proportional(tokens, self.sol_leg - self.R, self.lp_supply_virtual)   # lines 92-95
        msol_out = proportional(tokens, self.msol_leg, self.lp_supply_virtual)          # lines 97-100
        if sol_out + self.msol_to_sol(msol_out) < self.min_withdraw:                    # lines 104-105
            raise WithdrawTooLow(f"WithdrawAmountIsTooLow({sol_out})")
        self.sol_leg -= sol_out                               # line 114 transfer SOL
        self.msol_leg -= msol_out                             # line 133 transfer mSOL
        self.lp_mint_supply -= tokens                         # burn
        self.lp_supply_virtual -= tokens                      # on_lp_burn
        return sol_out, msol_out

    def donate(self, lamports):
        """Plain system_program::transfer to liq_pool_sol_leg_pda - NO program code involved."""
        self.sol_leg += lamports

    def snapshot(self):
        return (f"sol_leg={self.sol_leg} (available={self.sol_leg - self.R}) "
                f"msol_leg={self.msol_leg} lp_mint_supply={self.lp_mint_supply} "
                f"lp_supply_virtual={self.lp_supply_virtual} cap={self.cap}")


# ---------------- helpers ----------------

def money(n):
    return f"{n} lamports ({n/1e9:.9f} SOL)"


def attack_fresh_pool(v, D, A=1, cap=U64_MAX):
    """TEST A-D sequence on a fresh pool. Returns dict of results."""
    p = Pool(liquidity_sol_cap=cap)
    out = {}
    k_a, T0 = p.add_liquidity(A)                     # TEST A
    out["A_attacker_shares"] = k_a
    out["A_state_after"] = p.snapshot()
    sol_before = p.sol_leg
    p.donate(D)                                      # TEST B
    out["B_sol_leg_before"] = sol_before
    out["B_sol_leg_after"] = p.sol_leg
    out["B_donation"] = D
    try:
        k_v, T_v = p.add_liquidity(v)                # TEST C
        out["C_status"] = "SUCCESS"
        out["C_victim_shares"] = k_v
        out["C_pool_value_before_victim"] = T_v
    except Exception as e:
        out["C_status"] = f"FAILED: {e}"
        out["C_victim_shares"] = None
        return out
    out["C_state_after"] = p.snapshot()
    sol_out, msol_out = p.remove_liquidity(k_a)      # TEST D
    out["D_attacker_sol_out"] = sol_out
    out["D_attacker_msol_out"] = msol_out
    out["D_attacker_invested"] = A + D
    out["D_attacker_profit"] = sol_out + msol_out - (A + D)
    # victim value if he holds k_v shares (liquidity left in pool):
    if k_v:
        val = value_from_shares(k_v, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply)
        out["D_victim_residual_value"] = val
        out["D_victim_loss"] = v - val
    else:
        out["D_victim_residual_value"] = 0
        out["D_victim_loss"] = v
    out["D_state_final"] = p.snapshot()
    return out


def partial_theft_scan(S_first, D_extra, v, dead=0, cap=U64_MAX, oz_offset=0, min_shares_fix=False):
    """Generic: attacker makes the FIRST deposit S_first (gets S_first shares, plus 'dead'
    locked shares if dead>0), donates D_extra, victim deposits v. Returns attacker profit
    and victim loss.  oz_offset>0 switches to OZ virtual-share arithmetic for both sides."""
    p = Pool(liquidity_sol_cap=cap)
    if dead:
        # dead-share variant: first deposit mints user=S_first and dead=dead shares
        k_a, _ = p.add_liquidity(S_first)
        # emulate extra dead shares minted to a locked address at first deposit:
        p.lp_mint_supply += dead
        p.lp_supply_virtual += dead
    else:
        k_a, _ = p.add_liquidity(S_first)
    p.donate(D_extra)
    if oz_offset:
        # OZ-style: shares = floor(v * (S+O) / (T+1));  assets_out = floor(t * (T+1) / (S+O))
        T = (p.sol_leg - p.R) + p.msol_to_sol(p.msol_leg)
        S = p.lp_supply_virtual
        k_v = (v * (S + oz_offset)) // (T + 1)
        if min_shares_fix and k_v == 0:
            return {"victim_shares": 0, "victim_loss": 0, "attacker_profit": 0,
                    "note": "R1 min-shares: victim tx reverts - SAFE"}
        # deposit v (state update as usual + virtual accounting)
        p.sol_leg += v
        S2 = S + k_v
        T2 = T + v
        # attacker withdrawal under OZ: floor(k_a * (T2+1) / (S2+O))
        out_val = (k_a * (T2 + 1)) // (S2 + oz_offset)
        # victim residual value under OZ:
        victim_val = (k_v * (T2 + 1)) // (S2 + oz_offset)
        profit = out_val - (S_first + D_extra)
        loss = v - victim_val
        return {"victim_shares": k_v, "victim_loss": loss, "attacker_profit": profit,
                "note": "OZ virtual-offset arithmetic"}
    try:
        k_v, _ = p.add_liquidity(v)
    except Exception as e:
        return {"victim_shares": None, "victim_loss": 0, "attacker_profit": 0,
                "note": f"victim tx FAILED ({e}) - funds SAFE"}
    if min_shares_fix and k_v == 0:
        return {"victim_shares": 0, "victim_loss": 0, "attacker_profit": 0,
                "note": "R1 min-shares: victim tx reverts - SAFE"}
    try:
        sol_out, msol_out = p.remove_liquidity(k_a)
        attacker_gets = sol_out + msol_out
    except Exception as e:
        # attacker cannot even withdraw (dust below min_withdraw) -> his shares stay in pool
        resid = value_from_shares(k_a, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply)
        return {"victim_shares": k_v,
                "victim_loss": v - value_from_shares(k_v, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply),
                "attacker_profit": resid - (S_first + D_extra),
                "note": f"attacker withdrawal FAILED ({e}); residual share value counted"}
    profit = attacker_gets - (S_first + D_extra)
    if k_v == 0:
        loss = v
    else:
        victim_val = value_from_shares(k_v, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply)
        loss = v - victim_val
    return {"victim_shares": k_v, "victim_loss": loss, "attacker_profit": profit, "note": ""}


def banner(t):
    print("\n" + "=" * 78)
    print("MODEL OUTPUT — " + t)
    print("=" * 78)


# ================= RUN 1: TEST A-D (fresh pool, exact attack) =================
banner("TEST A-D: fresh pool, attacker A=1 lamport, donation D=v, victim v=10 SOL")
v = 10_000_000_000
r = attack_fresh_pool(v=v, D=v)
for k, val in r.items():
    print(f"  {k}: {val}")
print(f"\n  victim loss    : {money(r['D_victim_loss'])}")
print(f"  attacker profit: {money(r['D_attacker_profit'])}")

banner("TEST A-D: same but D = v-1 (just BELOW zero-share threshold)")
r = attack_fresh_pool(v=v, D=v - 1)
print(f"  C_status={r['C_status']} victim_shares={r['C_victim_shares']}")
print(f"  victim loss    : {r.get('D_victim_loss')}")
print(f"  attacker profit: {r.get('D_attacker_profit')}")

banner("TEST A-D: D = v/2 region (partial rounding theft, k_v>=1)")
for D in [v // 2 - 1, v // 2, v // 2 + 1, v - 2, v - 1, v, v + 1]:
    r = attack_fresh_pool(v=v, D=D)
    print(f"  D={D:>13}: shares={r['C_victim_shares']} "
          f"victim_loss={r.get('D_victim_loss')} attacker_profit={r.get('D_attacker_profit')}")

# ================= RUN 2: boundary matrix =================
banner("ATTACKER ECONOMICS: donation is REFUNDED to the sole-LP attacker (net cost ~= tx fees only)")
for D7 in [v, 2 * v, 5 * v]:
    r = attack_fresh_pool(v=v, D=D7)
    print(f"  D={D7:>13}: attacker gets back sol={r['D_attacker_sol_out']}, "
          f"invested={r['D_attacker_invested']}, PROFIT={r['D_attacker_profit']} (= v in every case)")
print("  => for a sole-LP attacker the donation size is NOT a cost - it rotates back at withdrawal;")
print("     the only real attack cost is transaction fees (+ temporary capital lockup).")

banner("BOUNDARY: lp_supply=0 first deposit (value 0, and with pre-donation)")
p = Pool()
s, T = p.add_liquidity(1)
print(f"  add(1) on fresh pool: shares={s} (1:1), pool value before={T}, {p.snapshot()}")
p = Pool()
p.donate(12345)  # donation BEFORE first deposit
s, T = p.add_liquidity(1)
print(f"  add(1) after pre-donation 12345: shares={s}, value_before={T} -> first depositor takes the donation")
p = Pool()
try:
    p.add_liquidity(0)
except Exception as e:
    print(f"  add(0): {e}  (min_deposit=1)")

banner("BOUNDARY: lp_supply=1, zero-share threshold exact (v=100)")
A, v2 = 1, 100
for D in [97, 98, 99, 100, 101]:
    r = attack_fresh_pool(v=v2, D=D, A=A)
    print(f"  A=1 D={D}: k_v={r['C_victim_shares']} loss={r.get('D_victim_loss')} profit={r.get('D_attacker_profit')}")
print("  threshold: k_v = floor(v*A/(A+D)) = 0  <=>  D >= A*(v-1)+1 = v (for A=1)")

banner("BOUNDARY: small vs large existing supply (attacker IS the only LP)")
for S_first in [2, 10, 1_000, 1_000_000, 10**14]:
    # find donation needed for zero shares: D > v*S - T0 where T0 = S (1:1 fresh)
    v3 = 1_000_000_000  # 1 SOL victim
    D_need = v3 * S_first - S_first + 1  # minimal D for k_v=0 (T = S+D > v*S)
    res = partial_theft_scan(S_first, D_need - S_first + S_first, v3)  # D_extra given post-deposit
    print(f"  S_first={S_first:>8}: min donation for zero shares = {D_need} lamports; "
          f"k_v={res['victim_shares']} loss={res['victim_loss']} profit={res['attacker_profit']}")

banner("BOUNDARY: total_liq_pool_value = 0 with lp_supply>0 (denominator==0 branch)")
p = Pool()
# force state: S>0, T=0 — e.g. all value drained but shares remain (synthetic)
p.add_liquidity(10)
p.sol_leg = p.R + 0  # synthetic: value 0
p.msol_leg = 0
s, T = p.add_liquidity(5)
print(f"  S={p.lp_supply_virtual} T_before={T}: add(5) -> shares={s} (calc.rs denominator==0 returns amount)")
print("  note: proportional(denominator==0) -> Ok(amount) [calc.rs:12-13]")

banner("BOUNDARY: nonzero mSOL leg (TEST F) — attacker owns ALL shares of pool with mSOL in leg")
# setup: attacker first LP with A=1_000_000; pool also holds mSOL 500_000 at price exactly 1
p = Pool(tv=10**7, ms=10**7)  # msol price = tv/ms = 1
A4 = 1_000_000
k_a4, _ = p.add_liquidity(A4)
p.msol_leg = 500_000        # mSOL sitting in the leg (raises share value)
S = p.lp_mint_supply
T = (p.sol_leg - p.R) + p.msol_to_sol(p.msol_leg)
v4 = 100_000
D_min_zero = v4 * S - T + 1   # minimal donation so that v*S < T+D
print(f"  pool before attack: {p.snapshot()}")
print(f"  value T={T}, supply S={S}, victim v={v4}: zero-share needs D >= v*S - T + 1 = {D_min_zero}")
p.donate(D_min_zero)
k_v4, _ = p.add_liquidity(v4)
sol4, msol4 = p.remove_liquidity(k_a4)
invested = A4 + D_min_zero
profit4 = sol4 + msol4 - invested
victim_val4 = 0 if k_v4 == 0 else value_from_shares(k_v4, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply)
print(f"  attacker: sol_out={sol4} msol_out={msol4} (takes the mSOL leg too!), invested={invested}")
print(f"  victim shares={k_v4}  victim_loss={v4 - victim_val4}  attacker_profit={profit4}")
print(f"  NOTE: with a nonzero mSOL leg, required donation is REDUCED by the mSOL value (D = v*S - T + 1)")

banner("BOUNDARY: existing pool where attacker holds only HALF of LP shares")
# other LP half is locked (as if owned by someone else) -> attacker captures only pro-rata
p = Pool(tv=10**7, ms=10**7)
A5 = 500_000
k_a5, _ = p.add_liquidity(A5)
p.lp_mint_supply += 500_000   # other LP's shares (simulate second LP; value also +500_000)
p.sol_leg += 500_000
p.lp_supply_virtual = p.lp_mint_supply
S = p.lp_mint_supply
T = (p.sol_leg - p.R) + p.msol_to_sol(p.msol_leg)
D_min_zero = v4 * S - T + 1
print(f"  S={S} T={T}: D_min_zero={D_min_zero}")
p.donate(D_min_zero)
k_v5, _ = p.add_liquidity(v4)
sol5, msol5 = p.remove_liquidity(k_a5)
profit5 = sol5 + msol5 - (A5 + D_min_zero)
victim_val5 = 0 if k_v5 == 0 else value_from_shares(k_v5, p.sol_leg - p.R + p.msol_leg, p.lp_mint_supply)
print(f"  victim shares={k_v5} victim_loss={v4 - victim_val5}  attacker_profit={profit5}")
print("  => with partial ownership the donation leaks value to OTHER holders; profit turns NEGATIVE")

# ================= RUN 3: TEST E — liquidity cap =================
banner("TEST E: liquidity cap boundaries  (cap C on total sol_leg incl. rent R)")
v5 = 1_000_000_000  # 1 SOL victim
A = 1
for C in [U64_MAX, 3 * 10**9, 2 * 10**9 + 2_039_280 + 1 + v5, 2 * 10**9 + 2_039_280 + 1 + v5 - 1]:
    # donation for zero shares: D >= v (A=1)
    D = v5
    r = attack_fresh_pool(v=v5, D=D, A=A, cap=C)
    status = r["C_status"]
    print(f"  C={C:>22}: D={D} -> victim {status}")
print("\n  feasible interval for D (zero shares AND victim tx succeeds):")
print("    D_min = A*(v-1)+1   (zero-share threshold: v*A < A+D)")
print("    D_max = C - R - A - v   (cap: (R+A+D) + v <= C)")
print("    non-empty iff A*(v-1)+1 <= C - R - A - v")
for C in [10**14, 10**13, 5 * 10**9]:
    dmin = A * (v5 - 1) + 1
    dmax = C - Pool.R - A - v5
    print(f"  C={C:>13}: D_min={dmin}  D_max={dmax}  -> {'FEASIBLE' if dmin <= dmax else 'EMPTY'}")

# ================= RUN 4: remediations =================
banner("TEST E supplement: exact cap REJECTION boundary (D=v=10^9, A=1)")
v6 = 10**9
D6 = 10**9
boundary = Pool.R + 1 + D6 + v6  # sol_leg(R+1+D) + v <= C  <=>  C >= R+1+D+v
for C in [boundary + 1, boundary, boundary - 1]:
    r = attack_fresh_pool(v=v6, D=D6, A=1, cap=C)
    print(f"  C={C} (boundary={boundary}): victim {r['C_status']}")
print("  => victim deposit is rejected iff  C < R + A + D + v   (cap counts the RENT floor R too)")

banner("REMEDIATION R1: require_gte!(shares_for_user, 1)  — total theft blocked, partial theft REMAINS")
max_profit, worst = 0, None
for D in range(0, 200):
    r = partial_theft_scan(1, D, 100, min_shares_fix=True)
    if r["attacker_profit"] > max_profit:
        max_profit, worst = r["attacker_profit"], (D, r)
print(f"  scan A=1,S=1,D in [0,200], v=100 with R1:")
print(f"  worst attacker profit = {max_profit} lamports at D={worst[0]} -> {worst[1]}")
print(f"  => R1 alone: zero-share blocked, but ~{max_profit/100:.1%} of victim deposit still stealable")
r = partial_theft_scan(1, 100, 100, min_shares_fix=True)
print(f"  example D=v=100 (would be total theft w/o fix): {r}")

banner("REMEDIATION R2: OZ virtual shares  (offset O=10^6: shares=floor(v*(S+O)/(T+1)))")
max_profit, worst = None, None
for D in [0, 1, 2, 5, 10, 50, 99, 100, 1000, 10**6, 10**9]:
    r = partial_theft_scan(1, D, 100, oz_offset=10**6)
    if max_profit is None or r["attacker_profit"] > max_profit:
        max_profit, worst = r["attacker_profit"], (D, r)
    print(f"  D={D:>10}: k_v={r['victim_shares']:>4} loss={r['victim_loss']:>4} profit={r['attacker_profit']}")
print(f"  worst attacker profit over scan = {max_profit} lamports at D={worst[0]} -> (all <= 0 => unprofitable)")
print("  ordinary round-trip check (no donation):")
p = Pool()
k, _ = p.add_liquidity(10**9)
T = p.sol_leg - p.R
S = p.lp_supply_virtual
k_oz = (10**9 * (S + 10**6)) // (T + 1)
out_oz = (k_oz * (T + 10**9 + 1)) // (S + k_oz + 10**6)
print(f"  deposit 1 SOL via OZ formula: shares={k_oz}; withdraw -> {out_oz} lamports (loss {10**9 - out_oz})")

banner("REMEDIATION R3: dead shares (MINIMUM_LIQUIDITY=1000 locked on first deposit)")
for dead in [1, 2, 10, 1000]:
    max_profit, worst = None, None
    for D in [0, 1, 5, 50, 99, 100, 500, 1000, 5000]:
        r = partial_theft_scan(1, D, 100, dead=dead)
        if max_profit is None or r["attacker_profit"] > max_profit:
            max_profit, worst = r["attacker_profit"], (D, r)
    print(f"  dead={dead:>5}: worst attacker profit over D-scan = {max_profit} at D={worst[0]}"
          + ("" if max_profit <= 0 else "   <-- PROFITABLE!"))
r = partial_theft_scan(1, 100, 100, dead=1000)
print(f"  dead=1000, zero-share attempt D=v=100: {r}")
r = partial_theft_scan(1, 10**6, 10**6, dead=1000)
print(f"  dead=1000, D=v=1 SOL: {r}")
print("  large attacker position (A=10^6, dead=1000, v=1 SOL, worst-ish D):")
r = partial_theft_scan(10**6, 5 * 10**8, 10**9, dead=1000)
print(f"  -> {r}")

banner("TINY-SCALE ATTACK: v=1 lamport (verified: NO per-side minimum in remove_liquidity)")
r = attack_fresh_pool(v=1, D=1)
print(f"  A=1, D=1, v=1: k_v={r['C_victim_shares']} victim_loss={r.get('D_victim_loss')} "
      f"attacker_profit={r.get('D_attacker_profit')}")
print("  NOTE (source-verified): MAX_WITHDRAW_ATOM (0.1 SOL) is ONLY a config-side upper")
print("  bound on min_withdraw (config_marinade.rs:122-127); remove_liquidity has NO")
print("  per-side minimum -> attack works at ANY victim size >= 1 lamport")

banner("min_withdraw BOUNDARY (sum-of-legs check, remove_liquidity.rs:103-107)")
p = Pool(min_withdraw=5)
p.add_liquidity(10)
try:
    p.remove_liquidity(1)   # sol_out = floor(1*10/10) = 1  -> 1 < 5
except Exception as e:
    print(f"  withdraw sum=1 with min_withdraw=5: {e}")
p2 = Pool(min_withdraw=5)
p2.add_liquidity(10)
out = p2.remove_liquidity(5)   # sol_out=5 -> passes exactly
print(f"  withdraw sum=5 with min_withdraw=5: OK sol_out={out[0]} (boundary inclusive: >=")
p3 = Pool()  # min_withdraw=1 default
p3.add_liquidity(1_000_000)
try:
    p3.remove_liquidity(1)   # sol_out=0 -> 0 < 1
except Exception as e:
    print(f"  dust withdraw (sol_out=0) with min_withdraw=1: {e}")

banner("OVERFLOW EDGE: T=1 with huge S -> shares = v*S may exceed u64 (CalculationFailure)")
p = Pool()
p.add_liquidity(1)
p.lp_mint_supply = 10**18; p.lp_supply_virtual = 10**18   # synthetic huge supply, T=1 (sol_leg=R+1)
try:
    s, _ = p.add_liquidity(10**10)
    print(f"  v=1e10, S=1e18, T=1 -> shares={s} (no overflow?)")
except OverflowError as e:
    print(f"  v=1e10, S=1e18, T=1 -> {e}  (deposit REVERTS; edge-case DoS only)")
print("  note: u128 intermediate absorbs v*S, but u64::try_from of the quotient fails [calc.rs:15-16]")

banner("FUZZ (seeded): partial-theft magnitude over random states")
import random
random.seed(42)
worst_frac, worst_case = 0.0, None
checked = 0
for _ in range(200000):
    S = random.randint(1, 10**6)
    v = random.randint(1, 10**6)
    D = random.randint(0, 10**9)
    # sole-LP attacker: first deposit S (S shares at 1:1), donate D, victim v
    T2 = S + D
    k = (v * S) // T2
    if k == 0:
        continue
    got = (S * (T2 + v)) // (S + k)          # attacker withdraws all S shares
    victim_val = (k * (T2 + v)) // (S + k)   # victim residual value
    loss = v - victim_val
    profit = got - (S + D)
    if v > 0 and loss / v > worst_frac:
        worst_frac, worst_case = loss / v, (S, v, D, k, loss, profit)
    checked += 1
print(f"  checked {checked} random (S,v,D) with k>=1")
print(f"  worst victim loss fraction (k>=1, sole-LP attacker): {worst_frac:.4%}")
print(f"  worst case (S,v,D,k,loss,attacker_profit): {worst_case}")
print("  analytic bound: loss < v/2 for k=1 at T2 -> vS/2+  (R1 min-shares does NOT prevent this)")
print("  (for k==0 the loss is 100% by construction - the zero-share case proven above)")

banner("ROUNDING DIRECTION CHECKS (protocol-favourable?)")
print(f"  proportional(10, 1, 3) = {proportional(10, 1, 3)}  (floor)")
print(f"  proportional(10, 3, 3) = {proportional(10, 3, 3)}")
print(f"  shares_from_value(5, 0, 0) = {shares_from_value(5, 0, 0)}  (first mint 1:1)")
print(f"  shares_from_value(5, 100, 7) = {shares_from_value(5, 100, 7)}  (floor(5*7/100)=0)")
print(f"  value_from_shares(3, 100, 7) = {value_from_shares(3, 100, 7)}")

banner("END OF MODEL RUN")
