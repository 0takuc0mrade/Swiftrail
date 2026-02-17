use alloy::{
    network::{Ethereum, EthereumWallet},
    providers::{
        fillers::{FillProvider, JoinFill, RecommendedFiller, WalletFiller},
        Provider, ProviderBuilder, RootProvider,
    },
    rpc::types::TransactionRequest,
    signers::local::PrivateKeySigner,
    sol,
    sol_types::SolCall,
    transports::http::{Client, Http},
};
use alloy_primitives::{Address, FixedBytes, U256};
use anyhow::Context;
use axum::{
    extract::{Json, Path as AxumPath, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use dotenv::dotenv;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use uuid::Uuid;

const DEFAULT_CHAIN_ID: u64 = 421_614;
const MAX_HISTORY_RECORDS: usize = 2_000;

// Define the contract interface using Alloy's sol! macro
sol! {
    #[allow(missing_docs)]
    contract IGaslessPayment {
        function processPayment(
            address liquidity_owner,
            address recipient,
            uint256 amount,
            uint256 deadline,
            uint8 v,
            bytes32 r,
            bytes32 s
        ) external;
    }
}

sol! {
    #[allow(missing_docs)]
    contract IERC20 {
        function permit(
            address owner,
            address spender,
            uint256 value,
            uint256 deadline,
            uint8 v,
            bytes32 r,
            bytes32 s
        ) external;
        function transfer(address to, uint256 amount) external returns (bool);
    }
}

// We use the result of ProviderBuilder which includes fillers and wallet
type WalletProvider = FillProvider<
    JoinFill<RecommendedFiller, WalletFiller<EthereumWallet>>,
    RootProvider<Http<Client>>,
    Http<Client>,
    Ethereum,
>;

#[derive(Clone)]
struct ServerState {
    provider: WalletProvider,
    contract_address: Address,
    usdc_address: Address,
    fee_collector: Address,
    store: Arc<RwLock<AppStore>>,
    chain_id: u64,
    expected_chain_id: u64,
    store_path: PathBuf,
}

#[derive(Default, Serialize, Deserialize)]
struct AppStore {
    settlements: Vec<SettlementRecord>,
    cashouts: Vec<CashoutRecord>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SettlementRecord {
    id: String,
    merchant: Address,
    customer: Address,
    gross_amount: U256,
    fee_amount: U256,
    net_amount: U256,
    fee_bps: u32,
    payment_tx_hash: String,
    settlement_tx_hash: String,
    created_at: u64,
    fee_model_notes: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct CashoutRecord {
    id: String,
    merchant: Address,
    amount: U256,
    created_at: u64,
    bank_account_hint: String,
    status: String,
}

struct FeeQuote {
    gross_amount: U256,
    fee_amount: U256,
    net_amount: U256,
    fee_bps: u32,
    notes: Vec<String>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

#[derive(Serialize)]
struct HealthResponse {
    status: String,
    chain_id: u64,
    expected_chain_id: u64,
    contract_address: String,
    usdc_address: String,
    fee_collector: String,
    settlement_records: usize,
    cashout_records: usize,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv().ok();
    tracing_subscriber::fmt::init();

    // Configuration
    let rpc_url = env::var("RPC_URL").expect("RPC_URL must be set").parse()?;

    let contract_addr_str = env::var("CONTRACT_ADDRESS").expect("CONTRACT_ADDRESS must be set");
    let contract_address: Address = contract_addr_str.parse()?;

    let usdc_addr_str = env::var("USDC_ADDRESS").context("USDC_ADDRESS must be set")?;
    let usdc_address: Address = usdc_addr_str.parse()?;
    let expected_chain_id = env::var("EXPECTED_CHAIN_ID")
        .ok()
        .map(|value| value.parse::<u64>())
        .transpose()
        .context("EXPECTED_CHAIN_ID must be a valid integer when set")?
        .unwrap_or(DEFAULT_CHAIN_ID);
    let store_path = PathBuf::from(
        env::var("STATE_FILE_PATH").unwrap_or_else(|_| "relayer/state.json".to_string()),
    );
    let initial_store = load_store(&store_path)?;

    // Load Keystore
    let keystore_path =
        env::var("KEYSTORE_PATH").unwrap_or_else(|_| "secrets/keystore.json".to_string());
    if !Path::new(&keystore_path).exists() {
        anyhow::bail!("Keystore file not found at: {}. Run `cargo run --manifest-path relayer/Cargo.toml --bin generate_wallet` first.", keystore_path);
    }

    println!("Decrypting keystore at: {}", keystore_path);
    print!("Enter password: ");
    std::io::Write::flush(&mut std::io::stdout())?;
    let password = rpassword::read_password()?;

    let signer = PrivateKeySigner::decrypt_keystore(keystore_path, password)?;
    let wallet_address = signer.address();
    println!("Wallet unlocked: {}", wallet_address);

    let fee_collector = env::var("RELAYER_FEE_COLLECTOR")
        .ok()
        .map(|addr| addr.parse())
        .transpose()?
        .unwrap_or(wallet_address);

    let wallet = EthereumWallet::from(signer);
    let provider = ProviderBuilder::new()
        .with_recommended_fillers()
        .wallet(wallet)
        .on_http(rpc_url);

    let current_chain_id = provider
        .get_chain_id()
        .await
        .context("Unable to fetch chain ID from RPC")?;
    if current_chain_id != expected_chain_id {
        anyhow::bail!(
            "Wrong chain detected: RPC returned {}, expected {}. Set EXPECTED_CHAIN_ID or update RPC_URL.",
            current_chain_id,
            expected_chain_id
        );
    }

    let state = ServerState {
        provider,
        contract_address,
        usdc_address,
        fee_collector,
        store: Arc::new(RwLock::new(initial_store)),
        chain_id: current_chain_id,
        expected_chain_id,
        store_path,
    };

    // Router
    let app = Router::new()
        .route("/health", get(health_check))
        .route("/quote", post(quote_payment))
        .route("/submit-payment", post(submit_payment))
        .route("/dashboard/:merchant", get(get_dashboard))
        .route("/cashout", post(cashout_to_bank))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    println!("Relayer listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

#[derive(Deserialize)]
struct PaymentPayload {
    user_address: Address,
    recipient: Address,
    amount: U256,
    deadline: U256,
    v: u8,
    r: FixedBytes<32>,
    s: FixedBytes<32>,
}

#[derive(Serialize)]
struct PaymentResponse {
    payment_tx_hash: String,
    settlement_tx_hash: String,
    gross_amount: String,
    fee_amount: String,
    net_amount: String,
    fee_bps: u32,
    fee_model_notes: Vec<String>,
}

#[derive(Deserialize)]
struct QuotePayload {
    amount: String,
}

#[derive(Serialize)]
struct QuoteResponse {
    gross_amount: String,
    fee_amount: String,
    net_amount: String,
    fee_bps: u32,
    fee_model_notes: Vec<String>,
}

#[derive(Serialize)]
struct DashboardResponse {
    merchant: String,
    lifetime_gross: String,
    lifetime_fees: String,
    lifetime_net: String,
    cashed_out_total: String,
    available_to_cashout: String,
    settlements: Vec<SettlementView>,
    cashouts: Vec<CashoutView>,
}

#[derive(Serialize)]
struct SettlementView {
    id: String,
    customer: String,
    gross_amount: String,
    fee_amount: String,
    net_amount: String,
    fee_bps: u32,
    payment_tx_hash: String,
    settlement_tx_hash: String,
    created_at: u64,
}

#[derive(Serialize)]
struct CashoutView {
    id: String,
    amount: String,
    created_at: u64,
    bank_account_hint: String,
    status: String,
}

#[derive(Deserialize)]
struct CashoutPayload {
    merchant: Address,
    bank_account_hint: Option<String>,
}

#[derive(Serialize)]
struct CashoutResponse {
    cashout_id: String,
    merchant: String,
    amount: String,
    status: String,
}

async fn health_check(State(state): State<ServerState>) -> impl IntoResponse {
    let store = state.store.read().await;
    (
        StatusCode::OK,
        Json(HealthResponse {
            status: "ok".to_string(),
            chain_id: state.chain_id,
            expected_chain_id: state.expected_chain_id,
            contract_address: state.contract_address.to_string(),
            usdc_address: state.usdc_address.to_string(),
            fee_collector: state.fee_collector.to_string(),
            settlement_records: store.settlements.len(),
            cashout_records: store.cashouts.len(),
        }),
    )
}

async fn submit_payment(
    State(state): State<ServerState>,
    Json(payload): Json<PaymentPayload>,
) -> impl IntoResponse {
    println!("Received payment request from: {}", payload.user_address);

    if let Err(reason) = validate_payment_payload(&payload) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse { error: reason }),
        )
            .into_response();
    }

    let gas_price = state.provider.get_gas_price().await.ok().map(U256::from);
    let quote = calculate_fee_quote(payload.amount, gas_price);
    if quote.net_amount.is_zero() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Payment amount is too low after fee calculation".to_string(),
            }),
        )
            .into_response();
    }

    // Encode the transaction data manually using the generated ABI struct
    // Some wallets return v as 0/1 while on-chain permit verification expects 27/28.
    let permit_v = match payload.v {
        0 | 1 => payload.v + 27,
        _ => payload.v,
    };

    let permit_data = IERC20::permitCall {
        owner: payload.user_address,
        spender: state.contract_address,
        value: quote.gross_amount,
        deadline: payload.deadline,
        v: permit_v,
        r: payload.r,
        s: payload.s,
    }
    .abi_encode();
    let permit_tx = TransactionRequest::default()
        .to(state.usdc_address)
        .input(permit_data.into());
    if let Err(e) = state.provider.call(&permit_tx).await {
        eprintln!("Permit preflight failed: {:?}", e);
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Permit preflight failed: {:?}", e),
            }),
        )
            .into_response();
    }

    let call_data = IGaslessPayment::processPaymentCall {
        liquidity_owner: payload.user_address,
        recipient: state.fee_collector,
        amount: quote.gross_amount,
        deadline: payload.deadline,
        v: permit_v,
        r: payload.r,
        s: payload.s,
    }
    .abi_encode();

    // Create the transaction request
    let tx = TransactionRequest::default()
        .to(state.contract_address)
        .input(call_data.into());

    // Send the transaction via the provider (which includes the signer)
    let payment_result = state.provider.send_transaction(tx).await;

    match payment_result {
        Ok(payment_tx_builder) => {
            let payment_tx_hash = payment_tx_builder.tx_hash().to_string();
            println!("Payment transaction submitted: {}", payment_tx_hash);

            let payment_receipt = match payment_tx_builder.get_receipt().await {
                Ok(receipt) => receipt,
                Err(e) => {
                    eprintln!("Payment confirmation failed: {:?}", e);
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Payment confirmation failed: {:?}", e),
                        }),
                    )
                        .into_response();
                }
            };
            if !payment_receipt.status() {
                eprintln!(
                    "Payment transaction reverted on-chain. tx_hash={}",
                    payment_tx_hash
                );
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: format!(
                            "Payment transaction reverted on-chain. tx_hash={}",
                            payment_tx_hash
                        ),
                    }),
                )
                    .into_response();
            }
            println!("Payment transaction confirmed: {}", payment_tx_hash);

            let transfer_data = IERC20::transferCall {
                to: payload.recipient,
                amount: quote.net_amount,
            }
            .abi_encode();

            let settlement_tx = TransactionRequest::default()
                .to(state.usdc_address)
                .input(transfer_data.into());

            let settlement_result = state.provider.send_transaction(settlement_tx).await;
            match settlement_result {
                Ok(settlement_tx_builder) => {
                    let settlement_tx_hash = settlement_tx_builder.tx_hash().to_string();
                    println!("Merchant settlement tx submitted: {}", settlement_tx_hash);

                    let settlement_receipt = match settlement_tx_builder.get_receipt().await {
                        Ok(receipt) => receipt,
                        Err(e) => {
                            eprintln!("Settlement confirmation failed: {:?}", e);
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(ErrorResponse {
                                    error: format!("Settlement confirmation failed: {:?}", e),
                                }),
                            )
                                .into_response();
                        }
                    };
                    if !settlement_receipt.status() {
                        eprintln!(
                            "Settlement transaction reverted on-chain. tx_hash={}",
                            settlement_tx_hash
                        );
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(ErrorResponse {
                                error: format!(
                                    "Settlement transaction reverted on-chain. tx_hash={}",
                                    settlement_tx_hash
                                ),
                            }),
                        )
                            .into_response();
                    }
                    println!("Merchant settlement tx confirmed: {}", settlement_tx_hash);

                    let mut store = state.store.write().await;
                    store.settlements.push(SettlementRecord {
                        id: Uuid::new_v4().to_string(),
                        merchant: payload.recipient,
                        customer: payload.user_address,
                        gross_amount: quote.gross_amount,
                        fee_amount: quote.fee_amount,
                        net_amount: quote.net_amount,
                        fee_bps: quote.fee_bps,
                        payment_tx_hash: payment_tx_hash.clone(),
                        settlement_tx_hash: settlement_tx_hash.clone(),
                        created_at: unix_now(),
                        fee_model_notes: quote.notes.clone(),
                    });
                    trim_history(&mut store);
                    if let Err(err) = persist_store(&state.store_path, &store) {
                        eprintln!("Failed to persist store: {err:?}");
                    }

                    (
                        StatusCode::OK,
                        Json(PaymentResponse {
                            payment_tx_hash,
                            settlement_tx_hash,
                            gross_amount: quote.gross_amount.to_string(),
                            fee_amount: quote.fee_amount.to_string(),
                            net_amount: quote.net_amount.to_string(),
                            fee_bps: quote.fee_bps,
                            fee_model_notes: quote.notes,
                        }),
                    )
                        .into_response()
                }
                Err(e) => {
                    eprintln!("Settlement transfer failed: {:?}", e);
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: format!("Settlement transfer failed: {:?}", e),
                        }),
                    )
                        .into_response()
                }
            }
        }
        Err(e) => {
            eprintln!("Failed to send transaction: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!("Transaction failed: {:?}", e),
                }),
            )
                .into_response()
        }
    }
}

