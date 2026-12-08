# marinade-anchor
Marinade-finance liquid staking program for the Solana blockchain

# Deployments
Branch `mainnet` contains the version deployed on mainnet, keep it up to date with every deployment.

Even though the audited and deployed commit hashes might differ, it is critical that the program source is identical.

## TODO (v2.2.0): stake rent from the Rent sysvar, Anchor 0.32.1 as SBPF v3, canonical stake reclaim

* stake rent is read from the Rent sysvar, not the frozen stake meta (SIMD-0437 rent reduction, [#98](https://github.com/marinade-finance/liquid-staking-program/pull/98))
* new error 6093 `WrongStakeAccountDataLength` for deposited stake accounts of a non-standard size
* Anchor 0.32.1, built as an SBPF v3 binary ([#108](https://github.com/marinade-finance/liquid-staking-program/pull/108))
* `create_canonical_stake` reclaims the lamports of an emptied canonical stake account ([#108](https://github.com/marinade-finance/liquid-staking-program/pull/108))
* `merge_stakes` accepts surplus lamports on the source stake; an activating merge delegates them without the protocol fee, like the stake rent ([#108](https://github.com/marinade-finance/liquid-staking-program/pull/108))

commit: TODO

tx: [TODO](https://solscan.io/tx/TODO)

audits:

* [Neodyme](Docs/audits/2026_10_marinade_rent_reduction_changes.pdf) (rent change)

## 2026-07-16 (v2.1.0): fix delinquent stakes and introduce deposit fees

commit: [`0f031c4`](https://github.com/marinade-finance/liquid-staking-program/pull/84)

tx: [wyCLBNG716ScBE1rAU7FC2EmqHJxcho3LCofb2vLBcCDxVfXn6SF8b3gfjda1cUEhdYeKwbF2j4AmhimxNA9PUh](https://solscan.io/tx/wyCLBNG716ScBE1rAU7FC2EmqHJxcho3LCofb2vLBcCDxVfXn6SF8b3gfjda1cUEhdYeKwbF2j4AmhimxNA9PUh)

audits:

* [Neodyme](https://docs.marinade.finance/marinade-protocol/security/audits#id-2026)

## 2023-11-14 (v2.0): upgrade with Anchor v0.27.0

commit: [`1bd5133`](https://github.com/marinade-finance/liquid-staking-program/pull/8)

audits:

* [Neodyme](https://marinade.finance/docs/Neodyme_2023.pdf)
* [Sec3](https://marinade.finance/docs/Sec3_2023.pdf)

# Older audits & code reviews

## Q4/2021

* [Kudelski Security](https://marinade.finance/docs/KudelskiSecurity.pdf)
* [Ackee Blockchain](https://marinade.finance/docs/AckeeBlockchain.pdf)
* [Neodyme](https://marinade.finance/docs/Neodyme.pdf)

# Documentation

[Marinade Finance Docs](https://docs.marinade.finance)

[Backend Design](Docs/Backend-Design.md)

[Mainnet Deployment](Docs/DEPLOYMENT.md)

# Integration Testing

Note: integration tests are not included in this repo. Tests will be published later.
