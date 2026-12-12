# DIDO Devnet issuance runbook

Use this procedure for a separately authorized Solana Devnet rehearsal. Preparing or reviewing this document requires no RPC access or signatures. Mainnet deployment, transfers and liquidity pools are outside its scope.

## Release inputs

| Field | Expected value |
| --- | --- |
| Cluster | Devnet, genesis hash `EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG` |
| Token program | Classic SPL Token, `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Supply | 100,000,000 DIDO × 1,000,000 base units per DIDO = `100000000000000` base units |
| Recipient | One designated project wallet's canonical associated token account (ATA) for this mint and program |
| Final authorities | Mint authority absent after revocation. Freeze authority absent from initialization onward. |

## Environment and signers

Use the reviewed Rust CLI at commit `3b724fc` with its Cargo.lock. Before signing, record the full implementation SHA, client versions, mint and project wallet public keys, derived ATA, Metaplex metadata PDA and approved metadata URI. The URI must contain 1–200 bytes without whitespace or control characters.

| Role | Access and responsibility |
| --- | --- |
| Dedicated Devnet payer | Funds fees and rent and holds the initial mint authority. Give one operator exclusive signing control from preflight through final verification. Suspend other processes or signers with payer access during this window. |
| Mint account signer | Use a fresh mint keypair distinct from the payer and project wallet. It co-signs issuance. Retain the same keypair for retries. |
| Project wallet | Owns the ATA and receives metadata update authority. Only its public key is needed. Its custodian must hold the balance, ATA controls and metadata unchanged through revocation and the final evidence snapshot. Suspend transfers, burns, delegations and metadata edits during this window. |
| Verifier | Reads finalized Devnet transactions and accounts using public addresses. |

The CLI checks the finalized state before signing revocation. A concurrent payer or wallet operation could change that state between the check and revocation. Establish exclusive payer control and the project custodian’s hold before starting. Keep keypair files in protected local storage outside source control. Record only public keys in release evidence.

## Devnet invocation

From the implementation checkout, verify that the following read-only command returns the full Devnet hash in the table above. The CLI pins the same endpoint and checks its genesis before signing each transaction.

```sh
solana genesis-hash --url https://api.devnet.solana.com
```

Confirm the payer has sufficient Devnet SOL for fees and rent. Set the two keypair path variables to the protected files, `DIDO_MINT` to the mint keypair’s public key, `PROJECT_WALLET` to the custodian-confirmed address, and `METADATA_URI` to the approved URI. The following command submits transactions during an authorized rehearsal. Capture stdout and stderr, including each pre-submission signature.

```sh
cargo run --locked -- --network devnet \
  --payer-keypair "${PAYER_KEYPAIR:?}" --mint-keypair "${MINT_KEYPAIR:?}" \
  --mint "${DIDO_MINT:?}" --project-wallet "${PROJECT_WALLET:?}" \
  --metadata-uri "${METADATA_URI:?}"
```

1. **Atomic issuance.** The CLI reads the mint, ATA and metadata account together at finalized commitment. If all three are absent, the payer and mint signer sign one transaction. It creates the fresh mint account, initializes six decimals with the payer as mint authority and no freeze authority, creates the project ATA idempotently, mints `100000000000000` base units to it, and creates mutable Metaplex metadata. All five instructions succeed or fail together. The required fresh mint account prevents duplicate issuance for the same mint.
2. **Irreversible revocation.** Once the CLI verifies the complete issued state with the payer still holding mint authority, the payer alone signs a second transaction setting the mint’s MintTokens authority to None. The CLI proceeds automatically and rereads all three finalized accounts before reporting success.

## Reconcile a timeout or restart

Preserve every printed signature. Query `getSignatureStatuses` with history search enabled, then use `getTransaction` at finalized commitment to record each finalized slot, instructions and `meta.err`. A missing signature or timeout leaves the outcome unknown. Once RPC access is reliable, rerun the same CLI command with the same network, keypairs, mint, wallet and URI. The CLI reconciles a single finalized snapshot of the three accounts on every start.

| Finalized state | CLI action |
| --- | --- |
| All three accounts absent | Attempt the full atomic issuance using the same pinned mint. |
| All issued-state checks pass, mint authority equals payer | Submit revocation only. |
| All checks pass, mint authority absent | Report verified completion without a submission. |
| Partial accounts, unexpected authority, balance or metadata mismatch | Stop. Preserve the signatures and inspect the discrepancy before proceeding. Never mint a top-up or substitute a fresh mint to recover this run. |

After the custodian releases the hold, transfers or metadata updates may cause a later rerun to fail its current-state checks. Preserve the sign-off snapshot for historical verification.

## Evidence and release checklist

- [ ] Record run ID, UTC time, implementation SHA, tool versions, endpoint, observed genesis, role addresses, metadata URI, ATA and metadata PDA.
- [ ] Record payer exclusivity and project custodian hold. Retain sanitized CLI output, every attempted signature, finalized transaction results, slots and retry decisions outside source control.
- [ ] Decode the successful transactions. Verify the pinned mint, payer and mint signatures on issuance, the checked amount and ATA, absence of freeze authority at initialization, and payer-signed revocation on the same mint.
- [ ] Use one finalized `getMultipleAccounts` snapshot of the mint, ATA and metadata at or after the revocation slot. Record its context slot. Verify classic SPL ownership of both token accounts, mint decimals `6`, raw supply `100000000000000`, and null mint and freeze authorities.
- [ ] Verify the canonical ATA is initialized, unfrozen and non-native, belongs to the project wallet, names the correct mint, holds the full raw supply, and has no delegate, delegated amount or separate close authority.
- [ ] Decode the canonical metadata PDA. Verify Metaplex program ownership, MetadataV1, the mint, project wallet as update authority, mutable fungible metadata, name `DIDO-TOKEN`, symbol `DIDO`, approved URI and zero seller fee basis points.
- [ ] Have the verifier record the result and any discrepancy. Release the custodian hold and sign off only after all checks reconcile.
