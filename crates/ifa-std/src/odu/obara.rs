//! # Ọ̀bàrà Domain (1000)
//!
//! The Expander - Mathematical Operations (Add/Mul)
//!
//! Handles addition, multiplication, power, and positive math operations.

use crate::impl_odu_domain;
use ifa_vm::error::{IfaError, IfaResult};

/// Ọ̀bàrà - The Expander (Math Add/Mul)
pub struct Obara;

impl_odu_domain!(Obara, "Ọ̀bàrà", "1000", "The Expander - Math Add/Mul");

impl Obara {
    /// Add two numbers (fikun)
    pub fn fikun(&self, a: f64, b: f64) -> f64 {
        a + b
    }

    /// Exact decimal addition
    pub fn fikun_odidi(&self, a: i64, b: i64, _scale: u32) -> IfaResult<i64> {
        a.checked_add(b)
            .ok_or_else(|| IfaError::Overflow(format!("{} + {} overflows", a, b)))
    }

    /// Exact decimal addition (with rounding signature)
    pub fn fikun_rounded(
        &self,
        a: i64,
        b: i64,
        scale: u32,
        _mode: crate::odu::oturupon::RoundingMode,
    ) -> IfaResult<i64> {
        self.fikun_odidi(a, b, scale)
    }

    /// Multiply (ìsọdìpúpọ̀)
    pub fn isodipupo(&self, a: f64, b: f64) -> f64 {
        a * b
    }

    /// Exact decimal multiplication
    pub fn isodipupo_odidi(&self, a: i64, b: i64, scale: u32) -> IfaResult<i64> {
        let prod = (a as i128) * (b as i128);
        let divisor = 10_i128.checked_pow(scale).ok_or_else(|| {
            IfaError::Overflow("Decimal multiplication scale overflows i128".into())
        })?;
        crate::odu::oturupon::round_div(prod, divisor, crate::odu::oturupon::RoundingMode::HalfEven)
    }

    /// Power (agbára)
    pub fn agbara(&self, base: f64, exp: f64) -> f64 {
        base.powf(exp)
    }

    /// Square root (gbòǹgbò)
    pub fn gbongbo(&self, x: f64) -> f64 {
        x.sqrt()
    }

    /// Absolute value
    pub fn abs(&self, x: f64) -> f64 {
        x.abs()
    }

    /// Sum of list (àpapọ̀)
    pub fn apapo(&self, items: &[f64]) -> f64 {
        items.iter().sum()
    }

    /// Floor (ilé)
    pub fn ile(&self, x: f64) -> f64 {
        x.floor()
    }

    /// Ceiling (orúlé)
    pub fn orule(&self, x: f64) -> f64 {
        x.ceil()
    }

    /// Round (yíká)
    pub fn yika(&self, x: f64, decimals: i32) -> f64 {
        let factor = 10_f64.powi(decimals);
        (x * factor).round() / factor
    }

    /// Modulo (ìyọkù)
    pub fn iyoku(&self, a: f64, b: f64) -> f64 {
        a % b
    }

    // Trigonometry
    pub fn sin(&self, x: f64) -> f64 {
        x.sin()
    }
    pub fn cos(&self, x: f64) -> f64 {
        x.cos()
    }
    pub fn tan(&self, x: f64) -> f64 {
        x.tan()
    }
    pub fn asin(&self, x: f64) -> f64 {
        x.asin()
    }
    pub fn acos(&self, x: f64) -> f64 {
        x.acos()
    }
    pub fn atan(&self, x: f64) -> f64 {
        x.atan()
    }

    // Logarithms
    pub fn log(&self, x: f64) -> f64 {
        x.ln()
    }
    pub fn log10(&self, x: f64) -> f64 {
        x.log10()
    }
    pub fn exp(&self, x: f64) -> f64 {
        x.exp()
    }

    // Statistics
    pub fn aropin(&self, items: &[f64]) -> f64 {
        if items.is_empty() {
            return 0.0;
        }
        items.iter().sum::<f64>() / items.len() as f64
    }

    pub fn nla_julo(&self, items: &[f64]) -> f64 {
        items.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
    }

    pub fn kere_julo(&self, items: &[f64]) -> f64 {
        items.iter().cloned().fold(f64::INFINITY, f64::min)
    }

