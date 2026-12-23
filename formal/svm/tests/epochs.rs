//! What changes at an epoch boundary, tested one step before and after each limit.

use marinade_finance::error::MarinadeError as E;
use marinade_finance::state::{stake_system::StakeStatus, Fee};
use marinade_finance_svm_tests::{
    expect_error, expect_ok, Setup, World, SLOTS, SOL, START_EPOCH as E0,
};

/// Slots before the end of the epoch in which stake may be moved by the delta crank
const WINDOW: u64 = 20_000;

fn total(w: &World) -> u64 {
    w.state().total_virtual_staked_lamports()
}

#[test]
fn claim_waits_one_epoch_and_thirty_minutes() {
    let mut w = World::new(Setup::default());
    let ticket = w.create_ticket(20 * SOL + 3, E0);
    let claim = w.claim(&ticket);

    w.warp(E0, SLOTS - 1, 172_799);
    expect_error(w.send(&claim), E::TicketNotDue);
    for (seconds, ok) in [(0, false), (1_799, false), (1_800, true)] {
        w.warp(E0 + 1, 0, seconds);
        let mut fork = World::new(Setup::default());
        std::mem::swap(&mut fork.svm, &mut w.svm.clone());
        let outcome = fork.send(&claim);
        if ok {
            expect_ok(outcome)
        } else {
            expect_error(outcome, E::TicketNotReady)
        }
    }
    // from the second epoch on there is no extra wait
    w.warp(E0 + 2, 0, 0);
    let (before, v) = (w.lamports(&w.user), total(&w));
    expect_ok(w.send(&claim));
    assert_eq!(w.lamports(&w.user), before + 20 * SOL + 3 + SOL / 100);
    assert_eq!(total(&w), v);
    w.check_invariants("claim");
    assert!(w.send(&claim).is_err(), "claimed twice");
}

#[test]
fn stake_move_cap_is_per_epoch() {
    let mut w = World::new(Setup::default());
    w.edit(|s| s.max_stake_moved_per_epoch = Fee::from_basis_points(2_000)); // 20% of 3350 = 670
    for i in 0..3 {
        expect_ok(w.send(&w.set_validator_score(i, 0)));
    }
    expect_ok(w.send(&w.emergency_unstake(2))); // 600
    let blocked = w.emergency_unstake(3); // 400
    expect_error(w.send(&blocked), E::MovingStakeIsCapped);
    assert_eq!(w.state().stake_moved, 600 * SOL);
    // the last second of the epoch is still the same epoch
    w.warp(E0, SLOTS - 1, 172_799);
    expect_error(w.send(&blocked), E::MovingStakeIsCapped);
    w.warp(E0 + 1, 0, 0);
    expect_ok(w.send(&blocked));
    let s = w.state();
    assert_eq!(
        (s.stake_moved, s.last_stake_move_epoch),
        (400 * SOL + 1, E0 + 1)
    );
    w.check_invariants("cap");
}

#[test]
fn stake_reserve_only_in_window_and_once_per_epoch() {
    let mut w = World::new(Setup::default());
    let try_stake = |w: &mut World, v: u32| {
        let (n, before) = (w.stakes().len(), total(w));
        let ix = w.stake_reserve(v);
        let outcome = w.send(&ix);
        assert_eq!(total(w), before);
        w.check_invariants("stake_reserve");
        outcome.map(|()| w.stakes().len() - n)
    };
    // the last slot of the epoch is SLOTS - 1
    w.warp(E0, SLOTS - 1 - WINDOW - 1, 160_000);
    let early = try_stake(&mut w, 2).map(|_| ());
    expect_error(early, E::TooEarlyForStakeDelta);
    w.warp(E0, SLOTS - 1 - WINDOW, 160_000);
    assert_eq!(try_stake(&mut w, 2), Ok(1));

    // more SOL arrives: the same validator is not served again in this epoch
    expect_ok(w.send(&w.deposit(3_000 * SOL)));
    assert_eq!(try_stake(&mut w, 2), Ok(0));
    // unless the manager allows an extra run, which is used up
    expect_ok(w.send(&w.config_validator_system(1)));
    assert_eq!(try_stake(&mut w, 2), Ok(1));
    assert_eq!(w.state().stake_system.extra_stake_delta_runs, 0);
    expect_ok(w.send(&w.deposit(3_000 * SOL)));
    assert_eq!(try_stake(&mut w, 2), Ok(0));

    // the window closes with the epoch and the limit is lifted in the next window
    w.warp(E0 + 1, 0, 0);
    let early = try_stake(&mut w, 2).map(|_| ());
    expect_error(early, E::TooEarlyForStakeDelta);
    w.warp_to_delta_window();
    assert_eq!(try_stake(&mut w, 2), Ok(1));
}

fn owe_tickets(w: &mut World, amount: u64) {
    let epoch = w.clock().epoch;
    w.create_ticket(amount, epoch);
    w.edit(|s| {
        s.circulating_ticket_balance += amount;
        s.circulating_ticket_count += 1;
    });
}

