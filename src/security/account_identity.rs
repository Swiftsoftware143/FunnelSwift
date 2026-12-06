//! ONE email address = ONE account, on every door that can create one.
//!
//! David, 2026-12-06: "We need to have something in place where users can't have two accounts.
//! Based on email." A signup that appears to fail gets retried, and the person ends up with two
//! accounts, two workspaces and two billing relationships.
//!
//! This module is the ONE place the refusal is spelled, so every writer says the same thing:
//!
//! * [`EMAIL_TAKEN`] — the sentence a person reads. It must always name the way forward, never
//!   just state the collision; a bare 409 leaves them with nothing to do.
//! * [`taken`] — the 409 that carries it.
//! * [`is_duplicate_email`] — recognises the database's own refusal. The unique indexes
//!   (`users_email_lower_key` on `lower(email)`, and the older case-sensitive `users_email_key`)
//!   are the real arbiter, because a fast-path SELECT cannot see a concurrent writer that has not
//!   committed yet. Every INSERT into `users` must map this to [`taken`], not to a raw 500.
//!
//! The product rule behind it: a duplicate attempt is REFUSED with a way back in. It is never
//! merged, never silently accepted, and never a deletion of the account that already exists.

use crate::error::AppError;

/// The sentence every door gives a caller whose address already owns an account.
///
/// Wording is deliberate and shared: a page may draw its own Sign in / Reset links around it, but
/// no door invents its own shorter variant (the doors used to say three different things, and two
/// of them gave no way forward at all).
pub const EMAIL_TAKEN: &str =
    "You already have an account with this email. Sign in, or reset your password.";

/// The refusal: **409** with [`EMAIL_TAKEN`].
pub fn taken() -> AppError {
    AppError::Conflict(EMAIL_TAKEN.to_string())
}

/// True when `err` is Postgres refusing a second row for one address.
///
/// Both spellings are recognised: `users_email_lower_key` is the case-insensitive index this app
/// now creates (`CREATE UNIQUE INDEX ... ON users (lower(email))`), and `users_email_key` is the
/// older case-sensitive constraint that is still present. Any other 23505 (a tenant slug, a plan
/// name) is NOT an email collision and must keep its own answer.
pub fn is_duplicate_email(err: &sqlx::Error) -> bool {
    let sqlx::Error::Database(db) = err else {
        return false;
    };
    if db.code().as_deref() != Some("23505") {
        return false;
    }
    matches!(
        db.constraint(),
        Some("users_email_lower_key") | Some("users_email_key")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentence_always_names_the_way_forward() {
        assert!(EMAIL_TAKEN.contains("Sign in"));
        assert!(EMAIL_TAKEN.contains("reset your password"));
        assert!(matches!(taken(), AppError::Conflict(_)));
    }
}
