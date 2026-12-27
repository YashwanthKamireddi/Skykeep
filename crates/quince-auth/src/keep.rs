//! Keeping the session alive before a sync pass, the same on the desktop and the phone.
//!
//! Apple's cookies lapse after an idle spell long before the session does, and the session
//! token lapses in days, long before this device's trust does. A pass that went ahead on a
//! lapsed session failed with "needs a fresh sign-in", and on the phone, where nothing else
//! ever woke the session, every background sync after that failed the same way, silently, for
//! good. So every pass asks [`Client::ensure_session`] first: the heartbeat (`/validate`),
//! and when Apple says the session lapsed, the resume that takes it up again from the tokens
//! or the kept password, never asking for a code.
//!
//! It never hammers Apple:
//!
//! * a session found alive is trusted for [`ALIVE_FOR`] without asking again, so the passes
//!   of every service starting together cost one request between them;
//! * a session Apple has ended (it wants the password, or a code) is not asked about again
//!   until a sign-in brings a new one: each pass after it is answered from here, at once;
//! * signing back in goes through the sign-in's own cooldown (`Error::CoolingDown`, kept on
//!   disk per account), which this never resets.

use crate::Client;
use std::time::{Duration, Instant};

/// How long a session found alive is taken to stay so without asking Apple again.
pub const ALIVE_FOR: Duration = Duration::from_secs(60);

/// Tries at renewing after a refusal are at least this far apart, whatever Apple answered: the
/// first comes at once, and a service that keeps refusing for its own reasons (or a busy Apple)
/// costs at most one `accountLogin` in this long. A request the person is waiting on may try
/// sooner ([`Client::session_refused_now`]).
pub const RENEW_GAP: Duration = Duration::from_secs(600);

/// The gap for a request the person is waiting on: short, but never every request.
pub const RENEW_GAP_NOW: Duration = Duration::from_secs(30);

/// Where the session stands before a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// Alive, or taken up again: passes go ahead.
    Alive,
    /// Apple couldn't be reached, was busy, or asked to wait: nothing is known to have changed
    /// about the session. Passes are tried again later.
    Away,
    /// Apple wants a code before it trusts this device again. None has been asked for: that is
    /// left to the person, at the code screen.
    Code,
    /// Apple ended the session, and only the password brings it back.
    SignIn,
    /// Nobody is signed in.
    SignedOut,
}

impl Kept {
    /// Apple has ended the session: only the person, signing in again, can bring it back.
    #[must_use]
    pub fn ended(self) -> bool {
        matches!(self, Kept::Code | Kept::SignIn)
    }
}

/// What this run remembers between passes (see the module's notes).
#[derive(Debug, Default)]
pub(crate) struct Keeping {
    /// When the session was last found alive.
    alive_at: Option<Instant>,
    /// The session Apple ended, by its token, and what it wanted: not asked about again.
    ended: Option<(Option<String>, Kept)>,
    /// A pass or request was refused since the last look: the next look renews the session
    /// (see [`Client::session_refused`]).
    doubt: bool,
    /// The refusal was a request the person is waiting on: tried without waiting out the gap.
    urgent: bool,
    /// Times the cookies have been traded afresh this run (any `accountLogin` Apple took): a
    /// pass or request refused under an earlier count is sent again once it has moved.
    generation: u64,
    /// When renewing was last tried, whatever Apple answered (see [`RENEW_GAP`]).
    tried_at: Option<Instant>,
    /// The session token last seen: a new session (signed in since) is not doubted for what
    /// the old one met.
    token: Option<String>,
    /// The phone's one-service passes Apple answered "sign in again", each with the renewal it
    /// went out under and when (see [`Client::service_refused`]).
    refused_by: Vec<(String, u64, Instant)>,
}

/// What a look at the session does next, decided with the client locked.
enum Next {
    /// Answered without asking Apple (anything more).
    Done(Kept),
    /// Trade the tokens for fresh cookies (`accountLogin`, [`Client::renew`]).
    Renew {
        request: reqwest::RequestBuilder,
        /// When renewing was tried before this, put back if Apple was never reached.
        tried_before: Option<Instant>,
        /// The renewal count before this one.
        before: u64,
    },
    /// Ask `/validate` ([`Client::heartbeat`]).
    Look(reqwest::RequestBuilder),
    /// Apple turned the tokens down: sign back in with the kept password
    /// ([`Client::sign_back_in`]).
    SignBack,
}

