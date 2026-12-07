#![allow(missing_docs)] // Arithmetic methods are self-describing; see the module docs.

//! In-house exact arithmetic: arbitrary-precision unsigned/signed integers and
//! normalised rationals. No floating point, no external crates.
//!
//! Limbs are `u32` stored little-endian with no trailing zero limbs, so the
//! representation of every value is canonical and equality is structural.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

/// Maximum number of decimal digits accepted by [`Rational::from_decimal_str`].
pub const MAX_DECIMAL_DIGITS: usize = 512;
/// Maximum absolute decimal exponent accepted by [`Rational::from_decimal_str`].
pub const MAX_DECIMAL_EXPONENT: i64 = 512;

/// Arbitrary-precision unsigned integer.
#[derive(Clone, PartialEq, Eq, Debug, Default, Hash)]
pub struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    pub fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    pub fn from_u64(v: u64) -> Self {
        let mut r = Self {
            limbs: vec![v as u32, (v >> 32) as u32],
        };
        r.trim();
        r
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    pub fn is_one(&self) -> bool {
        self.limbs.len() == 1 && self.limbs[0] == 1
    }

    fn trim(&mut self) {
        while let Some(&0) = self.limbs.last() {
            self.limbs.pop();
        }
    }

    /// Number of significant bits (0 for zero).
    pub fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    fn bit(&self, i: usize) -> bool {
        let limb = i / 32;
        limb < self.limbs.len() && (self.limbs[limb] >> (i % 32)) & 1 == 1
    }

    /// `self = self * 2 + bit`
    fn shl1_or(&mut self, bit: bool) {
        let mut carry = bit as u32;
        for limb in self.limbs.iter_mut() {
            let next = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        let n = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = *self.limbs.get(i).unwrap_or(&0) as u64;
            let b = *other.limbs.get(i).unwrap_or(&0) as u64;
            let s = a + b + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut r = Self { limbs: out };
        r.trim();
        r
    }

    /// Subtraction. Panics if `other > self`.
    pub fn sub(&self, other: &Self) -> Self {
        assert!(*self >= *other, "BigUint subtraction underflow");
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for (i, &limb) in self.limbs.iter().enumerate() {
            let a = limb as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut d = a - b - borrow;
            if d < 0 {
                d += 1 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(d as u32);
        }
        let mut r = Self { limbs: out };
        r.trim();
        r
    }

    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let t = out[i + j] as u64 + a as u64 * b as u64 + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            let mut k = i + other.limbs.len();
            while carry != 0 {
                let t = out[k] as u64 + carry;
                out[k] = t as u32;
                carry = t >> 32;
                k += 1;
            }
        }
        let mut r = Self { limbs: out };
        r.trim();
        r
    }

    /// Quotient and remainder. Panics if `d` is zero.
    pub fn divrem(&self, d: &Self) -> (Self, Self) {
        assert!(!d.is_zero(), "BigUint division by zero");
        let mut q = Self {
            limbs: vec![0u32; self.limbs.len()],
        };
        let mut r = Self::zero();
        for i in (0..self.bit_len()).rev() {
            r.shl1_or(self.bit(i));
            if r >= *d {
                r = r.sub(d);
                q.limbs[i / 32] |= 1 << (i % 32);
            }
        }
        q.trim();
        (q, r)
    }

    pub fn gcd(a: &Self, b: &Self) -> Self {
        let mut a = a.clone();
        let mut b = b.clone();
        while !b.is_zero() {
            let r = a.divrem(&b).1;
            a = b;
            b = r;
        }
        a
    }

    pub fn pow10(exp: usize) -> Self {
        let ten = Self::from_u64(10);
        let mut r = Self::one();
        for _ in 0..exp {
            r = r.mul(&ten);
        }
        r
    }

    pub fn one() -> Self {
        Self::from_u64(1)
    }

    /// Returns `Some(v)` if the value fits in a `u64`.
    pub fn to_u64(&self) -> Option<u64> {
        match self.limbs.len() {
            0 => Some(0),
            1 => Some(self.limbs[0] as u64),
            2 => Some(self.limbs[0] as u64 | (self.limbs[1] as u64) << 32),
            _ => None,
        }
    }

    fn to_decimal(&self) -> String {
        if self.is_zero() {
            return String::from("0");
        }
        const CHUNK: u64 = 1_000_000_000;
        let chunk = Self::from_u64(CHUNK);
        let mut parts: Vec<u64> = Vec::new();
        let mut cur = self.clone();
        while !cur.is_zero() {
            let (q, r) = cur.divrem(&chunk);
            parts.push(r.to_u64().unwrap_or(0));
            cur = q;
        }
        let mut s = String::new();
        for (i, p) in parts.iter().rev().enumerate() {
            if i == 0 {
                s.push_str(&alloc::format!("{}", p));
            } else {
                s.push_str(&alloc::format!("{:09}", p));
            }
        }
        s
    }
}

