use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, ensure, Context, Result};
use clap::{Parser, ValueEnum};
use mpl_token_metadata::{
    accounts::Metadata,
    instructions::{CreateMetadataAccountV3, CreateMetadataAccountV3InstructionArgs},
    types::{DataV2, Key, TokenStandard},
    ID as METADATA_PROGRAM,
};
use solana_rpc_client::rpc_client::RpcClient;
use solana_sdk::{
    account::Account,
    commitment_config::CommitmentConfig,
    hash::Hash,
    instruction::Instruction,
    program_option::COption,
    program_pack::Pack,
    pubkey::Pubkey,
    signature::{read_keypair_file, Keypair, Signer},
    system_instruction, system_program,
    transaction::Transaction,
};
use spl_associated_token_account::{
    get_associated_token_address, instruction::create_associated_token_account_idempotent,
};
use spl_token::{
    instruction::{mint_to_checked, set_authority, AuthorityType},
    state::{Account as TokenAccount, AccountState, Mint},
};

const NAME: &str = "DIDO-TOKEN";
const SYMBOL: &str = "DIDO";
const DECIMALS: u8 = 6;
const SUPPLY: u64 = 100_000_000 * 10u64.pow(DECIMALS as u32);
const DEVNET_GENESIS: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";
const MAINNET_GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
const TESTNET_GENESIS: &str = "4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY";
const FINALIZED: CommitmentConfig = CommitmentConfig::finalized();

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Network {
    Local,
    Devnet,
}

#[derive(Parser)]
#[command(about = "Issue DIDO on a local Solana validator or Devnet")]
struct Args {
    #[arg(long, value_enum)]
    network: Network,
    #[arg(long)]
    local_genesis: Option<Hash>,
    #[arg(long)]
    local_port: Option<NonZeroU16>,
    #[arg(long)]
    payer_keypair: PathBuf,
    #[arg(long)]
    mint_keypair: PathBuf,
    #[arg(long)]
    mint: Pubkey,
    #[arg(long)]
    project_wallet: Pubkey,
    #[arg(long)]
    metadata_uri: String,
}

fn endpoint(
    network: Network,
    local_genesis: Option<Hash>,
    local_port: Option<NonZeroU16>,
) -> Result<(String, Hash)> {
    match network {
        Network::Local => {
            let genesis = local_genesis.context("--local-genesis is required for local")?;
            ensure!(
                ![MAINNET_GENESIS, TESTNET_GENESIS, DEVNET_GENESIS]
                    .contains(&genesis.to_string().as_str()),
                "local genesis must differ from public Solana clusters"
            );
            let port = local_port.map_or(8899, NonZeroU16::get);
            Ok((format!("http://127.0.0.1:{port}"), genesis))
        }
        Network::Devnet => {
            ensure!(
                local_genesis.is_none() && local_port.is_none(),
                "local options require --network local"
            );
            Ok((
                "https://api.devnet.solana.com".into(),
                DEVNET_GENESIS.parse()?,
            ))
        }
    }
}

struct Issuance {
    mint: Pubkey,
    payer: Pubkey,
    wallet: Pubkey,
    ata: Pubkey,
    metadata: Pubkey,
    uri: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Absent,
    Issued,
    Revoked,
}

impl Issuance {
    fn new(mint: Pubkey, payer: Pubkey, wallet: Pubkey, uri: String) -> Result<Self> {
        ensure!(
            mint != payer && mint != wallet,
            "mint must differ from payer and project wallet"
        );
        ensure!(
            wallet != system_program::ID,
            "project wallet must be a usable address"
        );
        ensure!(
            !uri.is_empty()
                && uri.len() <= 200
                && !uri.chars().any(|c| c.is_whitespace() || c.is_control()),
            "metadata URI must contain 1–200 bytes without whitespace or control characters"
        );
        Ok(Self {
            mint,
            payer,
            wallet,
            ata: get_associated_token_address(&wallet, &mint),
            metadata: Metadata::find_pda(&mint).0,
            uri,
        })
    }

