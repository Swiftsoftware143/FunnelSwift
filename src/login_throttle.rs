//! Sign-in brute-force throttle — the IN-APP half of the fleet standard (David, 2026-12-06).
//!
//! ## The standard this implements (identical in every app — do not invent a different shape)
//!
//! 1. **5 failed attempts per ACCOUNT inside 15 min → lock.** The key is
//!    `sha256(lower(trim(email)))`; the raw address is never stored in the counter. A successful
//!    sign-in clears the account's history.
//! 2. **5 failed attempts per IP inside 15 min → lock**, the bypass-proof twin for traffic that
//!    reaches the backend without passing the edge limiter.
//! 3. **Increasing backoff:** 15 min, then 30, 60, 120, capped at 4 h, per key. The offence counter
//!    decays after 24 h without a failure, so one bad afternoon does not follow a customer for life.
//! 4. **One refusal sentence**, with the minutes remaining (ceil, minimum 1), status 429 and a
//!    `Retry-After` header. The answer is identical whether or not the address exists — see below.
//! 5. **Audit:** one row per lock in [`LOCKOUT_TABLE`] — masked address (or its hash), IP, failure
//!    count, action and lock seconds.
//! 6. **Reset is not a bypass:** `forgot-password` and `reset-password` carry the same account+IP
//!    pair in their OWN buckets, so hammering the reset door never clears a sign-in lock, and a
//!    completed reset via a valid emailed token MAY clear it.
//! 7. Never lock on a successful attempt; never count a throttle refusal as a new failure.
//!
//! ## Why the key is now the ACCOUNT as well as the address
//!
//! This module used to count the CLIENT ADDRESS ONLY (`MAX_FAILURES = 30`), on the argument that a
//! per-account lockout hands an attacker a denial of service against any address they know. David
//! decided the standard on 2026-12-06: five attempts per account per quarter hour, because a
//! single address bucket lets an attacker rotate source addresses and guess one victim's password
//! for ever, and because 30 failures per address is not a limit worth having. The denial-of-service
//! objection is answered by the rest of the shape rather than by dropping the account key: the lock
//! is short and backs off only on repeat offences, the refusal names the reset flow (which is
//! throttled in its own buckets and still works during a sign-in lock), and a completed reset
//! clears the lock so the account's real owner is never stuck.
//!
//! ## The hash, not the address
//!
//! The counter and the audit row hold `sha256(lower(trim(email)))`, never the raw address: a process
//! dump, a panic message or a log line must not be a list of customers who mistyped a password. The
//! audit row carries a MASKED address (`d***@example.com`) only where the caller sent one, so an
//! operator can tell two locks apart without the row becoming a credential-adjacent record.
//!
//! ## Trusting the address
//!
//! `X-Real-IP` is read FIRST, and it is trustworthy only because every FunnelSwift vhost in
//! `/opt/swift/nginx/sites` sets `proxy_set_header X-Real-IP $remote_addr` — nginx REPLACES a header
//! it sets, so a client cannot choose it. `CF-Connecting-IP` is the second arm, and the rightmost
//! `X-Forwarded-For` hop (the one nginx appended) the third. A caller that presents none of them
//! shares the `unknown` bucket, so omitting the header is not a way around the IP limiter. The same
//! honesty applies to `X-Real-IP` on a direct-to-backend request: the app cannot tell a spoofed
//! value from a real one there, which is exactly why the ACCOUNT key exists as the bypass-proof arm.
//!
//! Nothing is persisted except the lock audit rows: a restart forgets every live counter, which is
//! acceptable for a burst limiter (it is not the audit log — the audit log is).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// Failed attempts allowed per account, and per address, inside [`WINDOW`].
pub const MAX_FAILURES: u32 = 5;
/// The rolling window the failures are counted in.
pub const WINDOW: Duration = Duration::from_secs(15 * 60);
/// The lock ladder, in seconds, indexed by how many times this key has already been locked:
/// 15 min, 30 min, 1 h, 2 h, then 4 h for every offence after that.
pub const BACKOFF_SECONDS: [u64; 5] = [900, 1_800, 3_600, 7_200, 14_400];
/// A key that has not failed for this long forgets its offences, so the ladder starts at 15 min again.
pub const OFFENCE_DECAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Which door produced the lock. Namespaces its buckets: a `forgot-password` refusal can therefore
/// never spend, clear or inspect a `login` key.
pub const ACTION_LOGIN: &str = "login";
pub const ACTION_FORGOT: &str = "forgot-password";
pub const ACTION_RESET: &str = "reset-password";

