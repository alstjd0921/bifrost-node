//! ERC20 token interaction via pallet-evm Runner.
//!
//! This module provides functions to interact with ERC20 contracts
//! from within the Substrate runtime using pallet-evm's Runner::call.

use frame_support::traits::Get;
use pallet_evm::{ExitReason, Runner};
use sp_core::{H160, U256};
use sp_std::vec::Vec;

/// ERC20 function selectors.
pub mod selectors {
	/// `transfer(address,uint256)` selector: 0xa9059cbb
	pub const TRANSFER: [u8; 4] = [0xa9, 0x05, 0x9c, 0xbb];

	/// `transferFrom(address,address,uint256)` selector: 0x23b872dd
	pub const TRANSFER_FROM: [u8; 4] = [0x23, 0xb8, 0x72, 0xdd];

	/// `balanceOf(address)` selector: 0x70a08231
	pub const BALANCE_OF: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];

	/// `allowance(address,address)` selector: 0xdd62ed3e
	pub const ALLOWANCE: [u8; 4] = [0xdd, 0x62, 0xed, 0x3e];

	/// `approve(address,uint256)` selector: 0x095ea7b3
	pub const APPROVE: [u8; 4] = [0x09, 0x5e, 0xa7, 0xb3];
}

/// Execute ERC20 `transferFrom(from, to, amount)`.
///
/// This is the primary function for fee payment - transfers tokens
/// from the user to the treasury.
///
/// # Arguments
/// * `from` - Address to transfer tokens from (user)
/// * `token` - ERC20 token contract address
/// * `to` - Address to transfer tokens to (treasury)
/// * `amount` - Amount of tokens to transfer
///
/// # Requirements
/// * User must have approved the system to spend their tokens
/// * User must have sufficient token balance
pub fn transfer_from<T: crate::Config>(
	from: H160,
	token: H160,
	to: H160,
	amount: U256,
) -> Result<(), ()> {
	if amount.is_zero() {
		return Ok(());
	}

	// Encode calldata: transferFrom(address from, address to, uint256 amount)
	let calldata = encode_transfer_from(from, to, amount);

	// Execute call via pallet-evm Runner
	// Treasury is msg.sender, pulling tokens from user
	// User must have approved Treasury to spend their tokens
	let treasury = T::TreasuryAddress::get();

	log::debug!(
		target: "evm-fee-token",
		"transfer_from: from={:?}, to={:?}, token={:?}, amount={}, treasury(msg.sender)={:?}",
		from, treasury, token, amount, treasury
	);

	// Use call_bypassing_reentrancy to avoid reentrancy protection
	// This is safe because this is called during fee payment processing
	let result = T::Runner::call_bypassing_reentrancy(
		treasury,                                // source (msg.sender = treasury)
		token,                                   // target (ERC20 contract)
		calldata,                                // input
		T::ERC20TransferGasLimit::get(),         // gas_limit
		true,                                    // is_transactional = true (persist state changes)
		T::config(),
	);

	let result = match result {
		Ok(r) => {
			log::debug!(
				target: "evm-fee-token",
				"transfer_from: Runner::call succeeded, exit_reason={:?}, return_data={:?}",
				r.exit_reason, r.value
			);
			r
		},
		Err(e) => {
			log::warn!(
				target: "evm-fee-token",
				"transfer_from: Runner::call failed ({:?})",
				e.error.into()
			);
			return Err(());
		}
	};

	// Check execution result
	match result.exit_reason {
		ExitReason::Succeed(_) => {
			// Check return value - ERC20 returns true on success
			if !check_bool_return(&result.value) {
				log::warn!(
					target: "evm-fee-token",
					"transfer_from: ERC20 returned false or invalid data: {:?}",
					result.value
				);
				return Err(());
			}
			log::debug!(target: "evm-fee-token", "transfer_from: SUCCESS");
			Ok(())
		},
		ref reason => {
			log::warn!(
				target: "evm-fee-token",
				"transfer_from: EVM execution failed with reason: {:?}",
				reason
			);
			Err(())
		},
	}
}

/// Execute ERC20 `transfer(to, amount)`.
///
/// Used for refunds - transfers tokens from treasury back to user.
///
/// # Note
/// This function transfers FROM the treasury address.
/// The treasury must hold the tokens.
pub fn transfer<T: crate::Config>(
	token: H160,
	to: H160,
	amount: U256,
) -> Result<(), ()> {
	if amount.is_zero() {
		return Ok(());
	}

	// Encode calldata: transfer(address to, uint256 amount)
	let calldata = encode_transfer(to, amount);

	// Execute from treasury address using bypass to avoid reentrancy
	let result = T::Runner::call_bypassing_reentrancy(
		T::TreasuryAddress::get(),               // source (treasury)
		token,                                   // target (ERC20 contract)
		calldata,                                // input
		T::ERC20TransferGasLimit::get(),         // gas_limit
		true,                                    // is_transactional = true (persist state changes)
		T::config(),
	)
	.map_err(|_| ())?;

	match result.exit_reason {
		ExitReason::Succeed(_) => {
			if !check_bool_return(&result.value) {
				return Err(());
			}
			Ok(())
		},
		_ => Err(()),
	}
}