    fn create_instructions(&self, rent: u64) -> Result<Vec<Instruction>> {
        let token = spl_token::id();
        Ok(vec![
            // This non-idempotent creation guards the whole atomic issuance against replay.
            system_instruction::create_account(
                &self.payer,
                &self.mint,
                rent,
                Mint::LEN as u64,
                &token,
            ),
            spl_token::instruction::initialize_mint2(
                &token,
                &self.mint,
                &self.payer,
                None,
                DECIMALS,
            )?,
            create_associated_token_account_idempotent(
                &self.payer,
                &self.wallet,
                &self.mint,
                &token,
            ),
            mint_to_checked(
                &token,
                &self.mint,
                &self.ata,
                &self.payer,
                &[],
                SUPPLY,
                DECIMALS,
            )?,
            CreateMetadataAccountV3 {
                metadata: self.metadata,
                mint: self.mint,
                mint_authority: self.payer,
                payer: self.payer,
                update_authority: (self.wallet, false),
                system_program: system_program::ID,
                rent: None,
            }
            .instruction(CreateMetadataAccountV3InstructionArgs {
                data: DataV2 {
                    name: NAME.into(),
                    symbol: SYMBOL.into(),
                    uri: self.uri.clone(),
                    seller_fee_basis_points: 0,
                    creators: None,
                    collection: None,
                    uses: None,
                },
                is_mutable: true,
                collection_details: None,
            }),
        ])
    }

    fn revoke_instruction(&self) -> Result<Instruction> {
        Ok(set_authority(
            &spl_token::id(),
            &self.mint,
            None,
            AuthorityType::MintTokens,
            &self.payer,
            &[],
        )?)
    }

    fn inspect(&self, accounts: &[Option<Account>]) -> Result<Phase> {
        let [mint, ata, metadata] = accounts else {
            bail!("RPC returned an unexpected number of accounts");
        };
        if mint.is_none() && ata.is_none() && metadata.is_none() {
            return Ok(Phase::Absent);
        }
        let mint = mint
            .as_ref()
            .context("mint missing from partial issuance")?;
        let ata = ata
            .as_ref()
            .context("project ATA missing from partial issuance")?;
        let metadata = metadata
            .as_ref()
            .context("metadata missing from partial issuance")?;
        ensure!(
            mint.owner == spl_token::id() && ata.owner == spl_token::id(),
            "mint and ATA must belong to the original SPL Token program"
        );
        ensure!(
            metadata.owner == METADATA_PROGRAM,
            "metadata program owner mismatch"
        );
        let mint = Mint::unpack(&mint.data).context("decode initialized SPL mint")?;
        let ata = TokenAccount::unpack(&ata.data).context("decode project ATA")?;
        let metadata = Metadata::from_bytes(&metadata.data).context("decode Metaplex metadata")?;

        ensure!(
            mint.decimals == DECIMALS && mint.supply == SUPPLY && mint.freeze_authority.is_none(),
            "mint decimals, supply, or freeze authority mismatch"
        );
        ensure!(
            ata.mint == self.mint
                && ata.owner == self.wallet
                && ata.amount == SUPPLY
                && ata.state == AccountState::Initialized
                && ata.delegate.is_none()
                && ata.delegated_amount == 0
                && ata.close_authority.is_none()
                && ata.is_native.is_none(),
            "project ATA has unexpected mint, owner, balance, or account controls"
        );
        ensure!(
            metadata.key == Key::MetadataV1
                && metadata.mint == self.mint
                && metadata.update_authority == self.wallet
                && metadata.is_mutable
                && metadata.token_standard == Some(TokenStandard::Fungible)
                && metadata.name.trim_end_matches('\0') == NAME
                && metadata.symbol.trim_end_matches('\0') == SYMBOL
                && metadata.uri.trim_end_matches('\0') == self.uri
                && metadata.seller_fee_basis_points == 0,
            "Metaplex metadata does not match issuance parameters"
        );
        match mint.mint_authority {
            COption::None => Ok(Phase::Revoked),
            COption::Some(authority) if authority == self.payer => Ok(Phase::Issued),
            COption::Some(_) => bail!("mint authority does not match the configured payer"),
        }
    }

    fn phase(&self, client: &RpcClient) -> Result<Phase> {
        let response = client
            .get_multiple_accounts_with_commitment(&[self.mint, self.ata, self.metadata], FINALIZED)
            .context("read finalized mint, project ATA, and metadata together")?;
        self.inspect(&response.value)
    }
}

fn checked_genesis(client: &RpcClient, expected: Hash) -> Result<()> {
    let observed = client.get_genesis_hash().context("read RPC genesis hash")?;
    ensure!(
        observed == expected,
        "RPC genesis mismatch: expected {expected}, got {observed}"
    );
    Ok(())
}

