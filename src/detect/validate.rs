//! Checksum and format validation for the built-in detectors.
//!
//! Every function here takes the candidate as found in the text (already
//! stripped of separators where noted) and answers one question: is this a
//! well-formed value of that type? None of them allocate on the hot path
//! except the IBAN check.

/// Turkish national ID number (T.C. kimlik no): 11 digits, the first is not
/// zero, digit 10 and digit 11 are check digits.
pub fn tckn(digits: &str) -> bool {
    let d: Vec<i32> = match ascii_digits(digits, 11) {
        Some(d) => d,
        None => return false,
    };
    if d[0] == 0 {
        return false;
    }
    let odd = d[0] + d[2] + d[4] + d[6] + d[8];
    let even = d[1] + d[3] + d[5] + d[7];
    let c10 = (odd * 7 - even).rem_euclid(10);
    if c10 != d[9] {
        return false;
    }
    let c11 = d[..10].iter().sum::<i32>() % 10;
    c11 == d[10]
}

/// Turkish tax number (vergi kimlik no, VKN): 10 digits, the last one is a
/// check digit computed from the first nine.
pub fn vkn(digits: &str) -> bool {
    let d: Vec<i32> = match ascii_digits(digits, 10) {
        Some(d) => d,
        None => return false,
    };
    let mut sum = 0;
    for (i, &digit) in d[..9].iter().enumerate() {
        let tmp = (digit + 10 - (i as i32 + 1)) % 10;
        if tmp == 9 {
            sum += 9;
        } else {
            sum += (tmp * (1 << (9 - i))) % 9;
        }
    }
    (10 - sum % 10) % 10 == d[9]
}

