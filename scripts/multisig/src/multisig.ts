// Multisig transactions of a program upgrade, checked against the program-buffer multisig.json
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { parseArgs } from 'node:util'

import { parseHardwareWallet } from '@marinade.finance/solana-hw-wallet'
import {
  ComputeBudgetProgram,
  Connection,
  Keypair,
  PublicKey,
  SystemProgram,
  SYSVAR_RENT_PUBKEY,
  Transaction,
  TransactionInstruction,
  VersionedTransaction,
} from '@solana/web3.js'

import type { Web3HardwareWallet } from '@marinade.finance/solana-hw-wallet'

const BPF_LOADER_UPGRADEABLE = new PublicKey('BPFLoaderUpgradeab1e11111111111111111111111')
const BPF_BUFFER_HEADER = 37 // u32 tag, Option<Pubkey> authority
const BPF_PROGRAMDATA_HEADER = 45 // u32 tag, u64 slot, Option<Pubkey> authority

export interface ArtifactAccount {
  pubkey: string
  is_signer: boolean
  is_writable: boolean
}

export interface ArtifactEntry {
  name: string
  label: string
  program_id: string
  accounts: ArtifactAccount[]
  data: string
}

export interface Artifact {
  multisig: string
  multisig_program: string
  signer: string
  threshold: number
  owner_set_seqno: number
  executor: string | null
  transactions: ArtifactEntry[]
  abort: ArtifactEntry[]
}

export interface MultisigAccount {
  owners: PublicKey[]
  threshold: bigint
  nonce: number
  ownerSetSeqno: number
}

export interface MultisigTransaction {
  multisig: PublicKey
  programId: PublicKey
  accounts: { pubkey: PublicKey; isSigner: boolean; isWritable: boolean }[]
  data: Buffer
  signers: boolean[]
  didExecute: boolean
  ownerSetSeqno: number
}

function sighash(name: string): Buffer {
  return createHash('sha256').update(`global:${name}`).digest().subarray(0, 8)
}

function discriminator(account: string): Buffer {
  return createHash('sha256').update(`account:${account}`).digest().subarray(0, 8)
}

class Reader {
  offset = 0
  constructor(private readonly data: Buffer) {}
  take(n: number): Buffer {
    if (this.offset + n > this.data.length) throw new Error('account data ends early')
    const out = this.data.subarray(this.offset, this.offset + n)
    this.offset += n
    return out
  }
  u8(): number {
    return this.take(1)[0]
  }
  u32(): number {
    return this.take(4).readUInt32LE(0)
  }
  u64(): bigint {
    return this.take(8).readBigUInt64LE(0)
  }
  bool(): boolean {
    return this.u8() !== 0
  }
  pubkey(): PublicKey {
    return new PublicKey(this.take(32))
  }
}

export function decodeMultisig(data: Buffer): MultisigAccount {
  if (!data.subarray(0, 8).equals(discriminator('Multisig'))) throw new Error('not a multisig account')
  const r = new Reader(data)
  r.take(8)
  const owners = Array.from({ length: r.u32() }, () => r.pubkey())
  return { owners, threshold: r.u64(), nonce: r.u8(), ownerSetSeqno: r.u32() }
}

export function decodeTransaction(data: Buffer): MultisigTransaction {
  if (!data.subarray(0, 8).equals(discriminator('Transaction'))) {
    throw new Error('not a multisig transaction account')
  }
  const r = new Reader(data)
  r.take(8)
  const multisig = r.pubkey()
  const programId = r.pubkey()
  const accounts = Array.from({ length: r.u32() }, () => ({
    pubkey: r.pubkey(),
    isSigner: r.bool(),
    isWritable: r.bool(),
  }))
  const ixData = Buffer.from(r.take(r.u32()))
  const signers = Array.from({ length: r.u32() }, () => r.bool())
  return { multisig, programId, accounts, data: ixData, signers, didExecute: r.bool(), ownerSetSeqno: r.u32() }
}

function u32(n: number): Buffer {
  const b = Buffer.alloc(4)
  b.writeUInt32LE(n)
  return b
}