#[test]
fn deactivate_stake_only_in_window_and_one_split_per_epoch() {
    let mut w = World::new(Setup {
        reserve: 0,
        tickets: vec![300 * SOL],
        ..Setup::default()
    });
    let deactivate = |w: &mut World| {
        let (n, before) = (w.stakes().len(), total(w));
        let ix = w.deactivate_stake(0);
        let outcome = w.send(&ix);
        assert_eq!(total(w), before);
        w.check_invariants("deactivate_stake");
        outcome.map(|()| w.stakes().len() - n)
    };
    w.warp(E0, SLOTS - 1 - WINDOW - 1, 160_000);
    let early = deactivate(&mut w).map(|_| ());
    expect_error(early, E::TooEarlyForStakeDelta);
    w.warp(E0, SLOTS - 1 - WINDOW, 160_000);
    assert_eq!(deactivate(&mut w), Ok(1));
    assert_eq!(
        w.state().stake_system.delayed_unstake_cooling_down,
        300 * SOL
    );
    let done = deactivate(&mut w).map(|_| ());
    expect_error(done, E::UnstakingOnPositiveDelta);

    owe_tickets(&mut w, 100 * SOL);
    assert_eq!(deactivate(&mut w), Ok(0), "second split in one epoch");
    w.warp(E0 + 1, SLOTS - 1, 172_000);
    assert_eq!(deactivate(&mut w), Ok(1));
    assert_eq!(
        w.state().stake_system.delayed_unstake_cooling_down,
        400 * SOL
    );
}

#[test]
fn unstaked_lamports_arrive_only_after_the_epoch_ends() {
    let mut w = World::new(Setup {
        reserve: 0,
        tickets: vec![300 * SOL],
        ..Setup::default()
    });
    w.warp_to_delta_window();
    let ix = w.deactivate_stake(0);
    expect_ok(w.send(&ix));
    let split = w.stakes().len() as u32 - 1;
    assert_eq!(
        w.stakes()[split as usize].last_update_status,
        StakeStatus::Deactivating
    );
    let update = w.update_deactivated(split);

    // still cooling down in the same epoch: the stake program refuses, nothing changes
    let before = w.state().try_to_bytes();
    assert!(w.send(&update).is_err());
    assert_eq!(w.state().try_to_bytes(), before);

    w.warp(E0 + 1, 0, 0);
    let v = total(&w);
    expect_ok(w.send(&update));
    let s = w.state();
    assert_eq!(s.stake_system.delayed_unstake_cooling_down, 0);
    assert_eq!((s.available_reserve_balance, total(&w)), (300 * SOL, v));
    w.check_invariants("update_deactivated");
}

#[test]
fn delinquent_stake_deactivated_by_others_is_recovered() {
    let mut w = World::new(Setup::default());
    let (stake, _) = w.stake_at(1);
    w.edit_stake(&stake, |_, d| d.deactivation_epoch = E0);
    expect_error(w.send(&w.update_active(1)), E::RequiredActiveStake);
    assert!(
        w.send(&w.update_deactivated(1)).is_err(),
        "still cooling down"
    );
    w.check_invariants("deactivated by others");
    w.warp(E0 + 1, 0, 0);
    let v = total(&w);
    expect_ok(w.send(&w.update_deactivated(1)));
    assert_eq!(total(&w), v);
    assert_eq!(
        w.state().available_reserve_balance,
        500 * SOL + 800 * SOL + 7
    );
    w.check_invariants("delinquent");
}

#[test]
fn rewards_of_a_new_epoch_raise_the_price_once() {
    let mut w = World::new(Setup::default());
    w.warp(E0 + 1, 10, 100);
    let (stake, _) = w.stake_at(0);
    w.edit_stake(&stake, |lamports, d| {
        *lamports += SOL;
        d.stake += SOL;
    });
    let s0 = w.state();
    expect_ok(w.send(&w.update_active(0)));
    let s1 = w.state();
    let (v0, v1) = (
        s0.total_virtual_staked_lamports(),
        s1.total_virtual_staked_lamports(),
    );
    assert_eq!(v1, v0 + SOL);
    assert!(v1 as u128 * s0.msol_supply as u128 > v0 as u128 * s1.msol_supply as u128);
    let fee = w.tokens(&w.treasury_msol);
    assert_eq!(
        fee as u128,
        (SOL as u128 * 6 / 100) * s0.msol_supply as u128 / v0 as u128
    );
    // a second update in the same epoch finds nothing new
    expect_ok(w.send(&w.update_active(0)));
    assert_eq!((total(&w), w.tokens(&w.treasury_msol)), (v1, fee));
    w.check_invariants("rewards");
}