impl Ord for BigUint {
    fn cmp(&self, other: &Self) -> Ordering {
        self.limbs
            .len()
            .cmp(&other.limbs.len())
            .then_with(|| self.limbs.iter().rev().cmp(other.limbs.iter().rev()))
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Arbitrary-precision signed integer (sign + magnitude; zero is never negative).
#[derive(Clone, PartialEq, Eq, Debug, Default, Hash)]
pub struct BigInt {
    neg: bool,
    mag: BigUint,
}

impl BigInt {
    fn make(neg: bool, mag: BigUint) -> Self {
        let neg = neg && !mag.is_zero();
        Self { neg, mag }
    }

    pub fn zero() -> Self {
        Self::make(false, BigUint::zero())
    }

    pub fn from_i64(v: i64) -> Self {
        Self::make(v < 0, BigUint::from_u64(v.unsigned_abs()))
    }

    pub fn from_biguint(mag: BigUint) -> Self {
        Self::make(false, mag)
    }

    pub fn is_zero(&self) -> bool {
        self.mag.is_zero()
    }

    pub fn is_negative(&self) -> bool {
        self.neg
    }

    pub fn magnitude(&self) -> &BigUint {
        &self.mag
    }

    pub fn neg(&self) -> Self {
        Self::make(!self.neg, self.mag.clone())
    }

    pub fn add(&self, other: &Self) -> Self {
        if self.neg == other.neg {
            return Self::make(self.neg, self.mag.add(&other.mag));
        }
        match self.mag.cmp(&other.mag) {
            Ordering::Equal => Self::zero(),
            Ordering::Greater => Self::make(self.neg, self.mag.sub(&other.mag)),
            Ordering::Less => Self::make(other.neg, other.mag.sub(&self.mag)),
        }
    }

    pub fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Self) -> Self {
        Self::make(self.neg != other.neg, self.mag.mul(&other.mag))
    }

    /// Multiplies by a non-negative magnitude (used for denominators).
    fn mul_mag(&self, m: &BigUint) -> Self {
        Self::make(self.neg, self.mag.mul(m))
    }
}

impl Ord for BigInt {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.neg, other.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => self.mag.cmp(&other.mag),
            (true, true) => other.mag.cmp(&self.mag),
        }
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Exact rational number, always stored normalised: `gcd(|num|, den) == 1`
/// and `den > 0`. Zero is `0/1`.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Rational {
    num: BigInt,
    den: BigUint,
}

impl Default for Rational {
    fn default() -> Self {
        Self::zero()
    }
}

impl Rational {
    /// Builds `num / den` in normalised form. Panics if `den` is zero.
    pub fn new(num: BigInt, den: BigUint) -> Self {
        assert!(!den.is_zero(), "Rational with zero denominator");
        let g = BigUint::gcd(num.magnitude(), &den);
        if g.is_one() {
            return Self { num, den };
        }
        let n = num.magnitude().divrem(&g).0;
        let d = den.divrem(&g).0;
        Self {
            num: BigInt::make(num.neg, n),
            den: d,
        }
    }

    pub fn from_i64(v: i64) -> Self {
        Self {
            num: BigInt::from_i64(v),
            den: BigUint::one(),
        }
    }

    pub fn zero() -> Self {
        Self::from_i64(0)
    }

    pub fn one() -> Self {
        Self::from_i64(1)
    }

    pub fn numerator(&self) -> &BigInt {
        &self.num
    }

    pub fn denominator(&self) -> &BigUint {
        &self.den
    }

    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    /// True iff the value equals 1.
    pub fn is_one(&self) -> bool {
        self.den.is_one() && self.num == BigInt::from_i64(1)
    }

    /// -1, 0 or 1.
    pub fn signum(&self) -> i8 {
        if self.num.is_zero() {
            0
        } else if self.num.is_negative() {
            -1
        } else {
            1
        }
    }