/// Get ERC20 balance of an address.
pub fn balance_of<T: crate::Config>(token: H160, account: H160) -> Result<U256, ()> {
	let calldata = encode_balance_of(account);

	let result = T::Runner::call(
		H160::zero(),                            // source (view call)
		token,                                   // target
		calldata,                                // input
		U256::zero(),                            // value
		50_000u64,                               // gas_limit
		None,
		None,
		None,
		Vec::new(),
		Vec::new(),
		false,
		false,
		None,
		None,
		T::config(),
	)
	.map_err(|_| ())?;

	match result.exit_reason {
		ExitReason::Succeed(_) => {
			parse_uint256(&result.value)
		},
		_ => Err(()),
	}
}

/// Get ERC20 allowance.
pub fn allowance<T: crate::Config>(
	token: H160,
	owner: H160,
	spender: H160,
) -> Result<U256, ()> {
	let calldata = encode_allowance(owner, spender);

	let result = T::Runner::call(
		H160::zero(),
		token,
		calldata,
		U256::zero(),
		50_000u64,
		None,
		None,
		None,
		Vec::new(),
		Vec::new(),
		false,
		false,
		None,
		None,
		T::config(),
	)
	.map_err(|_| ())?;

	match result.exit_reason {
		ExitReason::Succeed(_) => {
			parse_uint256(&result.value)
		},
		_ => Err(()),
	}
}

// ============================================================================
// ABI Encoding Functions
// ============================================================================

/// Encode `transferFrom(address from, address to, uint256 amount)` calldata.
fn encode_transfer_from(from: H160, to: H160, amount: U256) -> Vec<u8> {
	let mut calldata = Vec::with_capacity(4 + 32 * 3);

	// Function selector
	calldata.extend_from_slice(&selectors::TRANSFER_FROM);

	// from address (32 bytes, left-padded with zeros)
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(from.as_bytes());

	// to address (32 bytes, left-padded with zeros)
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(to.as_bytes());

	// amount (32 bytes) - U256 is big-endian encoded
	let amount_bytes: [u8; 32] = amount.to_big_endian();
	calldata.extend_from_slice(&amount_bytes);

	calldata
}

/// Encode `transfer(address to, uint256 amount)` calldata.
fn encode_transfer(to: H160, amount: U256) -> Vec<u8> {
	let mut calldata = Vec::with_capacity(4 + 32 * 2);

	// Function selector
	calldata.extend_from_slice(&selectors::TRANSFER);

	// to address (32 bytes, left-padded)
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(to.as_bytes());

	// amount (32 bytes) - U256 is big-endian encoded
	let amount_bytes: [u8; 32] = amount.to_big_endian();
	calldata.extend_from_slice(&amount_bytes);

	calldata
}

/// Encode `balanceOf(address account)` calldata.
fn encode_balance_of(account: H160) -> Vec<u8> {
	let mut calldata = Vec::with_capacity(4 + 32);

	calldata.extend_from_slice(&selectors::BALANCE_OF);
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(account.as_bytes());

	calldata
}

/// Encode `allowance(address owner, address spender)` calldata.
fn encode_allowance(owner: H160, spender: H160) -> Vec<u8> {
	let mut calldata = Vec::with_capacity(4 + 32 * 2);

	calldata.extend_from_slice(&selectors::ALLOWANCE);
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(owner.as_bytes());
	calldata.extend_from_slice(&[0u8; 12]);
	calldata.extend_from_slice(spender.as_bytes());

	calldata
}

// ============================================================================
// ABI Decoding Functions
// ============================================================================

/// Check if ERC20 call returned true.
///
/// ERC20 functions return a boolean. Some implementations return empty
/// data on success, so we treat empty data as success.
fn check_bool_return(data: &[u8]) -> bool {
	if data.is_empty() {
		// Some ERC20 tokens don't return anything on success (like USDT)
		return true;
	}

	if data.len() < 32 {
		return false;
	}

	// Check if last byte is 1 (true) or all zeros except last byte
	data[31] == 1 && data[0..31].iter().all(|&b| b == 0)
}

/// Parse uint256 return value.
fn parse_uint256(data: &[u8]) -> Result<U256, ()> {
	if data.len() < 32 {
		return Err(());
	}

	Ok(U256::from_big_endian(&data[0..32]))
}

