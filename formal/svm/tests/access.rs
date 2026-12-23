//! Every instruction, with each of its accounts tampered with in turn.

use std::collections::BTreeSet;

use anchor_lang::prelude::Pubkey;
use anchor_lang::solana_program::instruction::{AccountMeta, Instruction};
use marinade_finance::error::MarinadeError as E;
use marinade_finance::instructions::{ChangeAuthorityData, ConfigLpParams, ConfigMarinadeParams};
use marinade_finance::state::delinquent_upgrader::DelinquentUpgraderState;
use marinade_finance_svm_tests::{
    expect_error, expect_ok, key, Setup, World, SOL, START_EPOCH as E0,
};

struct Case {
    name: &'static str,
    w: World,
    ix: Instruction,
    /// runs while the program is paused
    when_paused: bool,
    /// accounts the caller may choose freely, see `free_accounts_are_the_known_ones`
    free: &'static [&'static str],
}

fn unstake_world() -> World {
    let mut w = World::new(Setup {
        reserve: 0,
        tickets: vec![300 * SOL],
        ..Setup::default()
    });
    w.warp_to_delta_window();
    w
}

fn cases() -> Vec<Case> {
    let mut out = vec![];
    let mut add = |name, when_paused, free, w: World, ix| {
        out.push(Case {
            name,
            w,
            ix,
            when_paused,
            free,
        })
    };
    let world = || World::new(Setup::default());

    // users
    let w = world();
    let ix = w.deposit(5 * SOL);
    add("deposit", false, &["user", "user_msol"], w, ix);
    let mut w = world();
    let vote = w.votes[0];
    let stake = w.create_user_stake(&vote, 10 * SOL, E0 - 3);
    let ix = w.deposit_stake_account(&stake, 0);
    add(
        "deposit_stake_account",
        false,
        &["stake", "duplication_flag", "rent_payer", "user_msol"],
        w,
        ix,
    );
    let mut w = world();
    let ix = w.withdraw_stake_account(0, 10 * SOL);
    add(
        "withdraw_stake_account",
        false,
        &["new", "rent_payer", "user_msol"],
        w,
        ix,
    );
    let w = world();
    let ix = w.liquid_unstake(10 * SOL);
    add("liquid_unstake", false, &["user", "user_msol"], w, ix);
    let w = world();
    let ix = w.add_liquidity(10 * SOL);
    add("add_liquidity", false, &["user", "user_lp"], w, ix);
    let w = world();
    let ix = w.remove_liquidity(10 * SOL);
    add(
        "remove_liquidity",
        false,
        &["user", "user_lp", "user_msol"],
        w,
        ix,
    );
    let mut w = world();
    let ticket = w.create_ticket(20 * SOL, E0 - 2);
    let ix = w.claim(&ticket);
    // a ticket is owned by the program, so nobody else can create the second one
    add("claim", false, &["ticket"], w, ix);

    // cranks, callable by anyone
    let w = world();
    let ix = w.update_active(0);
    add("update_active", false, &[], w, ix);
    let mut w = unstake_world();
    let ix = w.deactivate_stake(0);
    expect_ok(w.send(&ix));
    w.warp(E0 + 1, 0, 0);
    let ix = w.update_deactivated(5);
    add("update_deactivated", false, &[], w, ix);
    let mut w = world();
    w.warp_to_delta_window();
    let ix = w.stake_reserve(2);
    add("stake_reserve", false, &["new", "rent_payer"], w, ix);
    let mut w = unstake_world();
    let ix = w.deactivate_stake(0);
    add("deactivate_stake", false, &["new", "rent_payer"], w, ix);
    let w = world();
    let ix = w.create_canonical_stake(0);
    add("create_canonical_stake", false, &[], w, ix);
    let mut w = world();
    let ix = w.create_canonical_stake(0);
    expect_ok(w.send(&ix));
    let source = w
        .stakes()
        .iter()
        .position(|r| r.last_update_delegated_lamports == 400 * SOL + 1);
    let ix = w.merge_stakes(source.unwrap() as u32).unwrap();
    add("merge_stakes", false, &[], w, ix);
    let mut w = world();
    w.edit(|s| {
        s.delinquent_upgrader = DelinquentUpgraderState::IteratingValidators {
            visited_count: 3,
            delinquent_balance_left: 0,
        }
    });
    let ix = w.finalize_delinquent_upgrade(1);
    add("finalize_delinquent_upgrade", false, &["state"], w, ix);

    // validator manager
    let mut w = world();
    let vote = w.create_vote();
    let ix = w.add_validator(&vote, 7);
    add("add_validator", false, &["rent_payer"], w, ix);
    let mut w = World::new(Setup {
        validators: 6,
        ..Setup::default()
    });
    let ix = w.remove_validator(5);
    w.next += 1;
    add("remove_validator", false, &[], w, ix);
    let w = world();
    let ix = w.set_validator_score(0, 5);
    add("set_validator_score", false, &["state"], w, ix);
    let w = world();
    let ix = w.config_validator_system(3);
    add("config_validator_system", true, &["state"], w, ix);
    let mut w = world();
    expect_ok(w.send(&w.set_validator_score(0, 0)));
    let ix = w.emergency_unstake(0);
    add("emergency_unstake", false, &[], w, ix);
    let mut w = world();
    expect_ok(w.send(&w.set_validator_score(0, 0)));
    let ix = w.partial_unstake(0, 5 * SOL);
    // stake_history is declared without an address constraint; it is not read
    add(
        "partial_unstake",
        false,
        &["new", "rent_payer", "stake_history"],
        w,
        ix,
    );

    // admin
    let w = world();
    let ix = w.config_marinade(ConfigMarinadeParams {
        min_deposit: Some(5),
        ..Default::default()
    });
    add("config_marinade", true, &["state"], w, ix);
    let w = world();
    let ix = w.config_lp(ConfigLpParams {
        liquidity_target: Some(60 * SOL),
        ..Default::default()
    });
    add("config_lp", true, &["state"], w, ix);
    let w = world();
    let ix = w.change_authority(ChangeAuthorityData {
        admin: Some(key("next", 0)),
        ..Default::default()
    });
    add("change_authority", true, &["state"], w, ix);
    let w = world();
    let ix = w.realloc_stake_list(70);
    add("realloc_stake_list", true, &["state", "rent_payer"], w, ix);
    let w = world();
    let ix = w.realloc_validator_list(70);
    add(
        "realloc_validator_list",
        true,
        &["state", "rent_payer"],
        w,
        ix,
    );
    let w = world();
    let ix = w.pause();
    add("pause", false, &["state"], w, ix);
    let mut w = world();
    expect_ok(w.send(&w.pause()));
    let ix = w.resume();
    add("resume", true, &["state"], w, ix);
    out
}

