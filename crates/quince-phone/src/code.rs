//! A one-time code in a notification, for a Copy button beside it: the feature people value most
//! in every phone-on-PC app (docs/research/2026-12-16/continuity-ux-teardown.md), and the one they
//! most often get wrong — Windows' own finds about half. Precision over recall: a wrong code copied
//! is worse than no button. A code is offered only when the words around it say it is one, or it
//! has the shape nearly every service sends (six digits), and never when it reads as an amount, a
//! date, a time, a phone number or a year.

/// Words that say a number is a code, in the languages Skykeep speaks and a few more. Lowercase.
const CODE_WORDS: &[&str] = &[
    "code",
    "otp",
    "passcode",
    "pin",
    "verification",
    "verify",
    "one-time",
    "one time",
    "2fa",
    "security code",
    "login",
    "sign-in",
    "sign in",
    "authenticat",
    "confirm",
    // German, Spanish, French, Indonesian.
    "bestätigung",
    "einmal",
    "código",
    "codigo",
    "verificación",
    "verificacion",
    "clave",
    "vérification",
    "verification",
    "kode",
    "verifikasi",
    // Chinese (simplified and traditional), Japanese, Korean, Hindi, Russian.
    "验证码",
    "驗證碼",
    "校验码",
    "動態碼",
    "确认码",
    "認証",
    "コード",
    "인증",
    "코드",
    "कोड",
    "ओटीपी",
    "код",
];

/// The one-time code in `text`, digits only, or none.
pub fn one_time_code(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let worded = CODE_WORDS.iter().any(|w| lower.contains(w));
    let chars: Vec<char> = text.chars().collect();
    let mut found: Vec<String> = Vec::new();
    // Other numbers of two digits or more in the message (an amount, an order, a time).
    let mut others = 0;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        // A run of digits, allowing one space or hyphen in the middle ("123 456", "123-456").
        let start = i;
        let mut digits = String::new();
        let mut gaps = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_digit() {
                digits.push(c);
                i += 1;
            } else if (c == ' ' || c == '-')
                && gaps == 0
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_digit()
                && !digits.is_empty()
            {
                gaps += 1;
                i += 1;
            } else {
                break;
            }
        }
        let before = start.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i).copied();
        if plausible(&digits, before, after) {
            found.push(digits);
        } else if digits.len() >= 2 {
            others += 1;
        }
    }
    // More than one candidate is a message about numbers, not a code (an order, a balance).
    let [code] = found.as_slice() else {
        return None;
    };
    // Six digits alone pass as a code only where nothing else in it is a number; otherwise the
    // words must say it is one.
    (worded || (code.len() == 6 && others == 0)).then(|| code.clone())
}

fn plausible(digits: &str, before: Option<char>, after: Option<char>) -> bool {
    if !(4..=8).contains(&digits.len()) {
        return false;
    }
    // Part of an amount, a decimal, a time, a date or a longer number.
    let joined = |c: Option<char>| {
        c.is_some_and(|c| {
            c.is_alphanumeric()
                || matches!(
                    c,
                    '.' | ',' | ':' | '/' | '$' | '€' | '£' | '₹' | '¥' | '%' | '+' | '#'
                )
        })
    };
    if joined(before) || joined(after) {
        return false;
    }
    // A year, alone.
    if digits.len() == 4 && matches!(&digits[..2], "19" | "20") {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::one_time_code;

    /// A wrong code copied is worse than none: real codes are found, numbers that aren't codes
    /// (amounts, orders, times, years, phone numbers) never are.
    #[test]
    fn codes_are_found_and_numbers_are_not() {
        assert_eq!(
            one_time_code("Your verification code is 482913").as_deref(),
            Some("482913")
        );
        assert_eq!(
            one_time_code("G-482913 is your Google verification code.").as_deref(),
            Some("482913")
        );
        assert_eq!(
            one_time_code("Use 4829 to sign in").as_deref(),
            Some("4829")
        );
        assert_eq!(
            one_time_code("Your code: 123 456").as_deref(),
            Some("123456")
        );
        assert_eq!(one_time_code("482913").as_deref(), Some("482913"));
        assert_eq!(
            one_time_code("Dein Bestätigungscode lautet 551234").as_deref(),
            Some("551234")
        );
        assert_eq!(
            one_time_code("您的验证码是 3391，5分钟内有效").as_deref(),
            Some("3391")
        );
        assert_eq!(one_time_code("Meet at 1530 near gate 12"), None);
        assert_eq!(one_time_code("You paid ₹1500 to Asha"), None);
        assert_eq!(one_time_code("Order 123456 shipped, total 2499.00"), None);
        assert_eq!(one_time_code("See you in 2026"), None);
        assert_eq!(one_time_code("Call me on +91 98480 22338"), None);
        assert_eq!(one_time_code("Lunch at 12:30?"), None);
    }
}
