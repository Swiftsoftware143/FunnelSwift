use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct Tenant {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub logo: Option<String>,
    pub colors: Option<serde_json::Value>,
    pub settings: Option<serde_json::Value>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct User {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub email: String,
    pub password_hash: String,
    pub name: String,
    pub role: String,
    pub is_active: bool,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
    /// When this account's owner closed it (2026-11-13, migration 132). `None` = open. A closure is
    /// a STATE, never a delete: the row, the workspace and every figure stay readable for the
    /// operator, while `login` / `forgot_password` / `reset_password` refuse it by name and the
    /// close handler has already moved the session line and revoked the workspace's API keys.
    pub closed_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub tenant_id: String,
    pub email: String,
    pub role: String,
    pub exp: usize,
    pub iat: usize,
    pub aud: Option<String>,
    pub iss: Option<String>,
    #[serde(default)]
    pub impersonating: Option<String>,
    /// The workspace this session is working in (`workspaces.id`). `None` on a token minted
    /// before the switcher shipped, or on an impersonation token — such a session resolves to the
    /// account's default workspace at the door that needs it. Switching re-mints the session with
    /// this set.
    #[serde(default)]
    pub wsid: Option<String>,
    /// TRUE when the credential was a durable API KEY rather than a person's session token
    /// (2026-11-24, fleet standard §3). Set by `api_keys::resolve_api_key` and by nothing else:
    /// a JWT can never carry it (`#[serde(default)]`, and the boundary decodes JWTs into this type
    /// without ever setting it). It exists so the boundary and the erasure handler can refuse an
    /// AGENT holding a customer's key from ending or wiping the account — the key reaches the same
    /// handlers a session does, so that door has to be shut explicitly.
    #[serde(default)]
    pub via_api_key: bool,
    /// WHERE this token came from: `login`, `signup`, `switch`, `impersonation`, `api_key`.
    /// Set by every mint site in this app and by nothing else; a token minted by hand with
    /// `JWT_SECRET` carries no origin, which is what `auth::session_provenance` refuses at the two
    /// doors that take money or mail a customer (kanban t_a14ad547).
    #[serde(default)]
    pub origin: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    /// OPTIONAL: the fleet's signup model is NAME + EMAIL only, and the four sibling apps mint a
    /// password when this is absent (kanban cron 2026-10-27). This door used to require it, so an
    /// integration or the native app's fallback posting the documented shape was refused 422
    /// "Enter your password." while /api/v1/auth/signup the same second answered 201. Absent or
    /// empty now mints one and mails it; a SUPPLIED password keeps the 6-character policy below.
    #[serde(default)]
    pub password: String,
    pub name: String,
    pub tenant_name: Option<String>,
    /// The plan/product the visitor picked before signing up.
    ///
    /// The public signup page forwards it as `plan` (`/signup.html?plan=kinetic-pro` — the pricing
    /// cards have carried the slug since 2026-10-21), while API callers have always used
    /// `plan_slug`. BOTH names are accepted here, because a field that only one of the two callers
    /// can fill is a field that silently does nothing: measured live 2026-10-21, the page posted
    /// `plan: "kinetic-pro"` and this struct ignored it, so `register` seated the visitor on the
    /// Capture free tier while the page had just told them they picked Kinetic.
    #[serde(default, alias = "plan")]
    pub plan_slug: Option<String>,
    /// The username claimed at signup (David, 2026-12-30): kntcrd.com/<username> becomes this
    /// workspace's home path and every card nests under it. Optional at the wire level; saved as
    /// the tenant's `subdomain` setting through `normalize_subdomain`.
    #[serde(default, alias = "subdomain")]
    pub username: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserResponse,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserResponse {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub role: String,
    pub tenant_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// `POST /api/v1/auth/initial-password` — the signup session's OWN choice of first password.
///
/// Only meaningful for an account whose minted first password never left the building; the door is
/// gated in SQL on `users.password_undelivered`, so this body can never overwrite a password the
/// customer already knows.
#[derive(Debug, Deserialize)]
pub struct InitialPasswordRequest {
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}
