//! One constructor per program instruction, with the accounts an honest caller passes.

use crate::*;
use marinade_finance::instructions::{
    ChangeAuthorityData, ConfigLpParams, ConfigMarinadeParams, InitializeData,
    LiqPoolInitializeData,
};

impl World {
    fn deposit_authority(&self) -> Pubkey {
        StakeSystem::find_stake_deposit_authority(&self.state).0
    }

    fn withdraw_authority(&self) -> Pubkey {
        StakeSystem::find_stake_withdraw_authority(&self.state).0
    }

    pub fn vote_index(&self, vote: &Pubkey) -> u32 {
        self.validators()
            .iter()
            .position(|v| v.validator_account == *vote)
            .unwrap() as u32
    }

    /// (stake account, index of its validator)
    pub fn stake_at(&self, i: u32) -> (Pubkey, u32) {
        let stake = self.stakes()[i as usize].stake_account;
        (
            stake,
            self.vote_index(&self.delegation(&stake).unwrap().voter_pubkey),
        )
    }

    pub fn deposit(&self, lamports: u64) -> Instruction {
        Self::ix(
            acc::Deposit {
                state: self.state,
                msol_mint: self.msol_mint,
                liq_pool_sol_leg_pda: self.sol_leg(),
                liq_pool_msol_leg: self.msol_leg,
                liq_pool_msol_leg_authority: LiqPool::find_msol_leg_authority(&self.state).0,
                reserve_pda: self.reserve(),
                transfer_from: self.user,
                mint_to: self.user_msol,
                msol_mint_authority: State::find_msol_mint_authority(&self.state).0,
                system_program: system_program::ID,
                token_program: spl_token::ID,
            },
            ixs::Deposit { lamports },
        )
    }

    pub fn create_user_stake(&mut self, vote: &Pubkey, lamports: u64, activated: u64) -> Pubkey {
        let authorized = Authorized {
            staker: self.user,
            withdrawer: self.user,
        };
        self.create_stake(authorized, vote, lamports, activated)
    }

    pub fn deposit_stake_account(&self, stake: &Pubkey, validator_index: u32) -> Instruction {
        let vote = self.validators()[validator_index as usize].validator_account;
        Self::ix(
            acc::DepositStakeAccount {
                state: self.state,
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                stake_account: *stake,
                stake_authority: self.user,
                duplication_flag: ValidatorRecord::find_duplication_flag(&self.state, &vote).0,
                rent_payer: self.rent_payer,
                msol_mint: self.msol_mint,
                mint_to: self.user_msol,
                msol_mint_authority: State::find_msol_mint_authority(&self.state).0,
                clock: sysvar::clock::ID,
                rent: sysvar::rent::ID,
                system_program: system_program::ID,
                token_program: spl_token::ID,
                stake_program: stake::program::ID,
            },
            ixs::DepositStakeAccount { validator_index },
        )
    }

    pub fn withdraw_stake_account(&mut self, i: u32, msol_amount: u64) -> Instruction {
        let (stake_account, validator_index) = self.stake_at(i);
        let split = self.fresh("split");
        Self::ix(
            acc::WithdrawStakeAccount {
                state: self.state,
                msol_mint: self.msol_mint,
                burn_msol_from: self.user_msol,
                burn_msol_authority: self.user,
                treasury_msol_account: self.treasury_msol,
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                stake_withdraw_authority: self.withdraw_authority(),
                stake_deposit_authority: self.deposit_authority(),
                stake_account,
                split_stake_account: split,
                split_stake_rent_payer: self.rent_payer,
                clock: sysvar::clock::ID,
                system_program: system_program::ID,
                token_program: spl_token::ID,
                stake_program: stake::program::ID,
            },
            ixs::WithdrawStakeAccount {
                stake_index: i,
                validator_index,
                msol_amount,
                beneficiary: self.user,
            },
        )
    }

    pub fn liquid_unstake(&self, msol_amount: u64) -> Instruction {
        Self::ix(
            acc::LiquidUnstake {
                state: self.state,
                msol_mint: self.msol_mint,
                liq_pool_sol_leg_pda: self.sol_leg(),
                liq_pool_msol_leg: self.msol_leg,
                treasury_msol_account: self.treasury_msol,
                get_msol_from: self.user_msol,
                get_msol_from_authority: self.user,
                transfer_sol_to: self.user,
                system_program: system_program::ID,
                token_program: spl_token::ID,
            },
            ixs::LiquidUnstake { msol_amount },
        )
    }