async fn quote_payment(
    State(state): State<ServerState>,
    Json(payload): Json<QuotePayload>,
) -> impl IntoResponse {
    let amount = match U256::from_str(&payload.amount) {
        Ok(value) => value,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid amount format".to_string(),
                }),
            )
                .into_response();
        }
    };
    if amount.is_zero() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Amount must be greater than zero".to_string(),
            }),
        )
            .into_response();
    }

    let gas_price = state.provider.get_gas_price().await.ok().map(U256::from);
    let quote = calculate_fee_quote(amount, gas_price);

    (
        StatusCode::OK,
        Json(QuoteResponse {
            gross_amount: quote.gross_amount.to_string(),
            fee_amount: quote.fee_amount.to_string(),
            net_amount: quote.net_amount.to_string(),
            fee_bps: quote.fee_bps,
            fee_model_notes: quote.notes,
        }),
    )
        .into_response()
}

async fn get_dashboard(
    State(state): State<ServerState>,
    AxumPath(merchant): AxumPath<String>,
) -> impl IntoResponse {
    let merchant_address = match Address::from_str(&merchant) {
        Ok(addr) => addr,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid merchant address".to_string(),
                }),
            )
                .into_response();
        }
    };

    let store = state.store.read().await;
    let settlements: Vec<&SettlementRecord> = store
        .settlements
        .iter()
        .filter(|record| record.merchant == merchant_address)
        .collect();
    let cashouts: Vec<&CashoutRecord> = store
        .cashouts
        .iter()
        .filter(|record| record.merchant == merchant_address)
        .collect();

    let lifetime_gross = settlements
        .iter()
        .fold(U256::ZERO, |acc, record| acc + record.gross_amount);
    let lifetime_fees = settlements
        .iter()
        .fold(U256::ZERO, |acc, record| acc + record.fee_amount);
    let lifetime_net = settlements
        .iter()
        .fold(U256::ZERO, |acc, record| acc + record.net_amount);
    let cashed_out_total = cashouts
        .iter()
        .fold(U256::ZERO, |acc, record| acc + record.amount);
    let available_to_cashout = if lifetime_net > cashed_out_total {
        lifetime_net - cashed_out_total
    } else {
        U256::ZERO
    };

    let settlement_views = settlements
        .iter()
        .rev()
        .take(25)
        .map(|record| SettlementView {
            id: record.id.clone(),
            customer: record.customer.to_string(),
            gross_amount: record.gross_amount.to_string(),
            fee_amount: record.fee_amount.to_string(),
            net_amount: record.net_amount.to_string(),
            fee_bps: record.fee_bps,
            payment_tx_hash: record.payment_tx_hash.clone(),
            settlement_tx_hash: record.settlement_tx_hash.clone(),
            created_at: record.created_at,
        })
        .collect();

    let cashout_views = cashouts
        .iter()
        .rev()
        .take(25)
        .map(|record| CashoutView {
            id: record.id.clone(),
            amount: record.amount.to_string(),
            created_at: record.created_at,
            bank_account_hint: record.bank_account_hint.clone(),
            status: record.status.clone(),
        })
        .collect();

    (
        StatusCode::OK,
        Json(DashboardResponse {
            merchant: merchant_address.to_string(),
            lifetime_gross: lifetime_gross.to_string(),
            lifetime_fees: lifetime_fees.to_string(),
            lifetime_net: lifetime_net.to_string(),
            cashed_out_total: cashed_out_total.to_string(),
            available_to_cashout: available_to_cashout.to_string(),
            settlements: settlement_views,
            cashouts: cashout_views,
        }),
    )
        .into_response()
}

