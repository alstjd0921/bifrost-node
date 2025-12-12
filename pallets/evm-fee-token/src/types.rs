//! Type definitions for the EVM Fee Token pallet.

use parity_scale_codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
use sp_core::{H160, U256};

/// Configuration for an accepted fee token.
#[derive(Clone, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen, Debug, PartialEq, Eq)]
pub struct FeeTokenConfig {
	/// Whether the token is currently enabled for fee payment.
	pub enabled: bool,

	/// Oracle contract address (Chainlink-style latestRoundData interface).
	pub oracle_address: H160,

	/// Token decimals (e.g., 6 for USDC, 18 for most tokens).
	pub decimals: u8,

	/// Minimum fee amount in token's smallest unit.
	/// Transactions below this threshold will fail.
	pub min_fee_amount: u128,

	/// Maximum allowed price age in seconds from oracle.
	/// If oracle data is older than this, fee payment will fail.
	pub max_price_age_secs: u64,
}

impl Default for FeeTokenConfig {
	fn default() -> Self {
		Self {
			enabled: true,
			oracle_address: H160::zero(),
			decimals: 18,
			min_fee_amount: 0,
			max_price_age_secs: 3600, // 1 hour
		}
	}
}

/// Information about a fee payment.
#[derive(Clone, Encode, Decode, TypeInfo, Debug, PartialEq, Eq)]
pub enum FeePaymentInfo {
	/// Fee paid in native token (BFC).
	Native {
		/// Amount withdrawn in native token.
		amount: U256,
	},
	/// Fee paid in ERC20 token.
	ERC20 {
		/// ERC20 token address.
		token: H160,
		/// Amount withdrawn in token.
		amount: U256,
		/// Equivalent amount in native token (for accounting).
		native_equivalent: U256,
	},
	/// No fee was charged.
	None,
}

impl Default for FeePaymentInfo {
	fn default() -> Self {
		Self::None
	}
}

impl FeePaymentInfo {
	/// Create a new native fee payment info.
	pub fn native(amount: U256) -> Self {
		if amount.is_zero() {
			Self::None
		} else {
			Self::Native { amount }
		}
	}

	/// Create a new ERC20 fee payment info.
	pub fn erc20(token: H160, amount: U256, native_equivalent: U256) -> Self {
		if amount.is_zero() {
			Self::None
		} else {
			Self::ERC20 { token, amount, native_equivalent }
		}
	}

	/// Check if this is an ERC20 payment.
	pub fn is_erc20(&self) -> bool {
		matches!(self, Self::ERC20 { .. })
	}

	/// Check if no fee was charged.
	pub fn is_none(&self) -> bool {
		matches!(self, Self::None)
	}

	/// Get the token address if this is an ERC20 payment.
	pub fn token(&self) -> Option<H160> {
		match self {
			Self::ERC20 { token, .. } => Some(*token),
			_ => None,
		}
	}

	/// Get the amount paid.
	pub fn amount(&self) -> U256 {
		match self {
			Self::Native { amount } => *amount,
			Self::ERC20 { amount, .. } => *amount,
			Self::None => U256::zero(),
		}
	}
}

/// Oracle price data from Chainlink-style oracle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OraclePriceData {
	/// Round ID from oracle.
	pub round_id: u128,
	/// Price answer (typically with 8 or 18 decimals).
	pub answer: i128,
	/// Timestamp when the round started.
	pub started_at: u64,
	/// Timestamp when the answer was computed.
	pub updated_at: u64,
	/// Round ID in which the answer was computed.
	pub answered_in_round: u128,
}

impl OraclePriceData {
	/// Check if the price data is valid and not stale.
	pub fn is_valid(&self, max_age_secs: u64, current_timestamp: u64) -> bool {
		// Answer must be positive
		if self.answer <= 0 {
			return false;
		}

		// Check staleness
		if current_timestamp.saturating_sub(self.updated_at) > max_age_secs {
			return false;
		}

		// Round should be answered
		if self.answered_in_round < self.round_id as u128 {
			return false;
		}

		true
	}

	/// Get the price as U256 (absolute value).
	pub fn price_u256(&self) -> U256 {
		U256::from(self.answer.unsigned_abs())
	}
}

/// Result of fee estimation.
#[derive(Clone, Encode, Decode, TypeInfo, Debug, PartialEq, Eq)]
pub struct FeeEstimate {
	/// Estimated fee in native token.
	pub native_fee: U256,
	/// Estimated fee in ERC20 token (if applicable).
	pub token_fee: Option<U256>,
	/// Token address (if ERC20).
	pub token: Option<H160>,
	/// Current token price used for conversion.
	pub token_price: Option<U256>,
}