/// Whose session a look began on: an answer that comes back to another is not applied to it.
#[derive(PartialEq, Eq)]
struct Whose {
    apple_id: Option<String>,
    token: Option<String>,
}

impl Whose {
    fn of(client: &Client) -> Self {
        Self {
            apple_id: client.session.apple_id.clone(),
            token: client.session.session_token.clone(),
        }
    }
}

/// [`Client::ensure_session`] with the client's lock held only to decide and to take in what
/// Apple said, never while waiting on Apple. Held across the heartbeat and a renewal (15 s to
/// connect, a minute to read), every command, note opened and Drive-folder listing waited
/// behind it on a slow or dead network.
///
/// One look at a time ([`Client::looking`]): a second waits for the first and is then answered
/// as the first left things (alive for [`ALIVE_FOR`], or ended), exactly as when both waited on
/// the client. Whatever changes whose session this is (a sign-in, a sign-out, a resume at
/// launch) holds the same lock, so no answer lands on a session other than the one it was
/// asked for. The rare paths that sign in again or follow Apple to its regional servers run
/// with the client locked, as before: they change the session itself.
///
/// Answered with the client still locked, as the look left it.
pub async fn ensure_session(
    client: &tokio::sync::Mutex<Client>,
) -> (Kept, tokio::sync::MutexGuard<'_, Client>) {
    let looking = client.lock().await.looking();
    let _one = looking.lock().await;
    let mut c = client.lock().await;
    let mut next = c.look_begin();
    loop {
        let (request, renewal) = match next {
            // With the client still held, so what the caller does about the answer (the code
            // screen, the sign-in notice) is decided on the session it was found on.
            Next::Done(kept) => return (kept, c),
            Next::Renew {
                request,
                tried_before,
                before,
            } => (request, Some((tried_before, before))),
            Next::Look(request) => (request, None),
            Next::SignBack => {
                let kept = c.signed_back().await;
                return (kept, c);
            }
        };
        let whose = Whose::of(&c);
        drop(c);
        let answer = crate::Answer::of(request).await;
        c = client.lock().await;
        if Whose::of(&c) != whose {
            return (Kept::Away, c);
        }
        next = match renewal {
            Some((tried_before, before)) => {
                let renewed = c.renewed(answer).await;
                c.after_renewal(renewed, tried_before, before)
            }
            None => Next::Done(c.looked_at(answer).await),
        };
    }
}

/// The timed heartbeat ([`Client::heartbeat`]) with the client unlocked while Apple is asked, as
/// [`ensure_session`]: `None`, asking nothing, when `wanted` says the session isn't worth it.
pub async fn heartbeat(
    client: &tokio::sync::Mutex<Client>,
    wanted: impl FnOnce(&Client) -> bool,
) -> Option<crate::Result<bool>> {
    let looking = client.lock().await.looking();
    let _one = looking.lock().await;
    let (request, whose) = {
        let c = client.lock().await;
        if !wanted(&c) {
            return None;
        }
        (c.validate_request(), Whose::of(&c))
    };
    let answer = crate::Answer::of(request).await;
    let mut c = client.lock().await;
    if Whose::of(&c) != whose {
        return None;
    }
    Some(c.heartbeat_answered(answer).await)
}

/// [`Client::refresh_account`] with the client unlocked while Apple answers, as
/// [`ensure_session`]: asked each pass while new iCloud terms wait, and by Try Again. Answered
/// after a sign-in or sign-out took the session's place, nothing is taken from it: the session
/// here now is as it is.
pub async fn refresh_account(client: &tokio::sync::Mutex<Client>) -> crate::Result<()> {
    let looking = client.lock().await.looking();
    let _one = looking.lock().await;
    let (request, whose) = {
        let c = client.lock().await;
        (c.account_login_request(), Whose::of(&c))
    };
    let answer = crate::Answer::of(request).await?;
    let mut c = client.lock().await;
    if Whose::of(&c) != whose {
        return Ok(());
    }
    let data = c.account_login_answered(answer).await?;
    c.absorb(&data);
    c.keep();
    Ok(())
}

