// Layout tests of the multisig decoders and instruction builders, against accounts encoded here by hand
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { test } from 'node:test'

import { Keypair, PublicKey } from '@solana/web3.js'

import {
  compareEntry,
  createTransactionIx,
  decodeMultisig,
  decodeTransaction,
  executeTransactionIx,
  transactionAccountSize,
} from './multisig.js'

import type { Artifact, ArtifactEntry } from './multisig.js'

const key = (): PublicKey => Keypair.generate().publicKey

function prefix(kind: 'account' | 'global', name: string): Buffer {
  return createHash('sha256').update(`${kind}:${name}`).digest().subarray(0, 8)
}

function u32(n: number): Buffer {
  const b = Buffer.alloc(4)
  b.writeUInt32LE(n)
  return b
}

const executor = key()
const signer = key()
const multisig = key()
const entry: ArtifactEntry = {
  name: 'upgrade',
  label: 'BPF loader Upgrade',
  program_id: 'BPFLoaderUpgradeab1e11111111111111111111111',
  accounts: [
    { pubkey: key().toBase58(), is_signer: false, is_writable: true },
    { pubkey: key().toBase58(), is_signer: false, is_writable: true },
    { pubkey: signer.toBase58(), is_signer: true, is_writable: false },
    { pubkey: executor.toBase58(), is_signer: true, is_writable: false },
  ],
  data: Buffer.from([3, 0, 0, 0]).toString('base64'),
}
const artifact: Artifact = {
  multisig: multisig.toBase58(),
  multisig_program: 'msigmtwzgXJHj2ext4XJjCDmpbcMuufFb5cHuwg6Xdt',
  signer: signer.toBase58(),
  threshold: 2,
  owner_set_seqno: 1,
  executor: executor.toBase58(),
  transactions: [entry],
  abort: [],
}

/** A Transaction account as the multisig program stores it */
function encodeTransaction(signers: boolean[], didExecute: boolean, ownerSetSeqno: number): Buffer {
  const data = Buffer.from(entry.data, 'base64')
  return Buffer.concat([
    prefix('account', 'Transaction'),
    multisig.toBuffer(),
    new PublicKey(entry.program_id).toBuffer(),
    u32(entry.accounts.length),
    ...entry.accounts.map(a =>
      Buffer.concat([new PublicKey(a.pubkey).toBuffer(), Buffer.from([a.is_signer ? 1 : 0, a.is_writable ? 1 : 0])]),
    ),
    u32(data.length),
    data,
    u32(signers.length),
    Buffer.from(signers.map(s => (s ? 1 : 0))),
    Buffer.from([didExecute ? 1 : 0]),
    u32(ownerSetSeqno),
  ])
}

test('a Transaction account decodes to the entry, and its size formula is its encoded length', () => {
  const encoded = encodeTransaction([true, false, true], false, 1)
  assert.equal(transactionAccountSize(entry, 3), encoded.length)
  const stored = decodeTransaction(encoded)
  assert.equal(stored.multisig.toBase58(), artifact.multisig)
  assert.deepEqual(stored.signers, [true, false, true])
  assert.equal(stored.didExecute, false)
  assert.equal(stored.ownerSetSeqno, 1)
  assert.deepEqual(compareEntry(stored, entry, artifact), [])
})

test('compareEntry reports a stored flag that differs from the entry', () => {
  const stored = decodeTransaction(encodeTransaction([false, false], false, 1))
  stored.accounts[3].isSigner = false
  const issues = compareEntry(stored, entry, artifact)
  assert.equal(issues.length, 1)
  assert.match(issues[0], /^account 4 /)
})

test('a Multisig account decodes its owners, threshold, nonce and owner set', () => {
  const owners = [key(), key(), key()]
  const threshold = Buffer.alloc(8)
  threshold.writeBigUInt64LE(2n)
  const encoded = Buffer.concat([
    prefix('account', 'Multisig'),
    u32(owners.length),
    ...owners.map(o => o.toBuffer()),
    threshold,
    Buffer.from([254]),
    u32(7),
  ])
  const decoded = decodeMultisig(encoded)
  assert.deepEqual(
    decoded.owners.map(o => o.toBase58()),
    owners.map(o => o.toBase58()),
  )
  assert.equal(decoded.threshold, 2n)
  assert.equal(decoded.nonce, 254)
  assert.equal(decoded.ownerSetSeqno, 7)
})

test('create_transaction carries the entry as the account stores it', () => {
  const ix = createTransactionIx(new PublicKey(artifact.multisig_program), multisig, key(), key(), entry)
  const stored = encodeTransaction([], false, 0)
  // after the sighash: program id, accounts and data, as the account holds them after its multisig key
  assert.deepEqual(ix.data.subarray(0, 8), prefix('global', 'create_transaction'))
  assert.deepEqual(ix.data.subarray(8), stored.subarray(8 + 32, stored.length - 4 - 1 - 4))
})

test('execute_transaction keeps the executor a signer and signs for the multisig signer inside', () => {
  const stored = decodeTransaction(encodeTransaction([true, true], false, 1))
  const ix = executeTransactionIx(new PublicKey(artifact.multisig_program), multisig, signer, key(), stored)
  const inner = ix.keys.slice(3, -1)
  assert.equal(inner.find(k => k.pubkey.equals(signer))?.isSigner, false)
  assert.equal(inner.find(k => k.pubkey.equals(executor))?.isSigner, true)
  assert.ok(ix.keys[ix.keys.length - 1].pubkey.equals(stored.programId))
})
