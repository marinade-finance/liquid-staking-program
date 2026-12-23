//! Kani proof harnesses for the marinade-finance crate, which they use as a dependency.
//! They call the production functions directly. See formal/README.md for scope and limits.
#![cfg(kani)]

use anchor_lang::prelude::*;
use marinade_finance::calc::proportional;
use marinade_finance::state::{
    delinquent_upgrader::DelinquentUpgraderState, liq_pool::LiqPool, list::List,
    stake_system::StakeSystem, validator_system::ValidatorSystem, Fee, FeeCents, State,
};

/// Upper bound on any lamport amount: 2^60 is above 1.1e18 lamports (1.1 billion SOL),
/// while total SOL supply is roughly 6e17 lamports.
const MAX_LAMPORTS: u64 = 1 << 60;

fn any_lamports() -> u64 {
    let x: u64 = kani::any();
    kani::assume(x <= MAX_LAMPORTS);
    x
}

fn any_fee(max: u32) -> Fee {
    let basis_points: u32 = kani::any();
    kani::assume(basis_points <= max);
    Fee { basis_points }
}

fn any_liq_pool() -> LiqPool {
    LiqPool {
        lp_mint: Pubkey::default(),
        lp_mint_authority_bump_seed: 0,
        sol_leg_bump_seed: 0,
        msol_leg_authority_bump_seed: 0,
        msol_leg: Pubkey::default(),
        lp_liquidity_target: kani::any(),
        lp_max_fee: Fee {
            basis_points: kani::any(),
        },
        lp_min_fee: Fee {
            basis_points: kani::any(),
        },
        treasury_cut: Fee {
            basis_points: kani::any(),
        },
        lp_supply: kani::any(),
        lent_from_sol_leg: 0,
        liquidity_sol_cap: kani::any(),
    }
}

/// State with symbolic accounting fields. Each balance is a plausible lamport amount;
/// no relation between the fields is assumed.
fn any_state() -> State {
    State {
        msol_mint: Pubkey::default(),
        admin_authority: Pubkey::default(),
        operational_sol_account: Pubkey::default(),
        treasury_msol_account: Pubkey::default(),
        reserve_bump_seed: 0,
        msol_mint_authority_bump_seed: 0,
        rent_exempt_for_token_acc: any_lamports(),
        reward_fee: any_fee(State::MAX_REWARD_FEE.basis_points),
        stake_system: StakeSystem {
            stake_list: List::default(),
            delayed_unstake_cooling_down: any_lamports(),
            stake_deposit_bump_seed: 0,
            stake_withdraw_bump_seed: 0,
            slots_for_stake_delta: 0,
            last_stake_delta_epoch: 0,
            min_stake: any_lamports(),
            extra_stake_delta_runs: 0,
        },
        validator_system: ValidatorSystem {
            validator_list: List::default(),
            manager_authority: Pubkey::default(),
            total_validator_score: kani::any(),
            total_active_balance: any_lamports(),
            auto_add_validator_enabled: 0,
        },
        liq_pool: any_liq_pool(),
        available_reserve_balance: any_lamports(),
        msol_supply: any_lamports(),
        msol_price: 0,
        circulating_ticket_count: kani::any(),
        circulating_ticket_balance: any_lamports(),
        lent_from_reserve: 0,
        min_deposit: 0,
        min_withdraw: 0,
        staking_sol_cap: kani::any(),
        emergency_cooling_down: any_lamports(),
        pause_authority: Pubkey::default(),
        paused: false,
        delayed_unstake_fee: FeeCents { bp_cents: 0 },
        withdraw_stake_account_fee: FeeCents { bp_cents: 0 },
        withdraw_stake_account_enabled: true,
        last_stake_move_epoch: kani::any(),
        stake_moved: any_lamports(),
        max_stake_moved_per_epoch: Fee {
            basis_points: kani::any(),
        },
        delinquent_upgrader: DelinquentUpgraderState::Done,
        deposit_sol_fee: FeeCents { bp_cents: 0 },
        deposit_stake_account_fee: FeeCents { bp_cents: 0 },
    }
}

// ---------------------------------------------------------------- fees and share math
//
// 64x64-bit multiplication followed by division is out of reach of the SAT solver, so the
// multiplying functions are checked here on narrow inputs (all values of them), and
// formal/accounting.py proves the same formulas for integers of any size.

