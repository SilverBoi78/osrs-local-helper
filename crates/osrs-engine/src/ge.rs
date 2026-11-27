//! Grand Exchange tax.

use serde::{Deserialize, Serialize};

/// The GE sales tax. These are settings, not constants, because Jagex has
/// changed them before. Defaults: 2% of the sale price, rounded down, capped
/// at 5M per item. Rounding down means items under 50 gp pay nothing.
///
/// Not handled yet: the list of fully exempt items (bonds, some low level tools).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeTax {
    /// Tax rate in basis points (200 = 2%).
    pub rate_bp: u64,
    /// Maximum tax per item, in gp.
    pub cap: u64,
}

impl Default for GeTax {
    fn default() -> Self {
        Self {
            rate_bp: 200,
            cap: 5_000_000,
        }
    }
}

impl GeTax {
    pub fn tax_on(&self, price: u64) -> u64 {
        (price.saturating_mul(self.rate_bp) / 10_000).min(self.cap)
    }

    /// Profit from buying at `buy` and selling at `sell`, after tax.
    pub fn margin(&self, buy: u64, sell: u64) -> i64 {
        sell as i64 - self.tax_on(sell) as i64 - buy as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tax_rounds_down_and_caps() {
        let tax = GeTax::default();
        assert_eq!(tax.tax_on(49), 0);
        assert_eq!(tax.tax_on(50), 1);
        assert_eq!(tax.tax_on(1_000_000), 20_000);
        assert_eq!(tax.tax_on(2_000_000_000), 5_000_000);
        assert_eq!(tax.margin(1_000, 1_100), 78);
    }
}