    // Constants
    pub fn pi(&self) -> f64 {
        std::f64::consts::PI
    }
    pub fn e(&self) -> f64 {
        std::f64::consts::E
    }

    // Arbitrary-precision integer arithmetic (BigInt over decimal strings)
    pub fn big_add(&self, a: &str, b: &str) -> IfaResult<String> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        Ok(ba.add(&bb).to_decimal_string())
    }

    pub fn big_sub(&self, a: &str, b: &str) -> IfaResult<String> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        Ok(ba.sub(&bb).to_decimal_string())
    }

    pub fn big_mul(&self, a: &str, b: &str) -> IfaResult<String> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        Ok(ba.mul(&bb).to_decimal_string())
    }

    pub fn big_cmp(&self, a: &str, b: &str) -> IfaResult<i64> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        Ok(match ba.cmp_val(&bb) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })
    }

    pub fn big_div(&self, a: &str, b: &str) -> IfaResult<String> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        let (q, _) = ba.div_rem(&bb)?;
        Ok(q.to_decimal_string())
    }

    pub fn big_rem(&self, a: &str, b: &str) -> IfaResult<String> {
        let ba = BigIntDec::parse(a)?;
        let bb = BigIntDec::parse(b)?;
        let (_, r) = ba.div_rem(&bb)?;
        Ok(r.to_decimal_string())
    }

    pub fn big_abs(&self, a: &str) -> IfaResult<String> {
        let mut ba = BigIntDec::parse(a)?;
        ba.neg = false;
        Ok(ba.to_decimal_string())
    }

    pub fn big_pow(&self, base: &str, exp: u32) -> IfaResult<String> {
        if exp > 100_000 {
            return Err(IfaError::ArgumentError(
                "big_pow exponent exceeds 100000 limit".into(),
            ));
        }
        let ba = BigIntDec::parse(base)?;
        Ok(ba.pow_u32(exp).to_decimal_string())
    }
}

const BIGINT_BASE: u64 = 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct BigIntDec {
    neg: bool,
    limbs: Vec<u32>, // little-endian base 10^9
}

impl BigIntDec {
    fn zero() -> Self {
        Self {
            neg: false,
            limbs: Vec::new(),
        }
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
        if self.limbs.is_empty() {
            self.neg = false;
        }
    }

    fn parse(raw: &str) -> IfaResult<Self> {
        let s = raw.trim();
        if s.is_empty() {
            return Err(IfaError::ArgumentError("Empty BigInt string".into()));
        }
        let (neg, digits) = if let Some(rest) = s.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = s.strip_prefix('+') {
            (false, rest)
        } else {
            (false, s)
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(IfaError::ArgumentError(format!("Invalid BigInt: '{raw}'")));
        }
        let mut limbs = Vec::new();
        let mut i = digits.len();
        while i > 0 {
            let start = i.saturating_sub(9);
            let chunk: u32 = digits[start..i]
                .parse()
                .map_err(|_| IfaError::ArgumentError(format!("Invalid BigInt: '{raw}'")))?;
            limbs.push(chunk);
            i = start;
        }
        let mut out = Self { neg, limbs };
        out.normalize();
        Ok(out)
    }

    fn to_decimal_string(&self) -> String {
        if self.limbs.is_empty() {
            return "0".to_string();
        }
        let mut s = String::new();
        if self.neg {
            s.push('-');
        }
        let mut iter = self.limbs.iter().rev();
        if let Some(first) = iter.next() {
            s.push_str(&first.to_string());
        }
        for limb in iter {
            s.push_str(&format!("{:09}", limb));
        }
        s
    }

    fn cmp_abs(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
        if a.len() != b.len() {
            return a.len().cmp(&b.len());
        }
        for (x, y) in a.iter().rev().zip(b.iter().rev()) {
            if x != y {
                return x.cmp(y);
            }
        }
        std::cmp::Ordering::Equal
    }

