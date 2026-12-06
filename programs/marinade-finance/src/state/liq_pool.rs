use crate::{calc::proportional, error::MarinadeError, require_lte, state::Fee, ID};
use anchor_lang::{prelude::*, solana_program::native_token::LAMPORTS_PER_SOL};
use anchor_spl::token::spl_token;

#[derive(Clone, AnchorSerialize, AnchorDeserialize, Debug)]
pub struct LiqPool {
    pub lp_mint: Pubkey,
    pub lp_mint_authority_bump_seed: u8,
    pub sol_leg_bump_seed: u8,
    pub msol_leg_authority_bump_seed: u8,
    pub msol_leg: Pubkey,

    //The next 3 values define the SOL/mSOL Liquidity pool fee curve params
    // We assume this pool is always UNBALANCED, there should be more SOL than mSOL 99% of the time
    ///Liquidity target. If the Liquidity reach this amount, the fee reaches lp_min_discount_fee
    pub lp_liquidity_target: u64, // 10_000 SOL initially
    /// Liquidity pool max fee
    pub lp_max_fee: Fee, //3% initially
    /// SOL/mSOL Liquidity pool min fee
    pub lp_min_fee: Fee, //0.3% initially
    /// Treasury cut
    pub treasury_cut: Fee, //2500 => 25% how much of the Liquid unstake fee goes to treasury_msol_account

    pub lp_supply: u64, // virtual lp token supply. May be > real supply because of burning tokens. Use UpdateLiqPool to align it with real value
    pub lent_from_sol_leg: u64,
    pub liquidity_sol_cap: u64,
}

impl LiqPool {
    pub const LP_MINT_AUTHORITY_SEED: &'static [u8] = b"liq_mint";
    pub const SOL_LEG_SEED: &'static [u8] = b"liq_sol";
    pub const MSOL_LEG_AUTHORITY_SEED: &'static [u8] = b"liq_st_sol_authority";
    pub const MSOL_LEG_SEED: &'static str = "liq_st_sol";
    pub const MAX_FEE: Fee = Fee::from_basis_points(1000); // 10%
    pub const MIN_LIQUIDITY_TARGET: u64 = 50 * LAMPORTS_PER_SOL; // 50 SOL
    pub const MAX_TREASURY_CUT: Fee = Fee::from_basis_points(7500); // 75%

    pub fn find_lp_mint_authority(state: &Pubkey) -> (Pubkey, u8) {
        Pubkey::find_program_address(
            &[&state.to_bytes()[..32], Self::LP_MINT_AUTHORITY_SEED],
            &ID,
        )
    }

    pub fn find_sol_leg_address(state: &Pubkey) -> (Pubkey, u8) {
        Pubkey::find_program_address(&[&state.to_bytes()[..32], Self::SOL_LEG_SEED], &ID)
    }

    pub fn find_msol_leg_authority(state: &Pubkey) -> (Pubkey, u8) {
        Pubkey::find_program_address(
            &[&state.to_bytes()[..32], Self::MSOL_LEG_AUTHORITY_SEED],
            &ID,
        )
    }

    pub fn default_msol_leg_address(state: &Pubkey) -> Pubkey {
        Pubkey::create_with_seed(state, Self::MSOL_LEG_SEED, &spl_token::ID).unwrap()
    }

    pub fn delta(&self) -> u32 {
        self.lp_max_fee
            .basis_points
            .saturating_sub(self.lp_min_fee.basis_points)
    }

    ///compute a linear fee based on liquidity amount, it goes from fee(0)=max -> fee(x>=target)=min
    pub fn linear_fee(&self, lamports: u64) -> Fee {
        if lamports >= self.lp_liquidity_target {
            self.lp_min_fee
        } else {
            Fee {
                basis_points: self.lp_max_fee.basis_points
                    - proportional(self.delta() as u64, lamports, self.lp_liquidity_target).unwrap()
                        as u32,
            }
        }
    }

    pub fn on_lp_mint(&mut self, amount: u64) {
        self.lp_supply += amount
    }

    pub fn on_lp_burn(&mut self, amount: u64) {
        self.lp_supply -= amount
    }