/// While partitioned epoch rewards are paid out, stake accounts are partly credited.
/// `update_active` checks for this itself; everything else that touches a stake account
/// must be stopped by the stake program.
#[test]
fn stake_instructions_are_blocked_while_rewards_are_paid_out() {
    let mut w = World::new(Setup {
        reserve: 0,
        tickets: vec![300 * SOL],
        ..Setup::default()
    });
    w.warp_to_delta_window();
    let ix = w.deactivate_stake(0);
    expect_ok(w.send(&ix));
    expect_ok(w.send(&w.set_validator_score(0, 0)));
    let split = w.stakes().len() as u32 - 1;
    owe_tickets(&mut w, 100 * SOL);
    w.warp(E0 + 1, SLOTS - 1, 172_000);
    let vote = w.votes[1];
    let user_stake = w.create_user_stake(&vote, 30 * SOL, E0 - 5);

    let ixs = vec![
        ("update_active", w.update_active(1)),
        ("update_deactivated", w.update_deactivated(split)),
        ("deactivate_stake", w.deactivate_stake(0)),
        ("emergency_unstake", w.emergency_unstake(0)),
        ("partial_unstake", w.partial_unstake(1, 5 * SOL)),
        ("create_canonical_stake", w.create_canonical_stake(1)),
        (
            "withdraw_stake_account",
            w.withdraw_stake_account(1, 5 * SOL),
        ),
        (
            "deposit_stake_account",
            w.deposit_stake_account(&user_stake, 1),
        ),
    ];
    let vm = w.svm.clone();
    for (name, ix) in ixs {
        w.svm = vm.clone();
        w.set_epoch_rewards(true);
        let before = w.state().try_to_bytes();
        let outcome = w.send(&ix);
        if name == "update_active" {
            expect_error(outcome, E::EpochRewardsDistributionActive);
        } else {
            assert!(
                outcome.is_err(),
                "{name} ran while rewards were being paid out"
            );
        }
        assert_eq!(w.state().try_to_bytes(), before);
        // the same instruction works once the distribution is over
        w.set_epoch_rewards(false);
        println!("{name}");
        expect_ok(w.send(&ix));
        w.check_invariants(name);
    }
}

#[test]
fn stake_activating_in_a_future_epoch_cannot_be_deposited() {
    let mut w = World::new(Setup::default());
    let vote = w.votes[0];
    let stake = w.create_user_stake(&vote, 10 * SOL, E0 + 1);
    let ix = w.deposit_stake_account(&stake, 0);
    expect_error(w.send(&ix), E::DepositingNotActivatedStake);
    w.warp(E0 + 1, 0, 0);
    expect_ok(w.send(&ix));
    w.check_invariants("deposit_stake_account");
}

trait Bytes {
    fn try_to_bytes(&self) -> Vec<u8>;
}
impl Bytes for marinade_finance::State {
    fn try_to_bytes(&self) -> Vec<u8> {
        anchor_lang::AnchorSerialize::try_to_vec(self).unwrap()
    }
}

/// Merging depends on the epoch of the two stakes. While both are activating, the stake program
/// turns the rent of the source into stake; once they are active, the rent is returned.
#[test]
fn merging_accounts_for_rent_before_and_after_activation() {
    for activating in [true, false] {
        let mut w = World::new(Setup {
            stakes: vec![],
            tickets: vec![],
            ..Setup::default()
        });
        expect_ok(w.send(&w.config_validator_system(1)));
        w.warp_to_delta_window();
        for _ in 0..2 {
            let ix = w.stake_reserve(2);
            expect_ok(w.send(&ix));
            expect_ok(w.send(&w.deposit(400 * SOL)));
        }
        assert_eq!(w.stakes().len(), 2);
        expect_ok(w.send(&w.create_canonical_stake(0)));
        if !activating {
            w.warp(E0 + 1, 0, 0);
        }
        let vote = w.votes[2];
        let source = w
            .stakes()
            .iter()
            .position(|r| r.stake_account != w.canonical(&vote))
            .unwrap();
        let (v, s, operational) = (total(&w), w.state().msol_supply, w.lamports(&w.operational));
        let merge = w.merge_stakes(source as u32).unwrap();
        expect_ok(w.send(&merge));

        let rent = w.stake_rent();
        let (stake, returned) = if activating { (rent, 0) } else { (0, rent) };
        assert_eq!(total(&w), v + stake, "activating: {activating}");
        assert_eq!(w.lamports(&w.operational), operational + returned);
        assert_eq!((w.stakes().len(), w.state().msol_supply), (1, s));
        w.check_invariants("merge");
    }
}

/// An activating stake can be withdrawn again at once, and then costs no epoch of cooling down.
#[test]
fn stake_deactivated_while_activating_returns_in_the_same_epoch() {
    let mut w = World::new(Setup {
        stakes: vec![],
        tickets: vec![],
        ..Setup::default()
    });
    w.warp_to_delta_window();
    let ix = w.stake_reserve(2);
    expect_ok(w.send(&ix));
    expect_ok(w.send(&w.set_validator_score(2, 0)));
    expect_ok(w.send(&w.emergency_unstake(0)));
    w.check_invariants("emergency unstake while activating");
    let v = total(&w);
    expect_ok(w.send(&w.update_deactivated(0)));
    assert_eq!(
        (
            total(&w),
            w.stakes().len(),
            w.state().emergency_cooling_down
        ),
        (v, 0, 0)
    );
    w.check_invariants("returned");
}
