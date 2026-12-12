# DIDO Devnet 发行操作手册

本流程用于经单独授权的 Solana Devnet 演练。准备或审阅本文档不需要 RPC 访问权限或签名。本文不涵盖主网部署、代币转账或流动性池。

## 发布输入

| 字段 | 预期值 |
| --- | --- |
| 集群 | Devnet，genesis hash 为 `EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG` |
| 代币程序 | 经典 SPL Token，`TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| 供应量 | 100,000,000 DIDO × 每个 DIDO 1,000,000 个基本单位 = `100000000000000` 个基本单位 |
| 接收方 | 此 mint 和程序对应的一个指定项目钱包的规范关联代币账户（ATA） |
| 最终权限 | 撤销后不再有 mint authority。初始化时起始终不设置 freeze authority。 |

## 环境和签名方

使用提交 `3b724fc` 中经过审阅的 Rust CLI，并使用其 Cargo.lock。签名前记录完整实现 SHA、客户端版本、mint 和项目钱包公钥、派生的 ATA、Metaplex 元数据 PDA 以及已批准的元数据 URI。URI 必须为 1–200 字节，且不含空白字符或控制字符。

| 角色 | 权限和职责 |
| --- | --- |
| 专用 Devnet 付款方 | 为手续费和租金提供资金，并持有初始 mint authority。从预检到最终验证期间，仅允许一名操作员控制其签名。此期间暂停其他可使用该付款方签名的进程或人员。 |
| Mint 账户签名方 | 使用一个新的 mint 密钥对，且与付款方和项目钱包不同。该签名方与付款方共同签署发行交易。重试时保留并继续使用同一密钥对。 |
| 项目钱包 | 持有 ATA，并获得元数据更新权限。仅需其公钥。其托管方必须确保余额、ATA 控制项和元数据从撤销前直至最终证据快照期间保持不变。此期间暂停转账、销毁、授权委托和元数据编辑。 |
| 验证方 | 使用公开地址读取已最终确认的 Devnet 交易和账户。 |

CLI 会在签署撤销交易前检查已最终确认的状态。付款方或钱包的并发操作可能在检查和撤销之间改变状态。因此，开始前应确保付款方签名控制权唯一，并由项目钱包托管方承诺保持状态。将密钥文件保存在受保护的本地存储中，不要纳入源代码管理。发布证据中只记录公钥。

## Devnet 命令

在实现代码检出目录中运行以下只读命令，确认返回的完整 Devnet hash 与上表一致。CLI 固定使用同一端点，并在每笔交易签名前检查 genesis。

```sh
solana genesis-hash --url https://api.devnet.solana.com
```

确认付款方有足够的 Devnet SOL 支付手续费和租金。将两个密钥文件路径变量设为受保护文件的位置，将 `DIDO_MINT` 设为 mint 密钥对的公钥，将 `PROJECT_WALLET` 设为托管方确认的钱包地址，将 `METADATA_URI` 设为已批准的 URI。以下命令会在获准的演练中提交交易。保存标准输出和标准错误，其中包括每笔交易广播前打印的签名。

```sh
cargo run --locked -- --network devnet \
  --payer-keypair "${PAYER_KEYPAIR:?}" --mint-keypair "${MINT_KEYPAIR:?}" \
  --mint "${DIDO_MINT:?}" --project-wallet "${PROJECT_WALLET:?}" \
  --metadata-uri "${METADATA_URI:?}"
```

1. **原子发行。** CLI 在 finalized 确认级别同时读取 mint、ATA 和元数据账户。如果三个账户都不存在，付款方和 mint 签名方共同签署一笔交易。该交易创建新的 mint 账户，以六位小数初始化，并将付款方设为 mint authority、不设置 freeze authority；随后幂等地创建项目 ATA，向其中铸造 `100000000000000` 个基本单位，并创建可修改的 Metaplex 元数据。五条指令要么全部成功，要么全部失败。要求使用新的 mint 账户可防止同一 mint 重复发行。
2. **不可逆撤销。** CLI 验证发行状态完整且付款方仍持有 mint authority 后，付款方单独签署第二笔交易，将该 mint 的 MintTokens authority 设为 None。CLI 会自动继续，并在报告成功前重新读取三个已最终确认的账户。

## 超时或重启后的对账

保留所有打印出的交易签名。启用历史搜索查询 `getSignatureStatuses`，随后在 finalized 确认级别调用 `getTransaction`，记录每笔交易的最终确认 slot、指令和 `meta.err`。签名查询不到或发生超时都意味着结果未知。RPC 恢复稳定后，使用完全相同的网络、密钥对、mint、钱包和 URI 重新运行 CLI。每次启动时，CLI 都会对三个账户的同一份 finalized 快照进行对账。

| 已最终确认的状态 | CLI 操作 |
| --- | --- |
| 三个账户都不存在 | 使用原定 mint 尝试完整的原子发行。 |
| 所有已发行状态检查通过，且 mint authority 等于付款方 | 只提交撤销交易。 |
| 所有检查通过，且 mint authority 已不存在 | 不提交交易，报告验证完成。 |
| 账户不完整、权限异常、余额不符或元数据不符 | 停止。保留签名并检查差异后再继续。恢复本次流程时，禁止追加铸造或改用新 mint。 |

托管方解除保持状态的约定后，转账或元数据更新可能导致之后重新运行时无法通过当前状态检查。应保留签核快照供后续历史验证。

## 证据和发布检查清单

- [ ] 记录运行 ID、UTC 时间、实现 SHA、工具版本、端点、观察到的 genesis、各角色地址、元数据 URI、ATA 和元数据 PDA。
- [ ] 记录付款方签名控制唯一以及项目钱包托管方的保持状态承诺。将脱敏后的 CLI 输出、每个尝试过的交易签名、最终交易结果、slot 和重试决定保存在源代码管理之外。
- [ ] 解码成功交易。核对发行交易使用指定 mint、付款方和 mint 签名，铸造数量和 ATA 正确，初始化时未设置 freeze authority，且同一 mint 的撤销交易由付款方签署。
- [ ] 在撤销 slot 或之后，对 mint、ATA 和元数据使用一次 finalized `getMultipleAccounts` 快照，并记录上下文 slot。验证两个代币账户均由经典 SPL 程序持有，mint 小数位为 `6`，原始供应量为 `100000000000000`，mint authority 和 freeze authority 均为空。
- [ ] 验证规范 ATA 已初始化、未冻结且非原生账户，账户归项目钱包所有，mint 地址正确，持有全部原始供应量，并且没有 delegate、委托数量或单独的关闭权限。
- [ ] 解码规范元数据 PDA。验证账户归 Metaplex 程序所有，类型为 MetadataV1，mint 正确，更新权限属于项目钱包，元数据可修改且为可替代代币，名称为 `DIDO-TOKEN`，符号为 `DIDO`，URI 已获批准，卖方费用基点为零。
- [ ] 由验证方记录结果和任何差异。所有检查均对账一致后，才解除项目钱包托管保持状态并签核。