    pub fn check_liquidity_cap(
        &self,
        transfering_lamports: u64,
        sol_leg_balance: u64,
    ) -> Result<()> {
        let result_amount = sol_leg_balance + transfering_lamports;
        require_lte!(
            result_amount,
            self.liquidity_sol_cap,
            MarinadeError::LiquidityIsCapped
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        self.lp_min_fee
            .check()
            .map_err(|e| e.with_source(source!()))?;
        self.lp_max_fee
            .check()
            .map_err(|e| e.with_source(source!()))?;
        self.treasury_cut
            .check()
            .map_err(|e| e.with_source(source!()))?;
        // hard-limit, max liquid unstake-fee of 10%
        require_lte!(
            self.lp_max_fee,
            Self::MAX_FEE,
            MarinadeError::LpMaxFeeIsTooHigh
        );
        require_gte!(
            self.lp_max_fee,
            self.lp_min_fee,
            MarinadeError::LpFeesAreWrongWayRound
        );
        require_gte!(
            self.lp_liquidity_target,
            Self::MIN_LIQUIDITY_TARGET,
            MarinadeError::LiquidityTargetTooLow
        );
        require_lte!(
            self.treasury_cut,
            Self::MAX_TREASURY_CUT,
            MarinadeError::TreasuryCutIsTooHigh
        );

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOL: u64 = LAMPORTS_PER_SOL;

    fn pool(target: u64, max_bp: u32, min_bp: u32) -> LiqPool {
        LiqPool {
            lp_mint: Pubkey::default(),
            lp_mint_authority_bump_seed: 0,
            sol_leg_bump_seed: 0,
            msol_leg_authority_bump_seed: 0,
            msol_leg: Pubkey::default(),
            lp_liquidity_target: target,
            lp_max_fee: Fee::from_basis_points(max_bp),
            lp_min_fee: Fee::from_basis_points(min_bp),
            treasury_cut: Fee::from_basis_points(2500),
            lp_supply: 0,
            lent_from_sol_leg: 0,
            liquidity_sol_cap: u64::MAX,
        }
    }

    #[test]
    fn linear_fee_endpoints() {
        let p = pool(50 * SOL, 300, 30);
        assert_eq!(p.linear_fee(0), p.lp_max_fee);
        assert_eq!(p.linear_fee(50 * SOL), p.lp_min_fee);
        assert_eq!(p.linear_fee(u64::MAX), p.lp_min_fee);
        assert_eq!(p.linear_fee(50 * SOL - 1).basis_points, 31); // one lamport short still rounds toward max
    }

    #[test]
    fn linear_fee_midpoint_and_rounding() {
        let p = pool(50 * SOL, 300, 30);
        // 300 - floor(270 * 25 / 50) = 165
        assert_eq!(p.linear_fee(25 * SOL).basis_points, 165);
        // 300 - floor(270 * 0.9 / 50) = 300 - floor(4.86) = 296: the reduction is rounded down, so the fee rounds up
        assert_eq!(p.linear_fee(9 * SOL / 10).basis_points, 296);
    }

    #[test]
    fn linear_fee_is_monotonic_non_increasing() {
        let p = pool(3_500 * SOL, 150, 3);
        let mut prev = u32::MAX;
        for i in 0..=400u64 {
            let fee = p.linear_fee(i * 10 * SOL).basis_points;
            assert!(fee <= prev && (3..=150).contains(&fee));
            prev = fee;
        }
    }

    #[test]
    fn linear_fee_flat_when_min_equals_max() {
        let p = pool(50 * SOL, 100, 100);
        for l in [0, SOL, 49 * SOL, 50 * SOL, 1_000 * SOL] {
            assert_eq!(p.linear_fee(l).basis_points, 100);
        }
    }

    /// Replays a liquid_unstake observed on a devnet deployment of this program:
    /// pool SOL leg holding 1 SOL available, mSOL price 1.0, 0.1 mSOL unstaked.
    /// The program logged `msol_fee 2960000` and `treasury_msol_cut 740000`,
    /// and the SOL leg paid out 97_040_000 lamports.
    #[test]
    fn liquid_unstake_fee_matches_devnet_trace() {
        let p = pool(50 * SOL, 300, 30);
        let available = SOL;
        let msol_amount = SOL / 10;
        let user_remove_lamports = msol_amount; // price 1.0
        let fee = p.linear_fee(available - user_remove_lamports); // fee on the liquidity left after the user
        assert_eq!(fee.basis_points, 296);
        let msol_fee = fee.apply(msol_amount);
        assert_eq!(msol_fee, 2_960_000);
        assert_eq!(p.treasury_cut.apply(msol_fee), 740_000);
        assert_eq!(msol_amount - msol_fee, 97_040_000);
    }
}
