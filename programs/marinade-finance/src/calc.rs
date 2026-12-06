//! Common calculations

use crate::error::MarinadeError;
use anchor_lang::prelude::{error, Result};
use std::convert::TryFrom;

/// calculate amount*numerator/denominator
/// as value  = shares * share_price where share_price=total_value/total_shares
/// or shares = amount_value / share_price where share_price=total_value/total_shares
///     => shares = amount_value * 1/share_price where 1/share_price=total_shares/total_value
pub fn proportional(amount: u64, numerator: u64, denominator: u64) -> Result<u64> {
    if denominator == 0 {
        return Ok(amount);
    }
    u64::try_from((amount as u128) * (numerator as u128) / (denominator as u128))
        .map_err(|_| error!(MarinadeError::CalculationFailure))
}

#[inline] //alias for proportional
pub fn value_from_shares(shares: u64, total_value: u64, total_shares: u64) -> Result<u64> {
    proportional(shares, total_value, total_shares)
}

pub fn shares_from_value(value: u64, total_value: u64, total_shares: u64) -> Result<u64> {
    if total_shares == 0 {
        //no shares minted yet / First mint
        Ok(value)
    } else {
        proportional(value, total_shares, total_value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_rounds_down() {
        assert_eq!(proportional(10, 1, 3).unwrap(), 3);
        assert_eq!(proportional(2, 2, 3).unwrap(), 1);
        assert_eq!(
            proportional(u64::MAX, u64::MAX, u64::MAX).unwrap(),
            u64::MAX
        );
    }

    #[test]
    fn proportional_zero_denominator_returns_amount() {
        assert_eq!(proportional(123, 456, 0).unwrap(), 123);
    }

    #[test]
    fn proportional_overflow_is_an_error() {
        assert!(proportional(u64::MAX, 2, 1).is_err());
    }

    #[test]
    fn first_mint_is_one_to_one() {
        assert_eq!(shares_from_value(5_000, 0, 0).unwrap(), 5_000);
        assert_eq!(shares_from_value(5_000, 1_000_000, 0).unwrap(), 5_000);
    }

    #[test]
    fn shares_and_value_round_in_favour_of_the_pool() {
        // 3 shares backed by 10 lamports: price 3.33..
        let (total_value, total_shares) = (10, 3);
        // depositing 4 lamports gives floor(4 * 3 / 10) = 1 share
        assert_eq!(shares_from_value(4, total_value, total_shares).unwrap(), 1);
        // redeeming 1 share gives floor(10 / 3) = 3 lamports, less than the 4 paid in
        assert_eq!(value_from_shares(1, total_value, total_shares).unwrap(), 3);
    }

    #[test]
    fn round_trip_never_creates_value() {
        let (total_value, total_shares) = (1_234_567_891u64, 1_000_000_007u64);
        for v in [1u64, 999, 1_000_000, 987_654_321] {
            let s = shares_from_value(v, total_value, total_shares).unwrap();
            assert!(value_from_shares(s, total_value, total_shares).unwrap() <= v);
        }
    }
}