    fn add_abs(a: &[u32], b: &[u32]) -> Vec<u32> {
        let len = a.len().max(b.len());
        let mut out = Vec::with_capacity(len + 1);
        let mut carry = 0u64;
        for i in 0..len {
            let av = *a.get(i).unwrap_or(&0) as u64;
            let bv = *b.get(i).unwrap_or(&0) as u64;
            let sum = av + bv + carry;
            out.push((sum % BIGINT_BASE) as u32);
            carry = sum / BIGINT_BASE;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        out
    }

    // Precondition: |a| >= |b|
    fn sub_abs(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(a.len());
        let mut borrow = 0i64;
        for (i, &limb_a) in a.iter().enumerate() {
            let av = limb_a as i64;
            let bv = *b.get(i).unwrap_or(&0) as i64;
            let mut diff = av - bv - borrow;
            if diff < 0 {
                diff += BIGINT_BASE as i64;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(diff as u32);
        }
        out
    }

    fn add(&self, other: &Self) -> Self {
        if self.neg == other.neg {
            let mut res = Self {
                neg: self.neg,
                limbs: Self::add_abs(&self.limbs, &other.limbs),
            };
            res.normalize();
            res
        } else {
            match Self::cmp_abs(&self.limbs, &other.limbs) {
                std::cmp::Ordering::Equal => Self::zero(),
                std::cmp::Ordering::Greater => {
                    let mut res = Self {
                        neg: self.neg,
                        limbs: Self::sub_abs(&self.limbs, &other.limbs),
                    };
                    res.normalize();
                    res
                }
                std::cmp::Ordering::Less => {
                    let mut res = Self {
                        neg: other.neg,
                        limbs: Self::sub_abs(&other.limbs, &self.limbs),
                    };
                    res.normalize();
                    res
                }
            }
        }
    }

    fn sub(&self, other: &Self) -> Self {
        let mut neg_other = other.clone();
        if !neg_other.limbs.is_empty() {
            neg_other.neg = !neg_other.neg;
        }
        self.add(&neg_other)
    }

    fn mul(&self, other: &Self) -> Self {
        if self.limbs.is_empty() || other.limbs.is_empty() {
            return Self::zero();
        }
        let mut out = vec![0u64; self.limbs.len() + other.limbs.len()];
        for (i, &av) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &bv) in other.limbs.iter().enumerate() {
                let prod = (av as u64) * (bv as u64) + out[i + j] + carry;
                out[i + j] = prod % BIGINT_BASE;
                carry = prod / BIGINT_BASE;
            }
            out[i + other.limbs.len()] += carry;
        }
        let mut res = Self {
            neg: self.neg ^ other.neg,
            limbs: out.into_iter().map(|v| v as u32).collect(),
        };
        res.normalize();
        res
    }

