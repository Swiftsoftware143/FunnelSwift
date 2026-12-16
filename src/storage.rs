//! Cloudflare R2 storage — the account media library's byte home.
//!
//! David 2026-12-16: the media bucket is the DEFAULT store for the Library MEDIA tab. Postgres
//! keeps METADATA only (`media_assets.r2_key`); the bytes live in R2 and are served by a SIGNED
//! URL the app mints at read time (or a public URL when R2_PUBLIC_BASE/R2_PUBLIC_DEV is set).
//!
//! This module is a deliberately small S3 client: R2 speaks the S3 API and the app needs four
//! verbs (put, get, delete) plus a presigned GET for one bucket. Pulling in the full AWS SDK
//! would add a large compile for that — and this box builds one binary at a time.
//!
//! Signature: AWS SigV4, service `s3`, region `auto` (R2's fixed region). The body hash is
//! computed (never `UNSIGNED-PAYLOAD` on a PUT), so a truncated PUT cannot be silently accepted.
//!
//! Configuration comes from the environment (the compose file loads
//! `/opt/swift/secure/r2-funnelswift-media.env`):
//!   R2_ENDPOINT, R2_BUCKET, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY,
//!   R2_PUBLIC_BASE (or the older R2_PUBLIC_DEV) — the public host that serves the bucket (optional;
//!   when absent the app mints presigned URLs instead).
//!
//! Absent configuration is NOT an error at boot: `R2::from_env()` returns `None`, uploads answer an
//! honest "cloud storage is not configured" refusal instead of quietly writing bytes to Postgres.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct R2 {
    endpoint: String,
    bucket: String,
    access_key: String,
    secret_key: String,
    public_base: Option<String>,
    http: reqwest::Client,
}

fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A key is a `/`-separated path; each segment is escaped, the separators are kept.
fn encode_key(key: &str) -> String {
    key.split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl R2 {
    /// Read the configuration from the environment. `None` = this deployment has no bucket wired.
    pub fn from_env() -> Option<Self> {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let endpoint = get("R2_ENDPOINT")?;
        let bucket = get("R2_BUCKET")?;
        let access_key = get("R2_ACCESS_KEY_ID")?;
        let secret_key = get("R2_SECRET_ACCESS_KEY")?;
        // A public base is optional: when configured, the app returns permanent public URLs;
        // when absent, it mints presigned URLs (still served directly from R2).
        let public_base = get("R2_PUBLIC_BASE").or_else(|| get("R2_PUBLIC_DEV"));
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .ok()?;
        Some(Self {
            endpoint: endpoint.trim_end_matches('/').to_string(),
            bucket,
            access_key,
            secret_key,
            public_base: public_base.map(|s| s.trim_end_matches('/').to_string()),
            http,
        })
    }

    pub fn public_base(&self) -> Option<&str> {
        self.public_base.as_deref()
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// A permanent public URL when a public base is configured, else `None` (caller mints a signed
    /// URL instead). Never returns a bare bucket host.
    pub fn public_url(&self, key: &str) -> Option<String> {
        self.public_base
            .as_ref()
            .map(|base| format!("{base}/{}", encode_key(key)))
    }

    fn host(&self) -> String {
        self.endpoint
            .split("//")
            .nth(1)
            .unwrap_or(&self.endpoint)
            .to_string()
    }

    fn signing_key(&self, day: &str) -> Vec<u8> {
        let mut k = HmacSha256::new_from_slice(format!("AWS4{}", self.secret_key).as_bytes())
            .expect("hmac accepts any key length");
        k.update(day.as_bytes());
        let k_date = k.finalize().into_bytes();
        let mut k = HmacSha256::new_from_slice(&k_date).expect("hmac accepts any key length");
        k.update(b"auto");
        let k_region = k.finalize().into_bytes();
        let mut k = HmacSha256::new_from_slice(&k_region).expect("hmac accepts any key length");
        k.update(b"s3");
        let k_service = k.finalize().into_bytes();
        let mut k = HmacSha256::new_from_slice(&k_service).expect("hmac accepts any key length");
        k.update(b"aws4_request");
        k.finalize().into_bytes().to_vec()
    }

    /// The `Authorization` header plus the two headers it signs. `payload` is hashed even for
    /// DELETE/GET (empty body hash), so every verb signs the same three headers.
    fn signed_headers(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
    ) -> reqwest::header::HeaderMap {
        let host = self.host();
        let path = format!("/{}/{}", encode_key(&self.bucket), encode_key(key));
        let now = chrono::Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let day = now.format("%Y%m%d").to_string();
        let payload_hash = sha256_hex(payload);

        let canonical_headers =
            format!("host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
        let signed = "host;x-amz-content-sha256;x-amz-date";
        let canonical_request =
            format!("{method}\n{path}\n\n{canonical_headers}\n{signed}\n{payload_hash}");
        let scope = format!("{day}/auto/s3/aws4_request");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_signing = self.signing_key(&day);
        let mut k = HmacSha256::new_from_slice(&k_signing).expect("hmac accepts any key length");
        k.update(string_to_sign.as_bytes());
        let signature = hex::encode(k.finalize().into_bytes());

        let mut headers = reqwest::header::HeaderMap::new();
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}",
            self.access_key
        );
        headers.insert(
            reqwest::header::AUTHORIZATION,
            reqwest::header::HeaderValue::from_str(&auth).expect("ascii header"),
        );
        headers.insert(
            "x-amz-content-sha256",
            reqwest::header::HeaderValue::from_str(&payload_hash).expect("hex header"),
        );
        headers.insert(
            "x-amz-date",
            reqwest::header::HeaderValue::from_str(&amz_date).expect("date header"),
        );
        headers.insert(
            reqwest::header::HOST,
            reqwest::header::HeaderValue::from_str(&host).expect("host header"),
        );
        headers
    }

    fn url(&self, key: &str) -> String {
        format!(
            "{}/{}",
            self.endpoint,
            encode_key(&format!("{}/{}", self.bucket, key))
        )
    }

    /// Store one object. `cache_immutable` sets the year-long cache every variant wants (the key
    /// changes when the bytes change); false is for objects that may be replaced.
    pub async fn put(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
        cache_immutable: bool,
    ) -> Result<(), String> {
        let mut headers = self.signed_headers("PUT", key, &bytes);
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_str(content_type)
                .map_err(|_| "invalid content type".to_string())?,
        );
        headers.insert(
            reqwest::header::CACHE_CONTROL,
            reqwest::header::HeaderValue::from_static(if cache_immutable {
                "public, max-age=31536000, immutable"
            } else {
                "public, max-age=300"
            }),
        );
        let resp = self
            .http
            .put(self.url(key))
            .headers(headers)
            .body(bytes)
            .send()
            .await
            .map_err(|e| format!("bucket unreachable: {e}"))?;
        if resp.status().is_success() {
            Ok(())
        } else {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            Err(format!(
                "bucket refused the upload ({status}): {}",
                body.chars().take(300).collect::<String>()
            ))
        }
    }

    /// Read one object back — used when the app needs the pixels of an object that lives in the
    /// bucket rather than in Postgres.
    pub async fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        let headers = self.signed_headers("GET", key, b"");
        let resp = self
            .http
            .get(self.url(key))
            .headers(headers)
            .send()
            .await
            .map_err(|e| format!("bucket unreachable: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("bucket answered {}", resp.status()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| format!("could not read the object: {e}"))
    }

    pub async fn delete(&self, key: &str) -> Result<(), String> {
        let headers = self.signed_headers("DELETE", key, b"");
        let resp = self
            .http
            .delete(self.url(key))
            .headers(headers)
            .send()
            .await
            .map_err(|e| format!("bucket unreachable: {e}"))?;
        // S3 answers 204 for a delete whether or not the object existed; 404 is also fine here.
        if resp.status().is_success() || resp.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(format!("bucket answered {}", resp.status()))
        }
    }

    /// A presigned GET URL the browser fetches directly from the bucket — used when no public base
    /// is configured. SigV4 query-parameter auth, valid for `expires_secs` (max 604800 = 7 days).
    /// The bucket stays PRIVATE: only this URL can fetch the object, and only until it expires.
    pub fn presign_get(&self, key: &str, expires_secs: u32) -> String {
        let host = self.host();
        let path = format!("/{}/{}", encode_key(&self.bucket), encode_key(key));
        let now = chrono::Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let day = now.format("%Y%m%d").to_string();
        let scope = format!("{day}/auto/s3/aws4_request");
        let credential = format!("{}/{}", self.access_key, scope);

        // The query params, sorted, each URL-encoded (canonical query string order matters).
        let qs = format!(
            "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={}&X-Amz-Date={amz_date}&X-Amz-Expires={expires_secs}&X-Amz-SignedHeaders=host",
            encode_segment(&credential)
        );

        let canonical_request = format!("GET\n{path}\n{qs}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_signing = self.signing_key(&day);
        let mut k = HmacSha256::new_from_slice(&k_signing).expect("hmac accepts any key length");
        k.update(string_to_sign.as_bytes());
        let signature = hex::encode(k.finalize().into_bytes());

        format!(
            "https://{host}/{bucket}/{key}?{qs}&X-Amz-Signature={signature}",
            host = host,
            bucket = encode_key(&self.bucket),
            key = encode_key(key),
        )
    }
}