impl Client {
    /// Held by whatever looks at the session with the client unlocked ([`ensure_session`]),
    /// and to be taken, before the client's own lock, by whatever changes whose session this
    /// is: a sign-in, a code, a sign-out, a resume.
    #[must_use]
    pub fn looking(&self) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        std::sync::Arc::clone(&self.looking)
    }

    /// Make sure the session is alive before a pass uses it: the heartbeat, and the resume
    /// when Apple says it lapsed. See the module's notes for how often Apple is asked. The
    /// desktop asks [`ensure_session`], which is this with the client unlocked while Apple
    /// answers.
    pub async fn ensure_session(&mut self) -> Kept {
        let mut next = self.look_begin();
        loop {
            next = match next {
                Next::Done(kept) => return kept,
                Next::Renew {
                    request,
                    tried_before,
                    before,
                } => {
                    let renewed = self.renewed(crate::Answer::of(request).await).await;
                    self.after_renewal(renewed, tried_before, before)
                }
                Next::Look(request) => {
                    Next::Done(self.looked_at(crate::Answer::of(request).await).await)
                }
                Next::SignBack => Next::Done(self.signed_back().await),
            };
        }
    }

    /// A look up to asking Apple: answered here, or the request to send.
    fn look_begin(&mut self) -> Next {
        if self.session.webservices.is_none() {
            return Next::Done(Kept::SignedOut);
        }
        // Apple took the password and waits for a code: nothing else opens the session, and
        // `/validate` can vouch for the old cookies all the same, so it is never asked.
        if self.awaiting_code() {
            return Next::Done(self.settle(Kept::Code));
        }
        // The person is typing the code of a sign-in of theirs: left alone until it is done.
        if self.sign.code_wanted() {
            return Next::Done(Kept::Away);
        }
        let token = self.session.session_token.clone();
        // A person's request asks for one sooner try, this look's, whatever this look does.
        let urgent = std::mem::take(&mut self.keeping.urgent);
        if let Some((was, kept)) = &self.keeping.ended {
            // The code entered since (it no longer waits on one) is a session taken up again.
            let code_given = *kept == Kept::Code && !self.awaiting_code();
            if *was == token && !code_given {
                return Next::Done(*kept);
            }
            // Signed in since: a new session, asked about afresh.
            self.keeping.ended = None;
        }
        // A pass was refused: `/validate` can go on vouching for a session every service
        // refuses (26–27 Nov 2026: a window failed every sync for a day, saying nothing), so it is
        // renewed, not looked at: the tokens traded for fresh cookies (`accountLogin`), at most
        // once every ten minutes (`RENEW_GAP`). Taken, the session is alive; turned down, it is
        // over, and the kept password signs back in. A service refusing never ends a session by
        // itself: Apple's sign-in has to turn the tokens down too.
        self.note_session();
        let gap = if urgent { RENEW_GAP_NOW } else { RENEW_GAP };
        let due = !self.keeping.tried_at.is_some_and(|at| at.elapsed() < gap);
        if self.keeping.doubt && due {
            let tried_before = self.keeping.tried_at;
            self.keeping.tried_at = Some(Instant::now());
            let before = self.keeping.generation;
            return match self.renew_request() {
                Ok(Some(request)) => Next::Renew {
                    request,
                    tried_before,
                    before,
                },
                // Nothing to renew from, or a keyring that would not answer: the renewal's
                // answer, without asking Apple.
                Ok(None) => self.after_renewal(Ok(false), tried_before, before),
                Err(e) => self.after_renewal(Err(e), tried_before, before),
            };
        }
        if self
            .keeping
            .alive_at
            .is_some_and(|at| at.elapsed() < ALIVE_FOR)
        {
            return Next::Done(Kept::Alive);
        }
        Next::Look(self.validate_request())
    }

    /// What a renewal's outcome means for the look: the cookies traded is alive, the tokens
    /// turned down is over. Any other answer says neither, and the look every pass makes
    /// (`/validate`, then the resume with the kept password) decides.
    fn after_renewal(
        &mut self,
        renewed: crate::Result<bool>,
        tried_before: Option<Instant>,
        before: u64,
    ) -> Next {
        match renewed {
            // Taken. Held part-way by new terms or a repair (no cookies, the count not moved),
            // it is alive too, and the window's own notice for those says what to do; the
            // doubt goes either way, so Apple is not asked again every gap for it.
            Ok(true) => {
                if self.keeping.generation == before {
                    self.keeping.doubt = false;
                }
                Next::Done(self.settle(Kept::Alive))
            }
            // Out of reach: Apple was never asked, so the gap is not spent — the next pass
            // tries again, as the network comes back (Wi-Fi flapping at wake). Spent, the
            // services said "sign in again" on stale cookies for up to ten minutes.
            Err(crate::Error::Network(_)) => {
                self.keeping.tried_at = tried_before;
                Next::Done(Kept::Away)
            }
            // Busy or asking to wait: Apple answered, and is given its gap. The doubt stands.
            Err(
                crate::Error::Unavailable(_)
                | crate::Error::RateLimited
                | crate::Error::SignInUnavailable { .. },
            ) => Next::Done(Kept::Away),
            // Two services and Apple's own sign-in all say this session is over: it is, whatever
            // `/validate` answers. Asked here, it answered 200, and Skykeep went on as signed in
            // with every sync failing until the person signed out and in by themselves.
            Err(crate::Error::ReauthRequired) => {
                self.keeping.doubt = false;
                Next::SignBack
            }
            // Any other answer: the look every pass makes decides, now, as it always has
            // (`/validate`, and when that fails the resume with the kept password).
            // The doubt goes with it: that look has had its say, and Apple is not asked to
            // renew again every gap while the session works.
            _ => {
                self.keeping.doubt = false;
                Next::Look(self.validate_request())
            }
        }
    }

    /// The look's `/validate` answered: what it says of the session, remembered.
    async fn looked_at(&mut self, answer: crate::Result<crate::Answer>) -> Kept {
        let looked = self.heartbeat_answered(answer).await;
        let kept = self.looked(looked);
        self.settle(kept)
    }

    /// Signed back in after Apple turned the tokens down, and what that leaves the session as.
    async fn signed_back(&mut self) -> Kept {
        let back = self.sign_back_in().await;
        let kept = self.looked(back);
        self.settle(kept)
    }

    /// What Apple's answer to a look at the session says about it.
    fn looked(&self, answer: crate::Result<bool>) -> Kept {
        match answer {
            Ok(true) => Kept::Alive,
            Ok(false) if self.awaiting_code() => Kept::Code,
            Ok(false) => Kept::SignIn,
            // Apple saying no to the account itself (see `Error::ends_session`).
            Err(e) if e.ends_session() => Kept::SignIn,
            // Offline, Apple busy or asking to wait, the sign-in's own cooldown, an answer not
            // understood, a keyring that would not answer: none says whether Apple still holds
            // the session, and none is a reason to ask again sooner than the next pass.
            Err(_) => Kept::Away,
        }
    }

    /// A session other than the one last seen (signed in since, by the person or by a resume
    /// with the kept password) is noted at once: passes still in flight under the old cookies
    /// count as before it, and nothing the old one met is held against it. The run's first look
    /// only notes it.
    fn note_session(&mut self) {
        let token = self.session.session_token.clone();
        if self.keeping.token != token {
            if self.keeping.token.is_some() {
                self.keeping.doubt = false;
                self.keeping.tried_at = None;
            }
            self.keeping.token = token;
        }
    }

    /// Remembers what a look found (see the module's notes), and answers it.
    pub(crate) fn settle(&mut self, kept: Kept) -> Kept {
        self.note_session();
        match kept {
            Kept::Alive => self.keeping.alive_at = Some(Instant::now()),
            Kept::Code | Kept::SignIn => {
                self.keeping.alive_at = None;
                // By the token it ends with: the resume drops it, so a sign-in brings another.
                self.keeping.ended = Some((self.session.session_token.clone(), kept));
            }
            Kept::Away | Kept::SignedOut => self.keeping.alive_at = None,
        }
        kept
    }

    /// How many times the cookies have been traded afresh this run: a pass or request notes it
    /// before going out, and is sent again after a refusal only once it has moved.
    #[must_use]
    pub fn session_generation(&self) -> u64 {
        self.keeping.generation
    }

    /// A pass or request was answered "sign in again": the next [`Self::ensure_session`] renews
    /// the session rather than trusting `/validate`, once the gap since the last try is out.
    pub fn session_refused(&mut self, generation: u64) {
        // Refused under cookies renewed since: a pass still in flight on the old ones, already
        // mended, is no reason to ask Apple again.
        if generation < self.keeping.generation {
            return;
        }
        self.keeping.alive_at = None;
        self.keeping.doubt = true;
    }

    /// [`Self::session_refused`] for a request the person is waiting on (opening a folder, a
    /// file): renewed at the next look without waiting out the gap.
    pub fn session_refused_now(&mut self, generation: u64) {
        // Urgent only for a refusal that counts: one from before a renewal is not the person's.
        if generation >= self.keeping.generation {
            self.session_refused(generation);
            self.keeping.urgent = true;
        }
    }

    /// Apple took the tokens for fresh cookies (`accountLogin`), by a renewal or by any resume:
    /// counted, and nothing refused before it is held against the session.
    pub(crate) fn cookies_renewed(&mut self) {
        self.keeping.generation += 1;
        self.keeping.doubt = false;
        self.keeping.urgent = false;
    }

    /// A pass of one service was refused (the phone's passes are one service each): the next
    /// look asks Apple rather than trusting the last one, and renews nothing on its word alone,
    /// as before renewing existed. One service refusing may be its own doing.
    pub fn session_look_again(&mut self) {
        self.keeping.alive_at = None;
    }

    /// The phone's pass of `service`, sent under renewal `generation`, was answered "sign in
    /// again". The phone passes one service at a time, so the desktop's rule is kept across
    /// them: a second service refused under the same cookies, within [`RENEW_GAP`], is the
    /// session's doing, and the next look renews it ([`Self::session_refused`]); one service
    /// alone is only asked about afresh ([`Self::session_look_again`]). Before, the phone never
    /// renewed: `/validate` went on vouching for a session every service refused, and every
    /// pass failed, on every service, for good (#374).
    pub fn service_refused(&mut self, service: &str, generation: u64) {
        if generation < self.keeping.generation {
            // Refused under cookies renewed since: already mended.
            self.session_look_again();
            return;
        }
        let now = Instant::now();
        self.keeping.refused_by.retain(|(s, g, at)| {
            *g == generation && now.duration_since(*at) < RENEW_GAP && s != service
        });
        let others = !self.keeping.refused_by.is_empty();
        self.keeping
            .refused_by
            .push((service.to_string(), generation, now));
        if others {
            self.session_refused(generation);
        } else {
            self.session_look_again();
        }
    }

    /// A person's request was answered without a look at the session (renewed since, or the
    /// short gap not out): the urgency goes with it, never to a later background look.
    pub fn session_urgency_spent(&mut self) {
        self.keeping.urgent = false;
    }

    /// Whether the next look would renew the session: refused since the last look, and the
    /// gap since the last try out. A pass that need not wait on the session asks first.
    #[must_use]
    pub fn session_renewal_due(&self) -> bool {
        let gap = if self.keeping.urgent {
            RENEW_GAP_NOW
        } else {
            RENEW_GAP
        };
        self.keeping.doubt && !self.keeping.tried_at.is_some_and(|at| at.elapsed() < gap)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Client, Endpoints, Kept, Store};

    /// A renewal that never reached Apple (nothing listening) leaves the gap unspent: the next
    /// pass tries again rather than waiting ten minutes on stale cookies.
    #[tokio::test]
    async fn a_renewal_lost_to_the_network_is_tried_again_at_the_next_pass() {
        let dir = tempfile::tempdir().unwrap();
        let mut client = Client::with(
            dir.path(),
            Endpoints::at("http://127.0.0.1:9"),
            Store::file(dir.path()).unwrap(),
        )
        .unwrap();
        client.session.webservices = Some(serde_json::json!({}));
        client.session.session_token = Some("token".into());
        client.keeping.doubt = true;
        assert_eq!(client.ensure_session().await, Kept::Away);
        assert!(client.keeping.doubt, "nothing known: the doubt stands");
        assert!(
            client.keeping.tried_at.is_none(),
            "Apple was never asked: the gap is not spent"
        );
    }
}
