//! Long random sequences of all balance-changing instructions, with network events and epoch
//! changes in between. After every successful instruction:
//!   - the lists, totals and real balances agree (`World::check_invariants`),
//!   - the mSOL price has not fallen, except for a slash and the known rounding gap,
//!   - every balance moved by exactly what the formulas in formal/accounting.py say.
//!
//! SEEDS and STEPS set the amount of work; FIRST_SEED replays one seed.

use std::collections::BTreeMap;

use anchor_lang::solana_program::program_pack::Pack;
use anchor_spl::token::spl_token;
use marinade_finance::state::stake_system::StakeStatus;
use marinade_finance_svm_tests::{Setup, World, SLOTS, SOL};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    /// Any order of magnitude up to `max`, with the limits themselves over-represented
    fn amount(&mut self, max: u64) -> u64 {
        match self.below(12) {
            0 => max,
            1 => 1.min(max),
            2 => SOL.min(max),
            _ => {
                let bits = self.below(65 - max.leading_zeros() as u64) as u32;
                (self.next() >> (63 - bits.min(63))).min(max)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Balances {
    v: i128, // total_virtual_staked_lamports
    s: i128, // msol_supply in state
    active: i128,
    reserve: i128,
    sol_leg: i128,
    msol_leg: i128,
    user_msol: i128,
    user_lp: i128,
    lp: i128,
    treasury: i128,
    mint: i128,
}

fn balances(w: &World) -> Balances {
    let s = w.state();
    Balances {
        v: s.total_virtual_staked_lamports() as i128,
        s: s.msol_supply as i128,
        active: s.validator_system.total_active_balance as i128,
        reserve: w.lamports(&w.reserve()) as i128,
        sol_leg: (w.lamports(&w.sol_leg()) - s.rent_exempt_for_token_acc) as i128,
        msol_leg: w.tokens(&w.msol_leg) as i128,
        user_msol: w.tokens(&w.user_msol) as i128,
        user_lp: w.tokens(&w.user_lp) as i128,
        lp: w.supply(&w.lp_mint) as i128,
        treasury: w.tokens(&w.treasury_msol) as i128,
        mint: w.supply(&w.msol_mint) as i128,
    }
}

// The formulas of formal/accounting.py. Amounts stay far below 2^63, products below 2^127.
fn part(amount: i128, num: i128, den: i128) -> i128 {
    if den == 0 {
        amount
    } else {
        amount * num / den
    }
}
/// calc::shares_from_value
fn shares(value: i128, total_value: i128, total_shares: i128) -> i128 {
    if total_shares == 0 {
        value
    } else {
        part(value, total_shares, total_value)
    }
}
fn cents(amount: i128, fee: u32) -> i128 {
    amount * fee as i128 / 1_000_000
}

fn burn_user_msol(w: &mut World, burn: u64) {
    let (mint, account) = (w.msol_mint, w.user_msol);
    let a = w.account(&mint).unwrap();
    let mut m = spl_token::state::Mint::unpack(&a.data).unwrap();
    m.supply -= burn;
    let mut data = a.data.clone();
    m.pack_into_slice(&mut data);
    w.put(&mint, a.lamports, data, &spl_token::ID);
    let a = w.account(&account).unwrap();
    let mut t = spl_token::state::Account::unpack(&a.data).unwrap();
    t.amount -= burn;
    let mut data = a.data.clone();
    t.pack_into_slice(&mut data);
    w.put(&account, a.lamports, data, &spl_token::ID);
}

/// Unless a slash is still unseen, real lamports cover everything the state claims to hold.
fn check_backing(w: &World, context: &str) {
    let s = w.state();
    let mut real = (w.lamports(&w.reserve()) - s.rent_exempt_for_token_acc) as i128;
    for r in w.stakes() {
        let own = (w.lamports(&r.stake_account) - w.stake_rent()) as i128;
        if own < r.last_update_delegated_lamports as i128 {
            return;
        }
        real += own;
    }
    assert!(
        real >= s.total_lamports_under_control() as i128,
        "{context}: assets are not backed"
    );
}

fn run(seed: u64, steps: u64, stats: &mut BTreeMap<String, (u64, u64)>) {
    let mut r = Rng(seed);
    let fees = seed % 4 != 0;
    let setup = Setup {
        stakes: (0..3 + r.below(6))
            .map(|_| SOL + r.amount(5_000 * SOL))
            .collect(),
        reserve: r.amount(2_000 * SOL),
        msol_supply: 1_000 * SOL + r.amount(10_000 * SOL),
        msol_leg: r.amount(900 * SOL),
        fees,
        ..Setup::default()
    };
    // some pools start empty: no stake, no supply, price undefined
    let mut w = World::new(if seed % 5 == 0 {
        Setup {
            stakes: vec![],
            reserve: 0,
            msol_supply: 0,
            tickets: vec![],
            sol_leg: 0,
            msol_leg: 0,
            lp_supply: 0,
            fees,
            ..setup
        }
    } else {
        setup
    });
    let mut tickets = vec![];

    for step in 0..steps {
        let choice = r.below(30);
        let mut n = w.stakes().len() as u32;
        let mut i = r.below(n as u64) as u32;
        if n > 0 && r.below(4) != 0 {
            // most of the time, make the instruction likely to pass its preconditions
            if choice == 21 {
                if let Some(at) = w
                    .stakes()
                    .iter()
                    .position(|x| x.last_update_status == StakeStatus::Deactivating)
                {
                    i = at as u32;
                }
            }
            if [11, 12, 23, 24, 25, 27, 28].contains(&choice) {
                let _ = w.send(&w.update_active(i));
                w.check_invariants("update before use");
            }
            if [22, 23].contains(&choice) {
                w.warp_to_delta_window();
            }
            if choice == 27 {
                let (_, validator) = w.stake_at(i);
                let _ = w.send(&w.set_validator_score(validator, 0));
            }
            n = w.stakes().len() as u32;
        }
        let validators = w.votes.len() as u64;
        let b = balances(&w);
        let state = w.state();
        let v = r.below(validators) as u32;
        let mut expected = b.clone();
        let mut exact = true; // `expected` is complete
        let mut gap = 0; // allowed fall of V*S' - V'*S
        let mut may_fall = false;

        let (name, ix) = match choice {
            // ------------------------------------------------ the network
            0 => {
                let c = w.clock();
                let epoch = c.epoch + 1;
                w.warp(epoch, r.below(SLOTS), r.below(172_800) as i64);
                for (k, a) in w
                    .stakes()
                    .iter()
                    .map(|x| (x.stake_account, x.last_update_status))
                    .collect::<Vec<_>>()
                {
                    if a == StakeStatus::Active && r.below(10) < 8 {
                        w.edit_stake(&k, |lamports, d| {
                            let reward = d.stake / 2_000;
                            if d.deactivation_epoch == u64::MAX {
                                d.stake += reward;
                                *lamports += reward;
                            }
                        });
                    }
                }
                continue;
            }
            1 => {
                w.warp_to_delta_window();
                continue;
            }
            2 if n > 0 => {
                let (k, _) = w.stake_at(i);
                let tip = r.amount(SOL);
                w.edit_stake(&k, |lamports, _| *lamports += tip);
                continue;
            }
            3 if n > 0 && r.below(4) == 0 => {
                // slashing or outside deactivation of a delinquent validator's stake
                let (k, _) = w.stake_at(i);
                let epoch = w.clock().epoch;
                if r.below(2) == 0 {
                    let share = r.below(50);
                    w.edit_stake(&k, |lamports, d| {
                        let cut = d.stake * share / 1_000;
                        d.stake -= cut;
                        *lamports -= cut;
                    });
                } else {
                    w.edit_stake(&k, |_, d| {
                        if d.deactivation_epoch == u64::MAX {
                            d.deactivation_epoch = epoch
                        }
                    });
                }
                continue;
            }
            4 => {
                // gifts to the reserve and burning of one's own mSOL
                let (reserve, gift) = (w.reserve(), r.amount(SOL));
                let lamports = w.lamports(&reserve);
                w.put(
                    &reserve,
                    lamports + gift,
                    vec![],
                    &anchor_lang::solana_program::system_program::ID,
                );
                let burn = r.amount(SOL).min(b.user_msol as u64);
                burn_user_msol(&mut w, burn);
                continue;
            }
            5 => {
                // what the removed order_unstake did: burn mSOL, owe its value
                let burn = r.amount((1_000 * SOL).min(b.user_msol as u64));
                let amount = part(burn as i128, b.v, b.s) as u64;
                if amount == 0 {
                    continue;
                }
                burn_user_msol(&mut w, burn);
                let epoch = w.clock().epoch;
                tickets.push(w.create_ticket(amount, epoch));
                w.edit(|s| {
                    s.msol_supply -= burn;
                    s.circulating_ticket_balance += amount;
                    s.circulating_ticket_count += 1;
                });
                continue;
            }
            // ------------------------------------------------ users
            6..=8 => {
                let lamports = r.amount(3_000 * SOL);
                let l = lamports as i128;
                let order = shares(l - cents(l, state.deposit_sol_fee.bp_cents), b.v, b.s);
                let swapped = order.min(b.msol_leg);
                let sol_swapped = match swapped {
                    0 => 0,
                    x if x == order => l,
                    x => part(x, b.v, b.s),
                };
                expected.sol_leg += sol_swapped;
                expected.reserve += l - sol_swapped;
                expected.v += l - sol_swapped;
                expected.msol_leg -= swapped;
                expected.user_msol += order;
                expected.s += order - swapped;
                expected.mint += order - swapped;
                ("deposit", w.deposit(lamports))
            }
            9 | 10 => {
                let lamports = SOL + r.amount(3_000 * SOL);
                let l = lamports as i128;
                let vote = w.votes[v as usize];
                let activated = w.clock().epoch - r.below(3);
                let stake = w.create_user_stake(&vote, lamports, activated);
                let minted = shares(
                    l - cents(l, state.deposit_stake_account_fee.bp_cents),
                    b.v,
                    b.s,
                );
                expected.v += l;
                expected.active += l;
                expected.s += minted;
                expected.mint += minted;
                expected.user_msol += minted;
                (
                    "deposit_stake_account",
                    w.deposit_stake_account(&stake, w.vote_index(&vote)),
                )
            }
            11 | 12 if n > 0 => {
                // at most twice the worth of the stake account
                let stake = w.stakes()[i as usize].last_update_delegated_lamports as i128;
                let msol =
                    (2 * SOL + r.amount(part(stake, b.s, b.v) as u64)).min(b.user_msol as u64);
                let m = msol as i128;
                let value = part(m, b.v, b.s);
                let split = value - cents(value, state.withdraw_stake_account_fee.bp_cents);
                let burned = m.min(shares(split, b.v, b.s));
                expected.v -= split;
                expected.active -= split;
                expected.user_msol -= m;
                expected.treasury += m - burned;
                expected.s -= burned;
                expected.mint -= burned;
                gap = b.v; // less than the value of one mSOL atom
                ("withdraw_stake_account", w.withdraw_stake_account(i, msol))
            }
            13 | 14 => {
                let msol = r.amount(b.user_msol as u64);
                let m = msol as i128;
                let left = b.sol_leg - part(m, b.v, b.s);
                let p = &state.liq_pool;
                let (max, min) = (
                    p.lp_max_fee.basis_points as i128,
                    p.lp_min_fee.basis_points as i128,
                );
                let target = p.lp_liquidity_target as i128;
                let bp = if left <= 0 {
                    max
                } else if left >= target {
                    min
                } else {
                    max - (max - min) * left / target
                };
                let fee = m * bp / 10_000;
                let cut = fee * p.treasury_cut.basis_points as i128 / 10_000;
                expected.sol_leg -= part(m - fee, b.v, b.s);
                expected.user_msol -= m;
                expected.msol_leg += m - cut;
                expected.treasury += cut;
                ("liquid_unstake", w.liquid_unstake(msol))
            }
            15 => {
                let lamports = r.amount(500 * SOL);
                let value = b.sol_leg + part(b.msol_leg, b.v, b.s);
                let minted = shares(lamports as i128, value, b.lp);
                expected.sol_leg += lamports as i128;
                expected.lp += minted;
                expected.user_lp += minted;
                ("add_liquidity", w.add_liquidity(lamports))
            }
            16 => {
                let tokens = r.amount(b.user_lp as u64);
                let t = tokens as i128;
                expected.sol_leg -= part(t, b.sol_leg, b.lp);
                expected.msol_leg -= part(t, b.msol_leg, b.lp);
                expected.user_msol += part(t, b.msol_leg, b.lp);
                expected.lp -= t;
                expected.user_lp -= t;
                ("remove_liquidity", w.remove_liquidity(tokens))
            }
            17 if !tickets.is_empty() => {
                let t = tickets.swap_remove(r.below(tickets.len() as u64) as usize);
                if w.account(&t).is_none() {
                    continue;
                }
                exact = false;
                let ix = w.claim(&t);
                tickets.push(t);
                ("claim", ix)
            }
            // ------------------------------------------------ cranks
            18..=20 if n > 0 => {
                let (k, _) = w.stake_at(i);
                let record = &w.stakes()[i as usize];
                let delegated = w.delegation(&k).unwrap().stake as i128;
                let last = record.last_update_delegated_lamports as i128;
                may_fall = delegated < last;
                // begin() first aligns reserve and supply with the real balances
                let rent = state.rent_exempt_for_token_acc as i128;
                let gift = b.reserve - rent - state.available_reserve_balance as i128;
                let assets = state.total_lamports_under_control() as i128 + gift;
                let owed = state.circulating_ticket_balance as i128;
                let extra = (w.lamports(&k) - w.stake_rent()) as i128 - delegated;
                let fee_bp = state.reward_fee.basis_points as i128;
                let mint = |s: i128, assets: i128, reward: i128| {
                    shares(reward * fee_bp / 10_000, (assets - owed).max(0), s)
                };
                let mut supply = b.mint;
                supply += mint(supply, assets + extra, extra);
                if delegated >= last {
                    supply += mint(supply, assets + extra, delegated - last);
                }
                expected.v = (assets + extra + delegated - last - owed).max(0);
                expected.s = supply;
                expected.treasury += supply - b.mint;
                expected.mint = supply;
                expected.reserve += extra;
                expected.active += delegated - last;
                ("update_active", w.update_active(i))
            }
            21 if n > 0 => {
                let (k, _) = w.stake_at(i);
                let last = w.stakes()[i as usize].last_update_delegated_lamports;
                let balance = (w.lamports(&k) - w.stake_rent()) as i128;
                let last = last as i128;
                may_fall = balance < last;
                let rent = state.rent_exempt_for_token_acc as i128;
                let gift = b.reserve - rent - state.available_reserve_balance as i128;
                let assets = state.total_lamports_under_control() as i128 + gift;
                let owed = state.circulating_ticket_balance as i128;
                let fee = (balance - last).max(0) * state.reward_fee.basis_points as i128 / 10_000;
                let minted = shares(fee, (assets - owed).max(0), b.mint);
                expected.v = (assets + balance - last - owed).max(0);
                expected.s = b.mint + minted;
                expected.mint = expected.s;
                expected.treasury += minted;
                expected.reserve += balance;
                if w.stakes()[i as usize].last_update_status == StakeStatus::Active {
                    expected.active -= last;
                }
                ("update_deactivated", w.update_deactivated(i))
            }
            22 => {
                exact = false;
                ("stake_reserve", w.stake_reserve(v))
            }
            23 if n > 0 => {
                exact = false;
                ("deactivate_stake", w.deactivate_stake(i))
            }
            24 if n > 0 => {
                exact = false;
                ("create_canonical_stake", w.create_canonical_stake(i))
            }
            25 if n > 0 => {
                exact = false;
                match w.merge_stakes(i) {
                    Some(ix) => ("merge_stakes", ix),
                    None => continue,
                }
            }
            // ------------------------------------------------ manager
            26 => {
                let score = [0, 1, 100, 1_000][r.below(4) as usize];
                ("set_validator_score", w.set_validator_score(v, score))
            }
            27 if n > 0 => {
                exact = false;
                ("emergency_unstake", w.emergency_unstake(i))
            }
            28 if n > 0 => {
                exact = false;
                let amount = SOL + r.amount(500 * SOL);
                ("partial_unstake", w.partial_unstake(i, amount))
            }
            _ => (
                "config_validator_system",
                w.config_validator_system(r.below(3) as u32),
            ),
        };

        let context = format!("seed {seed} step {step} {name}");
        let count = stats.entry(name.to_string()).or_default();
        match w.send(&ix) {
            Ok(()) => {
                count.0 += 1;
                let a = balances(&w);
                if exact {
                    // owing more than is held shows as V = 0
                    let net = state.total_lamports_under_control() as i128
                        - state.circulating_ticket_balance as i128;
                    if net < 0 && !name.starts_with("update_") {
                        expected.v = (net + expected.v).max(0);
                    }
                    assert_eq!(
                        a, expected,
                        "{context}: differs from the formula, before: {b:?}"
                    );
                }
                // moving stake around must not change the total
                if [
                    "stake_reserve",
                    "deactivate_stake",
                    "emergency_unstake",
                    "partial_unstake",
                    "create_canonical_stake",
                    "claim",
                ]
                .contains(&name)
                {
                    assert_eq!((a.v, a.s), (b.v, b.s), "{context}: total changed");
                }
                if !may_fall && b.s > 0 {
                    assert!(
                        a.v * b.s + gap >= b.v * a.s,
                        "{context}: price fell {b:?} -> {a:?}"
                    );
                }
                w.check_invariants(&context);
                check_backing(&w, &context);
            }
            Err(f) => {
                count.1 += 1;
                // an abort is not a loss, but worth knowing about
                if let Some(line) = f.logs.iter().find(|l| l.contains("panicked")) {
                    let at = line.split("panicked at ").nth(1).unwrap_or(line);
                    stats.entry(format!("PANIC in {name}: {at}")).or_default().1 += 1;
                } else {
                    let why = match f.custom {
                        Some(c) => format!("{c}"),
                        None => format!("{:?}", f.error),
                    };
                    stats
                        .entry(format!("  {name} rejected: {why}"))
                        .or_default()
                        .1 += 1;
                }
            }
        }
    }
}

#[test]
fn random_sequences_match_the_formulas() {
    let var = |n: &str, d: u64| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (first, seeds, steps) = (var("FIRST_SEED", 1), var("SEEDS", 40), var("STEPS", 400));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                let mut stats = BTreeMap::new();
                for seed in (first..first + seeds).filter(|s| s % threads == t) {
                    run(seed, steps, &mut stats);
                }
                stats
            })
        })
        .collect();
    let mut total: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for h in handles {
        for (k, (ok, err)) in h.join().unwrap() {
            let e = total.entry(k).or_default();
            e.0 += ok;
            e.1 += err;
        }
    }
    for (k, (ok, err)) in &total {
        println!("{k:<70} ok {ok:>6}  rejected {err:>6}");
    }
    if seeds >= 40 {
        for name in [
            "deposit",
            "deposit_stake_account",
            "withdraw_stake_account",
            "liquid_unstake",
            "add_liquidity",
            "remove_liquidity",
            "claim",
            "update_active",
            "update_deactivated",
            "stake_reserve",
            "deactivate_stake",
            "create_canonical_stake",
            "merge_stakes",
            "emergency_unstake",
            "partial_unstake",
        ] {
            assert!(
                total.get(name).is_some_and(|x| x.0 >= 10),
                "{name} hardly ever succeeded"
            );
        }
    }
}