    pub fn add_liquidity(&self, lamports: u64) -> Instruction {
        Self::ix(
            acc::AddLiquidity {
                state: self.state,
                lp_mint: self.lp_mint,
                lp_mint_authority: LiqPool::find_lp_mint_authority(&self.state).0,
                liq_pool_msol_leg: self.msol_leg,
                liq_pool_sol_leg_pda: self.sol_leg(),
                transfer_from: self.user,
                mint_to: self.user_lp,
                system_program: system_program::ID,
                token_program: spl_token::ID,
            },
            ixs::AddLiquidity { lamports },
        )
    }

    pub fn remove_liquidity(&self, tokens: u64) -> Instruction {
        Self::ix(
            acc::RemoveLiquidity {
                state: self.state,
                lp_mint: self.lp_mint,
                burn_from: self.user_lp,
                burn_from_authority: self.user,
                transfer_sol_to: self.user,
                transfer_msol_to: self.user_msol,
                liq_pool_sol_leg_pda: self.sol_leg(),
                liq_pool_msol_leg: self.msol_leg,
                liq_pool_msol_leg_authority: LiqPool::find_msol_leg_authority(&self.state).0,
                system_program: system_program::ID,
                token_program: spl_token::ID,
            },
            ixs::RemoveLiquidity { tokens },
        )
    }

    pub fn claim(&self, ticket: &Pubkey) -> Instruction {
        Self::ix(
            acc::Claim {
                state: self.state,
                reserve_pda: self.reserve(),
                ticket_account: *ticket,
                transfer_sol_to: self.user,
                clock: sysvar::clock::ID,
                system_program: system_program::ID,
            },
            ixs::Claim {},
        )
    }

    pub fn update_active(&self, i: u32) -> Instruction {
        let (stake, validator_index) = self.stake_at(i);
        Self::ix(
            acc::UpdateActive {
                common: self.update_common(&stake),
            },
            ixs::UpdateActive {
                stake_index: i,
                validator_index,
            },
        )
    }

    pub fn update_deactivated(&self, i: u32) -> Instruction {
        let (stake, validator_index) = self.stake_at(i);
        Self::ix(
            acc::UpdateDeactivated {
                common: self.update_common(&stake),
                operational_sol_account: self.operational,
                system_program: system_program::ID,
            },
            ixs::UpdateDeactivated {
                stake_index: i,
                validator_index,
            },
        )
    }

    pub fn stake_reserve(&mut self, validator_index: u32) -> Instruction {
        let stake_account = self.fresh("new_stake");
        Self::ix(
            acc::StakeReserve {
                state: self.state,
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                validator_vote: self.validators()[validator_index as usize].validator_account,
                reserve_pda: self.reserve(),
                stake_account,
                stake_deposit_authority: self.deposit_authority(),
                rent_payer: self.rent_payer,
                clock: sysvar::clock::ID,
                epoch_schedule: sysvar::epoch_schedule::ID,
                rent: sysvar::rent::ID,
                stake_history: sysvar::stake_history::ID,
                #[allow(deprecated)]
                stake_config: stake::config::ID,
                system_program: system_program::ID,
                stake_program: stake::program::ID,
            },
            ixs::StakeReserve { validator_index },
        )
    }

    pub fn deactivate_stake(&mut self, i: u32) -> Instruction {
        let (stake_account, validator_index) = self.stake_at(i);
        let split = self.fresh("split");
        Self::ix(
            acc::DeactivateStake {
                state: self.state,
                reserve_pda: self.reserve(),
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                stake_account,
                stake_deposit_authority: self.deposit_authority(),
                split_stake_account: split,
                split_stake_rent_payer: self.rent_payer,
                clock: sysvar::clock::ID,
                rent: sysvar::rent::ID,
                epoch_schedule: sysvar::epoch_schedule::ID,
                stake_history: sysvar::stake_history::ID,
                system_program: system_program::ID,
                stake_program: stake::program::ID,
            },
            ixs::DeactivateStake {
                stake_index: i,
                validator_index,
            },
        )
    }

    pub fn emergency_unstake(&self, i: u32) -> Instruction {
        let (stake_account, validator_index) = self.stake_at(i);
        Self::ix(
            acc::EmergencyUnstake {
                state: self.state,
                validator_manager_authority: self.manager,
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                stake_account,
                stake_deposit_authority: self.deposit_authority(),
                clock: sysvar::clock::ID,
                stake_program: stake::program::ID,
            },
            ixs::EmergencyUnstake {
                stake_index: i,
                validator_index,
            },
        )
    }

    pub fn partial_unstake(&mut self, i: u32, desired_unstake_amount: u64) -> Instruction {
        let (stake_account, validator_index) = self.stake_at(i);
        let split = self.fresh("split");
        Self::ix(
            acc::PartialUnstake {
                state: self.state,
                validator_manager_authority: self.manager,
                validator_list: self.validator_list,
                stake_list: self.stake_list,
                stake_account,
                stake_deposit_authority: self.deposit_authority(),
                reserve_pda: self.reserve(),
                split_stake_account: split,
                split_stake_rent_payer: self.rent_payer,
                clock: sysvar::clock::ID,
                rent: sysvar::rent::ID,
                stake_history: sysvar::stake_history::ID,
                system_program: system_program::ID,
                stake_program: stake::program::ID,
            },
            ixs::PartialUnstake {
                stake_index: i,
                validator_index,
                desired_unstake_amount,
            },
        )
    }

