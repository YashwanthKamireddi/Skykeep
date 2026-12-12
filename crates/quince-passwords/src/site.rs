//! Which site a website belongs to, and which sites share one sign-in.
//!
//! "mail.google.com" and "accounts.google.com" are one site, google.com: its registrable domain
//! (the "eTLD+1"), found with the Public Suffix List. "alice.github.io" and "bob.github.io" are
//! two, because github.io is itself on the list: one person's blog is not another's. Bitwarden
//! got two corners of this wrong that are handled here (bitwarden/clients #25224, #8643): a site
//! whose own domain is on the list (bearblog.dev) is its own site rather than none, and a bare
//! host name ("nas", "localhost") or an IP address is its own site too.
//!
//! Some companies sign in to several domains with one account (envato.com, themeforest.net, …).
//! Apple publishes those groups (apple/password-manager-resources, `shared-credentials.json`,
//! MIT); a password used on two of them is one account, not a reused password.
//!
//! Both lists are copies in `data/`, refreshed by downloading them again from where their
//! headers say. A copy a little old only misjudges a domain added since.

use publicsuffix::{List, Psl};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::LazyLock;

static SUFFIXES: LazyLock<List> = LazyLock::new(|| {
    // A list that failed to parse would make every host its own site: worse matching, nothing
    // lost. A test proves the copy parses, so this is never the case in a release.
    include_str!("../data/public_suffix_list.dat")
        .parse()
        .unwrap_or_default()
});

/// The site `host` belongs to: its registrable domain, lower-cased. A host that has none (an IP
/// address, a name with no dot, a public suffix itself) is its own site.
#[must_use]
pub fn site(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    if host.is_empty() || !host.contains('.') || host.parse::<IpAddr>().is_ok() {
        return host;
    }
    match SUFFIXES.domain(host.as_bytes()) {
        Some(domain) => String::from_utf8_lossy(domain.as_bytes()).into_owned(),
        None => host,
    }
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    shared: Vec<String>,
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    to: Vec<String>,
}

/// Every site in a shared group, to the one name the group is known by.
static OWNERS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let groups: Vec<Group> =
        serde_json::from_str(include_str!("../data/shared-credentials.json")).unwrap_or_default();
    // A site can be in more than one entry (moved from one domain, then shared with another),
    // so entries that meet are joined into one group: union-find over site names.
    let mut parent: HashMap<String, String> = HashMap::new();
    fn root(parent: &mut HashMap<String, String>, s: &str) -> String {
        let mut at = s.to_owned();
        while let Some(up) = parent.get(&at).filter(|up| **up != at) {
            at = up.clone();
        }
        at
    }
    for group in groups {
        let members: Vec<String> = group
            .shared
            .iter()
            .chain(&group.from)
            .chain(&group.to)
            .map(|d| site(d))
            .collect();
        let Some(first) = members.first() else {
            continue;
        };
        let head = root(&mut parent, first);
        parent.entry(head.clone()).or_insert_with(|| head.clone());
        for member in &members[1..] {
            let other = root(&mut parent, member);
            if other != head {
                parent.insert(other, head.clone());
            }
        }
    }
    let names: Vec<String> = parent.keys().cloned().collect();
    names
        .into_iter()
        .map(|s| {
            let r = root(&mut parent, &s);
            (s, r)
        })
        .collect()
});

/// Who signs a person in at `site`: the name of the shared group it is in, or the site itself.
/// Two sites with one owner take one account.
#[must_use]
pub fn owner(site: &str) -> &str {
    OWNERS.get(site).map_or(site, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_lists_read() {
        // More than the implicit "*" rule: the file parsed.
        assert_eq!(site("a.b.example.co.uk"), "example.co.uk");
        assert!(OWNERS.len() > 100, "shared-credentials.json parsed");
    }

    #[test]
    fn subdomains_are_one_site() {
        assert_eq!(site("mail.google.com"), "google.com");
        assert_eq!(site("Accounts.Google.COM."), "google.com");
        assert_eq!(site("google.com"), "google.com");
        assert_eq!(site("www.bbc.co.uk"), "bbc.co.uk");
    }

    #[test]
    fn private_suffixes_keep_people_apart() {
        assert_eq!(site("alice.github.io"), "alice.github.io");
        assert_ne!(site("alice.github.io"), site("bob.github.io"));
    }

    #[test]
    fn a_host_with_no_registrable_domain_is_its_own_site() {
        assert_eq!(site("bearblog.dev"), "bearblog.dev");
        assert_eq!(site("nas"), "nas");
        assert_eq!(site("localhost"), "localhost");
        assert_eq!(site("192.168.1.10"), "192.168.1.10");
        assert_eq!(site("::1"), "::1");
        assert_eq!(site(""), "");
    }

    #[test]
    fn sites_that_share_a_sign_in_have_one_owner() {
        assert_eq!(owner("themeforest.net"), owner("envato.com"));
        assert_eq!(owner("safeway.com"), owner("vons.com"));
        assert_ne!(owner("envato.com"), owner("safeway.com"));
        assert_eq!(owner("example.org"), "example.org");
    }
}
