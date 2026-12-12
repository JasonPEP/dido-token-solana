# DIDO-TOKEN issuance

This Rust CLI issues 100,000,000 DIDO with six decimals using the original SPL Token program. The entire supply goes to the configured project's associated token account. The project wallet receives the authority to update Metaplex metadata. The mint starts without freeze authority.

## Local validator

Use a local validator with the SPL Token, Associated Token Account, and Metaplex Token Metadata programs available at their canonical program IDs. The validator needs a compatible Metaplex program binary deployed at `metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s`. Fund a disposable payer with local SOL, generate and retain a fresh mint keypair, and generate a separate fixture project wallet.

Run the CLI with the validator's known genesis hash, the base58 mint and project wallet addresses, and the desired metadata URI.

```sh
cargo run -- --network local --local-genesis "$LOCAL_GENESIS" \
  --payer-keypair .dido/payer.json --mint-keypair .dido/mint.json \
  --mint "$DIDO_MINT" --project-wallet "$PROJECT_WALLET" \
  --metadata-uri "$METADATA_URI"
```

Local RPC defaults to loopback port 8899. Pass `--local-port` when the validator uses a different port. For Devnet, use `--network devnet`, omit the local options, and use a funded Devnet payer and a fresh mint keypair. The CLI pins Devnet to the public Solana Devnet endpoint and expected genesis. Private test keys belong in `.dido/` or outside the worktree.

## Retry and verification

Keep the same genesis, keypairs, mint, recipient, and URI on every retry. The first transaction creates the mint, creates its associated token account, issues the full supply, and creates metadata atomically. This transaction must create a new mint account, so competing attempts with the same mint cannot issue twice. A retry reads all three accounts in one finalized RPC snapshot. Any unexpected state, including partial state or a different recipient, stops the command.

The command submits a separate transaction to revoke mint authority after verifying the finalized issuance. It verifies the finalized result before reporting success. Use a payer dedicated to this run and keep the project balance and metadata intact through verification. Other transactions authorized by the payer or project wallet can change the state between verification and revocation. If the CLI reports an uncertain transaction outcome, rerun the same command after the RPC recovers. A finalized and verified rerun submits no transactions.

After the project transfers tokens or modifies metadata, the original issuance check may fail by design because it verifies the current account state. `cargo test` exercises transaction construction and retry state checks with disposable fixture keys.