    /// Parses an exact decimal literal such as `-0.95`, `12`, `1.5e-3`, `+7E2`.
    /// Returns `None` for anything else, or when the literal exceeds
    /// [`MAX_DECIMAL_DIGITS`] or [`MAX_DECIMAL_EXPONENT`].
    pub fn from_decimal_str(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        let mut i = 0;
        let mut neg = false;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            neg = b[i] == b'-';
            i += 1;
        }
        let mut mant = BigUint::zero();
        let ten = BigUint::from_u64(10);
        let mut digits = 0usize;
        let mut frac_digits: i64 = 0;
        let mut seen_dot = false;
        let mut any_digit = false;
        while i < b.len() {
            match b[i] {
                b'0'..=b'9' => {
                    digits += 1;
                    if digits > MAX_DECIMAL_DIGITS {
                        return None;
                    }
                    any_digit = true;
                    mant = mant.mul(&ten).add(&BigUint::from_u64((b[i] - b'0') as u64));
                    if seen_dot {
                        frac_digits += 1;
                    }
                }
                b'.' if !seen_dot => seen_dot = true,
                _ => break,
            }
            i += 1;
        }
        if !any_digit {
            return None;
        }
        let mut exp: i64 = 0;
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            let mut eneg = false;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                eneg = b[i] == b'-';
                i += 1;
            }
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                exp = exp.checked_mul(10)?.checked_add((b[i] - b'0') as i64)?;
                if exp > MAX_DECIMAL_EXPONENT {
                    return None;
                }
                i += 1;
            }
            if i == start {
                return None;
            }
            if eneg {
                exp = -exp;
            }
        }
        if i != b.len() {
            return None;
        }
        let scale = exp - frac_digits;
        if scale.abs() > MAX_DECIMAL_EXPONENT {
            return None;
        }
        let value = if scale >= 0 {
            Self::new(
                BigInt::make(neg, mant.mul(&BigUint::pow10(scale as usize))),
                BigUint::one(),
            )
        } else {
            Self::new(BigInt::make(neg, mant), BigUint::pow10((-scale) as usize))
        };
        Some(value)
    }

    pub fn neg(&self) -> Self {
        Self {
            num: self.num.neg(),
            den: self.den.clone(),
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        let num = self
            .num
            .mul_mag(&other.den)
            .add(&other.num.mul_mag(&self.den));
        Self::new(num, self.den.mul(&other.den))
    }

    pub fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Self) -> Self {
        Self::new(self.num.mul(&other.num), self.den.mul(&other.den))
    }

    /// Multiplicative inverse, or `None` for zero.
    pub fn recip(&self) -> Option<Self> {
        if self.is_zero() {
            return None;
        }
        let mag = self.num.magnitude().clone();
        let num = BigInt::make(self.num.is_negative(), self.den.clone());
        Some(Self::new(num, mag))
    }

    /// Exact quotient. Panics if `other` is zero.
    pub fn div(&self, other: &Self) -> Self {
        let inv = other.recip().expect("Rational division by zero");
        self.mul(&inv)
    }

    /// Decimal rendering when the value has a terminating decimal expansion
    /// (denominator only has factors 2 and 5). `None` otherwise.
    pub fn to_decimal_string(&self) -> Option<String> {
        let mut d = self.den.clone();
        let two = BigUint::from_u64(2);
        let five = BigUint::from_u64(5);
        let (mut t2, mut t5) = (0usize, 0usize);
        loop {
            let (q, r) = d.divrem(&two);
            if !r.is_zero() {
                break;
            }
            d = q;
            t2 += 1;
        }
        loop {
            let (q, r) = d.divrem(&five);
            if !r.is_zero() {
                break;
            }
            d = q;
            t5 += 1;
        }
        if !d.is_one() {
            return None;
        }
        let k = t2.max(t5);
        let scaled = self
            .num
            .mul_mag(&BigUint::pow10(k))
            .magnitude()
            .divrem(&self.den)
            .0
            .to_decimal();
        let mut digits = scaled;
        if k == 0 {
            // integer value
        } else {
            while digits.len() <= k {
                digits.insert(0, '0');
            }
            digits.insert(digits.len() - k, '.');
        }
        Some(if self.num.is_negative() {
            alloc::format!("-{}", digits)
        } else {
            digits
        })
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        // Denominators are positive, so cross-multiplication preserves order.
        let lhs = self.num.mul_mag(&other.den);
        let rhs = other.num.mul_mag(&self.den);
        lhs.cmp(&rhs)
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.neg {
            write!(f, "-")?;
        }
        write!(f, "{}", self.mag.to_decimal())
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den.is_one() {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den.to_decimal())
        }
    }
}