export function createTransactionIx(
  multisigProgram: PublicKey,
  multisig: PublicKey,
  transaction: PublicKey,
  proposer: PublicKey,
  entry: ArtifactEntry,
): TransactionInstruction {
  const data = Buffer.concat([
    sighash('create_transaction'),
    new PublicKey(entry.program_id).toBuffer(),
    u32(entry.accounts.length),
    ...entry.accounts.map(a =>
      Buffer.concat([new PublicKey(a.pubkey).toBuffer(), Buffer.from([a.is_signer ? 1 : 0, a.is_writable ? 1 : 0])]),
    ),
    u32(Buffer.from(entry.data, 'base64').length),
    Buffer.from(entry.data, 'base64'),
  ])
  return new TransactionInstruction({
    programId: multisigProgram,
    keys: [
      { pubkey: multisig, isSigner: false, isWritable: false },
      { pubkey: transaction, isSigner: false, isWritable: true },
      { pubkey: proposer, isSigner: true, isWritable: false },
      { pubkey: SYSVAR_RENT_PUBKEY, isSigner: false, isWritable: false },
    ],
    data,
  })
}

export function transactionAccountSize(entry: ArtifactEntry, owners: number): number {
  const dataLen = Buffer.from(entry.data, 'base64').length
  return 8 + 32 + 32 + 4 + 34 * entry.accounts.length + 4 + dataLen + 4 + owners + 1 + 4
}

export function approveIx(
  multisigProgram: PublicKey,
  multisig: PublicKey,
  transaction: PublicKey,
  owner: PublicKey,
): TransactionInstruction {
  return new TransactionInstruction({
    programId: multisigProgram,
    keys: [
      { pubkey: multisig, isSigner: false, isWritable: false },
      { pubkey: transaction, isSigner: false, isWritable: true },
      { pubkey: owner, isSigner: true, isWritable: false },
    ],
    data: sighash('approve'),
  })
}

/** The stored accounts, the multisig signer signing inside the program; any other stored signer (E) signs outside */
export function executeTransactionIx(
  multisigProgram: PublicKey,
  multisig: PublicKey,
  multisigSigner: PublicKey,
  transaction: PublicKey,
  stored: MultisigTransaction,
): TransactionInstruction {
  return new TransactionInstruction({
    programId: multisigProgram,
    keys: [
      { pubkey: multisig, isSigner: false, isWritable: false },
      { pubkey: multisigSigner, isSigner: false, isWritable: false },
      { pubkey: transaction, isSigner: false, isWritable: true },
      ...stored.accounts.map(a => ({
        pubkey: a.pubkey,
        isSigner: a.isSigner && !a.pubkey.equals(multisigSigner),
        isWritable: a.isWritable,
      })),
      { pubkey: stored.programId, isSigner: false, isWritable: false },
    ],
    data: sighash('execute_transaction'),
  })
}

/** Differences between the stored transaction and an artifact entry; empty when they match. */
export function compareEntry(stored: MultisigTransaction, entry: ArtifactEntry, artifact: Artifact): string[] {
  const issues: string[] = []
  if (!stored.multisig.equals(new PublicKey(artifact.multisig))) {
    issues.push(`multisig is ${stored.multisig.toBase58()}, expected ${artifact.multisig}`)
  }
  if (!stored.programId.equals(new PublicKey(entry.program_id))) {
    issues.push(`program is ${stored.programId.toBase58()}, expected ${entry.program_id}`)
  }
  if (!stored.data.equals(Buffer.from(entry.data, 'base64'))) {
    issues.push(`instruction data is ${stored.data.toString('base64')}, expected ${entry.data}`)
  }
  if (stored.accounts.length !== entry.accounts.length) {
    issues.push(`${stored.accounts.length} accounts, expected ${entry.accounts.length}`)
  }
  stored.accounts.forEach((a, i) => {
    const e = entry.accounts[i]
    if (e === undefined) return
    if (a.pubkey.toBase58() !== e.pubkey || a.isSigner !== e.is_signer || a.isWritable !== e.is_writable) {
      issues.push(
        `account ${i + 1} is ${a.pubkey.toBase58()} signer=${a.isSigner} writable=${a.isWritable}, ` +
          `expected ${e.pubkey} signer=${e.is_signer} writable=${e.is_writable}`,
      )
    }
  })
  return issues
}

export function executableHash(code: Buffer): string {
  let end = code.length
  while (end > 0 && code[end - 1] === 0) end--
  return createHash('sha256').update(code.subarray(0, end)).digest('hex')
}

