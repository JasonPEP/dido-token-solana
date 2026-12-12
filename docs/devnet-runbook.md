# DIDO Devnet issuance runbook

Use this procedure for a separately authorized Solana Devnet rehearsal. Preparing or reviewing this document requires no RPC access or signatures. Mainnet deployment, transfers and liquidity pools are outside its scope.

## Release inputs

| Field | Expected value |
| --- | --- |
| Cluster | Devnet, genesis hash `EtWTRABZaYq6iMfeYKouRu166VU2xqa1` |
| Token program | Classic SPL Token, `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Supply | 100,000,000 DIDO × 1,000,000 base units per DIDO = `100000000000000` base units |
| Recipient | One designated project wallet's canonical associated token account (ATA) for this mint and program |
| Final authorities | Mint authority absent after revocation. Freeze authority absent from initialization onward. |

Pin the implementation commit, client versions, Devnet RPC URL, mint public key, fee payer, initial mint authority, project wallet and derived ATA in the release record. Generate or select the intended mint key once. Use a single operator for submissions and resume from this record after an interruption. Use the mint address as the token identifier.

| Role | Required access |
| --- | --- |
| Fee payer | Devnet-only signer holding enough Devnet SOL for fees and account rent. Signs each transaction it funds. |
| Mint account signer | Signs creation of the designated mint account. Its address identifies the mint throughout the run. |
| Initial mint authority | Signs issuance and irreversible revocation. Confirm signer availability before initialization. |
| Project wallet | Owns the recipient ATA. Verify the wallet address with its custodian. Receipt needs only its public key. |
| Verifier | Reads finalized Devnet transactions and accounts using public addresses. |

Keep keypairs and recovery material in the signer's existing secure store. Record public keys only. Pin the RPC endpoint explicitly on each client invocation and check cluster identity before any signing. For the public Devnet endpoint the read-only identity check is:

```sh
solana genesis-hash --url https://api.devnet.solana.com
```

Stop if the hash differs from the release inputs. Derive the ATA using the project wallet, mint and classic Token program. Compare that address with the planned recipient. Check fee-payer balance, planned instructions, signer public keys and existing mint/ATA state before submission.

## Execution and checkpoints

For each transaction, capture its signature and recent blockhash validity limit locally before broadcasting. Record the operation and expected accounts beside it. Read back at finalized commitment after each checkpoint. If an implementation combines steps atomically, reconcile all included instructions under the same signature.

1. **Initialize the mint.** Create and initialize the pinned mint atomically with six decimals, the recorded initial mint authority and no freeze authority. Verify the account's program owner, initialized status, supply zero, decimals and both authorities. For a resumed run, reconcile prior signatures before interpreting an existing mint.
2. **Prepare the recipient.** Create the canonical ATA idempotently or verify the existing account. Check its program owner, parsed mint, parsed token owner (the project wallet), initialized/unfrozen state and zero opening balance before first issuance.
3. **Issue once.** Check zero supply and zero recipient balance immediately before issuance. The checked mint instruction takes integer amount `100000000000000` and decimals `6`. A client taking whole-token display units takes `100000000`. Inspect the built instruction, especially amount and destination, before signing. Require finalized success and an exact match between total supply and the recipient balance.
4. **Revoke mint authority.** Confirm the mint and ATA from step 3 and freeze authority absence. Set the mint's MintTokens authority to None. Once finalized this cannot be undone for this mint. Verify both authority fields are null and recheck the balances before sign-off.

## Interrupted or ambiguous submissions

Look up every recorded signature with `getSignatureStatuses` and history search enabled. For finalized signatures inspect `getTransaction`, including `meta.err`, instructions, program IDs and affected addresses. Inspect finalized mint and ATA state together with `getMultipleAccounts` using parsed data and a context slot at least as recent as the transaction. Compare raw integer strings.

| Observation | Operator action |
| --- | --- |
| Finalized success and expected state | Record signature, slot and state, then continue at the next incomplete checkpoint. |
| Pending, RPC timeout or unknown signature status | Pause. While the blockhash is valid, any rebroadcast must use the identical signed transaction. Never rebuild issuance while the original can land. |
| Finalized error | Record the error and recheck accounts. Correct the cause and retry only an incomplete step whose preconditions still hold. |
| Signature absent after expiry | Check finalized block height against the saved last valid block height, consult a history-capable Devnet RPC and reconcile account histories and state. Rebuild only after establishing the original did not apply and the step's preconditions still hold. |
| Supply already at target | Skip issuance. Reconcile the successful transaction and recipient balance before revoking or signing off. |
| Partial, excess or conflicting state, missing evidence, or unexpected authority | Stop and retain the record for investigation. Do not top up, burn, change recipient, or create a replacement mint during recovery. |

## Evidence and release checklist

- [ ] Record run ID, UTC time, implementation SHA, tool versions, sanitized endpoint, observed genesis hash and all role addresses.
- [ ] Record each attempted operation, signature, validity limit, finalized slot, transaction result and any retry decision. Retain sanitized transaction and account responses alongside the release record outside source control.
- [ ] Verify the successful mint instruction credited the pinned ATA and the revocation targeted the same mint. Verify that initialization omitted freeze authority.
- [ ] Capture one finalized account snapshot after revocation. Check program ID, mint address, decimals `6`, raw supply `100000000000000`, null mint and freeze authorities, ATA address, parsed owner and mint, and raw ATA balance `100000000000000`.
- [ ] Confirm the sole project wallet holds the full supply at the recorded slot. Have the verifier record the slot, result and unresolved discrepancies. Mark the rehearsal complete only when every checkpoint reconciles.
