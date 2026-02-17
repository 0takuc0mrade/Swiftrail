use alloy_primitives::{Address, FixedBytes, U256};
use serde::{Deserialize, Serialize};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::window;

const ARBITRUM_SEPOLIA_CHAIN_ID_HEX: &str = "0x66eee";

#[wasm_bindgen]
pub struct ArbitrumCheckout {
    relayer_url: String,
    contract_address: String,
    usdc_address: String,
}

#[derive(Serialize, Deserialize)]
struct PermitParams {
    user_address: Address,
    recipient: Address,
    amount: U256,
    deadline: U256,
    v: u8,
    r: FixedBytes<32>,
    s: FixedBytes<32>,
}

#[wasm_bindgen]
impl ArbitrumCheckout {
    #[wasm_bindgen(constructor)]
    pub fn new(relayer_url: String, contract_address: String, usdc_address: String) -> Self {
        console_error_panic_hook::set_once();
        Self {
            relayer_url,
            contract_address,
            usdc_address,
        }
    }

    /// Connects the user's wallet and returns their address.
    pub async fn connect_wallet(&self) -> Result<JsValue, JsValue> {
        let window = window().ok_or("No window found")?;
        let ethereum = js_sys::Reflect::get(&window, &JsValue::from_str("ethereum"))
            .map_err(|_| "No ethereum object found")?;

        if ethereum.is_undefined() {
            return Err(JsValue::from_str(
                "MetaMask not installed. Please install MetaMask to continue.",
            ));
        }

        // Request account access
        let params = js_sys::Array::new();
        let request_obj = js_sys::Object::new();
        js_sys::Reflect::set(
            &request_obj,
            &JsValue::from_str("method"),
            &JsValue::from_str("eth_requestAccounts"),
        )?;
        js_sys::Reflect::set(&request_obj, &JsValue::from_str("params"), &params)?;

        let request_fn = js_sys::Reflect::get(&ethereum, &JsValue::from_str("request"))?
            .dyn_into::<js_sys::Function>()?;
        let promise = request_fn.call1(&ethereum, &request_obj)?;
        let accounts = JsFuture::from(js_sys::Promise::from(promise)).await?;

        let accounts_array = js_sys::Array::from(&accounts);
        if accounts_array.length() == 0 {
            return Err(JsValue::from_str(
                "No accounts found. Please unlock MetaMask.",
            ));
        }

        self.ensure_correct_network(&ethereum).await?;

        Ok(accounts_array.get(0))
    }

    async fn ensure_correct_network(&self, ethereum: &JsValue) -> Result<(), JsValue> {
        let request_fn = js_sys::Reflect::get(ethereum, &JsValue::from_str("request"))?
            .dyn_into::<js_sys::Function>()?;

        let chain_request = js_sys::Object::new();
        js_sys::Reflect::set(
            &chain_request,
            &JsValue::from_str("method"),
            &JsValue::from_str("eth_chainId"),
        )?;
        let chain_promise = request_fn.call1(ethereum, &chain_request)?;
        let chain_value = JsFuture::from(js_sys::Promise::from(chain_promise)).await?;
        let chain_id = chain_value.as_string().unwrap_or_default().to_lowercase();
        if chain_id == ARBITRUM_SEPOLIA_CHAIN_ID_HEX {
            return Ok(());
        }

        let switch_params = js_sys::Array::new();
        let switch_target = js_sys::Object::new();
        js_sys::Reflect::set(
            &switch_target,
            &JsValue::from_str("chainId"),
            &JsValue::from_str(ARBITRUM_SEPOLIA_CHAIN_ID_HEX),
        )?;
        switch_params.push(&switch_target);

        let switch_request = js_sys::Object::new();
        js_sys::Reflect::set(
            &switch_request,
            &JsValue::from_str("method"),
            &JsValue::from_str("wallet_switchEthereumChain"),
        )?;
        js_sys::Reflect::set(
            &switch_request,
            &JsValue::from_str("params"),
            &switch_params,
        )?;

        let switch_promise = request_fn.call1(ethereum, &switch_request)?;
        JsFuture::from(js_sys::Promise::from(switch_promise))
            .await
            .map_err(|_| {
                JsValue::from_str("Please switch MetaMask to Arbitrum Sepolia (chainId 421614).")
            })?;

        Ok(())
    }

