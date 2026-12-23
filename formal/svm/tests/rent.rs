//! Stake accounts funded with today's rent while `Meta.rent_exempt_reserve` keeps the old value.
//! These fail on program versions before the rent-reduction fix (commit d4e2023).

use marinade_finance_svm_tests::{
    expect_ok, Setup, World, LEGACY_STAKE_RENT, SOL, START_EPOCH as E0,
};

#[test]
fn rent_is_below_the_frozen_field() {
    assert!(World::new(Setup::default()).stake_rent() < LEGACY_STAKE_RENT);
}

#[test]
fn user_can_deposit_a_new_stake_account() {
    let mut w = World::new(Setup::default());
    let vote = w.votes[0];
    let stake = w.create_user_stake(&vote, 10 * SOL, E0 - 3);
    let ix = w.deposit_stake_account(&stake, 0);
    expect_ok(w.send(&ix));
}

#[test]
fn canonical_stake_can_be_created_and_merged_into() {
    let mut w = World::new(Setup::default());
    expect_ok(w.send(&w.create_canonical_stake(0)));
    let source = w
        .stakes()
        .iter()
        .position(|r| r.last_update_delegated_lamports == 400 * SOL + 1);
    expect_ok(w.send(&w.merge_stakes(source.unwrap() as u32).unwrap()));
}

#[test]
fn finished_unstake_costs_the_pool_nothing() {
    let mut w = World::new(Setup {
        reserve: 0,
        tickets: vec![300 * SOL],
        ..Setup::default()
    });
    w.warp_to_delta_window();
    let ix = w.deactivate_stake(0);
    expect_ok(w.send(&ix));
    w.warp(E0 + 1, 0, 0);
    let before = w.state().total_virtual_staked_lamports();
    expect_ok(w.send(&w.update_deactivated(5)));
    let after = w.state().total_virtual_staked_lamports();
    assert_eq!(before, after, "the pool lost {} lamports", before - after);
}