type Signer =
  | { publicKey: PublicKey; source: string; keypair: Keypair }
  | { publicKey: PublicKey; source: string; wallet: Web3HardwareWallet }

async function loadSigner(pathOrUrl: string): Promise<Signer> {
  const wallet = await parseHardwareWallet(pathOrUrl)
  if (wallet !== null) return { publicKey: wallet.publicKey, source: pathOrUrl, wallet }
  const path = pathOrUrl.startsWith('~/') ? homedir() + pathOrUrl.slice(1) : pathOrUrl
  const keypair = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(path, 'utf8')) as number[]))
  return { publicKey: keypair.publicKey, source: pathOrUrl, keypair }
}

class Chain {
  /** Reads at least at the last confirmed slot, so a lagging RPC node cannot hide what this tool landed */
  private minContextSlot = 0

  constructor(
    readonly connection: Connection,
    readonly computeUnitPrice: number,
  ) {}

  async data(address: PublicKey, what: string): Promise<{ data: Buffer; owner: PublicKey; lamports: number }> {
    for (let attempt = 1; ; attempt++) {
      try {
        const info = await this.connection.getAccountInfo(address, {
          commitment: 'confirmed',
          minContextSlot: this.minContextSlot,
        })
        if (info === null) throw new Error(`${what} ${address.toBase58()} does not exist`)
        return { data: info.data, owner: info.owner, lamports: info.lamports }
      } catch (e) {
        // JSON-RPC -32016: the node serving the read has not reached minContextSlot yet
        const behind = (e as { code?: number }).code === -32016 || String(e).includes('Minimum context slot')
        if (!behind || attempt >= 10) throw e
        await new Promise(resolve => setTimeout(resolve, 1000))
      }
    }
  }

  /** Simulates before any signature, so a Ledger is asked only for a transaction that would land. */
  async send(
    label: string,
    instructions: TransactionInstruction[],
    feePayer: Signer,
    signers: Signer[],
    extra: Keypair[] = [],
    computeUnits = 200_000,
  ): Promise<string> {
    const tx = new Transaction()
    tx.add(ComputeBudgetProgram.setComputeUnitLimit({ units: computeUnits }))
    if (this.computeUnitPrice > 0) {
      tx.add(ComputeBudgetProgram.setComputeUnitPrice({ microLamports: this.computeUnitPrice }))
    }
    tx.add(...instructions)
    tx.feePayer = feePayer.publicKey
    const { blockhash, lastValidBlockHeight } = await this.connection.getLatestBlockhash('confirmed')
    tx.recentBlockhash = blockhash
    const simulation = await this.connection.simulateTransaction(new VersionedTransaction(tx.compileMessage()), {
      sigVerify: false,
      commitment: 'confirmed',
    })
    if (simulation.value.err !== null) {
      throw new Error(
        `${label}: simulation failed: ${JSON.stringify(simulation.value.err)}\n` +
          (simulation.value.logs ?? []).join('\n'),
      )
    }
    for (const kp of extra) tx.partialSign(kp)
    const seen = new Set<string>()
    for (const s of [feePayer, ...signers]) {
      const key = s.publicKey.toBase58()
      if (seen.has(key)) continue
      seen.add(key)
      if ('keypair' in s) {
        tx.partialSign(s.keypair)
      } else {
        console.error(`${label}: confirm on the device of ${key} (${s.source})`)
        await s.wallet.signTransaction(tx)
      }
    }
    const signature = await this.connection.sendRawTransaction(tx.serialize(), { preflightCommitment: 'confirmed' })
    const result = await this.connection.confirmTransaction(
      { signature, blockhash, lastValidBlockHeight },
      'confirmed',
    )
    if (result.value.err !== null) throw new Error(`${label}: ${signature} failed: ${JSON.stringify(result.value.err)}`)
    this.minContextSlot = Math.max(this.minContextSlot, result.context.slot)
    console.error(`${label}: ${signature}`)
    return signature
  }
}

function readArtifact(path: string): Artifact {
  const artifact = JSON.parse(readFileSync(path, 'utf8')) as Artifact
  for (const key of ['multisig', 'multisig_program', 'signer'] as const) new PublicKey(artifact[key])
  if (!Array.isArray(artifact.transactions) || !Array.isArray(artifact.abort)) {
    throw new Error(`${path} is not a multisig.json artifact`)
  }
  return artifact
}

