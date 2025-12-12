// SPDX-License-Identifier: Apache-2.0
pragma solidity ^0.8.0;

/**
 * @title IEVMFeeToken
 * @dev Interface for the EVM Fee Token precompile
 * @notice Precompile address: 0x0000000000000000000000000000000000000810
 *
 * This precompile allows users to:
 * - Set their preferred ERC20 token for gas fee payment
 * - Query fee estimates in different tokens
 * - Check accepted tokens and their configurations
 */
interface IEVMFeeToken {
    // ========================================================================
    // Events
    // ========================================================================

    /**
     * @dev Emitted when a user sets or clears their fee token preference
     * @param user The user's address
     * @param token The fee token address (zero address means native token)
     */
    event UserFeeTokenSet(address indexed user, address token);

    // ========================================================================
    // User Functions
    // ========================================================================

    /**
     * @notice Set the caller's preferred fee token
     * @dev User must first approve the treasury address to spend their tokens
     * @param token The ERC20 token address to use for fee payment
     *
     * Requirements:
     * - Token must be in the accepted tokens list
     * - Token must be enabled
     * - User should have approved treasury for token spending
     */
    function setUserFeeToken(address token) external;

    /**
     * @notice Clear the caller's fee token preference (use native BFC)
     */
    function clearUserFeeToken() external;

    // ========================================================================
    // View Functions
    // ========================================================================

    /**
     * @notice Get a user's current fee token preference
     * @param user The user address to query
     * @return The fee token address (zero address means native token)
     */
    function getUserFeeToken(address user) external view returns (address);

    /**
     * @notice Estimate the fee amount in a specific token
     * @param token The ERC20 token address
     * @param gasAmount The gas amount to estimate for
     * @return The estimated fee in token units
     */
    function estimateFeeInToken(address token, uint256 gasAmount) external view returns (uint256);

    /**
     * @notice Check if a token is accepted for fee payment
     * @param token The token address to check
     * @return True if the token is accepted and enabled
     */
    function isAcceptedToken(address token) external view returns (bool);

    /**
     * @notice Get the configuration for a fee token
     * @param token The token address to query
     * @return enabled Whether the token is enabled
     * @return oracle The oracle contract address for price feeds
     * @return decimals The token's decimals
     * @return minFeeAmount Minimum fee amount in token units
     */
    function getTokenConfig(address token)
    external
    view
    returns (
        bool enabled,
        address oracle,
        uint8 decimals,
        uint128 minFeeAmount
    );

    /**
     * @notice Get the current oracle price for a token
     * @param token The token address
     * @return The price (token per native, with oracle decimals)
     */
    function getTokenPrice(address token) external view returns (uint256);

    /**
     * @notice Get the native token fee for a given gas amount
     * @param gasAmount The gas amount
     * @return The fee in native token (wei)
     */
    function getNativeFee(uint256 gasAmount) external view returns (uint256);
}

/**
 * @title FeeTokenHelper
 * @dev Helper library for interacting with the EVM Fee Token precompile
 */
library FeeTokenHelper {
    /// @dev The precompile address
    IEVMFeeToken constant FEE_TOKEN = IEVMFeeToken(0x0000000000000000000000000000000000000810);

    /**
     * @notice Setup a token for fee payment
     * @param token The ERC20 token to use
     * @param treasury The treasury address to approve
     */
    function setupFeeToken(IERC20 token, address treasury) internal {
        // Approve treasury to spend tokens
        token.approve(treasury, type(uint256).max);

        // Set as fee token
        FEE_TOKEN.setUserFeeToken(address(token));
    }

    /**
     * @notice Get fee estimate with fallback
     * @param token The token to estimate for
     * @param gasAmount The gas amount
     * @return tokenFee The fee in token units
     * @return nativeFee The fee in native units
     */
    function estimateFeeWithFallback(address token, uint256 gasAmount)
    internal
    view
    returns (uint256 tokenFee, uint256 nativeFee)
    {
        nativeFee = FEE_TOKEN.getNativeFee(gasAmount);

        if (FEE_TOKEN.isAcceptedToken(token)) {
            tokenFee = FEE_TOKEN.estimateFeeInToken(token, gasAmount);
        } else {
            tokenFee = 0;
        }
    }
}

/**
 * @title IERC20
 * @dev Minimal ERC20 interface for approvals
 */
interface IERC20 {
    function approve(address spender, uint256 amount) external returns (bool);

    function allowance(address owner, address spender) external view returns (uint256);

    function balanceOf(address account) external view returns (uint256);
}

/**
 * @title Example: FeeTokenUser
 * @dev Example contract showing how to use the EVM Fee Token system
 */
contract FeeTokenUserExample {
    IEVMFeeToken constant FEE_TOKEN = IEVMFeeToken(0x0000000000000000000000000000000000000810);

    // Replace with actual addresses
    address public immutable treasury;
    IERC20 public immutable paymentToken;

    constructor(address _treasury, address _paymentToken) {
        treasury = _treasury;
        paymentToken = IERC20(_paymentToken);
    }

    /**
     * @notice One-time setup to enable ERC20 fee payment
     * @dev Must be called before transactions can use ERC20 for fees
     */
    function enableTokenFeePayment() external {
        // Step 1: Approve treasury to spend tokens
        // Use max approval for convenience (or specify exact amounts)
        paymentToken.approve(treasury, type(uint256).max);

        // Step 2: Set as preferred fee token
        FEE_TOKEN.setUserFeeToken(address(paymentToken));
    }

    /**
     * @notice Check if setup is complete
     */
    function isSetupComplete() external view returns (bool) {
        // Check approval
        uint256 allowance = paymentToken.allowance(address(this), treasury);
        if (allowance == 0) return false;

        // Check fee token preference
        address currentFeeToken = FEE_TOKEN.getUserFeeToken(address(this));
        return currentFeeToken == address(paymentToken);
    }

    /**
     * @notice Estimate fee for a transaction
     */
    function estimateFee(uint256 gasAmount) external view returns (uint256) {
        return FEE_TOKEN.estimateFeeInToken(address(paymentToken), gasAmount);
    }

    /**
     * @notice Switch back to native token for fees
     */
    function useNativeTokenForFees() external {
        FEE_TOKEN.clearUserFeeToken();
    }
}
