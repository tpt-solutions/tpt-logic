use tpt_logic_ast::{BigInt, BigUint, Rational};

fn lcg(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state
}

fn two64() -> BigUint {
    BigUint::from_u64(u64::MAX).add(&BigUint::one())
}

fn big(v: u128) -> BigUint {
    BigUint::from_u64((v >> 64) as u64)
        .mul(&two64())
        .add(&BigUint::from_u64(v as u64))
}

fn r(s: &str) -> Rational {
    Rational::from_decimal_str(s).unwrap_or_else(|| panic!("bad literal {s}"))
}

fn q(num: i64, den: u64) -> Rational {
    Rational::new(BigInt::from_i64(num), BigUint::from_u64(den))
}

#[test]
fn biguint_matches_u128_on_random_values() {
    let mut s = 42u64;
    for _ in 0..2000 {
        let a = ((lcg(&mut s) as u128) << 64 | lcg(&mut s) as u128) >> 2; // < 2^126
        let b = ((lcg(&mut s) as u128) << 64 | lcg(&mut s) as u128) >> 2;
        let (ba, bb) = (big(a), big(b));
        assert_eq!(ba.add(&bb), big(a + b));
        let (hi, lo) = if a >= b { (&ba, &bb) } else { (&bb, &ba) };
        assert_eq!(hi.sub(lo), big(a.max(b) - a.min(b)));
        let x = (lcg(&mut s) >> 33) as u128; // < 2^31
        let y = (lcg(&mut s) >> 33) as u128;
        assert_eq!(big(x).mul(&big(y)), big(x * y));
        let d = ((lcg(&mut s) as u128) << 1 | 1) >> 1;
        let (quot, rem) = ba.divrem(&big(d));
        assert_eq!(quot, big(a / d));
        assert_eq!(rem, big(a % d));
    }
}

#[test]
fn large_value_identities() {
    let p = BigUint::pow10(200);
    let one = BigUint::one();
    let lhs = p.add(&one).mul(&p.sub(&one));
    assert_eq!(lhs, BigUint::pow10(400).sub(&one));
    let (quot, rem) = BigUint::pow10(300).divrem(&BigUint::pow10(150));
    assert_eq!(quot, BigUint::pow10(150));
    assert!(rem.is_zero());
    assert_eq!(
        BigUint::gcd(&BigUint::pow10(100), &BigUint::pow10(60)),
        BigUint::pow10(60)
    );
}

#[test]
fn bigint_signed_arithmetic() {
    let a = BigInt::from_i64(-7);
    let b = BigInt::from_i64(3);
    assert_eq!(a.add(&b), BigInt::from_i64(-4));
    assert_eq!(a.sub(&b), BigInt::from_i64(-10));
    assert_eq!(a.mul(&b), BigInt::from_i64(-21));
    assert_eq!(a.add(&a.neg()), BigInt::zero());
    assert!(
        !BigInt::zero().neg().is_negative(),
        "zero is never negative"
    );
    assert!(BigInt::from_i64(-1) < BigInt::zero());
}

#[test]
fn rational_normalisation_and_arithmetic() {
    assert_eq!(q(2, 4), q(1, 2));
    assert_eq!(q(-3, 6), q(-1, 2));
    assert_eq!(q(3, 6), q(1, 2));
    assert_eq!(q(0, 9), Rational::zero());
    assert_eq!(q(1, 2).add(&q(1, 3)), q(5, 6));
    assert_eq!(q(1, 2).sub(&q(1, 2)), Rational::zero());
    assert_eq!(q(2, 3).mul(&q(-3, 4)), q(-1, 2));
    assert!(q(1, 3) < q(1, 2));
    assert!(q(-1, 2) < q(-1, 3));
}

#[test]
fn decimal_literals_are_exact() {
    assert_eq!(r("0.95"), q(19, 20));
    assert_eq!(r("-0.94"), q(-47, 50));
    assert_eq!(r("1.5e-3"), q(3, 2000));
    assert_eq!(r("+7E2"), Rational::from_i64(700));
    assert_eq!(r("2.50"), q(5, 2));
    assert_eq!(r("0.1").add(&r("0.2")), r("0.3"));
}

#[test]
fn malformed_decimal_literals_are_rejected() {
    for bad in [
        "", ".", "-", "1.2.3", "abc", "1e", "1e+", "0x10", " 1", "1 ",
    ] {
        assert!(
            Rational::from_decimal_str(bad).is_none(),
            "accepted {bad:?}"
        );
    }
    assert!(Rational::from_decimal_str("1e100000").is_none());
    let long = "1".repeat(600);
    assert!(Rational::from_decimal_str(&long).is_none());
}

#[test]
fn decimal_rendering_and_display() {
    assert_eq!(q(19, 20).to_decimal_string().as_deref(), Some("0.95"));
    assert_eq!(q(-47, 50).to_decimal_string().as_deref(), Some("-0.94"));
    assert_eq!(q(1, 3).to_decimal_string(), None);
    assert_eq!(
        Rational::from_i64(-12).to_decimal_string().as_deref(),
        Some("-12")
    );
    assert_eq!(q(1, 3).to_string(), "1/3");
    assert_eq!(Rational::from_i64(5).to_string(), "5");
}

#[test]
fn rational_division_and_reciprocal() {
    assert_eq!(q(1, 2).div(&q(1, 4)), Rational::from_i64(2));
    assert_eq!(q(-3, 4).div(&q(3, 8)), Rational::from_i64(-2));
    assert_eq!(q(3, 4).recip(), Some(q(4, 3)));
    assert_eq!(q(-3, 4).recip(), Some(q(-4, 3)));
    assert_eq!(Rational::zero().recip(), None);
}
