//! A world around the compiled marinade program: state, lists, mints, pools and stake accounts
//! in a local VM with the real System, SPL Token and Stake programs.

use anchor_lang::prelude::Pubkey;
use anchor_lang::solana_program::{
    clock::Clock as ProgramClock,
    instruction::Instruction,
    program_option::COption,
    program_pack::Pack,
    stake,
    stake::stake_flags::StakeFlags,
    stake::state::{Authorized, Delegation, Lockup, Meta, Stake, StakeStateV2},
    system_program, sysvar,
    vote::state::{VoteInit, VoteState, VoteStateVersions},
};
use anchor_lang::{AccountDeserialize, AccountSerialize, InstructionData, ToAccountMetas};
use anchor_spl::token::spl_token;
use litesvm::LiteSVM;
use marinade_finance::state::{
    delayed_unstake_ticket::TicketAccountData,
    delinquent_upgrader::DelinquentUpgraderState,
    liq_pool::LiqPool,
    stake_system::{StakeRecord, StakeStatus, StakeSystem},
    validator_system::{ValidatorRecord, ValidatorSystem},
    Fee, FeeCents, State,
};
use marinade_finance::{accounts as acc, instruction as ixs};
use solana_account::Account;
use solana_address::Address;
use solana_transaction_error::TransactionError;

pub mod ops;

pub const SOL: u64 = 1_000_000_000;
pub const SLOTS: u64 = 432_000;
pub const START_EPOCH: u64 = 100;
pub const LIST_CAPACITY: u32 = 60;
/// The stake program keeps writing this old value into `Meta`, whatever the rent is now.
pub const LEGACY_STAKE_RENT: u64 = 2_282_880;

pub fn addr(k: &Pubkey) -> Address {
    Address::from(k.to_bytes())
}

/// Deterministic keys, so that a failing seed can be replayed.
pub fn key(tag: &str, n: u64) -> Pubkey {
    let h = anchor_lang::solana_program::hash::hashv(&[tag.as_bytes(), &n.to_le_bytes()]);
    Pubkey::new_from_array(h.to_bytes())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub custom: Option<u32>,
    pub error: TransactionError,
    pub logs: Vec<String>,
}

pub type Outcome = Result<(), Failure>;

pub struct World {
    pub svm: LiteSVM,
    pub state: Pubkey,
    pub admin: Pubkey,
    pub manager: Pubkey,
    pub pauser: Pubkey,
    pub operational: Pubkey,
    pub user: Pubkey,
    pub payer: Pubkey,
    /// pays for new accounts; separate from `payer`, which signs every transaction
    pub rent_payer: Pubkey,
    pub treasury_msol: Pubkey,
    pub user_msol: Pubkey,
    pub user_lp: Pubkey,
    pub msol_mint: Pubkey,
    pub lp_mint: Pubkey,
    pub msol_leg: Pubkey,
    pub stake_list: Pubkey,
    pub validator_list: Pubkey,
    pub votes: Vec<Pubkey>,
    pub next: u64,
}

pub struct Setup {
    pub validators: u32,
    /// delegated lamports of the initial stake accounts, given to the validators in turn
    pub stakes: Vec<u64>,
    pub reserve: u64,
    pub msol_supply: u64,
    pub tickets: Vec<u64>,
    pub sol_leg: u64,
    pub msol_leg: u64,
    pub lp_supply: u64,
    pub fees: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            validators: 3,
            stakes: vec![
                1_000 * SOL,
                800 * SOL + 7,
                600 * SOL,
                400 * SOL + 1,
                50 * SOL,
            ],
            reserve: 500 * SOL,
            msol_supply: 2_500 * SOL + 13,
            tickets: vec![20 * SOL + 3],
            sol_leg: 300 * SOL,
            msol_leg: 100 * SOL + 5,
            lp_supply: 390 * SOL,
            fees: true,
        }
    }
}

pub fn token_account(mint: &Pubkey, owner: &Pubkey, amount: u64) -> Vec<u8> {
    let mut data = vec![0; spl_token::state::Account::LEN];
    spl_token::state::Account {
        mint: *mint,
        owner: *owner,
        amount,
        delegate: COption::None,
        state: spl_token::state::AccountState::Initialized,
        is_native: COption::None,
        delegated_amount: 0,
        close_authority: COption::None,
    }
    .pack_into_slice(&mut data);
    data
}

