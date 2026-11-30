use anchor_lang::solana_program::epoch_rewards::EpochRewards;
use anchor_lang::solana_program::hash::Hash;
use marinade_finance::checks::{check_epoch_rewards_flag, check_epoch_rewards_not_active};
use marinade_finance::error::MarinadeError;
use proptest::prelude::*;

fn arb_rewards() -> impl Strategy<Value = EpochRewards> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<u128>(),
        any::<u64>(),
        any::<u64>(),
        any::<bool>(),
    )
        .prop_map(|(h, n, hash, points, total, dist, active)| EpochRewards {
            distribution_starting_block_height: h,
            num_partitions: n,
            parent_blockhash: Hash::new_from_array(hash),
            total_points: points,
            total_rewards: total,
            distributed_rewards: dist,
            active,
        })
}

proptest! {
    #[test]
    fn guard_rejects_iff_active(r in arb_rewards()) {
        let res = check_epoch_rewards_not_active(&r);
        if r.active {
            prop_assert_eq!(res.unwrap_err(), anchor_lang::error!(MarinadeError::EpochRewardsDistributionActive));
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn flag_and_struct_agree(r in arb_rewards()) {
        prop_assert_eq!(
            check_epoch_rewards_flag(r.active).is_ok(),
            check_epoch_rewards_not_active(&r).is_ok()
        );
    }
}
