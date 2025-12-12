//! Oracle integration for price feeds.
//!
//! This module implements Chainlink-style oracle integration using the
//! `latestRoundData()` interface.

use crate::types::OraclePriceData;
use frame_support::traits::Time;
use pallet_evm::{ExitReason, Runner};
use sp_core::{H160, U256};

/// Chainlink AggregatorV3 function selectors.
pub mod selectors {
	/// `latestRoundData()` selector: 0xfeaf968c
	pub const LATEST_ROUND_DATA: [u8; 4] = [0xfe, 0xaf, 0x96, 0x8c];

	/// `decimals()` selector: 0x313ce567
	pub const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];
}

/// Get price from Chainlink-style oracle.
///
/// Calls `latestRoundData()` on the oracle contract and parses the response.
///
/// # Arguments
/// * `oracle_address` - Address of the oracle contract
///
/// # Returns
/// * `Ok(U256)` - Price as U256 (with oracle decimals)
/// * `Err(())` - If oracle call fails or returns invalid data
pub fn get_oracle_price<T: crate::Config>(oracle_address: H160) -> Result<U256, ()> {
	let price_data = call_latest_round_data::<T>(oracle_address)?;

	// Validate price data
	if price_data.answer <= 0 {
		return Err(());
	}

	Ok(price_data.price_u256())
}

/// Get price data with full validation.
///
/// Returns the complete price data for advanced validation.
pub fn get_oracle_price_data<T: crate::Config>(
	oracle_address: H160,
	max_age_secs: u64,
) -> Result<OraclePriceData, ()> {
	let price_data = call_latest_round_data::<T>(oracle_address)?;

	// Get current timestamp from pallet_timestamp
	let current_timestamp = T::Timestamp::now();
	let current_timestamp_secs: u64 = current_timestamp.try_into().map_err(|_| ())?;
	let current_timestamp_secs = current_timestamp_secs / 1000; // Convert ms to s

	// Validate
	if !price_data.is_valid(max_age_secs, current_timestamp_secs) {
		return Err(());
	}

	Ok(price_data)
}

/// Call `latestRoundData()` on oracle contract.
///
/// Returns parsed OraclePriceData struct.
fn call_latest_round_data<T: crate::Config>(oracle_address: H160) -> Result<OraclePriceData, ()> {
	// Prepare calldata: just the function selector
	let calldata = selectors::LATEST_ROUND_DATA.to_vec();

	log::debug!(
		target: "evm-fee-token",
		"Oracle call: calling latestRoundData() on {:?}",
		oracle_address
	);

	// Execute call via pallet-evm Runner using bypass to avoid reentrancy
	// This is safe because Oracle calls are read-only (view calls)
	let result = T::Runner::call_bypassing_reentrancy(
		H160::zero(),   // source (system call)
		oracle_address, // target (oracle contract)
		calldata,       // input (function selector)
		100_000u64,     // gas_limit (enough for view call)
		false,          // is_transactional (view call)
		T::config(),
	);

	let result = match result {
		Err(_) => {
			log::warn!(
				target: "evm-fee-token",
				"Oracle call failed: Runner::call returned error"
			);
			return Err(());
		},
		Ok(r) => {
			log::debug!(
				target: "evm-fee-token",
				"Oracle call result: exit_reason={:?}, return_data_len={}",
				r.exit_reason, r.value.len()
			);
			r
		},
	};

	// Check for successful execution
	match result.exit_reason {
		ExitReason::Succeed(_) => {},
		ref reason => {
			log::warn!(
				target: "evm-fee-token",
				"Oracle call reverted: {:?}",
				reason
			);
			return Err(());
		},
	}

	// Parse return data
	// latestRoundData returns: (uint80, int256, uint256, uint256, uint80)
	// Total: 5 * 32 = 160 bytes
	let return_data = result.value;
	if return_data.len() < 160 {
		log::warn!(
			target: "evm-fee-token",
			"Oracle call failed: return data too short, expected 160 bytes, got {}",
			return_data.len()
		);
		return Err(());
	}

	let price_data = parse_latest_round_data(&return_data)?;

	log::debug!(
		target: "evm-fee-token",
		"Oracle price data: answer={}, updated_at={}",
		price_data.answer, price_data.updated_at
	);

	Ok(price_data)
}