fn submit(
    client: &RpcClient,
    genesis: Hash,
    payer: &Keypair,
    signers: &[&Keypair],
    instructions: &[Instruction],
) -> Result<()> {
    checked_genesis(client, genesis)?;
    let blockhash = client
        .get_latest_blockhash()
        .context("get recent blockhash")?;
    let mut tx = Transaction::new_with_payer(instructions, Some(&payer.pubkey()));
    tx.try_sign(signers, blockhash)
        .context("sign issuance transaction")?;
    let signature = tx.signatures[0];
    eprintln!("Submitting transaction {signature}");
    client.send_and_confirm_transaction(&tx).with_context(|| {
        format!("transaction {signature} did not confirm; rerun with the same inputs to reconcile finalized state")
    })?;
    Ok(())
}

fn load_keypair(path: &Path) -> Result<Keypair> {
    read_keypair_file(path)
        .map_err(|_| anyhow!("could not read Solana keypair from {}", path.display()))
}

fn run(args: Args) -> Result<()> {
    let (rpc, genesis) = endpoint(args.network, args.local_genesis, args.local_port)?;
    let payer = load_keypair(&args.payer_keypair)?;
    let mint = load_keypair(&args.mint_keypair)?;
    ensure!(
        mint.pubkey() == args.mint,
        "--mint does not match --mint-keypair"
    );
    let issuance = Issuance::new(
        args.mint,
        payer.pubkey(),
        args.project_wallet,
        args.metadata_uri,
    )?;
    let client = RpcClient::new_with_commitment(rpc, FINALIZED);
    checked_genesis(&client, genesis)?;
    eprintln!(
        "Network {:?} ({genesis}), mint {}, project wallet {}, ATA {}, metadata {}",
        args.network, issuance.mint, issuance.wallet, issuance.ata, issuance.metadata
    );

    let mut phase = issuance.phase(&client)?;
    if phase == Phase::Absent {
        let rent = client.get_minimum_balance_for_rent_exemption(Mint::LEN)?;
        submit(
            &client,
            genesis,
            &payer,
            &[&payer, &mint],
            &issuance.create_instructions(rent)?,
        )?;
        checked_genesis(&client, genesis)?;
        phase = issuance.phase(&client)?;
    }
    ensure!(
        phase != Phase::Absent,
        "issuance is not visible at finalized commitment"
    );

    // Revocation is only attempted after the finalized issuance checks have succeeded.
    if phase == Phase::Issued {
        submit(
            &client,
            genesis,
            &payer,
            &[&payer],
            &[issuance.revoke_instruction()?],
        )?;
        checked_genesis(&client, genesis)?;
        phase = issuance.phase(&client)?;
    }
    ensure!(
        phase == Phase::Revoked,
        "mint authority revocation is not visible at finalized commitment"
    );
    println!("Verified {NAME} ({SYMBOL}), mint {}, project ATA {}, supply 100000000 at {DECIMALS} decimals with mint and freeze authorities disabled",
        issuance.mint, issuance.ata);
    Ok(())
}

fn main() -> Result<()> {
    run(Args::parse())
}

#[cfg(test)]
mod tests {
    use super::*;
    use borsh::BorshSerialize;
    use spl_token::instruction::TokenInstruction;

    fn fixture() -> (Keypair, Keypair, Issuance) {
        let payer = Keypair::new();
        let mint = Keypair::new();
        let wallet = Keypair::new();
        let target = Issuance::new(
            mint.pubkey(),
            payer.pubkey(),
            wallet.pubkey(),
            "https://example.test/dido.json".into(),
        )
        .unwrap();
        (payer, mint, target)
    }

    fn chain_account(owner: Pubkey, data: Vec<u8>) -> Option<Account> {
        Some(Account {
            owner,
            data,
            lamports: 1,
            executable: false,
            rent_epoch: 0,
        })
    }

    #[test]
    fn fixture_wallet_receives_entire_supply_and_metadata_authority() {
        let (payer, mint, target) = fixture();
        let instructions = target.create_instructions(2_000_000).unwrap();
        assert_eq!(instructions.len(), 5);
        assert_eq!(instructions[0].program_id, system_program::ID);
        assert_eq!(instructions[0].accounts[1].pubkey, target.mint);
        assert_eq!(
            TokenInstruction::unpack(&instructions[1].data).unwrap(),
            TokenInstruction::InitializeMint2 {
                decimals: 6,
                mint_authority: payer.pubkey(),
                freeze_authority: COption::None,
            }
        );
        assert_eq!(instructions[2].accounts[1].pubkey, target.ata);
        assert_eq!(instructions[2].accounts[2].pubkey, target.wallet);
        assert_eq!(instructions[3].accounts[1].pubkey, target.ata);
        assert_eq!(
            TokenInstruction::unpack(&instructions[3].data).unwrap(),
            TokenInstruction::MintToChecked {
                amount: 100_000_000_000_000,
                decimals: 6
            }
        );
        assert_eq!(instructions[4].program_id, METADATA_PROGRAM);
        assert_eq!(instructions[4].accounts[4].pubkey, target.wallet);
        assert!(!instructions[4].accounts[4].is_signer);

        let mut tx = Transaction::new_with_payer(&instructions, Some(&payer.pubkey()));
        tx.try_sign(&[&payer, &mint], Hash::new_unique()).unwrap();
        tx.verify().unwrap();

        let revoke = target.revoke_instruction().unwrap();
        assert_eq!(revoke.accounts[0].pubkey, target.mint);
        assert_eq!(
            TokenInstruction::unpack(&revoke.data).unwrap(),
            TokenInstruction::SetAuthority {
                authority_type: AuthorityType::MintTokens,
                new_authority: COption::None
            }
        );
    }