fn name(w: &World, k: &Pubkey) -> &'static str {
    let flag = |v: &Pubkey| {
        marinade_finance::state::validator_system::ValidatorRecord::find_duplication_flag(
            &w.state, v,
        )
        .0
    };
    match *k {
        k if k == w.state => "state",
        k if k == w.user => "user",
        k if k == w.rent_payer => "rent_payer",
        k if k == w.user_msol => "user_msol",
        k if k == w.user_lp => "user_lp",
        k if k == w.treasury_msol => "treasury_msol",
        k if k == w.operational => "operational",
        k if k == w.admin => "admin",
        k if k == w.manager => "manager",
        k if k == w.pauser => "pauser",
        k if k == w.reserve() => "reserve",
        k if k == w.sol_leg() => "sol_leg",
        k if k == w.msol_leg => "msol_leg",
        k if k == w.msol_mint => "msol_mint",
        k if k == w.lp_mint => "lp_mint",
        k if k == w.stake_list => "stake_list",
        k if k == w.validator_list => "validator_list",
        k if k == anchor_lang::solana_program::sysvar::stake_history::ID => "stake_history",
        k if w.votes.iter().any(|v| flag(v) == k) => "duplication_flag",
        k => match w.account(&k).map(|a| (a.data.len(), a.owner.to_string())) {
            None => "new",
            Some((200, _)) => "stake",
            Some((_, owner)) if owner == marinade_finance::ID.to_string() => "ticket",
            Some((_, owner)) if owner.starts_with("Vote") => "vote",
            _ => "other",
        },
    }
}

#[test]
fn all_instructions_have_a_case() {
    let source = include_str!("../../../programs/marinade-finance/src/lib.rs");
    let module = source.split("pub mod marinade_finance {").nth(1).unwrap();
    let declared: BTreeSet<_> = module
        .lines()
        .filter_map(|l| l.strip_prefix("    pub fn "))
        .map(|l| l.split('(').next().unwrap())
        .collect();
    let mut covered: BTreeSet<_> = cases().iter().map(|c| c.name).collect();
    covered.insert("initialize"); // initialize_* tests below
    assert_eq!(declared, covered);
}

#[test]
fn every_case_succeeds_untampered() {
    for mut c in cases() {
        println!("{}", c.name);
        expect_ok(c.w.send(&c.ix));
        c.w.check_invariants(c.name);
    }
}

#[test]
fn every_signer_is_required() {
    for c in cases() {
        for i in 0..c.ix.accounts.len() {
            if c.ix.accounts[i].is_signer {
                let (mut ix, mut svm) = (c.ix.clone(), World::new(Setup::default()));
                ix.accounts[i].is_signer = false;
                svm.svm = c.w.svm.clone();
                assert!(svm.send(&ix).is_err(), "{}: #{i} need not sign", c.name);
            }
        }
    }
}