    pub fn canonical(&self, vote: &Pubkey) -> Pubkey {
        State::find_canonical_stake_address(&self.state, vote).0
    }

    pub fn create_canonical_stake(&self, i: u32) -> Instruction {
        let (source_stake, validator_index) = self.stake_at(i);
        let vote = self.validators()[validator_index as usize].validator_account;
        Self::ix(
            acc::CreateCanonicalStake {
                state: self.state,
                stake_list: self.stake_list,
                validator_list: self.validator_list,
                canonical_stake: self.canonical(&vote),
                source_stake,
                stake_deposit_authority: self.deposit_authority(),
                stake_withdraw_authority: self.withdraw_authority(),
                operational_sol_account: self.operational,
                clock: sysvar::clock::ID,
                stake_history: sysvar::stake_history::ID,
                stake_program: stake::program::ID,
                system_program: system_program::ID,
            },
            ixs::CreateCanonicalStake {
                source_stake_index: i,
                validator_index,
            },
        )
    }

    /// Merge record `source` into the canonical stake of its validator, if there is one.
    pub fn merge_stakes(&self, source: u32) -> Option<Instruction> {
        let (source_stake, validator_index) = self.stake_at(source);
        let destination =
            self.canonical(&self.validators()[validator_index as usize].validator_account);
        let destination_stake_index =
            self.stakes()
                .iter()
                .position(|r| r.stake_account == destination)? as u32;
        Some(Self::ix(
            acc::MergeStakes {
                state: self.state,
                stake_list: self.stake_list,
                validator_list: self.validator_list,
                destination_stake: destination,
                source_stake,
                stake_deposit_authority: self.deposit_authority(),
                stake_withdraw_authority: self.withdraw_authority(),
                operational_sol_account: self.operational,
                clock: sysvar::clock::ID,
                stake_history: sysvar::stake_history::ID,
                stake_program: stake::program::ID,
            },
            ixs::MergeStakes {
                destination_stake_index,
                source_stake_index: source,
                validator_index,
            },
        ))
    }

    pub fn add_validator(&self, vote: &Pubkey, score: u32) -> Instruction {
        Self::ix(
            acc::AddValidator {
                state: self.state,
                manager_authority: self.manager,
                validator_list: self.validator_list,
                validator_vote: *vote,
                duplication_flag: ValidatorRecord::find_duplication_flag(&self.state, vote).0,
                rent_payer: self.rent_payer,
                clock: sysvar::clock::ID,
                rent: sysvar::rent::ID,
                system_program: system_program::ID,
            },
            ixs::AddValidator { score },
        )
    }

    pub fn remove_validator(&self, index: u32) -> Instruction {
        let validator_vote = self.validators()[index as usize].validator_account;
        Self::ix(
            acc::RemoveValidator {
                state: self.state,
                manager_authority: self.manager,
                validator_list: self.validator_list,
                duplication_flag: ValidatorRecord::find_duplication_flag(
                    &self.state,
                    &validator_vote,
                )
                .0,
                operational_sol_account: self.operational,
            },
            ixs::RemoveValidator {
                index,
                validator_vote,
            },
        )
    }

    pub fn set_validator_score(&self, index: u32, score: u32) -> Instruction {
        let validator_vote = self.validators()[index as usize].validator_account;
        Self::ix(
            acc::SetValidatorScore {
                state: self.state,
                manager_authority: self.manager,
                validator_list: self.validator_list,
            },
            ixs::SetValidatorScore {
                index,
                validator_vote,
                score,
            },
        )
    }

    pub fn config_validator_system(&self, extra_runs: u32) -> Instruction {
        Self::ix(
            acc::ConfigValidatorSystem {
                state: self.state,
                manager_authority: self.manager,
            },
            ixs::ConfigValidatorSystem { extra_runs },
        )
    }

    pub fn config_marinade(&self, params: ConfigMarinadeParams) -> Instruction {
        Self::ix(
            acc::ConfigMarinade {
                state: self.state,
                admin_authority: self.admin,
            },
            ixs::ConfigMarinade { params },
        )
    }

    pub fn config_lp(&self, params: ConfigLpParams) -> Instruction {
        Self::ix(
            acc::ConfigLp {
                state: self.state,
                admin_authority: self.admin,
            },
            ixs::ConfigLp { params },
        )
    }