async fn cashout_to_bank(
    State(state): State<ServerState>,
    Json(payload): Json<CashoutPayload>,
) -> impl IntoResponse {
    let mut store = state.store.write().await;

    let lifetime_net = store
        .settlements
        .iter()
        .filter(|record| record.merchant == payload.merchant)
        .fold(U256::ZERO, |acc, record| acc + record.net_amount);
    let cashed_out_total = store
        .cashouts
        .iter()
        .filter(|record| record.merchant == payload.merchant)
        .fold(U256::ZERO, |acc, record| acc + record.amount);

    let available_to_cashout = if lifetime_net > cashed_out_total {
        lifetime_net - cashed_out_total
    } else {
        U256::ZERO
    };

    if available_to_cashout.is_zero() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "No available balance to cash out".to_string(),
            }),
        )
            .into_response();
    }

    let cashout = CashoutRecord {
        id: Uuid::new_v4().to_string(),
        merchant: payload.merchant,
        amount: available_to_cashout,
        created_at: unix_now(),
        bank_account_hint: payload
            .bank_account_hint
            .unwrap_or_else(|| "sim-bank-0000".to_string()),
        status: "scheduled".to_string(),
    };
    store.cashouts.push(cashout.clone());
    trim_history(&mut store);
    if let Err(err) = persist_store(&state.store_path, &store) {
        eprintln!("Failed to persist store after cashout: {err:?}");
    }

    (
        StatusCode::OK,
        Json(CashoutResponse {
            cashout_id: cashout.id,
            merchant: cashout.merchant.to_string(),
            amount: cashout.amount.to_string(),
            status: cashout.status,
        }),
    )
        .into_response()
}