/// Luhn (mod 10) check over a string of ASCII digits.
pub fn luhn(digits: &str) -> bool {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut sum = 0u32;
    for (i, b) in digits.bytes().rev().enumerate() {
        let mut v = (b - b'0') as u32;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum.is_multiple_of(10)
}

/// Payment card: 13 to 19 digits, a known issuer prefix with a length that
/// issuer uses, and a valid Luhn check digit.
pub fn card(digits: &str) -> bool {
    let len = digits.len();
    if !(13..=19).contains(&len) || !luhn(digits) {
        return false;
    }
    let p = |n: usize| -> u32 { digits[..n].parse().unwrap_or(0) };
    match digits.as_bytes()[0] {
        // Visa
        b'4' => matches!(len, 13 | 16 | 19),
        // Mastercard (2221-2720), Mir (2200-2204)
        b'2' => {
            (len == 16 && (2221..=2720).contains(&p(4)))
                || (len == 16 && (2200..=2204).contains(&p(4)))
        }
        // American Express, Diners Club, JCB
        b'3' => {
            (len == 15 && matches!(p(2), 34 | 37))
                || ((14..=19).contains(&len)
                    && ((300..=305).contains(&p(3)) || matches!(p(2), 36 | 38 | 39)))
                || ((16..=19).contains(&len) && (3528..=3589).contains(&p(4)))
        }
        // Mastercard (51-55), Maestro (50, 56-58)
        b'5' => {
            (len == 16 && (51..=55).contains(&p(2))) || (p(2) == 50 || (56..=58).contains(&p(2)))
        }
        // Discover, UnionPay, Maestro (6x)
        b'6' => true,
        // Troy (Turkey)
        b'9' => len == 16 && p(4) == 9792,
        _ => false,
    }
}

/// IBAN: known country, the registered length for that country and a valid
/// mod-97 check. `compact` must already be stripped of spaces.
pub fn iban(compact: &str) -> bool {
    let bytes = compact.as_bytes();
    if bytes.len() < 15 || bytes.len() > 34 {
        return false;
    }
    let country = match std::str::from_utf8(&bytes[..2]) {
        Ok(c) => c.to_ascii_uppercase(),
        Err(_) => return false,
    };
    match iban_length(&country) {
        Some(len) if len == bytes.len() => {}
        _ => return false,
    }
    if !bytes[2].is_ascii_digit() || !bytes[3].is_ascii_digit() {
        return false;
    }
    if !bytes.iter().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let mut rem: u32 = 0;
    for &b in bytes[4..].iter().chain(bytes[..4].iter()) {
        let b = b.to_ascii_uppercase();
        if b.is_ascii_digit() {
            rem = (rem * 10 + (b - b'0') as u32) % 97;
        } else {
            let v = (b - b'A') as u32 + 10;
            rem = (rem * 100 + v) % 97;
        }
    }
    rem == 1
}

/// Registered IBAN length per country (ISO 13616 registry).
pub fn iban_length(country: &str) -> Option<usize> {
    const TABLE: &[(&str, usize)] = &[
        ("AD", 24),
        ("AE", 23),
        ("AL", 28),
        ("AT", 20),
        ("AZ", 28),
        ("BA", 20),
        ("BE", 16),
        ("BG", 22),
        ("BH", 22),
        ("BR", 29),
        ("BY", 28),
        ("CH", 21),
        ("CR", 22),
        ("CY", 28),
        ("CZ", 24),
        ("DE", 22),
        ("DK", 18),
        ("DO", 28),
        ("EE", 20),
        ("EG", 29),
        ("ES", 24),
        ("FI", 18),
        ("FO", 18),
        ("FR", 27),
        ("GB", 22),
        ("GE", 22),
        ("GI", 23),
        ("GL", 18),
        ("GR", 27),
        ("GT", 28),
        ("HR", 21),
        ("HU", 28),
        ("IE", 22),
        ("IL", 23),
        ("IQ", 23),
        ("IS", 26),
        ("IT", 27),
        ("JO", 30),
        ("KW", 30),
        ("KZ", 20),
        ("LB", 28),
        ("LC", 32),
        ("LI", 21),
        ("LT", 20),
        ("LU", 20),
        ("LV", 21),
        ("LY", 25),
        ("MC", 27),
        ("MD", 24),
        ("ME", 22),
        ("MK", 19),
        ("MR", 27),
        ("MT", 31),
        ("MU", 30),
        ("NL", 18),
        ("NO", 15),
        ("PK", 24),
        ("PL", 28),
        ("PS", 29),
        ("PT", 25),
        ("QA", 29),
        ("RO", 24),
        ("RS", 22),
        ("SA", 24),
        ("SC", 31),
        ("SD", 18),
        ("SE", 24),
        ("SI", 19),
        ("SK", 24),
        ("SM", 27),
        ("ST", 25),
        ("SV", 28),
        ("TL", 23),
        ("TN", 24),
        ("TR", 26),
        ("UA", 29),
        ("VA", 22),
        ("VG", 24),
        ("XK", 20),
    ];
    TABLE.iter().find(|(c, _)| *c == country).map(|(_, l)| *l)
}

/// Turkish national significant number (10 digits, without the leading 0
/// or +90): a mobile prefix, a geographic area code or a non-geographic
/// service prefix.
pub fn tr_phone_nsn(nsn: &str) -> bool {
    if nsn.len() != 10 || !nsn.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let p3: u32 = nsn[..3].parse().unwrap_or(0);
    match nsn.as_bytes()[0] {
        b'5' => matches!(nsn.as_bytes()[1], b'0' | b'3' | b'4' | b'5' | b'6'),
        b'8' => matches!(p3, 800 | 811 | 822 | 850 | 888),
        b'2' | b'3' | b'4' => TR_AREA_CODES.contains(&p3),
        _ => false,
    }
}

const TR_AREA_CODES: &[u32] = &[
    212, 216, 222, 224, 226, 228, 232, 236, 242, 246, 248, 252, 256, 258, 262, 264, 266, 272, 274,
    276, 282, 284, 286, 288, 312, 318, 322, 324, 326, 328, 332, 338, 342, 344, 346, 348, 352, 354,
    356, 358, 362, 364, 366, 368, 370, 372, 374, 376, 378, 380, 382, 384, 386, 388, 412, 414, 416,
    422, 424, 426, 428, 432, 434, 436, 438, 442, 446, 452, 454, 456, 458, 462, 464, 466, 472, 474,
    476, 478, 482, 484, 486, 488,
];

/// International number in E.164 shape after a `+`: 8 to 15 digits, the
/// country code does not start with 0.
pub fn e164(digits: &str) -> bool {
    (8..=15).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.as_bytes()[0] != b'0'
}

fn ascii_digits(s: &str, len: usize) -> Option<Vec<i32>> {
    if s.len() != len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(s.bytes().map(|b| (b - b'0') as i32).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a valid TCKN from its first nine digits.
    pub(crate) fn make_tckn(first9: &str) -> String {
        let d: Vec<i32> = first9.bytes().map(|b| (b - b'0') as i32).collect();
        let odd = d[0] + d[2] + d[4] + d[6] + d[8];
        let even = d[1] + d[3] + d[5] + d[7];
        let c10 = (odd * 7 - even).rem_euclid(10);
        let c11 = (d.iter().sum::<i32>() + c10) % 10;
        format!("{first9}{c10}{c11}")
    }

    /// Independent VKN implementation (the published algorithm written the
    /// other common way) used to cross-check `vkn`.
    fn vkn_reference(s: &str) -> bool {
        let d: Vec<u32> = s.bytes().map(|b| (b - b'0') as u32).collect();
        let mut sum = 0;
        for (i, &digit) in d.iter().enumerate().take(9) {
            let t = (digit + (9 - i as u32)) % 10;
            let mut v = (t * 2u32.pow(9 - i as u32)) % 9;
            if t != 0 && v == 0 {
                v = 9;
            }
            sum += v;
        }
        (10 - sum % 10) % 10 == d[9]
    }

    #[test]
    fn tckn_known_valid() {
        assert!(tckn("10000000146"));
        for first9 in [
            "123456789",
            "987654321",
            "555555555",
            "100000001",
            "684731298",
        ] {
            let id = make_tckn(first9);
            assert!(tckn(&id), "{id}");
        }
    }

    #[test]
    fn tckn_rejects_bad_check_digits_and_shapes() {
        assert!(!tckn("10000000147")); // 11th digit wrong
        assert!(!tckn("10000000156")); // 10th digit wrong
        assert!(!tckn("00000000000")); // leading zero
        assert!(!tckn("01234567890"));
        assert!(!tckn("1000000014")); // too short
        assert!(!tckn("100000001460")); // too long
        assert!(!tckn("1000000014a"));
        assert!(!tckn("１0000000146")); // full-width digit
    }

    #[test]
    fn tckn_every_single_digit_change_is_caught() {
        let id = make_tckn("384920175");
        let bytes = id.as_bytes();
        for pos in 0..11 {
            for repl in b'0'..=b'9' {
                if repl == bytes[pos] {
                    continue;
                }
                let mut changed = bytes.to_vec();
                changed[pos] = repl;
                let s = String::from_utf8(changed).unwrap();
                // Changing a payload digit and only that digit must break
                // at least one of the two check digits.
                assert!(!tckn(&s), "{s} accepted");
            }
        }
    }

    #[test]
    fn vkn_matches_reference_on_all_check_digits() {
        let mut valid = 0;
        for base in [
            "123456789",
            "000000001",
            "987654321",
            "450012345",
            "111111111",
            "730000999",
        ] {
            for c in 0..10 {
                let s = format!("{base}{c}");
                assert_eq!(vkn(&s), vkn_reference(&s), "{s}");
                if vkn(&s) {
                    valid += 1;
                }
            }
        }
        // Exactly one check digit is valid for every base.
        assert_eq!(valid, 6);
    }

    #[test]
    fn vkn_shape() {
        assert!(!vkn("123456789"));
        assert!(!vkn("12345678901"));
        assert!(!vkn("12345abc90"));
    }

    #[test]
    fn luhn_and_card() {
        assert!(luhn("79927398713"));
        assert!(!luhn("79927398710"));
        for good in [
            "4111111111111111", // Visa test
            "4012888888881881", // Visa test
            "5555555555554444", // Mastercard test
            "2223003122003222", // Mastercard 2-series test
            "378282246310005",  // Amex test
            "6011111111111117", // Discover test
            "3530111333300000", // JCB test
            "9792000000000003", // Troy prefix, Luhn-valid
        ] {
            assert!(card(good), "{good}");
        }
        for bad in [
            "4111111111111112", // Luhn fails
            "1234567812345670", // Luhn ok, unknown issuer
            "411111111111",     // too short
            "37828224631000",   // Amex wrong length
            "0000000000000000", // no issuer
        ] {
            assert!(!card(bad), "{bad}");
        }
        assert!(luhn("1234567812345670"));
    }

    #[test]
    fn iban_valid_samples() {
        for good in [
            "TR330006100519786457841326",
            "DE89370400440532013000",
            "GB82WEST12345698765432",
            "NL91ABNA0417164300",
            "FR1420041010050500013M02606",
            "tr330006100519786457841326",
        ] {
            assert!(iban(good), "{good}");
        }
    }

    #[test]
    fn iban_invalid_samples() {
        for bad in [
            "TR330006100519786457841327",  // check fails
            "TR33000610051978645784132",   // too short for TR
            "TR3300061005197864578413261", // too long for TR
            "XX330006100519786457841326",  // unknown country
            "DE89370400440532013001",
            "GB82WEST1234569876543!",
        ] {
            assert!(!iban(bad), "{bad}");
        }
    }

    #[test]
    fn turkish_phone_numbers() {
        assert!(tr_phone_nsn("5321234567"));
        assert!(tr_phone_nsn("5051234567"));
        assert!(tr_phone_nsn("2125550101"));
        assert!(tr_phone_nsn("3124441234"));
        assert!(tr_phone_nsn("8502223344"));
        assert!(!tr_phone_nsn("5121234567")); // 51x is not a mobile prefix
        assert!(!tr_phone_nsn("2135550101")); // 213 is not an area code
        assert!(!tr_phone_nsn("1234567890"));
        assert!(!tr_phone_nsn("532123456"));
    }

    #[test]
    fn e164_shape() {
        assert!(e164("14155552671"));
        assert!(e164("442079460958"));
        assert!(!e164("0123456789"));
        assert!(!e164("1234567"));
        assert!(!e164("1234567890123456"));
    }
}