pub fn mint_account(authority: &Pubkey, supply: u64) -> Vec<u8> {
    let mut data = vec![0; spl_token::state::Mint::LEN];
    spl_token::state::Mint {
        mint_authority: COption::Some(*authority),
        supply,
        decimals: 9,
        is_initialized: true,
        freeze_authority: COption::None,
    }
    .pack_into_slice(&mut data);
    data
}

impl World {
    pub fn new(setup: Setup) -> World {
        let so = std::env::var("MARINADE_SO").unwrap_or_else(|_| {
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../target/deploy/marinade_finance.so"
            )
            .into()
        });
        let mut svm = LiteSVM::new()
            .with_sigverify(false)
            .with_blockhash_check(false)
            .with_transaction_history(0)
            .with_log_bytes_limit(Some(20_000));
        svm.add_program_from_file(addr(&marinade_finance::ID), &so)
            .unwrap_or_else(|e| panic!("cannot load {so}: {e:?}"));

        let state = key("state", 0);
        let msol_mint = key("msol_mint", 0);
        let lp_mint = key("lp_mint", 0);
        let mut w = World {
            svm,
            state,
            admin: key("admin", 0),
            manager: key("manager", 0),
            pauser: key("pauser", 0),
            operational: key("operational", 0),
            user: key("user", 0),
            payer: key("payer", 0),
            rent_payer: key("rent_payer", 0),
            treasury_msol: key("treasury", 0),
            user_msol: key("user_msol", 0),
            user_lp: key("user_lp", 0),
            msol_mint,
            lp_mint,
            msol_leg: key("msol_leg", 0),
            stake_list: key("stake_list", 0),
            validator_list: key("validator_list", 0),
            votes: vec![],
            next: 0,
        };
        w.svm
            .set_sysvar(&solana_epoch_schedule::EpochSchedule::custom(
                SLOTS, SLOTS, false,
            ));
        w.warp(START_EPOCH, SLOTS / 2, 3 * 3600);

        for k in [
            w.admin,
            w.manager,
            w.pauser,
            w.operational,
            w.user,
            w.payer,
            w.rent_payer,
        ] {
            w.put(&k, 100_000 * SOL, vec![], &system_program::ID);
        }
        let rent = w
            .svm
            .minimum_balance_for_rent_exemption(spl_token::state::Account::LEN);
        let (reserve, reserve_bump_seed) = State::find_reserve_address(&state);
        let (sol_leg, sol_leg_bump_seed) = LiqPool::find_sol_leg_address(&state);
        w.put(&reserve, rent + setup.reserve, vec![], &system_program::ID);
        w.put(&sol_leg, rent + setup.sol_leg, vec![], &system_program::ID);

        // tokens: everything outside the pool belongs to the user
        let (msol_auth, msol_mint_authority_bump_seed) = State::find_msol_mint_authority(&state);
        let (lp_auth, lp_mint_authority_bump_seed) = LiqPool::find_lp_mint_authority(&state);
        let (leg_auth, msol_leg_authority_bump_seed) = LiqPool::find_msol_leg_authority(&state);
        let token = spl_token::ID;
        let user = w.user;
        w.put(
            &msol_mint,
            SOL,
            mint_account(&msol_auth, setup.msol_supply),
            &token,
        );
        w.put(
            &lp_mint,
            SOL,
            mint_account(&lp_auth, setup.lp_supply),
            &token,
        );
        w.put(
            &w.msol_leg.clone(),
            SOL,
            token_account(&msol_mint, &leg_auth, setup.msol_leg),
            &token,
        );
        w.put(
            &w.treasury_msol.clone(),
            SOL,
            token_account(&msol_mint, &w.admin.clone(), 0),
            &token,
        );
        w.put(
            &w.user_msol.clone(),
            SOL,
            token_account(&msol_mint, &user, setup.msol_supply - setup.msol_leg),
            &token,
        );
        w.put(
            &w.user_lp.clone(),
            SOL,
            token_account(&lp_mint, &user, setup.lp_supply),
            &token,
        );

        // lists, filled through the program's own code
        let stake_size = StakeSystem::bytes_for_list(LIST_CAPACITY, 0) as usize;
        let validator_size = ValidatorSystem::bytes_for_list(LIST_CAPACITY, 0) as usize;
        let (mut stakes, mut validators) = (vec![0; stake_size], vec![0; validator_size]);
        let mut stake_system =
            StakeSystem::new(&state, w.stake_list, &mut stakes, 20_000, SOL, 0, 0).unwrap();
        let mut validator_system =
            ValidatorSystem::new(w.validator_list, &mut validators, w.manager, 0).unwrap();