    pub fn change_authority(&self, data: ChangeAuthorityData) -> Instruction {
        Self::ix(
            acc::ChangeAuthority {
                state: self.state,
                admin_authority: self.admin,
            },
            ixs::ChangeAuthority { data },
        )
    }

    pub fn pause(&self) -> Instruction {
        Self::ix(
            acc::EmergencyPause {
                state: self.state,
                pause_authority: self.pauser,
            },
            ixs::Pause {},
        )
    }

    pub fn resume(&self) -> Instruction {
        Self::ix(
            acc::EmergencyPause {
                state: self.state,
                pause_authority: self.pauser,
            },
            ixs::Resume {},
        )
    }

    pub fn realloc_stake_list(&self, capacity: u32) -> Instruction {
        Self::ix(
            acc::ReallocStakeList {
                state: self.state,
                admin_authority: self.admin,
                stake_list: self.stake_list,
                rent_funds: self.rent_payer,
                system_program: system_program::ID,
            },
            ixs::ReallocStakeList { capacity },
        )
    }

    pub fn realloc_validator_list(&self, capacity: u32) -> Instruction {
        Self::ix(
            acc::ReallocValidatorList {
                state: self.state,
                admin_authority: self.admin,
                validator_list: self.validator_list,
                rent_funds: self.rent_payer,
                system_program: system_program::ID,
            },
            ixs::ReallocValidatorList { capacity },
        )
    }

    pub fn finalize_delinquent_upgrade(&self, max_validators: u32) -> Instruction {
        Self::ix(
            acc::FinalizeDelinquentUpgrade {
                state: self.state,
                validator_list: self.validator_list,
            },
            ixs::FinalizeDelinquentUpgrade { max_validators },
        )
    }

    /// A second, empty instance of the program: creates the accounts and returns `initialize`.
    pub fn initialize(&mut self) -> Instruction {
        let id = marinade_finance::ID;
        let state = self.fresh("init_state");
        let (stake_list, validator_list) = (self.fresh("init_sl"), self.fresh("init_vl"));
        self.put(
            &state,
            100 * SOL,
            vec![0; State::serialized_len() + 200],
            &id,
        );
        self.put(&stake_list, 100 * SOL, vec![0; 2_000], &id);
        self.put(&validator_list, 100 * SOL, vec![0; 2_000], &id);
        let rent = self
            .svm
            .minimum_balance_for_rent_exemption(spl_token::state::Account::LEN);
        let (reserve_pda, _) = State::find_reserve_address(&state);
        let (sol_leg_pda, _) = LiqPool::find_sol_leg_address(&state);
        self.put(&reserve_pda, rent, vec![], &system_program::ID);
        self.put(&sol_leg_pda, rent, vec![], &system_program::ID);
        let (msol_mint, lp_mint) = (self.fresh("init_msol"), self.fresh("init_lp"));
        let (msol_leg, treasury) = (self.fresh("init_leg"), self.fresh("init_treasury"));
        let token = spl_token::ID;
        self.put(
            &msol_mint,
            SOL,
            mint_account(&State::find_msol_mint_authority(&state).0, 0),
            &token,
        );
        self.put(
            &lp_mint,
            SOL,
            mint_account(&LiqPool::find_lp_mint_authority(&state).0, 0),
            &token,
        );
        let leg_auth = LiqPool::find_msol_leg_authority(&state).0;
        self.put(
            &msol_leg,
            SOL,
            token_account(&msol_mint, &leg_auth, 0),
            &token,
        );
        self.put(
            &treasury,
            SOL,
            token_account(&msol_mint, &self.admin.clone(), 0),
            &token,
        );
        Self::ix(
            acc::Initialize {
                state,
                reserve_pda,
                stake_list,
                validator_list,
                msol_mint,
                operational_sol_account: self.operational,
                liq_pool: acc::LiqPoolInitialize {
                    lp_mint,
                    sol_leg_pda,
                    msol_leg,
                },
                treasury_msol_account: treasury,
                clock: sysvar::clock::ID,
                rent: sysvar::rent::ID,
            },
            ixs::Initialize {
                data: InitializeData {
                    admin_authority: self.admin,
                    validator_manager_authority: self.manager,
                    min_stake: SOL,
                    rewards_fee: Fee::from_basis_points(600),
                    liq_pool: LiqPoolInitializeData {
                        lp_liquidity_target: 100 * SOL,
                        lp_max_fee: Fee::from_basis_points(300),
                        lp_min_fee: Fee::from_basis_points(30),
                        lp_treasury_cut: Fee::from_basis_points(2500),
                    },
                    additional_stake_record_space: 0,
                    additional_validator_record_space: 0,
                    slots_for_stake_delta: 20_000,
                    pause_authority: self.pauser,
                },
            },
        )
    }
}