fn validate_payment_payload(payload: &PaymentPayload) -> Result<(), String> {
    if payload.user_address == Address::ZERO {
        return Err("user_address cannot be zero".to_string());
    }
    if payload.recipient == Address::ZERO {
        return Err("recipient cannot be zero".to_string());
    }
    if payload.amount.is_zero() {
        return Err("amount must be greater than zero".to_string());
    }
    if payload.deadline < U256::from(unix_now()) {
        return Err("permit deadline has already expired".to_string());
    }
    if !matches!(payload.v, 0 | 1 | 27 | 28) {
        return Err("signature v must be one of: 0, 1, 27, 28".to_string());
    }
    Ok(())
}

fn trim_history(store: &mut AppStore) {
    if store.settlements.len() > MAX_HISTORY_RECORDS {
        let drop_count = store.settlements.len() - MAX_HISTORY_RECORDS;
        store.settlements.drain(0..drop_count);
    }
    if store.cashouts.len() > MAX_HISTORY_RECORDS {
        let drop_count = store.cashouts.len() - MAX_HISTORY_RECORDS;
        store.cashouts.drain(0..drop_count);
    }
}

fn load_store(path: &Path) -> anyhow::Result<AppStore> {
    if !path.exists() {
        return Ok(AppStore::default());
    }

    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed reading state file: {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(AppStore::default());
    }

    let store = serde_json::from_str::<AppStore>(&raw).unwrap_or_else(|err| {
        eprintln!(
            "State file parse failed ({}), starting with empty state",
            err
        );
        AppStore::default()
    });
    Ok(store)
}

