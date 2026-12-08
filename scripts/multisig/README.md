# Multisig tool for program upgrades

The upgrade authority of the liquid staking program is the signer of the multisig
`magrsHFQxkkioAy45VWnZnFBBdKVdy2ZiRoRGYT9Wed` (program `msigmtwzgXJHj2ext4XJjCDmpbcMuufFb5cHuwg6Xdt`).
The shared program-buffer workflow (`marinade-finance/.github`) builds the program, writes the buffer, and hands it to
that signer. It then publishes `multisig.json`, which lists the multisig transactions of the upgrade in execution
order. This tool proposes, checks, approves and executes those transactions, with a Ledger for the owners.

Each multisig transaction holds one instruction, and every one carries the executor key E as an extra signer, so once
the owners have approved, only E can execute any of them
([Program Upgrade Ceremony](https://github.com/marinade-finance/internal-docs)).

Every command first checks the multisig and the transaction account against `multisig.json`:
- the signer, the owner set and the threshold;
- the program, every account with its signer and writable flags, and the data;
- that E is a required signer; for the upgrade, also that the buffer belongs to the multisig signer.

A transaction that matches no entry is refused. Before a wallet is asked to sign, each transaction is simulated.

## Install

Node.js 20.19 or newer, and pnpm 10 or 11. `pnpm-workspace.yaml` lists the dependencies whose install scripts are
skipped (`allowBuilds`), which pnpm 11 otherwise refuses to install or run; `node-hid` loads its prebuilt binary.

```bash
pnpm install
```

## Use

Propose only after the run's handoff, with `multisig.json` from its `program-buffer-proposal` artifact: before the
handoff the proposer still holds the buffer, and `propose` would fund a transaction account the check then refuses.
The `program-buffer-review` artifact (published before the handoff) carries the same `multisig.json`, to check it
early.

| Step | Who | Command |
|---|---|---|
| Propose | one owner | `pnpm multisig propose --artifact multisig.json --keypair usb://ledger` |
| Check | every approver | `pnpm multisig check --artifact multisig.json --transaction <TX>` |
| Approve | owners, up to the threshold | `pnpm multisig approve --artifact multisig.json --transaction <TX> --keypair usb://ledger` |
| Execute | the executor | `pnpm multisig execute --artifact multisig.json --transaction <TX> --signer <E keypair>` |

- **Propose** creates one transaction account per entry, in order, and prints their addresses. They are also
  written to `multisig-proposed.json`. The proposal counts as the proposer's approval. A rerun (after a Ledger
  rejection, say) keeps the entries that file lists, each checked against the artifact, and proposes only the rest;
  move the file away to propose anew.
- **Check** prints the entry the transaction matches and each account, then the buffer's executable hash and who has
  approved. Compare the hash with your own build of the commit. For an executed upgrade, whose buffer is gone, it
  prints the deployed program's executable hash instead.
- **Execute** needs the threshold and E's signature: pass E's keypair, or its Ledger, with `--signer`.
  E pays the fees unless `--fee-payer` is set. After the upgrade, the tool checks that the deployed hash equals the
  buffer's. Execute the entries in the order of `multisig.json`: `execute` refuses an entry while an earlier one
  listed in `multisig-proposed.json` has not executed.
- **Abort:** if the upgrade is not to happen, `propose --abort` creates the transaction that closes the buffer and
  returns its rent to the run's `refund-to`. E executes it too.

Common options: `-u <rpc>` (default `https://api.mainnet-beta.solana.com`), and `--compute-unit-price <micro-lamports>`
(a non-negative integer, default 50000). A wallet is a keypair file or a
`usb://ledger[/<pubkey>][?key=<account>/<change>]` URL, as in the Solana CLI.

## Tests

`pnpm typecheck` and `pnpm test` (the account layouts and instruction builders, without a validator) run in CI on
changes to this directory.