function entries(artifact: Artifact): { entry: ArtifactEntry; group: 'transactions' | 'abort'; index: number }[] {
  return [
    ...artifact.transactions.map((entry, index) => ({ entry, group: 'transactions' as const, index })),
    ...artifact.abort.map((entry, index) => ({ entry, group: 'abort' as const, index })),
  ]
}

/** The multisig as the artifact describes it: same signer, owner set and threshold. */
async function checkMultisig(chain: Chain, artifact: Artifact): Promise<MultisigAccount> {
  const account = await chain.data(new PublicKey(artifact.multisig), 'multisig')
  if (!account.owner.equals(new PublicKey(artifact.multisig_program))) {
    throw new Error(`multisig ${artifact.multisig} is owned by ${account.owner.toBase58()}`)
  }
  const multisig = decodeMultisig(account.data)
  const signer = PublicKey.createProgramAddressSync(
    [new PublicKey(artifact.multisig).toBuffer(), Buffer.from([multisig.nonce])],
    new PublicKey(artifact.multisig_program),
  )
  if (signer.toBase58() !== artifact.signer) {
    throw new Error(`the multisig's signer is ${signer.toBase58()}, the artifact names ${artifact.signer}`)
  }
  if (multisig.ownerSetSeqno !== artifact.owner_set_seqno || Number(multisig.threshold) !== artifact.threshold) {
    throw new Error(
      `the multisig changed since the run: owner set ${multisig.ownerSetSeqno}, threshold ${multisig.threshold}; ` +
        `the artifact has ${artifact.owner_set_seqno} and ${artifact.threshold}`,
    )
  }
  return multisig
}

interface Checked {
  stored: MultisigTransaction
  entry: ArtifactEntry
  group: 'transactions' | 'abort'
  index: number
  multisig: MultisigAccount
  approvals: number
}

/** Fails unless the transaction account holds exactly one of the artifact's entries */
async function checkTransaction(chain: Chain, artifact: Artifact, address: PublicKey, name?: string): Promise<Checked> {
  const multisig = await checkMultisig(chain, artifact)
  const account = await chain.data(address, 'multisig transaction')
  if (!account.owner.equals(new PublicKey(artifact.multisig_program))) {
    throw new Error(`${address.toBase58()} is owned by ${account.owner.toBase58()}, not the multisig program`)
  }
  const stored = decodeTransaction(account.data)
  const candidates = entries(artifact).filter(c => name === undefined || c.entry.name === name)
  if (candidates.length === 0) throw new Error(`the artifact has no entry named ${name}`)
  const results = candidates.map(c => ({ ...c, issues: compareEntry(stored, c.entry, artifact) }))
  const match = results.find(r => r.issues.length === 0)
  if (match === undefined) {
    const report = results.map(r => `  ${r.entry.name}:\n    ${r.issues.join('\n    ')}`).join('\n')
    throw new Error(`${address.toBase58()} matches no entry of the artifact:\n${report}`)
  }
  if (stored.ownerSetSeqno !== multisig.ownerSetSeqno) {
    throw new Error(`${address.toBase58()} was created for owner set ${stored.ownerSetSeqno}, now ${multisig.ownerSetSeqno}`)
  }
  const entry = match.entry
  // every entry carries the executor E as a signer: once approved, only E can execute any of them
  if (artifact.executor === null) throw new Error('the artifact names no executor')
  const bound = entry.accounts.filter(a => a.pubkey === artifact.executor && a.is_signer && !a.is_writable)
  if (bound.length !== 1) throw new Error(`${entry.name} does not carry the executor ${artifact.executor} as a signer`)
  const approvals = stored.signers.filter(Boolean).length
  console.log(`${address.toBase58()}: ${match.group} entry ${match.index + 1} "${entry.name}" (${entry.label})`)
  console.log(`  program ${stored.programId.toBase58()}, executed: ${stored.didExecute}`)
  stored.accounts.forEach((a, i) =>
    console.log(`  ${i + 1}. ${a.pubkey.toBase58()}${a.isSigner ? ' signer' : ''}${a.isWritable ? ' writable' : ''}`),
  )
  console.log(`  approvals ${approvals} of ${multisig.threshold} needed:`)
  multisig.owners.forEach((o, i) => console.log(`    ${stored.signers[i] ? 'x' : ' '} ${o.toBase58()}`))
  if (entry.name === 'upgrade' && stored.didExecute) {
    // the buffer is gone: what the program runs now is the check left
    const info = await chain.data(stored.accounts[0].pubkey, 'program data')
    const deployed = executableHash(info.data.subarray(BPF_PROGRAMDATA_HEADER))
    console.log(`  program data ${stored.accounts[0].pubkey.toBase58()}: deployed executable hash ${deployed}`)
  }
  if (entry.name === 'upgrade' && !stored.didExecute) {
    const buffer = stored.accounts[2].pubkey
    const info = await chain.data(buffer, 'program buffer')
    if (!info.owner.equals(BPF_LOADER_UPGRADEABLE) || info.data.readUInt32LE(0) !== 1) {
      throw new Error(`${buffer.toBase58()} is not a program buffer`)
    }
    const authority = info.data[4] === 1 ? new PublicKey(info.data.subarray(5, BPF_BUFFER_HEADER)).toBase58() : null
    if (authority !== artifact.signer) {
      throw new Error(`buffer ${buffer.toBase58()} authority is ${authority}, not the multisig signer ${artifact.signer}`)
    }
    const hash = executableHash(info.data.subarray(BPF_BUFFER_HEADER))
    console.log(`  buffer ${buffer.toBase58()}: authority ${authority}, executable hash ${hash}`)
  }
  console.log(`  executor ${artifact.executor}: required signer`)
  return { stored, entry, group: match.group, index: match.index, multisig, approvals }
}

