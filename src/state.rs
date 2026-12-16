use sqlx::PgPool;

use crate::db::SchemaStatus;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub db: PgPool,
    /// Failed-sign-in counter for the password route (see `crate::login_throttle`).
    pub login_throttle: crate::login_throttle::LoginThrottle,
    /// Boot-time migration verdict (kanban t_c3823fd1). `GET /api/health` reads it so a release
    /// whose migration never applied is queryable/alertable instead of visible only in
    /// `docker logs`.
    pub schema: SchemaStatus,
    pub jwt_secret: String,
    pub internal_sync_key: String,
    pub workflowswift_url: String,
    pub coreswift_url: String,
    /// Cloudflare R2 media store (`R2::from_env()` = None when no bucket is wired). The Library
    /// MEDIA tab uses it; a missing bucket makes uploads refuse with an honest message.
    pub r2: Option<crate::storage::R2>,
}

impl AppState {
    pub fn new(
        pool: PgPool,
        schema: SchemaStatus,
        jwt_secret: String,
        internal_sync_key: String,
        workflowswift_url: String,
        coreswift_url: String,
    ) -> Self {
        Self {
            db: pool.clone(),
            pool,
            login_throttle: crate::login_throttle::LoginThrottle::new(),
            schema,
            jwt_secret,
            internal_sync_key,
            workflowswift_url,
            coreswift_url,
            r2: crate::storage::R2::from_env(),
        }
    }
}