fn persist_store(path: &Path, store: &AppStore) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create state directory: {}", parent.display())
            })?;
        }
    }

    let tmp_path = path.with_extension("tmp");
    let encoded = serde_json::to_vec_pretty(store).context("Failed to encode state file")?;
    fs::write(&tmp_path, encoded)
        .with_context(|| format!("Failed writing temp state file: {}", tmp_path.display()))?;
    fs::rename(&tmp_path, path).with_context(|| {
        format!(
            "Failed to atomically move state file from {} to {}",
            tmp_path.display(),
            path.display()
        )
    })?;
    Ok(())
}

fn calculate_fee_quote(amount: U256, gas_price_wei: Option<U256>) -> FeeQuote {
    const BPS_DENOM: u64 = 10_000;
    let mut fee_bps: u32 = 28;
    let mut notes = vec!["Base fee: 0.28%".to_string()];

    if amount <= U256::from(10_000_000u64) {
        fee_bps += 20;
        notes.push("Small-ticket surcharge (+0.20%)".to_string());
    } else if amount >= U256::from(250_000_000u64) {
        fee_bps = fee_bps.saturating_sub(8);
        notes.push("High-value discount (-0.08%)".to_string());
    }

    if let Some(gas_price) = gas_price_wei {
        if gas_price >= U256::from(300_000_000u64) {
            fee_bps += 10;
            notes.push("Network congestion adjustment (+0.10%)".to_string());
        } else if gas_price <= U256::from(30_000_000u64) {
            fee_bps = fee_bps.saturating_sub(5);
            notes.push("Low congestion discount (-0.05%)".to_string());
        }
    }

    let fee_from_bps = amount * U256::from(fee_bps) / U256::from(BPS_DENOM);
    let min_fee = U256::from(4_500u64); // 0.0045 USDC (6 decimals)
    let mut fee_amount = if fee_from_bps > min_fee {
        fee_from_bps
    } else {
        min_fee
    };

    if fee_amount >= amount {
        fee_amount = if amount > U256::ZERO {
            amount - U256::from(1u64)
        } else {
            U256::ZERO
        };
    }
    let net_amount = if amount > fee_amount {
        amount - fee_amount
    } else {
        U256::ZERO
    };

    FeeQuote {
        gross_amount: amount,
        fee_amount,
        net_amount,
        fee_bps,
        notes,
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