interface Proposed {
  name: string
  transaction: string
}

function readProposed(path: string): Proposed[] {
  if (!existsSync(path)) return []
  const list = JSON.parse(readFileSync(path, 'utf8')) as Proposed[]
  if (!Array.isArray(list) || list.some(p => typeof p.name !== 'string' || typeof p.transaction !== 'string')) {
    throw new Error(`${path} is not a list of proposed transactions`)
  }
  return list
}

async function cmdPropose(chain: Chain, artifact: Artifact, opts: Options): Promise<void> {
  const multisig = await checkMultisig(chain, artifact)
  const proposer = await loadSigner(required(opts.keypair, '--keypair'))
  const feePayer = opts['fee-payer'] ? await loadSigner(opts['fee-payer']) : proposer
  if (!multisig.owners.some(o => o.equals(proposer.publicKey))) {
    throw new Error(`${proposer.publicKey.toBase58()} is not an owner of ${artifact.multisig}`)
  }
  const group = opts.abort ? artifact.abort : artifact.transactions
  const selected = group.filter(e => opts.name === undefined || e.name === opts.name)
  if (selected.length === 0) throw new Error(`nothing to propose${opts.name ? ` named ${opts.name}` : ''}`)
  const program = new PublicKey(artifact.multisig_program)
  const out = opts.out ?? 'multisig-proposed.json'
  const proposed = readProposed(out)
  for (const entry of selected) {
    const earlier = proposed.find(p => p.name === entry.name)
    if (earlier !== undefined) {
      // a rerun after a partial failure keeps the account the owners may already approve
      try {
        await checkTransaction(chain, artifact, new PublicKey(earlier.transaction), entry.name)
      } catch (e) {
        throw new Error(
          `${out} lists ${earlier.transaction} for ${entry.name}, which does not hold this artifact's entry ` +
            `(${e instanceof Error ? e.message : String(e)}); move ${out} away to propose anew`,
        )
      }
      console.log(`${entry.name}: already proposed as ${earlier.transaction}, kept`)
      continue
    }
    const transaction = Keypair.generate()
    const space = transactionAccountSize(entry, multisig.owners.length)
    const rent = await chain.connection.getMinimumBalanceForRentExemption(space)
    await chain.send(
      `propose ${entry.name} as ${transaction.publicKey.toBase58()}`,
      [
        SystemProgram.createAccount({
          fromPubkey: feePayer.publicKey,
          newAccountPubkey: transaction.publicKey,
          lamports: rent,
          space,
          programId: program,
        }),
        createTransactionIx(program, new PublicKey(artifact.multisig), transaction.publicKey, proposer.publicKey, entry),
      ],
      feePayer,
      [proposer],
      [transaction],
    )
    // written after each confirmed proposal, so a rerun after a later failure keeps it
    proposed.push({ name: entry.name, transaction: transaction.publicKey.toBase58() })
    writeFileSync(out, JSON.stringify(proposed, null, 2) + '\n')
    await checkTransaction(chain, artifact, transaction.publicKey, entry.name)
  }
  const listed = proposed.filter(p => selected.some(e => e.name === p.name))
  console.log(`proposed ${listed.map(p => `${p.name} ${p.transaction}`).join(', ')}; listed in ${out}`)
}