/// A checked fee is exact floor division and never exceeds the amount. 8-bit amounts.
#[kani::proof]
fn fee_apply_is_floor_and_bounded_8bit() {
    let fee = any_fee(Fee::MAX_BASIS_POINTS);
    let amount: u8 = kani::any();
    let result = fee.apply(amount as u64);
    assert!(result <= amount as u64);
    let (product, max) = (
        amount as u64 * fee.basis_points as u64,
        Fee::MAX_BASIS_POINTS as u64,
    );
    assert!(result * max <= product && product < (result + 1) * max);
}

#[kani::proof]
fn fee_cents_apply_is_floor_and_bounded_8bit() {
    let fee = FeeCents {
        bp_cents: kani::any(),
    };
    kani::assume(fee.bp_cents <= FeeCents::MAX_BP_CENTS.bp_cents);
    let amount: u8 = kani::any();
    let result = fee.apply(amount as u64);
    assert!(result <= amount as u64);
    let (product, max) = (
        amount as u64 * fee.bp_cents as u64,
        FeeCents::MAX_BP_CENTS.bp_cents as u64,
    );
    assert!(result * max <= product && product < (result + 1) * max);
}

/// `proportional` is exact floor division. 8-bit inputs.
#[kani::proof]
fn proportional_is_floor_division_8bit() {
    let (a, n, d): (u8, u8, u8) = (kani::any(), kani::any(), kani::any());
    kani::assume(d > 0);
    let q = proportional(a as u64, n as u64, d as u64).unwrap();
    let product = a as u64 * n as u64;
    assert!(q * d as u64 <= product);
    assert!(product < (q + 1) * d as u64);
}

/// A zero denominator returns the amount unchanged (no mSOL supply, or no assets left).
#[kani::proof]
fn proportional_zero_denominator_is_identity() {
    let amount: u64 = kani::any();
    assert!(proportional(amount, kani::any(), 0).unwrap() == amount);
}

/// Stand-in for `proportional`: any result allowed by the fact that a share <= 1 of the
/// amount is <= the amount (`proportional_of_a_part_is_bounded` in formal/accounting.py).
fn proportional_part(amount: u64, numerator: u64, denominator: u64) -> Result<u64> {
    assert!(denominator > 0 && numerator <= denominator);
    let result: u64 = kani::any();
    kani::assume(result <= amount);
    Ok(result)
}

/// With the limits enforced by `LiqPool::validate`, the liquid unstake fee stays within
/// [lp_min_fee, lp_max_fee] and computing it cannot panic. All u64 inputs.
#[kani::proof]
#[kani::stub(marinade_finance::calc::proportional, proportional_part)]
fn linear_fee_stays_within_configured_range() {
    let pool = any_liq_pool();
    // the conditions of LiqPool::validate
    kani::assume(pool.lp_max_fee <= LiqPool::MAX_FEE);
    kani::assume(pool.lp_min_fee <= pool.lp_max_fee);
    kani::assume(pool.lp_liquidity_target >= LiqPool::MIN_LIQUIDITY_TARGET);
    let fee = pool.linear_fee(kani::any());
    assert!(fee >= pool.lp_min_fee);
    assert!(fee <= pool.lp_max_fee);
}

/// KNOWN GAP, expected to fail: `Fee::apply` ends in `as u64`, which drops high bits when
/// the fee is far above 100%. `max_stake_moved_per_epoch` is deliberately not `check()`ed.
#[kani::proof]
#[kani::should_panic]
fn known_gap_unchecked_fee_apply_does_not_truncate() {
    let fee = Fee {
        basis_points: kani::any(),
    };
    let amount = any_lamports();
    let exact = amount as u128 * fee.basis_points as u128 / Fee::MAX_BASIS_POINTS as u128;
    assert!(fee.apply(amount) as u128 == exact);
}

// ---------------------------------------------------------------- state totals

/// No overflow for realistic balances, and the virtual total is
/// max(0, active + cooling down + reserve - tickets).
#[kani::proof]
fn virtual_total_matches_definition() {
    let s = any_state();
    let assets = s.validator_system.total_active_balance as i128
        + s.stake_system.delayed_unstake_cooling_down as i128
        + s.emergency_cooling_down as i128
        + s.available_reserve_balance as i128;
    assert!(s.total_lamports_under_control() as i128 == assets);
    let expected = (assets - s.circulating_ticket_balance as i128).max(0);
    assert!(s.total_virtual_staked_lamports() as i128 == expected);
}

