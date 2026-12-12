//! The list: which items a view shows, which a search finds, and in what order.
//!
//! Apple's Passwords finds items by their name or website and sorts them by title, website, date
//! created or date edited, either way round. Matching and ordering go through the same `fold`
//! the other apps use, so "Émile" sorts and searches as "emile" here as it does in Contacts.
//!
//! A search that is itself a website ("https://mail.google.com/inbox", "google.com") also finds
//! every item for that site ([`crate::site`]): a link pasted from the browser finds the account
//! saved for "accounts.google.com", as Apple's AutoFill offers it there.

use crate::item::{host, Item, Kind};
use crate::security;
use crate::site::site;
use quince_core::fold;
use std::cmp::Ordering;

/// The lists in the sidebar, as Apple's Passwords has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Everything not deleted.
    All,
    Passwords,
    Passkeys,
    /// Every item with a verification code, alone or beside a password.
    Codes,
    WiFi,
    /// Saved passwords with a recommendation not hidden ([`security::review`]).
    Security,
    /// Deleted in the last thirty days.
    RecentlyDeleted,
}

/// What the list is sorted by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    /// The name the list shows (the default, as in Apple's app).
    #[default]
    Title,
    /// The first website's host.
    Website,
    Created,
    Edited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Ascending,
    Descending,
}

/// A sort and its direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub by: Sort,
    pub direction: Direction,
}

impl Order {
    /// `by`, the way round a person expects first: names A to Z, dates newest first.
    #[must_use]
    pub fn new(by: Sort) -> Self {
        let direction = match by {
            Sort::Title | Sort::Website => Direction::Ascending,
            Sort::Created | Sort::Edited => Direction::Descending,
        };
        Self { by, direction }
    }

    #[must_use]
    pub fn reversed(self) -> Self {
        let direction = match self.direction {
            Direction::Ascending => Direction::Descending,
            Direction::Descending => Direction::Ascending,
        };
        Self { direction, ..self }
    }
}

impl Default for Order {
    fn default() -> Self {
        Self::new(Sort::Title)
    }
}

/// Whether `view` lists `item`, other than [`View::Security`], which needs every item to judge
/// reuse (see [`arrange`]). Recently Deleted holds only deleted items, and only it does.
#[must_use]
pub fn shows(view: View, item: &Item) -> bool {
    if view == View::RecentlyDeleted || item.is_deleted() {
        return view == View::RecentlyDeleted && item.is_deleted();
    }
    match view {
        View::All | View::Security => true,
        View::Passwords => matches!(item.kind, Kind::Password { .. }),
        View::Passkeys => matches!(item.kind, Kind::Passkey(_)),
        View::Codes => item.kind.code().is_some(),
        View::WiFi => matches!(item.kind, Kind::WiFi { .. }),
        View::RecentlyDeleted => unreachable!("handled above"),
    }
}

/// A search, read once for every item it is matched against.
pub struct Query {
    words: Vec<String>,
    /// The site the search names, when it is a single website.
    site: Option<String>,
}

impl Query {
    #[must_use]
    pub fn new(text: &str) -> Self {
        let words = fold::words(text);
        let trimmed = text.trim();
        let looks_like_a_website = words.len() == 1
            && (trimmed.contains("://") || trimmed.contains('.'))
            && !trimmed.starts_with('.');
        let site = looks_like_a_website
            .then(|| site(host(trimmed)))
            .filter(|s| s.contains('.'));
        Self { words, site }
    }

    /// Whether it finds `item`: every word in the name the list shows or one of its websites'
    /// hosts, or (for a website) the same site. Nothing else is searched — not the user name
    /// (Apple's search is described as by name and website; to check against the app before
    /// this ships), and never a secret, so a search can't guess a password a letter at a time.
    #[must_use]
    pub fn finds(&self, item: &Item) -> bool {
        if self.words.is_empty() {
            return true;
        }
        if let Some(wanted) = &self.site {
            if item.sites().any(|s| &s == wanted) {
                return true;
            }
        }
        // One string, the fields a line apart: a word has no whitespace in it, so it can't
        // match across the join.
        let mut haystack = item.display_title();
        for h in item.hosts() {
            haystack.push('\n');
            haystack.push_str(h);
        }
        fold::holds_all(&fold::fold(&haystack), &self.words)
    }
}