    #[test]
    fn fixture_state_supports_restart_and_rejects_mismatched_state() {
        let (_, _, target) = fixture();
        let mut mint = Mint {
            mint_authority: COption::Some(target.payer),
            supply: SUPPLY,
            decimals: DECIMALS,
            is_initialized: true,
            freeze_authority: COption::None,
        };
        let mut ata = TokenAccount {
            mint: target.mint,
            owner: target.wallet,
            amount: SUPPLY,
            state: AccountState::Initialized,
            ..TokenAccount::default()
        };
        let metadata = Metadata {
            key: Key::MetadataV1,
            update_authority: target.wallet,
            mint: target.mint,
            name: format!("{NAME}\0"),
            symbol: SYMBOL.into(),
            uri: target.uri.clone(),
            seller_fee_basis_points: 0,
            creators: None,
            primary_sale_happened: false,
            is_mutable: true,
            edition_nonce: None,
            token_standard: Some(TokenStandard::Fungible),
            collection: None,
            uses: None,
            collection_details: None,
            programmable_config: None,
        };
        let accounts = |mint, ata, metadata: &Metadata| {
            let mut mint_data = vec![0; Mint::LEN];
            Mint::pack(mint, &mut mint_data).unwrap();
            let mut ata_data = vec![0; TokenAccount::LEN];
            TokenAccount::pack(ata, &mut ata_data).unwrap();
            [
                chain_account(spl_token::ID, mint_data),
                chain_account(spl_token::ID, ata_data),
                chain_account(METADATA_PROGRAM, metadata.try_to_vec().unwrap()),
            ]
        };

        assert_eq!(target.inspect(&[None, None, None]).unwrap(), Phase::Absent);
        let mut partial = accounts(mint, ata, &metadata);
        partial[2] = None;
        assert!(target.inspect(&partial).is_err());
        assert_eq!(
            target.inspect(&accounts(mint, ata, &metadata)).unwrap(),
            Phase::Issued
        );
        mint.mint_authority = COption::None;
        assert_eq!(
            target.inspect(&accounts(mint, ata, &metadata)).unwrap(),
            Phase::Revoked
        );
        mint.supply += 1;
        assert!(target.inspect(&accounts(mint, ata, &metadata)).is_err());
        mint.supply -= 1;
        ata.owner = Pubkey::new_unique();
        assert!(target.inspect(&accounts(mint, ata, &metadata)).is_err());
        ata.owner = target.wallet;
        ata.mint = Pubkey::new_unique();
        assert!(target.inspect(&accounts(mint, ata, &metadata)).is_err());
        ata.mint = target.mint;
        let mut metadata = metadata;
        metadata.update_authority = Pubkey::new_unique();
        assert!(target.inspect(&accounts(mint, ata, &metadata)).is_err());
    }

    #[test]
    fn accepts_only_pinned_local_and_devnet() {
        assert!(endpoint(Network::Local, None, None).is_err());
        for hash in [MAINNET_GENESIS, DEVNET_GENESIS, TESTNET_GENESIS] {
            assert!(endpoint(Network::Local, Some(hash.parse().unwrap()), None).is_err());
        }
        let local = Hash::new_unique();
        assert_eq!(
            endpoint(Network::Local, Some(local), None).unwrap(),
            ("http://127.0.0.1:8899".into(), local)
        );
        assert!(endpoint(Network::Devnet, Some(local), None).is_err());
        let (url, hash) = endpoint(Network::Devnet, None, None).unwrap();
        assert_eq!(url, "https://api.devnet.solana.com");
        assert_eq!(hash.to_string(), DEVNET_GENESIS);
    }
}