/// Replace each account by one with identical contents and owner at another address, signing
/// where the original signs. Exactly the accounts that belong to the caller may be accepted.
#[test]
fn free_accounts_are_the_known_ones() {
    let mut wrong = vec![];
    for c in cases() {
        let mut accepted = BTreeSet::new();
        for i in 0..c.ix.accounts.len() {
            let original = c.ix.accounts[i].pubkey;
            let (mut ix, mut w) = (c.ix.clone(), World::new(Setup::default()));
            w.svm = c.w.svm.clone();
            let twin = key("twin", i as u64);
            if let Some(a) = w.account(&original) {
                let owner = Pubkey::new_from_array(a.owner.to_bytes());
                w.put(&twin, a.lamports, a.data, &owner);
            }
            ix.accounts[i].pubkey = twin;
            if w.send(&ix).is_ok() {
                accepted.insert(name(&c.w, &original));
            }
        }
        let free: BTreeSet<_> = c.free.iter().copied().collect();
        if accepted != free {
            wrong.push(format!(
                "{}: accepted {accepted:?}, expected {free:?}",
                c.name
            ));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Same contents, but owned by another program: nothing the program reads may be accepted.
#[test]
fn accounts_of_a_foreign_program_are_rejected() {
    for c in cases() {
        for i in 0..c.ix.accounts.len() {
            let original = c.ix.accounts[i].pubkey;
            let mut w = World::new(Setup::default());
            w.svm = c.w.svm.clone();
            let Some(a) = w
                .account(&original)
                .filter(|a| !a.data.is_empty() && !a.executable)
            else {
                continue;
            };
            // sysvars are fixed by the runtime; the stake config is retired and not read by anyone
            #[allow(deprecated)]
            let config = anchor_lang::solana_program::stake::config::ID;
            if original.to_string().starts_with("Sysvar") || original == config {
                continue;
            }
            // not read by these instructions; the treasury may be invalid on purpose (no fee is paid then)
            // and the manager is trusted with the choice of a vote account
            let account = name(&c.w, &original);
            if account == "treasury_msol" || (c.name, account) == ("add_validator", "vote") {
                continue;
            }
            w.put(&original, a.lamports, a.data, &key("foreign_program", 0));
            assert!(
                w.send(&c.ix).is_err(),
                "{}: {} (#{i}) of a foreign owner",
                c.name,
                name(&c.w, &original)
            );
        }
    }
}

#[test]
fn additional_accounts_are_rejected() {
    for mut c in cases() {
        c.ix.accounts
            .push(AccountMeta::new_readonly(key("extra", 0), false));
        expect_error(c.w.send(&c.ix), E::UnexpectedAccount);
    }
}

#[test]
fn pause_stops_everything_but_configuration() {
    for mut c in cases() {
        println!("{}", c.name);
        c.w.edit(|s| s.paused = true);
        let outcome = c.w.send(&c.ix);
        match (c.name, c.when_paused) {
            (_, true) => expect_ok(outcome),
            ("pause", _) => expect_error(outcome, E::AlreadyPaused),
            _ => expect_error(outcome, E::ProgramIsPaused),
        }
    }
}

#[test]
fn delegate_can_spend_only_the_delegated_amount() {
    use anchor_lang::solana_program::{program_option::COption, program_pack::Pack};
    use anchor_spl::token::spl_token;
    let mut w = World::new(Setup::default());
    let delegate = key("delegate", 0);
    w.put(
        &delegate,
        SOL,
        vec![],
        &anchor_lang::solana_program::system_program::ID,
    );
    let user_msol = w.user_msol;
    let a = w.account(&user_msol).unwrap();
    let mut token = spl_token::state::Account::unpack(&a.data).unwrap();
    token.delegate = COption::Some(delegate);
    token.delegated_amount = 5 * SOL;
    let mut data = vec![0; spl_token::state::Account::LEN];
    token.pack_into_slice(&mut data);
    w.put(&user_msol, a.lamports, data, &spl_token::ID);
    for (amount, ok) in [(5 * SOL + 1, false), (5 * SOL, true)] {
        let mut ix = w.liquid_unstake(amount);
        let authority = ix.accounts.iter_mut().find(|m| m.is_signer).unwrap();
        authority.pubkey = delegate;
        let outcome = w.send(&ix);
        if ok {
            expect_ok(outcome)
        } else {
            expect_error(outcome, E::NotEnoughUserFunds)
        }
    }
}

#[test]
fn initialize_works_once_and_only_on_consistent_accounts() {
    let mut w = World::new(Setup::default());
    let ix = w.initialize();
    // state, reserve, lists, msol_mint, operational, lp_mint, sol_leg, msol_leg, treasury
    let mut accepted = vec![];
    for i in 0..10 {
        let original = ix.accounts[i].pubkey;
        let a = w.account(&original).unwrap();
        let mut fork = World::new(Setup::default());
        fork.svm = w.svm.clone();
        let twin = key("twin", i as u64);
        fork.put(
            &twin,
            a.lamports,
            a.data,
            &Pubkey::new_from_array(a.owner.to_bytes()),
        );
        let mut changed = ix.clone();
        changed.accounts[i].pubkey = twin;
        if fork.send(&changed).is_ok() {
            accepted.push(i);
        }
    }
    // lists, operational account, LP mint, mSOL leg and treasury are the deployer's choice,
    // recorded in state; the rest is derived from the state address or the mSOL mint
    assert_eq!(accepted, vec![2, 3, 5, 6, 8, 9]);
    expect_ok(w.send(&ix));
    assert!(w.send(&ix).is_err(), "initialized twice");
}
