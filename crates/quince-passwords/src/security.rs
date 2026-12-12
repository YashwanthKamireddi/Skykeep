//! Security recommendations, worked out on this computer as Apple's Passwords does.
//!
//! Apple's definitions (Apple Platform Security, "Password security recommendations"):
//!
//! - **Reused:** "the same password is seen used for more than one saved password across
//!   different domains". Two accounts on one site, or on sites that share one sign-in
//!   ([`crate::site::owner`]), are not reuse.
//! - **Weak:** "may be easily guessed by an attacker". Apple does not publish its rule beyond
//!   PINs ("one of the most common PIN codes, … an increasing or decreasing sequence such as 1234
//!   or 8765, or … a repetition pattern, such as 123123 or 123321"), so [`weak`] is this app's
//!   own reading of "easily guessed", written down below.
//! - **Compromised** (found in a data leak) needs a check against a leak list over the network.
//!   It is not here: this crate makes no network calls, and it would need its own design so a
//!   password, or a hash that gives it away, never leaves the computer.
//!
//! A person can hide an item's recommendations, as in Apple's app ([`Item::hide_warnings`]).

use crate::item::{Item, ItemId, Kind};
use crate::site::{owner, site};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;
use zeroize::Zeroizing;

/// What is wrong with an item's password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Warning {
    /// The same password is saved for another site.
    Reused,
    /// It could be guessed.
    Weak,
}

/// The warnings for every item that has any, hidden or not: saved passwords in the list only.
/// Passkeys, codes and Wi-Fi networks have no password a person chose for a website.
#[must_use]
pub fn review(items: &[Item]) -> BTreeMap<ItemId, Vec<Warning>> {
    let checked: Vec<(&Item, &str)> = items
        .iter()
        .filter(|item| !item.is_deleted())
        .filter_map(|item| match &item.kind {
            Kind::Password { password, .. } if !password.is_empty() => {
                Some((item, password.expose()))
            }
            _ => None,
        })
        .collect();

    // Who each item signs in to. An item with no website is its own owner, so a password it
    // shares with any other item counts as reused: nothing says they are the same account.
    let owners: Vec<HashSet<String>> = checked
        .iter()
        .map(|(item, _)| {
            let owned: HashSet<String> = item.hosts().map(|h| owner(&site(h)).to_owned()).collect();
            if owned.is_empty() {
                HashSet::from([format!("\u{0}{}", item.id.as_str())])
            } else {
                owned
            }
        })
        .collect();

    // Grouped by the password itself, borrowed: no copy of any password is made.
    let mut same: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, (_, password)) in checked.iter().enumerate() {
        same.entry(password).or_default().push(i);
    }

    let mut found: BTreeMap<ItemId, Vec<Warning>> = BTreeMap::new();
    for (i, (item, password)) in checked.iter().enumerate() {
        let mut warnings = Vec::new();
        let reused = same[password]
            .iter()
            .any(|&j| j != i && owners[j].is_disjoint(&owners[i]));
        if reused {
            warnings.push(Warning::Reused);
        }
        if weak(password) {
            warnings.push(Warning::Weak);
        }
        if !warnings.is_empty() {
            found.insert(item.id.clone(), warnings);
        }
    }
    found
}

/// The most common passwords leaked, most common first: SecLists' "10k most common"
/// (danielmiessler/SecLists, MIT; data/common-passwords.LICENSE).
static COMMON: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    include_str!("../data/common-passwords.txt")
        .lines()
        .collect()
});

/// Shorter than this is weak whatever it is made of: NIST SP 800-63B's minimum, and what most
/// sites ask for.
const SHORTEST: usize = 8;

/// Whether `password` could be easily guessed. Weak when any of these holds:
///
/// - shorter than eight characters;
/// - a common password, ignoring case and look-alike swaps ("P@ssw0rd"), or one with no more
///   than five digits and symbols after it ("Monkey2024!");
/// - nothing but a pattern: one character repeated, a run up or down ("abcdefgh",
///   "98765432"), a row of the keyboard ("qwertyui"), a short block repeated ("abcabcabc"), or
///   digits mirrored ("12344321") — Apple's own PIN rules, applied to any length;
/// - from so few kinds of character that there are under ten billion like it: nine digits or
///   fewer is a number to try them all.
#[must_use]
pub fn weak(password: &str) -> bool {
    let chars: Zeroizing<Vec<char>> = Zeroizing::new(password.chars().collect());
    chars.len() < SHORTEST || common(password) || pattern(&chars) || few_guesses(&chars)
}

fn common(password: &str) -> bool {
    // The copies made to compare are of the password too, so they are wiped like it.
    let lower = Zeroizing::new(password.to_lowercase());
    let plain: Zeroizing<String> = Zeroizing::new(lower.chars().map(unleet).collect());
    listed(&lower) || listed(&plain)
}

fn listed(p: &str) -> bool {
    if COMMON.contains::<str>(p) {
        return true;
    }
    // A common word with a year or a "!" after it is the first thing tried.
    let base = p.trim_end_matches(|c: char| !c.is_alphabetic());
    let tail = p.chars().count() - base.chars().count();
    base.chars().count() >= 4 && tail <= 5 && COMMON.contains::<str>(base)
}

/// The letter a look-alike swap stands for.
fn unleet(c: char) -> char {
    match c {
        '@' | '4' => 'a',
        '0' => 'o',
        '1' | '!' => 'i',
        '3' => 'e',
        '$' | '5' => 's',
        '7' => 't',
        _ => c,
    }
}

