//! Behaviour that is safe for funds but surprising. If one of these tests fails, the program
//! changed: update formal/README.md.

use anchor_lang::solana_program::system_program;
use marinade_finance::error::MarinadeError as E;
use marinade_finance::state::Fee;
use marinade_finance_svm_tests::{expect_error, expect_ok, Setup, World, SOL};

fn total(w: &World) -> u64 {
    w.state().total_virtual_staked_lamports()
}

/// `stake_reserve` sizes the stake by the real reserve but subtracts it from the recorded one.
/// One lamport sent to the reserve makes it abort until an update instruction syncs the two.
#[test]
fn gift_to_the_reserve_blocks_stake_reserve_until_an_update() {
    let mut w = World::new(Setup {
        tickets: vec![],
        ..Setup::default()
    });
    for v in 0..2 {
        expect_ok(w.send(&w.set_validator_score(v, 0)));
    }
    w.warp_to_delta_window();
    let reserve = w.reserve();
    let lamports = w.lamports(&reserve);
    w.put(&reserve, lamports + 1, vec![], &system_program::ID);

    let ix = w.stake_reserve(2);
    let failure = w.send(&ix).expect_err("no longer aborts");
    assert!(failure
        .logs
        .iter()
        .any(|l| l.contains("attempt to subtract with overflow")));

    expect_ok(w.send(&w.update_active(0)));
    expect_ok(w.send(&ix));
    assert_eq!(w.state().available_reserve_balance, 0);
    w.check_invariants("after update");
}

/// `Fee::apply` drops the high bits for a fee far above 100%: u32::MAX as "unlimited" may
/// come out as a very low cap. The state is chosen so that it does.
#[test]
fn unlimited_stake_move_cap_can_wrap_to_a_low_one() {
    // just past the first wrap: 2^64 * 10_000 / u32::MAX lamports, about 42,950 SOL
    let wrap = ((1u128 << 64) * 10_000 / u32::MAX as u128) as u64 + 1;
    let mut setup = Setup {
        tickets: vec![],
        ..Setup::default()
    };
    setup.reserve = wrap - setup.stakes.iter().sum::<u64>();
    let mut w = World::new(setup);
    expect_ok(w.send(&w.set_validator_score(0, 0)));
    let max = Fee::from_basis_points(u32::MAX);
    w.edit(|s| s.max_stake_moved_per_epoch = max);
    let cap = max.apply(w.state().total_lamports_under_control());
    assert!(cap < SOL, "cap {cap}");
    expect_error(w.send(&w.emergency_unstake(0)), E::MovingStakeIsCapped);
}

/// The burn in `withdraw_stake_account` rounds down. The loss of the other holders is less
/// than the value of one mSOL atom, and the caller pays more than that in fees.
#[test]
fn withdraw_stake_account_costs_others_at_most_dust() {
    let mut w = World::new(Setup {
        fees: false,
        ..Setup::default()
    });
    let mut worst = 0.0f64;
    for i in 0..200u64 {
        let (v, s) = (total(&w) as u128, w.state().msol_supply as u128);
        let ix = w.withdraw_stake_account(0, 2 * SOL + i);
        expect_ok(w.send(&ix));
        let (v2, s2) = (total(&w) as u128, w.state().msol_supply as u128);
        assert!(v2 * s + v > v * s2);
        worst = worst.max((v * s2) as f64 / s as f64 - v2 as f64);
    }
    println!("largest loss: {worst} lamports");
    assert!(worst < 2.0);
}