/// Bound on the bucket table. Every bucket is keyed by a caller-supplied value, so an unbounded map
/// would be a memory-exhaustion vector of its own. Past this size dead buckets are pruned and, if
/// that is not enough, new callers share one bucket instead of growing the map.
const MAX_ENTRIES: usize = 20_000;
/// Bucket shared by every caller once the table is at capacity and nothing can be pruned.
const OVERFLOW_BUCKET: &str = "__overflow__";

/// What one lock decision was: enough for the audit line and for logging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockInfo {
    /// Failures in the window that produced this lock (always `>= MAX_FAILURES`).
    pub failures: u32,
    /// How long this key is locked for, in seconds.
    pub lock_seconds: u64,
    /// Which rung of the ladder this lock sits on (1 = first offence).
    pub offence: u32,
}

#[derive(Debug, Default, Clone, Copy)]
struct Entry {
    /// Failures inside the current window.
    failures: u32,
    /// When the current window opened.
    window_start: Option<Instant>,
    /// The lock deadline, when this key is locked.
    blocked_until: Option<Instant>,
    /// How many times this key has been locked without a 24 h gap.
    offences: u32,
    /// When this key last failed (drives the offence decay).
    last_failure: Option<Instant>,
}

impl Entry {
    /// Whether this bucket still carries information at `now` (used to prune dead buckets).
    ///
    /// A bucket lives while it is locked, while its failure window is open, or while it carries
    /// offences inside the decay period — dropping it earlier would let an attacker reset the
    /// ladder, or the window counter, by pausing between attempts.
    fn live(&self, now: Instant) -> bool {
        if let Some(until) = self.blocked_until {
            return until > now;
        }
        if let Some(start) = self.window_start {
            if now.duration_since(start) < WINDOW {
                return true;
            }
        }
        match self.last_failure {
            Some(last) => self.offences > 0 && now.duration_since(last) < OFFENCE_DECAY,
            None => false,
        }
    }

    /// Seconds this bucket still has to wait, or `None` when the attempt may proceed.
    fn wait_for(&self, now: Instant) -> Option<u64> {
        match self.blocked_until {
            Some(until) if until > now => Some((until - now).as_secs().max(1)),
            _ => None,
        }
    }
}

/// The counter itself. `Clone` is cheap (the table is behind one `Arc`), so it lives in `AppState`
/// like every other shared handle.
#[derive(Clone)]
pub struct LoginThrottle {
    entries: std::sync::Arc<Mutex<HashMap<String, Entry>>>,
}