fn first_host(item: &Item) -> &str {
    item.hosts().next().unwrap_or("")
}

fn by(order: Order, a: &Item, b: &Item) -> Ordering {
    let title = || fold::natural(&a.display_title(), &b.display_title());
    let website = || fold::natural(first_host(a), first_host(b));
    let primary = match order.by {
        Sort::Title => title().then_with(website),
        Sort::Website => website().then_with(title),
        Sort::Created => a.created.cmp(&b.created),
        Sort::Edited => a.modified.cmp(&b.modified),
    };
    let primary = match order.direction {
        Direction::Ascending => primary,
        Direction::Descending => primary.reverse(),
    };
    // Ties by name A to Z, then by ID, so items alike in every shown way keep one order
    // between redraws.
    primary.then_with(title).then_with(|| a.id.cmp(&b.id))
}

/// The items `view` lists that `query` finds, in `order`.
#[must_use]
pub fn arrange(items: Vec<Item>, view: View, query: &str, order: Order) -> Vec<Item> {
    let warned = if view == View::Security {
        security::review(&items)
    } else {
        Default::default()
    };
    let query = Query::new(query);
    let mut shown: Vec<Item> = items
        .into_iter()
        .filter(|item| shows(view, item) && query.finds(item))
        .filter(|item| {
            view != View::Security || (!item.hide_warnings && warned.contains_key(&item.id))
        })
        .collect();
    shown.sort_by(|a, b| by(order, a, b));
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ItemId, Passkey, Secret, Totp};

    fn password(id: &str, title: &str, website: &str, created: i64, modified: i64) -> Item {
        Item {
            id: ItemId::from(id),
            title: title.into(),
            websites: vec![website.into()],
            username: "someone@mail.example".into(),
            notes: Secret::default(),
            kind: Kind::Password {
                password: "Secret-word-4-long".into(),
                code: None,
            },
            created,
            modified,
            deleted_at: None,
            hide_warnings: false,
        }
    }

    fn names(items: &[Item]) -> Vec<String> {
        items.iter().map(Item::display_title).collect()
    }

    fn sample() -> Vec<Item> {
        let mut passkey = password("pk", "", "https://github.com", 5, 5);
        passkey.kind = Kind::Passkey(Passkey {
            relying_party: "github.com".into(),
            credential_id: "AbC".into(),
        });
        let mut code = password("code", "Work VPN", "vpn.work.example", 6, 6);
        code.kind = Kind::Code(Totp::from_setup_key("MZXW6YTBOI").unwrap());
        let mut wifi = password("wifi", "Home Network", "", 0, 0);
        wifi.websites.clear();
        wifi.kind = Kind::WiFi {
            password: "wifi-pass".into(),
        };
        let mut gone = password("gone", "Old forum", "forum.example", 1, 1);
        gone.deleted_at = Some(100);
        vec![
            password("a", "", "https://www.zebra.example/login", 3, 9),
            password("b", "Émile's bank", "bank.example", 2, 2),
            password("c", "Server 10", "s10.example", 4, 4),
            password("d", "server 2", "s2.example", 1, 1),
            passkey,
            code,
            wifi,
            gone,
        ]
    }

    fn list(view: View, query: &str, order: Order) -> Vec<String> {
        names(&arrange(sample(), view, query, order))
    }

    #[test]
    fn title_order_ignores_case_and_accents_and_counts_numbers() {
        assert_eq!(
            list(View::All, "", Order::default()),
            [
                "Émile's bank",
                "github.com",
                "Home Network",
                "server 2",
                "Server 10",
                "Work VPN",
                "zebra.example"
            ]
        );
        let back = list(View::All, "", Order::default().reversed());
        assert_eq!(back.first().unwrap(), "zebra.example");
    }

    #[test]
    fn date_orders_put_the_newest_first_or_last() {
        let created = list(View::All, "", Order::new(Sort::Created));
        assert_eq!(created[..2], ["Work VPN", "github.com"]);
        let oldest = list(View::All, "", Order::new(Sort::Created).reversed());
        assert_eq!(oldest[0], "Home Network");
        let edited = list(View::All, "", Order::new(Sort::Edited));
        assert_eq!(edited[0], "zebra.example");
    }

    #[test]
    fn website_order_reads_the_host() {
        let all = list(View::Passwords, "", Order::new(Sort::Website));
        assert_eq!(
            all,
            ["Émile's bank", "server 2", "Server 10", "zebra.example"]
        );
    }

    #[test]
    fn search_finds_by_name_or_website_and_never_by_secret() {
        let find = |q| list(View::All, q, Order::default());
        assert_eq!(find("emile"), ["Émile's bank"]);
        assert_eq!(find("BANK.example"), ["Émile's bank"]);
        assert_eq!(find("zebra"), ["zebra.example"]);
        assert_eq!(find("server 1"), ["Server 10"]);
        assert!(find("Secret-word").is_empty(), "passwords are not searched");
        assert!(
            find("someone").is_empty(),
            "user names are not searched yet"
        );
        assert!(find("forum").is_empty(), "deleted items stay out of All");
    }

    #[test]
    fn a_website_finds_every_item_for_its_site() {
        let mut items = vec![
            password("g1", "Gmail", "https://mail.google.com", 0, 0),
            password("g2", "", "accounts.google.com", 0, 0),
            password("y", "YouTube", "youtube.com", 0, 0),
            password("al", "", "alice.github.io", 0, 0),
            password("bo", "", "bob.github.io", 0, 0),
        ];
        items[1].websites.push("https://other.example".into());
        let find = |q: &str| names(&arrange(items.clone(), View::All, q, Order::default()));
        assert_eq!(
            find("https://www.google.com/search?q=x"),
            ["accounts.google.com", "Gmail"]
        );
        assert_eq!(
            find("myaccount.google.com"),
            ["accounts.google.com", "Gmail"]
        );
        assert_eq!(
            find("other.example"),
            ["accounts.google.com"],
            "any of its websites"
        );
        assert_eq!(find("alice.github.io"), ["alice.github.io"], "not bob's");
        assert_eq!(find("github.io").len(), 2, "plain text still matches");
    }

    #[test]
    fn each_view_lists_its_own() {
        let view = |v| list(v, "", Order::default());
        assert_eq!(view(View::Passkeys), ["github.com"]);
        assert_eq!(view(View::Codes), ["Work VPN"]);
        assert_eq!(view(View::WiFi), ["Home Network"]);
        assert_eq!(view(View::RecentlyDeleted), ["Old forum"]);
        assert_eq!(view(View::Passwords).len(), 4);
        assert_eq!(view(View::All).len(), 7);
    }

    #[test]
    fn security_lists_warned_items_not_hidden() {
        let mut items = vec![
            password("a", "A", "a.example", 0, 0),
            password("b", "B", "b.example", 0, 0),
            password("c", "C", "c.example", 0, 0),
        ];
        items[2].kind = Kind::Password {
            password: "unique-and-Long-77#".into(),
            code: None,
        };
        let shown = |items: &Vec<Item>| {
            names(&arrange(
                items.clone(),
                View::Security,
                "",
                Order::default(),
            ))
        };
        assert_eq!(shown(&items), ["A", "B"], "a and b share a password");
        items[0].hide_warnings = true;
        assert_eq!(shown(&items), ["B"]);
    }

    #[test]
    fn a_password_with_a_code_is_in_codes_too() {
        let mut it = password("x", "Mail", "mail.example", 0, 0);
        it.kind = Kind::Password {
            password: "p".into(),
            code: Some(Totp::from_setup_key("MZXW6YTBOI").unwrap()),
        };
        assert!(shows(View::Codes, &it) && shows(View::Passwords, &it));
    }
}