    async fn eth_call_hex(&self, to: &str, data: &str) -> Result<String, JsValue> {
        let window = window().ok_or("No window found")?;
        let ethereum = js_sys::Reflect::get(&window, &JsValue::from_str("ethereum"))
            .map_err(|_| "No ethereum object")?;

        let call_obj = js_sys::Object::new();
        js_sys::Reflect::set(
            &call_obj,
            &JsValue::from_str("to"),
            &JsValue::from_str(to),
        )?;
        js_sys::Reflect::set(
            &call_obj,
            &JsValue::from_str("data"),
            &JsValue::from_str(data),
        )?;

        let params = js_sys::Array::new();
        params.push(&call_obj);
        params.push(&JsValue::from_str("latest"));

        let request_obj = js_sys::Object::new();
        js_sys::Reflect::set(
            &request_obj,
            &JsValue::from_str("method"),
            &JsValue::from_str("eth_call"),
        )?;
        js_sys::Reflect::set(&request_obj, &JsValue::from_str("params"), &params)?;

        let request_fn = js_sys::Reflect::get(&ethereum, &JsValue::from_str("request"))?
            .dyn_into::<js_sys::Function>()?;
        let promise = request_fn.call1(&ethereum, &request_obj)?;
        let result = JsFuture::from(js_sys::Promise::from(promise)).await?;

        let hex_str = result.as_string().ok_or("eth_call result not a string")?;
        Ok(hex_str)
    }

    fn decode_abi_string(return_data_hex: &str) -> Option<String> {
        let hex = return_data_hex.strip_prefix("0x").unwrap_or(return_data_hex);
        if hex.len() < 128 {
            return None;
        }

        let offset = usize::from_str_radix(&hex[0..64], 16).ok()?;
        let length_index = offset.checked_mul(2)?;
        if hex.len() < length_index + 64 {
            return None;
        }

        let byte_length = usize::from_str_radix(&hex[length_index..length_index + 64], 16).ok()?;
        let string_start = length_index + 64;
        let string_end = string_start.checked_add(byte_length.checked_mul(2)?)?;
        if hex.len() < string_end {
            return None;
        }

        let payload_hex = &hex[string_start..string_end];
        if payload_hex.is_empty() {
            return None;
        }

        let bytes = hex::decode(payload_hex).ok()?;
        String::from_utf8(bytes).ok()
    }

    async fn get_permit_domain(&self) -> (String, String) {
        let mut name = "USD Coin".to_string();
        let mut version = "2".to_string();

        if let Ok(raw_name) = self.eth_call_hex(&self.usdc_address, "0x06fdde03").await {
            if let Some(decoded_name) = Self::decode_abi_string(&raw_name) {
                if !decoded_name.is_empty() {
                    name = decoded_name;
                }
            }
        }

        if let Ok(raw_version) = self.eth_call_hex(&self.usdc_address, "0x54fd4d50").await {
            if let Some(decoded_version) = Self::decode_abi_string(&raw_version) {
                if !decoded_version.is_empty() {
                    version = decoded_version;
                }
            }
        }

        (name, version)
    }

    /// Fetches the current permit nonce for a user from the USDC contract.
    async fn get_nonce(&self, user_address: &str) -> Result<String, JsValue> {
        // Encode nonces(address) call: keccak256("nonces(address)")[:4] = 0x7ecebe00
        // + left-padded address (32 bytes)
        let addr_clean = user_address.strip_prefix("0x").unwrap_or(user_address);
        let data = format!("0x7ecebe00{:0>64}", addr_clean);
        let hex_str = self.eth_call_hex(&self.usdc_address, &data).await?;
        let hex_clean = hex_str.strip_prefix("0x").unwrap_or(&hex_str);
        if hex_clean.is_empty() {
            return Err(JsValue::from_str("USDC nonce call returned empty data."));
        }
        let nonce =
            U256::from_str_radix(hex_clean, 16).map_err(|_| JsValue::from_str("Failed to parse nonce"))?;
        Ok(nonce.to_string())
    }

