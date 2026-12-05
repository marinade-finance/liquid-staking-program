# Multisig tool for program upgrades

The upgrade authority of the liquid staking program is the signer of the multisig
`magrsHFQxkkioAy45VWnZnFBBdKVdy2ZiRoRGYT9Wed` (program `msigmtwzgXJHj2ext4XJjCDmpbcMuufFb5cHuwg6Xdt`).
The shared program-buffer workflow (`marinade-finance/.github`) builds the program, writes the buffer, and hands it to
that signer. It then publishes `multisig.json`, which lists the multisig transactions of the upgrade in execution
order. This tool proposes, checks, approves and executes those transactions, with a Ledger for the owners.

Each multisig transaction holds one instruction. The upgrade carries the executor key E as an extra signer, so only E
can execute it once the owners have approved ([Program Upgrade Ceremony](https://github.com/marinade-finance/internal-docs)).

Every command first checks the multisig and the transaction account against `multisig.json`:
- the signer, the owner set and the threshold;
- the program, every account with its signer and writable flags, and the data;
- for the upgrade, that the buffer belongs to the multisig signer and that E is a required signer.

A transaction that matches no entry is refused. Before a wallet is asked to sign, each transaction is simulated.

## Install

Node.js 20.19 or newer, and pnpm.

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
  written to `multisig-proposed.json`. The proposal counts as the proposer's approval.
- **Check** prints the entry the transaction matches and each account, then the buffer's executable hash and who has
  approved. Compare the hash with your own build of the commit.
- **Execute** needs the threshold. The upgrade needs E's signature: pass E's keypair, or its Ledger, with `--signer`.
  E pays the fees unless `--fee-payer` is set. After the upgrade, the tool checks that the deployed hash equals the
  buffer's. Execute the entries in the order of `multisig.json`.
- **Abort:** if the upgrade is not to happen, `propose --abort` creates the transaction that closes the buffer and
  returns its rent to the run's `refund-to`. That transaction needs no E.

Common options: `-u <rpc>` (default `https://api.mainnet-beta.solana.com`), and `--compute-unit-price <micro-lamports>`
(default 50000). A wallet is a keypair file or a `usb://ledger[/<pubkey>][?key=<account>/<change>]` URL, as in the
Solana CLI.