    fn cmp_val(&self, other: &Self) -> std::cmp::Ordering {
        match (self.neg, other.neg) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => Self::cmp_abs(&self.limbs, &other.limbs),
            (true, true) => Self::cmp_abs(&other.limbs, &self.limbs),
        }
    }

    fn mul_u32(a: &[u32], k: u32) -> Vec<u32> {
        if a.is_empty() || k == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(a.len() + 1);
        let mut carry = 0u64;
        for &av in a {
            let prod = (av as u64) * (k as u64) + carry;
            out.push((prod % BIGINT_BASE) as u32);
            carry = prod / BIGINT_BASE;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        while out.last() == Some(&0) {
            out.pop();
        }
        out
    }

    fn div_rem(&self, other: &Self) -> IfaResult<(Self, Self)> {
        if other.limbs.is_empty() {
            return Err(IfaError::DivisionByZero(
                "BigInt division by zero".to_string(),
            ));
        }
        if Self::cmp_abs(&self.limbs, &other.limbs) == std::cmp::Ordering::Less {
            return Ok((Self::zero(), self.clone()));
        }
        let mut quot_be = Vec::with_capacity(self.limbs.len());
        let mut rem_limbs: Vec<u32> = Vec::new();
        for &limb in self.limbs.iter().rev() {
            rem_limbs.insert(0, limb);
            while rem_limbs.last() == Some(&0) {
                rem_limbs.pop();
            }
            if Self::cmp_abs(&rem_limbs, &other.limbs) == std::cmp::Ordering::Less {
                quot_be.push(0);
                continue;
            }
            let mut lo = 1u64;
            let mut hi = BIGINT_BASE - 1;
            let mut best = 0u64;
            while lo <= hi {
                let mid = lo + (hi - lo) / 2;
                let prod = Self::mul_u32(&other.limbs, mid as u32);
                if Self::cmp_abs(&prod, &rem_limbs) != std::cmp::Ordering::Greater {
                    best = mid;
                    lo = mid + 1;
                } else {
                    hi = mid - 1;
                }
            }
            let sub_term = Self::mul_u32(&other.limbs, best as u32);
            rem_limbs = Self::sub_abs(&rem_limbs, &sub_term);
            quot_be.push(best as u32);
        }
        quot_be.reverse();
        let mut quot = Self {
            neg: self.neg ^ other.neg,
            limbs: quot_be,
        };
        quot.normalize();
        let mut rem = Self {
            neg: self.neg,
            limbs: rem_limbs,
        };
        rem.normalize();
        Ok((quot, rem))
    }

    fn pow_u32(&self, mut exp: u32) -> Self {
        let mut base = self.clone();
        let mut acc = Self {
            neg: false,
            limbs: vec![1],
        };
        while exp > 0 {
            if exp & 1 == 1 {
                acc = acc.mul(&base);
            }
            exp >>= 1;
            if exp > 0 {
                base = base.mul(&base);
            }
        }
        acc.normalize();
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_math() {
        let obara = Obara;
        assert_eq!(obara.fikun(5.0, 3.0), 8.0);
        assert_eq!(obara.isodipupo(4.0, 3.0), 12.0);
        assert_eq!(obara.agbara(2.0, 3.0), 8.0);
    }

    #[test]
    fn test_decimal_math() {
        let obara = Obara;

        // addition
        let res1 = obara.fikun_odidi(100, 200, 2).unwrap();
        assert_eq!(res1, 300);

        // overflow
        assert!(obara.fikun_odidi(i64::MAX, 1, 2).is_err());

        // multiplication: 1.50 * 2.00 scaled to 2 decimal places = 150 * 200 = 30000 -> /100 = 300 -> 3.00
        let res2 = obara.isodipupo_odidi(150, 200, 2).unwrap();
        assert_eq!(res2, 300);

        // multiplication banker's rounding: 1.25 * 2 = 2.50. Scale 1: 12 * 20 = 240 / 10 = 24 -> 2.4. Wait.
        // let's do: 15 * 15 = 225. Scale 1: 225 / 10 = 22.5. banker's rounding rounds 22.5 to 22.
        let res3 = obara.isodipupo_odidi(15, 15, 1).unwrap();
        assert_eq!(res3, 22);
    }

    #[test]
    fn test_statistics() {
        let obara = Obara;
        let items = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(obara.apapo(&items), 15.0);
        assert_eq!(obara.aropin(&items), 3.0);
        assert_eq!(obara.nla_julo(&items), 5.0);
        assert_eq!(obara.kere_julo(&items), 1.0);
    }

    #[test]
    fn test_bigint() {
        let obara = Obara;
        assert_eq!(
            obara.big_add("99999999999999999999999999", "1").unwrap(),
            "100000000000000000000000000"
        );
        assert_eq!(
            obara.big_sub("100000000000000000000", "2").unwrap(),
            "99999999999999999998"
        );
        assert_eq!(
            obara
                .big_mul("12345678901234567890", "98765432109876543210")
                .unwrap(),
            "1219326311370217952237463801111263526900"
        );
        assert_eq!(obara.big_cmp("-500", "1").unwrap(), -1);
        assert_eq!(
            obara
                .big_div(
                    "1219326311370217952237463801111263526900",
                    "98765432109876543210"
                )
                .unwrap(),
            "12345678901234567890"
        );
        assert_eq!(obara.big_div("-10000000000", "3").unwrap(), "-3333333333");
        assert_eq!(obara.big_rem("-10000000000", "3").unwrap(), "-1");
        assert_eq!(
            obara.big_abs("-99999999999999999999").unwrap(),
            "99999999999999999999"
        );
        assert_eq!(
            obara.big_pow("2", 100).unwrap(),
            "1267650600228229401496703205376"
        );
        assert!(obara.big_div("123", "0").is_err());
        assert!(obara.big_rem("123", "0").is_err());
    }
}