async function cmdCheck(chain: Chain, artifact: Artifact, opts: Options): Promise<void> {
  await checkTransaction(chain, artifact, new PublicKey(required(opts.transaction, '--transaction')), opts.name)
  console.log('OK: matches the artifact')
}

async function cmdApprove(chain: Chain, artifact: Artifact, opts: Options): Promise<void> {
  const address = new PublicKey(required(opts.transaction, '--transaction'))
  const { stored, multisig } = await checkTransaction(chain, artifact, address, opts.name)
  if (stored.didExecute) throw new Error(`${address.toBase58()} is already executed`)
  const owner = await loadSigner(required(opts.keypair, '--keypair'))
  const index = multisig.owners.findIndex(o => o.equals(owner.publicKey))
  if (index < 0) throw new Error(`${owner.publicKey.toBase58()} is not an owner of ${artifact.multisig}`)
  if (stored.signers[index]) {
    console.log(`${owner.publicKey.toBase58()} already approved ${address.toBase58()}`)
    return
  }
  const feePayer = opts['fee-payer'] ? await loadSigner(opts['fee-payer']) : owner
  await chain.send(
    `approve ${address.toBase58()}`,
    [approveIx(new PublicKey(artifact.multisig_program), new PublicKey(artifact.multisig), address, owner.publicKey)],
    feePayer,
    [owner],
  )
}

/** The entries before `index` in multisig.json must have executed: they are its execution order */
async function checkEarlierExecuted(chain: Chain, artifact: Artifact, index: number, out: string): Promise<void> {
  const proposed = readProposed(out)
  for (const earlier of artifact.transactions.slice(0, index)) {
    const listed = proposed.find(p => p.name === earlier.name)
    if (listed === undefined) {
      console.error(`WARNING: ${out} lists no ${earlier.name}; cannot check that it executed before this one`)
      continue
    }
    const account = await chain.data(new PublicKey(listed.transaction), `multisig transaction ${earlier.name}`)
    if (!decodeTransaction(account.data).didExecute) {
      throw new Error(`execute ${earlier.name} (${listed.transaction}) first: multisig.json lists it earlier`)
    }
  }
}

async function cmdExecute(chain: Chain, artifact: Artifact, opts: Options): Promise<void> {
  const address = new PublicKey(required(opts.transaction, '--transaction'))
  const { stored, entry, group, index, multisig, approvals } = await checkTransaction(chain, artifact, address, opts.name)
  if (stored.didExecute) throw new Error(`${address.toBase58()} is already executed`)
  if (BigInt(approvals) < multisig.threshold) {
    throw new Error(`${address.toBase58()} has ${approvals} approvals, ${multisig.threshold} are needed`)
  }
  if (group === 'transactions') await checkEarlierExecuted(chain, artifact, index, opts.out ?? 'multisig-proposed.json')
  const signerKey = new PublicKey(artifact.signer)
  const needed = stored.accounts.filter(a => a.isSigner && !a.pubkey.equals(signerKey)).map(a => a.pubkey.toBase58())
  const signers: Signer[] = []
  for (const source of opts.signer ?? []) signers.push(await loadSigner(source))
  for (const key of needed) {
    if (!signers.some(s => s.publicKey.toBase58() === key)) {
      throw new Error(`${entry.name} needs the signature of ${key}: pass its keypair with --signer`)
    }
  }
  const feePayer = opts['fee-payer'] ? await loadSigner(opts['fee-payer']) : signers[0]
  if (feePayer === undefined) throw new Error('pass --fee-payer, or the executor with --signer')
  let before: string | undefined
  if (entry.name === 'upgrade') {
    const buffer = await chain.data(stored.accounts[2].pubkey, 'program buffer')
    before = executableHash(buffer.data.subarray(BPF_BUFFER_HEADER))
  }
  await chain.send(
    `execute ${entry.name} ${address.toBase58()}`,
    [executeTransactionIx(new PublicKey(artifact.multisig_program), new PublicKey(artifact.multisig), signerKey, address, stored)],
    feePayer,
    signers,
    [],
    400_000,
  )
  if (entry.name === 'upgrade' && before !== undefined) {
    const programData = stored.accounts[0].pubkey
    const info = await chain.data(programData, 'program data')
    const deployed = executableHash(info.data.subarray(BPF_PROGRAMDATA_HEADER))
    if (deployed !== before) throw new Error(`deployed hash ${deployed} differs from the buffer's ${before}`)
    console.log(`deployed hash ${deployed} equals the approved buffer's`)
  }
}

