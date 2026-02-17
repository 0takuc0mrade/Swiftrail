#![cfg_attr(not(feature = "export-abi"), no_main)]
extern crate alloc;

use stylus_sdk::alloy_primitives::{Address, FixedBytes, U256};
use stylus_sdk::call::Call;
use stylus_sdk::contract;
use stylus_sdk::msg;
use stylus_sdk::prelude::*;
use stylus_sdk::storage::StorageAddress;

// Define the USDC interface with permit and transferFrom
sol_interface! {
    interface IUSDC {
        function permit(address owner, address spender, uint256 value, uint256 deadline, uint8 v, bytes32 r, bytes32 s) external;
        function transferFrom(address from, address to, uint256 value) external returns (bool);
    }
}

#[storage]
#[entrypoint]
pub struct GaslessPayment {
    owner: StorageAddress,
    usdc_token_address: StorageAddress,
}

#[public]
impl GaslessPayment {
    /// Initializes the contract by setting the owner. Can only be called once.
    pub fn initialize(&mut self, token: Address) -> Result<(), Vec<u8>> {
        let current_owner = self.owner.get();
        if current_owner != Address::ZERO {
            return Err(b"Already initialized".to_vec());
        }
        self.owner.set(msg::sender());
        self.usdc_token_address.set(token);
        Ok(())
    }

    /// Sets the USDC token address. Only callable by the owner.
    pub fn set_usdc_address(&mut self, token: Address) -> Result<(), Vec<u8>> {
        if msg::sender() != self.owner.get() {
            return Err(b"Only owner".to_vec());
        }
        self.usdc_token_address.set(token);
        Ok(())
    }

    /// Fetches the USDC token address.
    pub fn get_usdc_address(&self) -> Result<Address, Vec<u8>> {
        Ok(self.usdc_token_address.get())
    }

    /// Fetches the contract owner.
    pub fn get_owner(&self) -> Result<Address, Vec<u8>> {
        Ok(self.owner.get())
    }

    /// Processes a gasless payment using EIP-2612 permit.
    pub fn process_payment(
        &mut self,
        liquidity_owner: Address,
        recipient: Address,
        amount: U256,
        deadline: U256,
        v: u8,
        r: FixedBytes<32>,
        s: FixedBytes<32>,
    ) -> Result<(), Vec<u8>> {
        let usdc_address = self.usdc_token_address.get();
        let usdc = IUSDC::new(usdc_address);
        let contract_address = contract::address();

        // 1. Call permit to approve this contract to spend tokens
        let config = Call::new_in(self);
        usdc.permit(
            config,
            liquidity_owner,
            contract_address,
            amount,
            deadline,
            v,
            r,
            s,
        )?;

        // 2. Call transferFrom to move tokens from owner to recipient
        let config = Call::new_in(self);
        let transferred = usdc.transfer_from(config, liquidity_owner, recipient, amount)?;
        if !transferred {
            return Err(b"USDC transferFrom returned false".to_vec());
        }

        Ok(())
    }
}