        for i in 0..setup.validators {
            let vote = w.create_vote();
            let (flag, _) = ValidatorRecord::find_duplication_flag(&state, &vote);
            w.put(&flag, SOL, vec![], &marinade_finance::ID);
            validator_system
                .add(&mut validators, vote, 100 * (i + 1), &state, &flag)
                .unwrap();
            w.votes.push(vote);
        }
        let clock = w.program_clock();
        for (i, lamports) in setup.stakes.iter().enumerate() {
            let v = i as u32 % setup.validators;
            let stake = w.create_marinade_stake(&w.votes[v as usize].clone(), *lamports);
            stake_system
                .add(&mut stakes, &stake, *lamports, &clock, false, true)
                .unwrap();
            let mut record = validator_system.get(&validators, v).unwrap();
            record.active_balance += lamports;
            validator_system.set(&mut validators, v, record).unwrap();
            validator_system.total_active_balance += lamports;
        }
        for amount in &setup.tickets {
            w.create_ticket(*amount, START_EPOCH);
        }
        let fee = |bp| FeeCents::from_bp_cents(if setup.fees { bp } else { 0 });
        let data = State {
            msol_mint,
            admin_authority: w.admin,
            operational_sol_account: w.operational,
            treasury_msol_account: w.treasury_msol,
            reserve_bump_seed,
            msol_mint_authority_bump_seed,
            rent_exempt_for_token_acc: rent,
            reward_fee: Fee::from_basis_points(if setup.fees { 600 } else { 0 }),
            stake_system,
            validator_system,
            liq_pool: LiqPool {
                lp_mint,
                lp_mint_authority_bump_seed,
                sol_leg_bump_seed,
                msol_leg_authority_bump_seed,
                msol_leg: w.msol_leg,
                lp_liquidity_target: 200 * SOL,
                lp_max_fee: Fee::from_basis_points(300),
                lp_min_fee: Fee::from_basis_points(30),
                treasury_cut: Fee::from_basis_points(2500),
                lp_supply: setup.lp_supply,
                lent_from_sol_leg: 0,
                liquidity_sol_cap: u64::MAX,
            },
            available_reserve_balance: setup.reserve,
            msol_supply: setup.msol_supply,
            msol_price: 0,
            circulating_ticket_count: setup.tickets.len() as u64,
            circulating_ticket_balance: setup.tickets.iter().sum(),
            lent_from_reserve: 0,
            min_deposit: 1,
            min_withdraw: 1,
            staking_sol_cap: u64::MAX,
            emergency_cooling_down: 0,
            pause_authority: w.pauser,
            paused: false,
            delayed_unstake_fee: fee(0),
            withdraw_stake_account_fee: fee(1_000),
            withdraw_stake_account_enabled: true,
            last_stake_move_epoch: 0,
            stake_moved: 0,
            max_stake_moved_per_epoch: Fee::from_basis_points(10_000),
            delinquent_upgrader: DelinquentUpgraderState::Done,
            deposit_sol_fee: fee(50),
            deposit_stake_account_fee: fee(70),
        };
        w.put(
            &w.stake_list.clone(),
            100 * SOL,
            stakes,
            &marinade_finance::ID,
        );
        w.put(
            &w.validator_list.clone(),
            100 * SOL,
            validators,
            &marinade_finance::ID,
        );
        w.set_state(&data);
        w
    }

    // ------------------------------------------------------------ accounts

    pub fn put(&mut self, k: &Pubkey, lamports: u64, data: Vec<u8>, owner: &Pubkey) {
        let account = Account {
            lamports,
            data,
            owner: addr(owner),
            executable: false,
            rent_epoch: u64::MAX,
        };
        self.svm.set_account(addr(k), account).unwrap();
    }

    pub fn account(&self, k: &Pubkey) -> Option<Account> {
        self.svm.get_account(&addr(k)).filter(|a| a.lamports > 0)
    }

    pub fn lamports(&self, k: &Pubkey) -> u64 {
        self.account(k).map_or(0, |a| a.lamports)
    }

    pub fn tokens(&self, k: &Pubkey) -> u64 {
        spl_token::state::Account::unpack(&self.account(k).unwrap().data)
            .unwrap()
            .amount
    }

    pub fn supply(&self, mint: &Pubkey) -> u64 {
        spl_token::state::Mint::unpack(&self.account(mint).unwrap().data)
            .unwrap()
            .supply
    }

    pub fn state(&self) -> State {
        State::try_deserialize(&mut &self.account(&self.state).unwrap().data[..]).unwrap()
    }

    pub fn set_state(&mut self, s: &State) {
        let mut data = vec![];
        s.try_serialize(&mut data).unwrap();
        data.resize(State::serialized_len() + 200, 0);
        self.put(&self.state.clone(), 100 * SOL, data, &marinade_finance::ID);
    }

    /// Change configuration directly, for scenarios that are not about the config instructions.
    pub fn edit(&mut self, f: impl FnOnce(&mut State)) {
        let mut s = self.state();
        f(&mut s);
        self.set_state(&s);
    }

    pub fn stakes(&self) -> Vec<StakeRecord> {
        let (s, data) = (self.state(), self.account(&self.stake_list).unwrap().data);
        (0..s.stake_system.stake_count())
            .map(|i| s.stake_system.stake_list.get(&data, i).unwrap())
            .collect()
    }

    pub fn validators(&self) -> Vec<ValidatorRecord> {
        let (s, data) = (
            self.state(),
            self.account(&self.validator_list).unwrap().data,
        );
        (0..s.validator_system.validator_count())
            .map(|i| s.validator_system.get(&data, i).unwrap())
            .collect()
    }

    pub fn reserve(&self) -> Pubkey {
        State::find_reserve_address(&self.state).0
    }

    pub fn sol_leg(&self) -> Pubkey {
        LiqPool::find_sol_leg_address(&self.state).0
    }

    pub fn fresh(&mut self, tag: &str) -> Pubkey {
        self.next += 1;
        key(tag, self.next)
    }

    pub fn create_vote(&mut self) -> Pubkey {
        let vote = self.fresh("vote");
        let node = self.fresh("node");
        let init = VoteInit {
            node_pubkey: node,
            authorized_voter: node,
            authorized_withdrawer: node,
            commission: 5,
        };
        let versions = VoteStateVersions::new_current(VoteState::new(&init, &self.program_clock()));
        let mut data = bincode::serialize(&versions).unwrap();
        data.resize(VoteState::size_of(), 0);
        self.put(
            &vote,
            10 * SOL,
            data,
            &anchor_lang::solana_program::vote::program::ID,
        );
        vote
    }

    pub fn stake_rent(&self) -> u64 {
        self.svm
            .minimum_balance_for_rent_exemption(StakeStateV2::size_of())
    }

    pub fn create_stake(
        &mut self,
        authorized: Authorized,
        vote: &Pubkey,
        lamports: u64,
        activated: u64,
    ) -> Pubkey {
        let k = self.fresh("stake");
        let rent = self.stake_rent();
        let data = StakeStateV2::Stake(
            Meta {
                rent_exempt_reserve: LEGACY_STAKE_RENT,
                authorized,
                lockup: Lockup::default(),
            },
            Stake {
                delegation: Delegation {
                    voter_pubkey: *vote,
                    stake: lamports,
                    activation_epoch: activated,
                    ..Delegation::default()
                },
                credits_observed: 0,
            },
            StakeFlags::empty(),
        );
        self.put_stake(&k, rent + lamports, &data);
        k
    }

    pub fn put_stake(&mut self, k: &Pubkey, lamports: u64, data: &StakeStateV2) {
        let mut bytes = bincode::serialize(data).unwrap();
        bytes.resize(StakeStateV2::size_of(), 0);
        self.put(k, lamports, bytes, &stake::program::ID);
    }

    pub fn create_marinade_stake(&mut self, vote: &Pubkey, lamports: u64) -> Pubkey {
        let authorized = Authorized {
            staker: StakeSystem::find_stake_deposit_authority(&self.state).0,
            withdrawer: StakeSystem::find_stake_withdraw_authority(&self.state).0,
        };
        self.create_stake(authorized, vote, lamports, START_EPOCH - 10)
    }

    pub fn stake_state(&self, k: &Pubkey) -> Option<StakeStateV2> {
        self.account(k)
            .and_then(|a| bincode::deserialize(&a.data).ok())
    }

    pub fn delegation(&self, k: &Pubkey) -> Option<Delegation> {
        self.stake_state(k).and_then(|s| s.delegation())
    }

    /// What the network does to a stake account between instructions.
    pub fn edit_stake(&mut self, k: &Pubkey, f: impl FnOnce(&mut u64, &mut Delegation)) {
        let mut lamports = self.lamports(k);
        let mut state = self.stake_state(k).unwrap();
        if let StakeStateV2::Stake(_, stake, _) = &mut state {
            f(&mut lamports, &mut stake.delegation);
        }
        self.put_stake(k, lamports, &state);
    }

    pub fn create_ticket(&mut self, amount: u64, created_epoch: u64) -> Pubkey {
        let k = self.fresh("ticket");
        let mut data = vec![];
        TicketAccountData {
            state_address: self.state,
            beneficiary: self.user,
            lamports_amount: amount,
            created_epoch,
        }
        .try_serialize(&mut data)
        .unwrap();
        self.put(&k, SOL / 100, data, &marinade_finance::ID);
        k
    }

    // ------------------------------------------------------------ time

    pub fn clock(&self) -> solana_clock::Clock {
        self.svm.get_sysvar()
    }

    pub fn program_clock(&self) -> ProgramClock {
        let c = self.clock();
        ProgramClock {
            slot: c.slot,
            epoch_start_timestamp: c.epoch_start_timestamp,
            epoch: c.epoch,
            leader_schedule_epoch: c.leader_schedule_epoch,
            unix_timestamp: c.unix_timestamp,
        }
    }

    /// Set the clock to `slot_index` slots and `seconds` seconds into `epoch`.
    pub fn warp(&mut self, epoch: u64, slot_index: u64, seconds: i64) {
        let start = epoch as i64 * 172_800;
        self.svm.set_sysvar(&solana_clock::Clock {
            slot: epoch * SLOTS + slot_index,
            epoch_start_timestamp: start,
            epoch,
            leader_schedule_epoch: epoch + 1,
            unix_timestamp: start + seconds,
        });
    }

    pub fn warp_to_delta_window(&mut self) {
        let epoch = self.clock().epoch;
        self.warp(epoch, SLOTS - 1, 172_000);
    }

    /// Partitioned epoch rewards: `active` while they are being paid out.
    pub fn set_epoch_rewards(&mut self, active: bool) {
        self.svm.set_sysvar(&solana_epoch_rewards::EpochRewards {
            active,
            ..Default::default()
        });
    }

    // ------------------------------------------------------------ sending

    pub fn ix(accounts: impl ToAccountMetas, data: impl InstructionData) -> Instruction {
        Instruction {
            program_id: marinade_finance::ID,
            accounts: accounts.to_account_metas(None),
            data: data.data(),
        }
    }

    pub fn send(&mut self, ix: &Instruction) -> Outcome {
        let ix = solana_instruction::Instruction {
            program_id: addr(&ix.program_id),
            accounts: ix
                .accounts
                .iter()
                .map(|m| solana_instruction::AccountMeta {
                    pubkey: addr(&m.pubkey),
                    is_signer: m.is_signer,
                    is_writable: m.is_writable,
                })
                .collect(),
            data: ix.data.clone(),
        };
        // the default 200k units are too few for the stake instructions
        let mut limit = vec![2];
        limit.extend(1_000_000u32.to_le_bytes());
        let limit = solana_instruction::Instruction {
            program_id: Address::from(
                anchor_lang::solana_program::pubkey!("ComputeBudget111111111111111111111111111111")
                    .to_bytes(),
            ),
            accounts: vec![],
            data: limit,
        };
        let message = solana_message::Message::new(&[limit, ix], Some(&addr(&self.payer)));
        match self
            .svm
            .send_transaction(solana_transaction::Transaction::new_unsigned(message))
        {
            Ok(_) => Ok(()),
            Err(e) => Err(Failure {
                custom: match e.err {
                    TransactionError::InstructionError(
                        _,
                        solana_instruction_error::InstructionError::Custom(c),
                    ) => Some(c),
                    _ => None,
                },
                error: e.err,
                logs: e.meta.logs,
            }),
        }
    }

    // ------------------------------------------------------------ invariants

    /// Panics if stored totals do not match the lists, or the lists do not match real accounts.
    pub fn check_invariants(&self, context: &str) {
        let s = self.state();
        let (stakes, validators) = (self.stakes(), self.validators());
        let sum = |f: &dyn Fn(&StakeRecord) -> bool| -> u64 {
            stakes
                .iter()
                .filter(|r| f(r))
                .map(|r| r.last_update_delegated_lamports)
                .sum()
        };
        let active = sum(&|r| r.last_update_status == StakeStatus::Active);
        let cooling = |emergency| {
            sum(&|r| {
                r.last_update_status == StakeStatus::Deactivating
                    && r.is_emergency_unstaking == emergency
            })
        };
        assert_eq!(
            s.validator_system.total_active_balance, active,
            "{context}: total active"
        );
        assert_eq!(
            s.emergency_cooling_down,
            cooling(true),
            "{context}: emergency cooling down"
        );
        assert_eq!(
            s.stake_system.delayed_unstake_cooling_down,
            cooling(false),
            "{context}: delayed cooling down"
        );
        for v in &validators {
            let own: u64 = stakes
                .iter()
                .filter(|r| r.last_update_status == StakeStatus::Active)
                .filter(|r| {
                    self.delegation(&r.stake_account)
                        .is_some_and(|d| d.voter_pubkey == v.validator_account)
                })
                .map(|r| r.last_update_delegated_lamports)
                .sum();
            assert_eq!(
                v.active_balance, own,
                "{context}: validator {}",
                v.validator_account
            );
        }
        let score: u32 = validators.iter().map(|v| v.score).sum();
        assert_eq!(
            s.validator_system.total_validator_score, score,
            "{context}: total score"
        );
        let mut keys: Vec<_> = stakes.iter().map(|r| r.stake_account).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(
            keys.len(),
            stakes.len(),
            "{context}: duplicate stake record"
        );

        // real balances cover the recorded ones
        let rent = s.rent_exempt_for_token_acc;
        assert!(
            self.lamports(&self.reserve()) >= s.available_reserve_balance + rent,
            "{context}: reserve"
        );
        assert!(
            self.supply(&self.msol_mint) <= s.msol_supply,
            "{context}: mSOL supply"
        );
        assert!(
            self.supply(&self.lp_mint) <= s.liq_pool.lp_supply,
            "{context}: LP supply"
        );
        let withdrawer = StakeSystem::find_stake_withdraw_authority(&self.state).0;
        let staker = StakeSystem::find_stake_deposit_authority(&self.state).0;
        for r in &stakes {
            let authorized = self
                .stake_state(&r.stake_account)
                .and_then(|s| s.authorized());
            assert_eq!(
                authorized,
                Some(Authorized { staker, withdrawer }),
                "{context}: stake authority"
            );
            assert!(
                self.lamports(&r.stake_account)
                    >= self.stake_rent() + self.delegation(&r.stake_account).unwrap().stake,
                "{context}: stake account is not backed"
            );
        }
    }

    // shared account sets
    pub fn update_common(&self, stake: &Pubkey) -> acc::UpdateCommon {
        acc::UpdateCommon {
            state: self.state,
            stake_list: self.stake_list,
            stake_account: *stake,
            stake_withdraw_authority: StakeSystem::find_stake_withdraw_authority(&self.state).0,
            reserve_pda: self.reserve(),
            msol_mint: self.msol_mint,
            msol_mint_authority: State::find_msol_mint_authority(&self.state).0,
            treasury_msol_account: self.treasury_msol,
            clock: sysvar::clock::ID,
            stake_history: sysvar::stake_history::ID,
            stake_program: stake::program::ID,
            token_program: spl_token::ID,
            validator_list: self.validator_list,
        }
    }
}

/// The program must reject the instruction with exactly this error.
#[track_caller]
pub fn expect_error(outcome: Outcome, error: marinade_finance::error::MarinadeError) {
    let (name, code) = (format!("{error:?}"), u32::from(error));
    match outcome {
        Ok(()) => panic!("accepted, expected {name}"),
        Err(f) => assert_eq!(
            f.custom,
            Some(code),
            "expected {name}: {:?}\n{}",
            f.error,
            f.logs.join("\n")
        ),
    }
}

#[track_caller]
pub fn expect_ok(outcome: Outcome) {
    if let Err(f) = outcome {
        panic!("{:?}\n{}", f.error, f.logs.join("\n"));
    }
}