/// Parse the return data from `latestRoundData()`.
///
/// Expected format (ABI encoded):
/// - uint80 roundId (32 bytes, right-aligned)
/// - int256 answer (32 bytes)
/// - uint256 startedAt (32 bytes)
/// - uint256 updatedAt (32 bytes)
/// - uint80 answeredInRound (32 bytes, right-aligned)
fn parse_latest_round_data(data: &[u8]) -> Result<OraclePriceData, ()> {
	if data.len() < 160 {
		return Err(());
	}

	// Parse roundId (uint80, bytes 0-32)
	let round_id = parse_uint80(&data[0..32])?;

	// Parse answer (int256, bytes 32-64)
	let answer = parse_int256(&data[32..64])?;

	// Parse startedAt (uint256, bytes 64-96)
	let started_at = parse_uint256_as_u64(&data[64..96])?;

	// Parse updatedAt (uint256, bytes 96-128)
	let updated_at = parse_uint256_as_u64(&data[96..128])?;

	// Parse answeredInRound (uint80, bytes 128-160)
	let answered_in_round = parse_uint80(&data[128..160])?;

	Ok(OraclePriceData { round_id, answer, started_at, updated_at, answered_in_round })
}

/// Parse uint80 from 32-byte ABI encoded data.
fn parse_uint80(data: &[u8]) -> Result<u128, ()> {
	if data.len() != 32 {
		return Err(());
	}

	// uint80 is right-aligned in 32 bytes
	// Take the last 10 bytes (80 bits)
	let mut bytes = [0u8; 16];
	bytes[6..16].copy_from_slice(&data[22..32]);

	Ok(u128::from_be_bytes(bytes))
}

/// Parse int256 from 32-byte ABI encoded data.
fn parse_int256(data: &[u8]) -> Result<i128, ()> {
	if data.len() != 32 {
		return Err(());
	}

	// For simplicity, we'll parse as i128 (sufficient for price data)
	// Check if negative (MSB set)
	let is_negative = data[0] & 0x80 != 0;

	if is_negative {
		// Handle negative numbers
		// For now, we'll return error as prices should be positive
		return Err(());
	}

	// Take lower 16 bytes for positive i128
	let mut bytes = [0u8; 16];
	bytes.copy_from_slice(&data[16..32]);

	Ok(i128::from_be_bytes(bytes))
}

/// Parse uint256 as u64 (for timestamps).
fn parse_uint256_as_u64(data: &[u8]) -> Result<u64, ()> {
	if data.len() != 32 {
		return Err(());
	}

	// Take last 8 bytes for u64
	let mut bytes = [0u8; 8];
	bytes.copy_from_slice(&data[24..32]);

	Ok(u64::from_be_bytes(bytes))
}

/// Get oracle decimals.
///
/// Calls `decimals()` on the oracle contract.
pub fn get_oracle_decimals<T: crate::Config>(oracle_address: H160) -> Result<u8, ()> {
	let calldata = selectors::DECIMALS.to_vec();

	// Use call_bypassing_reentrancy for consistency with other Oracle calls
	let result = T::Runner::call_bypassing_reentrancy(
		H160::zero(),
		oracle_address,
		calldata,
		50_000u64,
		false, // view call
		T::config(),
	)
	.map_err(|_| ())?;

	match result.exit_reason {
		ExitReason::Succeed(_) => {},
		_ => return Err(()),
	}

	let return_data = result.value;
	if return_data.len() < 32 {
		return Err(());
	}

	// Decimals is uint8, right-aligned in 32 bytes
	Ok(return_data[31])
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn test_parse_uint80() {
		// Test with value 1
		let mut data = [0u8; 32];
		data[31] = 1;
		assert_eq!(parse_uint80(&data).unwrap(), 1);

		// Test with max uint80
		let mut data = [0u8; 32];
		data[22..32].copy_from_slice(&[0xff; 10]);
		let max_uint80 = (1u128 << 80) - 1;
		assert_eq!(parse_uint80(&data).unwrap(), max_uint80);
	}

	#[test]
	fn test_parse_int256_positive() {
		// Test with value 100000000 (1 USD with 8 decimals)
		let mut data = [0u8; 32];
		data[28..32].copy_from_slice(&100000000u32.to_be_bytes());
		assert_eq!(parse_int256(&data).unwrap(), 100000000);
	}

	#[test]
	fn test_parse_uint256_as_u64() {
		// Test with timestamp
		let timestamp: u64 = 1700000000;
		let mut data = [0u8; 32];
		data[24..32].copy_from_slice(&timestamp.to_be_bytes());
		assert_eq!(parse_uint256_as_u64(&data).unwrap(), timestamp);
	}
}