interface Options {
  url: string
  artifact?: string
  transaction?: string
  name?: string
  keypair?: string
  'fee-payer'?: string
  signer?: string[]
  abort?: boolean
  out?: string
  'compute-unit-price': string
  help?: boolean
}

function required(value: string | undefined, flag: string): string {
  if (value === undefined || value === '') throw new Error(`${flag} is required`)
  return value
}

const USAGE = `Usage: pnpm multisig <command> --artifact multisig.json [options]

Commands (each checks the multisig and the transaction against the artifact first):
  propose   create one multisig transaction per artifact entry, in order (--keypair: an owner)
  check     show and verify a multisig transaction (--transaction)
  approve   approve it (--transaction, --keypair: an owner)
  execute   execute it (--transaction, --signer: the executor E and any other stored signer)

Options:
  -u, --url <rpc>                  RPC URL (default https://api.mainnet-beta.solana.com)
  --artifact <file>                multisig.json of the program-buffer run
  --transaction <address>          a multisig transaction account
  --name <entry>                   only this artifact entry (upgrade, verified-build, close-buffer, ...)
  --keypair <usb://ledger|file>    owner wallet (propose, approve)
  --signer <usb://ledger|file>     signer the stored instruction requires (execute; repeatable)
  --fee-payer <usb://ledger|file>  pays the fees and rent (default: --keypair, or the first --signer)
  --abort                          propose the artifact's abort entries instead
  --out <file>                     created addresses: propose resumes from it, execute checks the order with it
                                   (default multisig-proposed.json)
  --compute-unit-price <micro>     priority fee (default 50000)
`

export async function main(argv: string[]): Promise<void> {
  const { values, positionals } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: {
      url: { type: 'string', short: 'u', default: 'https://api.mainnet-beta.solana.com' },
      artifact: { type: 'string' },
      transaction: { type: 'string' },
      name: { type: 'string' },
      keypair: { type: 'string' },
      'fee-payer': { type: 'string' },
      signer: { type: 'string', multiple: true },
      abort: { type: 'boolean' },
      out: { type: 'string' },
      'compute-unit-price': { type: 'string', default: '50000' },
      help: { type: 'boolean', short: 'h' },
    },
  })
  const opts = values as Options
  const command = positionals[0]
  if (opts.help || command === undefined) {
    console.log(USAGE)
    return
  }
  const computeUnitPrice = Number(opts['compute-unit-price'])
  if (!Number.isInteger(computeUnitPrice) || computeUnitPrice < 0) {
    throw new Error('--compute-unit-price must be a non-negative integer')
  }
  const chain = new Chain(new Connection(opts.url, 'confirmed'), computeUnitPrice)
  const artifact = readArtifact(required(opts.artifact, '--artifact'))
  const commands: Record<string, (c: Chain, a: Artifact, o: Options) => Promise<void>> = {
    propose: cmdPropose,
    check: cmdCheck,
    approve: cmdApprove,
    execute: cmdExecute,
  }
  const run = commands[command]
  if (run === undefined) throw new Error(`unknown command ${command}\n${USAGE}`)
  await run(chain, artifact, opts)
}

if (process.argv[1] !== undefined && import.meta.url.endsWith(process.argv[1].split('/').pop() ?? '')) {
  main(process.argv.slice(2)).then(
    () => process.exit(0),
    (e: unknown) => {
      console.error(`ERROR: ${e instanceof Error ? e.message : String(e)}`)
      process.exit(1)
    },
  )
}