impl Default for LoginThrottle {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginThrottle {
    pub fn new() -> Self {
        Self {
            entries: std::sync::Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Take the table lock, recovering from poisoning instead of panicking: this runs on every
    /// sign-in, so a panic elsewhere in the process must not become a permanent 500.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `Ok(())` when this attempt may proceed; `Err(seconds)` when the key must wait.
    ///
    /// Read-only apart from dropping an expired bucket, so a blocked caller cannot extend its own
    /// block — or count a refusal as a new failure — by hammering the route.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut entries = self.lock();
        if let Some(entry) = entries.get(key) {
            if let Some(wait) = entry.wait_for(now) {
                return Err(wait);
            }
            if !entry.live(now) {
                entries.remove(key);
            }
        }
        Ok(())
    }

    /// Count one failed attempt. Reaching [`MAX_FAILURES`] inside [`WINDOW`] locks the key, and the
    /// returned [`LockInfo`] is what the caller writes to the audit table. `None` means no lock was
    /// (re)set by this attempt.
    pub fn record_failure(&self, key: &str) -> Option<LockInfo> {
        let now = Instant::now();
        let mut entries = self.lock();
        if entries.len() >= MAX_ENTRIES && !entries.contains_key(key) {
            entries.retain(|_, e| e.live(now));
            if entries.len() >= MAX_ENTRIES {
                // Still full of live buckets: share one instead of growing the map. The shared
                // bucket is still counted and locked, so the cap never becomes a free pass.
                let entry = entries.entry(OVERFLOW_BUCKET.to_string()).or_default();
                return bump(entry, now);
            }
        }
        let entry = entries.entry(key.to_string()).or_default();
        bump(entry, now)
    }

    /// A successful sign-in clears the account's history.
    pub fn clear(&self, key: &str) {
        self.lock().remove(key);
    }
}

/// Add one failure to a bucket: decay the offences after a long quiet period, restart the window
/// when the old one has elapsed, and lock the key once the allowance is spent.
fn bump(entry: &mut Entry, now: Instant) -> Option<LockInfo> {
    // A locked key cannot be pushed further: a buggy or racing caller that records a failure while
    // the key is refused must not extend the deadline or climb the ladder (item 7 of the standard).
    if let Some(until) = entry.blocked_until {
        if until > now {
            return None;
        }
    }
    // 24 h without a failure forgets the ladder: the next lock is a first offence again.
    if let Some(last) = entry.last_failure {
        if now.duration_since(last) >= OFFENCE_DECAY {
            entry.offences = 0;
            entry.failures = 0;
            entry.window_start = None;
            entry.blocked_until = None;
        }
    }

    let window_expired = match entry.window_start {
        Some(start) => now.duration_since(start) >= WINDOW,
        None => true,
    };
    if window_expired {
        entry.failures = 1;
        entry.window_start = Some(now);
        entry.blocked_until = None;
        entry.last_failure = Some(now);
        return None;
    }

    entry.failures = entry.failures.saturating_add(1);
    entry.last_failure = Some(now);
    if entry.failures >= MAX_FAILURES {
        let lock_seconds = lock_seconds_for(entry.offences);
        entry.blocked_until = Some(now + Duration::from_secs(lock_seconds));
        entry.offences = entry.offences.saturating_add(1);
        return Some(LockInfo {
            failures: entry.failures,
            lock_seconds,
            offence: entry.offences,
        });
    }
    None
}

/// The lock length for the `offence`-th lock (0-based): 15 min, 30, 60, 120, then 4 h, capped.
pub fn lock_seconds_for(offence: u32) -> u64 {
    let idx = (offence as usize).min(BACKOFF_SECONDS.len() - 1);
    BACKOFF_SECONDS[idx]
}

/// `sha256(lower(trim(email)))` as lowercase hex — the account key's material, never the address.
pub fn account_hash(email: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(crate::security::email_addr::lookup_key(email).as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The bucket key for one account on one door. The action namespaces it, so a `forgot-password`
/// refusal can never spend, clear or inspect a `login` bucket.
pub fn account_key(action: &str, email: &str) -> String {
    format!("{action}:acct:{}", account_hash(email))
}

/// The bucket key for one client address on one door.
pub fn ip_key(action: &str, ip: &str) -> String {
    format!("{action}:ip:{ip}")
}

/// A loggable form of an address: first character, a fixed run of asterisks, the domain.
/// `david@example.com` → `d***@example.com`. A value with no `@` is masked whole.
pub fn mask_email(email: &str) -> String {
    let trimmed = email.trim();
    match trimmed.rsplit_once('@') {
        Some((local, domain)) if !local.is_empty() && !domain.is_empty() => {
            let first: String = local.chars().take(1).collect();
            format!("{first}***@{domain}")
        }
        _ => "***".to_string(),
    }
}

/// The client address, in order of trust. See the module docs for why `X-Real-IP` is first.
pub fn client_identity(headers: &axum::http::HeaderMap) -> String {
    let read = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };

    if let Some(ip) = read("x-real-ip") {
        return ip;
    }
    if let Some(ip) = read("cf-connecting-ip") {
        return ip;
    }
    if let Some(xff) = read("x-forwarded-for") {
        if let Some(last) = xff
            .rsplit(',')
            .map(|hop| hop.trim())
            .find(|hop| !hop.is_empty())
        {
            return last.to_string();
        }
    }
    "unknown".to_string()
}

/// Check every key of one attempt before any password work. The first key in lock order wins the
/// 429, so the caller learns one wait, never which key tripped.
pub fn check_all(throttle: &LoginThrottle, keys: &[&str]) -> Result<(), u64> {
    for key in keys {
        throttle.check(key)?;
    }
    Ok(())
}

/// Count one failed attempt against the account key (when the door knows an address) and the
/// address key, writing one audit row per lock that is set. A door that SENDs (forgot-password)
/// calls this on every request, so an existing and a non-existing address spend the same budget.
pub async fn count_failure(
    throttle: &LoginThrottle,
    pool: &sqlx::PgPool,
    action: &str,
    account: Option<&str>,
    ip_key: &str,
    email: Option<&str>,
    ip: &str,
) {
    let masked = email.map(mask_email);
    if let Some(account_key) = account {
        if let Some(info) = throttle.record_failure(account_key) {
            record_lock(
                pool,
                action,
                "account",
                account_key,
                masked.as_deref(),
                ip,
                info,
            )
            .await;
        }
    }
    if let Some(info) = throttle.record_failure(ip_key) {
        record_lock(pool, action, "ip", ip_key, masked.as_deref(), ip, info).await;
    }
}

/// Write one audit row per lock (item 5 of the standard) into `auth_lockouts` (migration 158). The
/// table name is a SQL LITERAL rather than a formatted constant: the fleet's pre-build gate refuses
/// run-time-built SQL, and a parameterized query cannot name an INSERT target. BEST-EFFORT: the
/// caller has already decided to refuse the attempt, and a failed audit insert must not turn a clean
/// 429 into a 500. The failure is logged with the same facts the row would have carried.
pub async fn record_lock(
    pool: &sqlx::PgPool,
    action: &str,
    bucket: &str,
    key: &str,
    masked_email: Option<&str>,
    ip: &str,
    info: LockInfo,
) {
    let key_hash = {
        let mut hasher = Sha256::new();
        hasher.update(key.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let res = sqlx::query(
        "INSERT INTO auth_lockouts \
         (id, action, bucket, key_hash, masked_email, ip, failure_count, lock_seconds, offence) \
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(action)
    .bind(bucket)
    .bind(&key_hash)
    .bind(masked_email)
    .bind(ip)
    .bind(i64::from(info.failures))
    .bind(i64::try_from(info.lock_seconds).unwrap_or(i64::MAX))
    .bind(i64::from(info.offence))
    .execute(pool)
    .await;

    match res {
        Ok(_) => tracing::warn!(
            action,
            bucket,
            %key_hash,
            masked_email = masked_email.unwrap_or("-"),
            ip,
            failures = info.failures,
            lock_seconds = info.lock_seconds,
            offence = info.offence,
            "sign-in lock set (audited)"
        ),
        Err(e) => tracing::warn!(
            action,
            bucket,
            %key_hash,
            masked_email = masked_email.unwrap_or("-"),
            ip,
            failures = info.failures,
            lock_seconds = info.lock_seconds,
            offence = info.offence,
            error = %e,
            "sign-in lock set but the audit row could not be written"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spend(t: &LoginThrottle, key: &str) -> Option<LockInfo> {
        let mut lock = None;
        for _ in 0..MAX_FAILURES {
            assert!(t.check(key).is_ok(), "key must be open while spending");
            lock = t.record_failure(key).or(lock);
        }
        lock
    }

    #[test]
    fn five_failures_lock_the_key_and_neighbours_are_untouched() {
        let t = LoginThrottle::new();
        let info = spend(&t, "1.2.3.4").expect("the fifth failure must lock");
        assert_eq!(info.failures, MAX_FAILURES);
        assert_eq!(info.lock_seconds, 900);
        assert_eq!(info.offence, 1);
        // The lock is visible, with a wait in seconds.
        let wait = t.check("1.2.3.4").expect_err("locked");
        assert!(wait > 0 && wait <= 900, "wait={wait}");
        // Another key is unaffected.
        assert!(t.check("5.6.7.8").is_ok());
    }

    #[test]
    fn four_failures_then_success_is_never_locked() {
        let t = LoginThrottle::new();
        for _ in 0..(MAX_FAILURES - 1) {
            assert!(t.check("1.2.3.4").is_ok());
            assert!(t.record_failure("1.2.3.4").is_none());
        }
        // The successful attempt clears the history and must not lock.
        t.clear("1.2.3.4");
        assert!(t.check("1.2.3.4").is_ok());
        // The next four failures start from zero again.
        for _ in 0..(MAX_FAILURES - 1) {
            assert!(t.record_failure("1.2.3.4").is_none());
        }
        assert!(t.check("1.2.3.4").is_ok());
    }

    #[test]
    fn hammering_a_locked_key_does_not_extend_or_count() {
        let t = LoginThrottle::new();
        spend(&t, "1.2.3.4");
        let first = t.check("1.2.3.4").expect_err("locked");
        for _ in 0..50 {
            let _ = t.check("1.2.3.4");
        }
        let after = t.check("1.2.3.4").expect_err("still locked");
        // The remaining wait only ever shrinks; it is a deadline, not a rolling one.
        assert!(after <= first, "first={first} after={after}");
        // And no refusal became a failure: still one offence on the counter.
        let mut entries = t.lock();
        assert_eq!(entries.get("1.2.3.4").map(|e| e.offences), Some(1));
        entries.clear();
    }

    #[test]
    fn the_ladder_escalates_and_caps_at_four_hours() {
        assert_eq!(lock_seconds_for(0), 900);
        assert_eq!(lock_seconds_for(1), 1_800);
        assert_eq!(lock_seconds_for(2), 3_600);
        assert_eq!(lock_seconds_for(3), 7_200);
        assert_eq!(lock_seconds_for(4), 14_400);
        assert_eq!(lock_seconds_for(99), 14_400, "capped at 4 h");
    }

    #[test]
    fn a_second_window_after_the_first_lock_takes_the_next_rung() {
        let t = LoginThrottle::new();
        let now = Instant::now();
        let mut entry = Entry::default();
        // First window: five failures → 15 min.
        for _ in 0..MAX_FAILURES {
            let _ = bump(&mut entry, now);
        }
        assert_eq!(entry.offences, 1);
        // The window and the lock have both elapsed, but the offence is still inside its 24 h life.
        let later = now + WINDOW + Duration::from_secs(902);
        let _ = bump(&mut entry, later);
        assert_eq!(entry.failures, 1, "the window restarted");
        for _ in 0..(MAX_FAILURES - 1) {
            let _ = bump(&mut entry, later);
        }
        assert_eq!(bump(&mut entry, later).map(|i| i.lock_seconds), Some(1_800));
    }

    #[test]
    fn the_offence_counter_decays_after_a_quiet_day() {
        let t = LoginThrottle::new();
        let now = Instant::now();
        let mut entry = Entry::default();
        for _ in 0..MAX_FAILURES {
            let _ = bump(&mut entry, now);
        }
        assert_eq!(entry.offences, 1);
        let after_a_day = now + OFFENCE_DECAY + Duration::from_secs(1);
        let _ = bump(&mut entry, after_a_day);
        assert_eq!(entry.failures, 1);
        for _ in 0..(MAX_FAILURES - 1) {
            let _ = bump(&mut entry, after_a_day);
        }
        assert_eq!(
            bump(&mut entry, after_a_day).map(|i| i.lock_seconds),
            Some(900),
            "a fresh offence starts at 15 min again"
        );
    }

    #[test]
    fn the_account_key_is_the_hash_of_the_normalised_address() {
        let a = account_key(ACTION_LOGIN, "  David@Example.COM ");
        let b = account_key(ACTION_LOGIN, "david@example.com");
        assert_eq!(a, b, "casing and padding must not open a second bucket");
        assert!(
            !a.contains("david"),
            "the raw address must not enter the key: {a}"
        );
        assert!(a.starts_with("login:acct:"));
        assert_eq!(account_hash("david@example.com").len(), 64);
        // The doors are namespaced apart.
        assert_ne!(
            account_key(ACTION_LOGIN, "david@example.com"),
            account_key(ACTION_FORGOT, "david@example.com")
        );
        assert_eq!(
            ip_key(ACTION_LOGIN, "1.2.3.4"),
            "login:ip:1.2.3.4".to_string()
        );
    }

    #[test]
    fn the_masked_address_keeps_only_the_domain() {
        assert_eq!(mask_email("david@example.com"), "d***@example.com");
        assert_eq!(mask_email("  a@b.co "), "a***@b.co");
        assert_eq!(mask_email("not-an-address"), "***");
    }

    #[test]
    fn the_identity_prefers_the_header_nginx_sets() {
        let mut h = axum::http::HeaderMap::new();
        assert_eq!(client_identity(&h), "unknown");
        h.insert("x-forwarded-for", "9.9.9.9, 8.8.8.8".parse().unwrap());
        assert_eq!(client_identity(&h), "8.8.8.8");
        h.insert("cf-connecting-ip", "7.7.7.7".parse().unwrap());
        assert_eq!(client_identity(&h), "7.7.7.7");
        h.insert("x-real-ip", "6.6.6.6".parse().unwrap());
        assert_eq!(client_identity(&h), "6.6.6.6");
    }
}