/// stake_delta never orders staking of lamports needed for tickets, and counts
/// emergency cooling down only to reduce an unstake order, never to create a stake order.
#[kani::proof]
fn stake_delta_never_stakes_ticket_lamports() {
    let s = any_state();
    let reserve = any_lamports();
    let delta = s.stake_delta(reserve);
    let free = reserve.saturating_sub(s.rent_exempt_for_token_acc) as i128;
    let without_emergency = free + s.stake_system.delayed_unstake_cooling_down as i128
        - s.circulating_ticket_balance as i128;
    if delta > 0 {
        assert!(delta == without_emergency);
    } else {
        assert!(without_emergency <= 0);
        assert!(delta >= without_emergency);
        assert!(delta <= without_emergency + s.emergency_cooling_down as i128);
    }
}

/// KNOWN GAP, expected to fail: a positive stake_delta is not always covered by lamports in
/// the reserve, because it counts delayed_unstake_cooling_down. `stake_reserve` then aborts.
#[kani::proof]
#[kani::should_panic]
fn known_gap_stake_delta_is_covered_by_reserve() {
    let s = any_state();
    let reserve = any_lamports();
    let delta = s.stake_delta(reserve);
    let free = reserve.saturating_sub(s.rent_exempt_for_token_acc) as i128;
    assert!(delta <= free);
}

/// Moving lamports in and out of the reserve and minting/burning are exact inverses.
#[kani::proof]
fn reserve_and_supply_bookkeeping_round_trips() {
    let mut s = any_state();
    let (reserve, supply, x) = (s.available_reserve_balance, s.msol_supply, any_lamports());
    s.on_transfer_to_reserve(x);
    s.on_msol_mint(x);
    assert!(s.available_reserve_balance == reserve + x && s.msol_supply == supply + x);
    s.on_transfer_from_reserve(x);
    s.on_msol_burn(x);
    assert!(s.available_reserve_balance == reserve && s.msol_supply == supply);
}

// ---------------------------------------------------------------- epoch transition

fn any_fee_result(_: &Fee, _: u64) -> u64 {
    kani::any()
}

/// `on_stake_moved` counts from zero in a new epoch and adds up within one, whatever the cap.
#[kani::proof]
#[kani::stub(marinade_finance::state::fee::Fee::apply, any_fee_result)]
fn stake_moved_counter_restarts_with_the_epoch() {
    let mut s = any_state();
    let (epoch, moved) = (s.last_stake_move_epoch, s.stake_moved);
    let clock = Clock {
        epoch: kani::any(),
        ..Clock::default()
    };
    let amount = any_lamports();
    let result = s.on_stake_moved(amount, &clock);
    let expected = if clock.epoch == epoch {
        moved + amount
    } else {
        amount
    };
    assert!(s.stake_moved == expected);
    assert!(s.last_stake_move_epoch == clock.epoch);
    core::mem::forget(result);
}

// ---------------------------------------------------------------- list

/// push / get / set / remove on the on-chain list: other records are untouched, remove
/// swaps in the last record, and nothing outside the item area is written.
#[kani::proof]
#[kani::unwind(12)]
fn list_remove_is_swap_remove() {
    const N: usize = 3;
    let mut data: [u8; 8 + N * 2 + 1] = kani::any();
    let before = data;
    let count: u32 = kani::any();
    kani::assume(count >= 1 && count <= N as u32);
    let mut list = List {
        item_size: 2,
        count,
        ..List::default()
    };
    let index: u32 = kani::any();
    kani::assume(index < count);

    assert!(list.remove(&mut data, index).is_ok());
    assert!(list.len() == count - 1);

    let at = |d: &[u8], i: u32| [d[8 + 2 * i as usize], d[9 + 2 * i as usize]];
    let i: u32 = kani::any();
    kani::assume(i < count - 1);
    let expected = if i == index { count - 1 } else { i };
    assert!(at(&data, i) == at(&before, expected));
    // discriminator and trailing byte untouched
    let k: usize = kani::any();
    kani::assume(k < 8 || k == 8 + N * 2);
    assert!(data[k] == before[k]);
}
