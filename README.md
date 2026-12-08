# marinade-anchor
Marinade-finance liquid staking program for the Solana blockchain

# Deployments
Branch `mainnet` contains the version deployed on mainnet, keep it up to date with every deployment.

Even though the audited and deployed commit hashes might differ, it is critical that the program source is identical.

## 2026-10-TODO (v2.1.0): derive stake rent from the Rent sysvar (SIMD-0437 rent reduction)

commit: [`d4e2023`](https://github.com/marinade-finance/liquid-staking-program/pull/98)

tx: [TODO](https://solscan.io/tx/TODO)

audits:

* [Neodyme](Docs/audits/2026_10_marinade_rent_reduction_changes.pdf)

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

# Program buffer workflow

`.github/workflows/program-buffer.yml` prepares an upgrade from GitHub Actions with the shared workflow of
[marinade-finance/.github](https://github.com/marinade-finance/.github): it builds `ref` verifiably, writes the program
buffer and the Anchor IDL buffers, hands the program buffer to the signer of the multisig
`magrsHFQxkkioAy45VWnZnFBBdKVdy2ZiRoRGYT9Wed` and the IDL buffers to the IDL governance
`M5Fg6GipNvPzWgXNr5wj1EDcp8GB9J53cgyE7YGYLbL`, and renders `multisig.json` (one entry per multisig transaction) and the
IDL proposal, with the steps owners and voters use to check them. The owners propose, approve and execute the entries
with [`scripts/multisig`](scripts/multisig/README.md). `.github/program-buffer.toml` holds the build settings, read at
the built ref. The caller passes the same values as inputs, except `multisig-tool`, which needs the tool at the built
ref: a key the file sets wins, and a key it omits falls back to the input (every key, at the release tags so far,
which have no file), so change both together.

Before the first run that is not a dry run, the repository needs (the setup script of the Program Upgrade Ceremony in
internal-docs creates them):

- the environments `program-buffer-write`, `program-buffer-handoff` and `program-buffer-refund`, each with the
  deployment approvers as required reviewers and deployments from `main` only;
- in each of them, the secrets `PROGRAM_BUFFER_KEYPAIR` (the proposer key, whose address both callers name as
  `proposer:`) and `PROGRAM_BUFFER_RPC_URL`.

```sh
gh workflow run program-buffer.yml -f ref=<TAG> -f dry-run=true
gh workflow run program-buffer.yml -f ref=<TAG> -f dry-run=false -f refund-to=<WALLET> -f executor=<EXECUTOR>
gh workflow run program-buffer-close.yml -f refund-to=<WALLET>
```

`<EXECUTOR>` is the public key of this release's executor key. Every entry of `multisig.json`, the abort's too, carries
it as a signer, so once the owners approve, nothing executes without its signature. Keep the key until every
transaction has executed, or the abort has.

A dry run builds and compares with mainnet only. A full run then waits for two approvals: `write`, once the proposer
holds what the plan job prints, and `handoff`, which gives the program buffer to the multisig signer and the IDL
buffers to the IDL governance (the run's summary then lists the multisig transactions and the IDL proposal). To stop
instead, reject `handoff`; the `refund` approval then follows and closes the buffers. *Program buffer close* closes the
proposer's buffers, the Anchor IDL ones included, and returns its balance when a run is gone.
If `write` is rejected, or its approval expires, after the proposer was funded, nothing cleans up: run
*Program buffer close* to return the proposer's balance.

Both callers share the `program-buffer` concurrency group, and GitHub keeps one pending run per group: a newly queued
run cancels the one already pending. Dispatch nothing while a close waits behind a run, or the close is cancelled and
the buffers' rent stays with the proposer until the next close.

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