const KEYBOARD_ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"];

fn pattern(chars: &[char]) -> bool {
    let n = chars.len();
    let lower: Zeroizing<Vec<char>> =
        Zeroizing::new(chars.iter().flat_map(|c| c.to_lowercase()).collect());
    if lower.len() != n {
        return false;
    }
    // A short block repeated: "aaaaaaaa", "abcabcabc", "123123123".
    let repeated = (1..=n / 2)
        .filter(|size| n.is_multiple_of(*size))
        .any(|size| lower.chunks(size).all(|c| c == &lower[..size]));
    // A run up or down by one: "abcdefgh", "98765432".
    let step = |d: i64| {
        lower
            .windows(2)
            .all(|w| i64::from(u32::from(w[1])) - i64::from(u32::from(w[0])) == d)
    };
    // Along a row of the keyboard, either way.
    let text: Zeroizing<String> = Zeroizing::new(lower.iter().collect());
    let reversed: Zeroizing<String> = Zeroizing::new(lower.iter().rev().collect());
    let keyboard = KEYBOARD_ROWS
        .iter()
        .any(|row| row.contains(text.as_str()) || row.contains(reversed.as_str()));
    // Digits mirrored: "12344321", "1234321".
    let mirrored = lower.iter().all(char::is_ascii_digit) && text == reversed;
    repeated || step(1) || step(-1) || keyboard || mirrored
}

/// Whether there are under ten billion passwords as long as this one made of the same kinds of
/// character — few enough to try them all.
fn few_guesses(chars: &[char]) -> bool {
    let has = |f: fn(&char) -> bool| chars.iter().any(f);
    let mut pool = 0u32;
    if has(char::is_ascii_lowercase) {
        pool += 26;
    }
    if has(char::is_ascii_uppercase) {
        pool += 26;
    }
    if has(char::is_ascii_digit) {
        pool += 10;
    }
    if has(char::is_ascii_punctuation) || has(|c| *c == ' ') {
        pool += 33;
    }
    if has(|c| !c.is_ascii()) {
        pool += 100;
    }
    (chars.len() as f64) * f64::from(pool.max(1)).log10() < 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Secret, Totp};

    fn login(id: &str, website: &str, password: &str) -> Item {
        Item {
            id: ItemId::from(id),
            title: String::new(),
            websites: if website.is_empty() {
                vec![]
            } else {
                vec![website.into()]
            },
            username: "me".into(),
            notes: Secret::default(),
            kind: Kind::Password {
                password: password.into(),
                code: None,
            },
            created: 0,
            modified: 0,
            deleted_at: None,
            hide_warnings: false,
        }
    }

    const STRONG: &str = "vK7#pQ2!mZ9@wX4$";

    #[test]
    fn reuse_is_across_different_sites_only() {
        let items = [
            login("a", "https://mail.google.com", STRONG),
            login("b", "https://accounts.google.com", STRONG),
            login("c", "https://shop.example", "another-Long-pass-9"),
        ];
        assert!(review(&items).is_empty(), "two Google logins are one site");

        let items = [
            login("a", "https://google.com", STRONG),
            login("b", "https://bank.example", STRONG),
        ];
        let found = review(&items);
        assert_eq!(found[&ItemId::from("a")], [Warning::Reused]);
        assert_eq!(found[&ItemId::from("b")], [Warning::Reused]);
    }

    #[test]
    fn sites_sharing_a_sign_in_are_not_reuse() {
        let items = [
            login("a", "https://themeforest.net", STRONG),
            login("b", "https://account.envato.com", STRONG),
        ];
        assert!(review(&items).is_empty());
    }

    #[test]
    fn an_item_without_a_website_still_counts() {
        let items = [login("a", "", STRONG), login("b", "bank.example", STRONG)];
        assert_eq!(review(&items).len(), 2);
    }

    #[test]
    fn deleted_items_and_other_kinds_are_not_reviewed() {
        let mut gone = login("a", "x.example", STRONG);
        gone.deleted_at = Some(1);
        let mut code = login("b", "y.example", "");
        code.kind = Kind::Code(Totp::from_setup_key("MZXW6YTBOI").unwrap());
        let items = [gone, code, login("c", "z.example", STRONG)];
        assert!(review(&items).is_empty());
    }

    #[test]
    fn weak_passwords_are_found() {
        for pw in [
            "short1!",
            "password",
            "P@ssw0rd",
            "Monkey2024!",
            "iloveyou",
            "aaaaaaaaaa",
            "abcabcabcabc",
            "abcdefghij",
            "98765432",
            "qwertyuiop",
            "LKJHGFDSA",
            "12344321",
            "123456789",
            "908172635",
        ] {
            assert!(weak(pw), "{pw} should be weak");
        }
    }

    #[test]
    fn strong_passwords_are_not() {
        for pw in [
            STRONG,
            "correct horse battery staple",
            "dkqmfhzt",
            "Tq8-mVx2-hR4n",
            "monkey8274950163",
            "84629175302",
            // Apple's own strong-password shape.
            "kocfoh-Gufbe7-wyqrez",
        ] {
            assert!(!weak(pw), "{pw} should not be weak");
        }
    }

    #[test]
    fn a_weak_password_is_flagged_alone() {
        let found = review(&[login("a", "site.example", "password1")]);
        assert_eq!(found[&ItemId::from("a")], [Warning::Weak]);
    }
}