    /// Initiates the checkout process: connects wallet, signs a permit, and sends to relayer.
    pub async fn checkout(
        &self,
        user_address_str: String,
        recipient_str: String,
        amount_str: String,
    ) -> Result<JsValue, JsValue> {
        let user: Address = user_address_str
            .parse()
            .map_err(|e| JsValue::from_str(&format!("Invalid user address: {}", e)))?;
        let recipient: Address = recipient_str
            .parse()
            .map_err(|e| JsValue::from_str(&format!("Invalid recipient address: {}", e)))?;
        let amount: U256 = amount_str
            .parse()
            .map_err(|e| JsValue::from_str(&format!("Invalid amount: {}", e)))?;

        // Use Unix timestamp deadline: 1 hour from now
        // We get the current time via js_sys::Date
        let now_ms = js_sys::Date::now() as u64; // milliseconds
        let deadline_secs = (now_ms / 1000) + 3600; // 1 hour from now
        let deadline = U256::from(deadline_secs);

        // Fetch on-chain nonce for this user
        let nonce = self.get_nonce(&user_address_str).await?;
        let (domain_name, domain_version) = self.get_permit_domain().await;

        // 1. Construct EIP-712 Typed Data for USDC Permit
        let typed_data = json!({
            "types": {
                "EIP712Domain": [
                    { "name": "name", "type": "string" },
                    { "name": "version", "type": "string" },
                    { "name": "chainId", "type": "uint256" },
                    { "name": "verifyingContract", "type": "address" }
                ],
                "Permit": [
                    { "name": "owner", "type": "address" },
                    { "name": "spender", "type": "address" },
                    { "name": "value", "type": "uint256" },
                    { "name": "nonce", "type": "uint256" },
                    { "name": "deadline", "type": "uint256" }
                ]
            },
            "primaryType": "Permit",
            "domain": {
                "name": domain_name,
                "version": domain_version,
                "chainId": 421614,
                "verifyingContract": self.usdc_address
            },
            "message": {
                "owner": user_address_str,
                "spender": self.contract_address,
                "value": amount.to_string(),
                "nonce": nonce,
                "deadline": deadline.to_string()
            }
        });

        // 2. Request Signature via MetaMask
        let window = window().ok_or("No window found")?;
        let ethereum = js_sys::Reflect::get(&window, &JsValue::from_str("ethereum"))
            .map_err(|_| "No ethereum object found")?;

        if ethereum.is_undefined() {
            return Err(JsValue::from_str("MetaMask not installed"));
        }

        let params = js_sys::Array::new();
        params.push(&JsValue::from_str(&user_address_str));
        params.push(&JsValue::from_str(&typed_data.to_string()));

        let request_obj = js_sys::Object::new();
        js_sys::Reflect::set(
            &request_obj,
            &JsValue::from_str("method"),
            &JsValue::from_str("eth_signTypedData_v4"),
        )?;
        js_sys::Reflect::set(&request_obj, &JsValue::from_str("params"), &params)?;

        let promise = js_sys::Reflect::get(&ethereum, &JsValue::from_str("request"))?
            .dyn_into::<js_sys::Function>()?
            .call1(&ethereum, &request_obj)?;

        let signature_val = JsFuture::from(js_sys::Promise::from(promise)).await?;
        let signature_str = signature_val
            .as_string()
            .ok_or("Signature must be a string")?;

        // 3. Parse Signature (r, s, v)
        let sig_bytes = hex::decode(signature_str.strip_prefix("0x").unwrap_or(&signature_str))
            .map_err(|_| "Invalid hex signature")?;

        if sig_bytes.len() != 65 {
            return Err(JsValue::from_str("Invalid signature length"));
        }

        let r = FixedBytes::<32>::from_slice(&sig_bytes[0..32]);
        let s = FixedBytes::<32>::from_slice(&sig_bytes[32..64]);
        let v = sig_bytes[64];

        // 4. Submit to Relayer
        let client = reqwest::Client::new();
        let payload = PermitParams {
            user_address: user,
            recipient,
            amount,
            deadline,
            v,
            r,
            s,
        };

        let res = client
            .post(&format!("{}/submit-payment", self.relayer_url))
            .json(&payload)
            .send()
            .await
            .map_err(|e| JsValue::from_str(&format!("Relayer request failed: {}", e)))?;

        let status = res.status();
        let text = res.text().await.map_err(|_| "Failed to read response")?;
        if !status.is_success() {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(error) = value.get("error").and_then(|val| val.as_str()) {
                    return Err(JsValue::from_str(error));
                }
            }
            return Err(JsValue::from_str(&text));
        }

        Ok(JsValue::from_str(&text))
    }
}
