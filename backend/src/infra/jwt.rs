//! Access tokens: JSON Web Tokens signed with HS256.
//!
//! A token says who is logged in and in which session (`sub`, `sid`). On its
//! own it is not a proof of anything: every request must also find that
//! session alive in Redis, which is what makes logout immediate. Only this
//! service holds the secret, so only this service can issue a valid token.

use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode, errors::ErrorKind,
};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// Below this length a key is too weak to bother with, whatever the
/// configuration says. [`Jwt::new`] refuses it.
const MIN_SECRET_LEN: usize = 32;

/// What a token asserts. `sub` is the user ID; `sid` is the login session the
/// token belongs to; `jti` tells two tokens of one session apart.
///
/// `sub` is a decimal string, not a number: the JWT standard makes it a
/// string, and the library counts a numeric one as missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub sid: String,
    pub jti: String,
    /// Issued at, seconds since the Unix epoch.
    pub iat: i64,
    /// Not valid at or after this time, seconds since the Unix epoch.
    pub exp: i64,
}

/// Why a token was not accepted. Neither variant carries detail on purpose:
/// a client learns that its token is no good, and nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// Malformed, forged, signed with another key, or naming another
    /// algorithm. The only answer is to log in again.
    #[error("the token is not valid")]
    Invalid,
    /// Well signed, but past its `exp`. The client should renew it.
    #[error("the token has expired")]
    Expired,
}

#[derive(Clone)]
pub struct Jwt {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
}

impl Jwt {
    /// `secret` is the signing key from the configuration.
    pub fn new(secret: &str) -> Result<Self, AppError> {
        if secret.chars().count() < MIN_SECRET_LEN {
            return Err(AppError::bug(
                "the JWT secret is shorter than 32 characters",
            ));
        }
        let encoding = EncodingKey::from_secret(secret.as_bytes()).map_err(AppError::internal)?;
        let decoding = DecodingKey::from_secret(secret.as_bytes()).map_err(AppError::internal)?;
        let mut validation = Validation::new(Algorithm::HS256);
        // One process signs and verifies on one clock: there is no skew to be
        // lenient about, and a token must not outlive its own `exp`.
        validation.leeway = 0;
        validation.set_required_spec_claims(&["exp", "sub"]);
        Ok(Self {
            encoding,
            decoding,
            validation,
        })
    }

    pub fn sign(&self, claims: &Claims) -> Result<String, AppError> {
        encode(&Header::new(Algorithm::HS256), claims, &self.encoding).map_err(|error| {
            AppError::internal(std::io::Error::other(format!(
                "signing a token failed: {error}"
            )))
        })
    }

    /// Check the signature, the algorithm and the expiry, and give back what
    /// the token asserts.
    pub fn verify(&self, token: &str) -> Result<Claims, TokenError> {
        decode::<Claims>(token, &self.decoding, &self.validation)
            .map(|data| data.claims)
            .map_err(|error| match error.kind() {
                ErrorKind::ExpiredSignature => TokenError::Expired,
                _ => TokenError::Invalid,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use jsonwebtoken::{Algorithm, Header, encode};

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789";
    const OTHER_KEY: &str = "abcdefghijabcdefghijabcdefghijabcdefghij";

    fn claims(user_id: &str, seconds_left: i64) -> Claims {
        let now = Utc::now().timestamp();
        Claims {
            sub: user_id.to_owned(),
            sid: "session-1".to_owned(),
            jti: "token-1".to_owned(),
            iat: now,
            exp: now + seconds_left,
        }
    }

    #[test]
    fn round_trips_claims() {
        let jwt = Jwt::new(KEY).expect("keys");
        let expected = claims("42", 60);
        let token = jwt.sign(&expected).expect("sign");
        assert_eq!(jwt.verify(&token).expect("valid token"), expected);
    }

    #[test]
    fn rejects_a_tampered_token() {
        let jwt = Jwt::new(KEY).expect("keys");
        let victim = jwt.sign(&claims("42", 60)).expect("sign");
        let admin = jwt.sign(&claims("1", 60)).expect("sign");
        let victim: Vec<&str> = victim.split('.').collect();
        let admin: Vec<&str> = admin.split('.').collect();
        assert_eq!(victim.len(), 3, "a JWS has three segments");
        // The administrator's payload under the victim's signature.
        let forged = format!("{}.{}.{}", victim[0], admin[1], victim[2]);
        assert_eq!(
            jwt.verify(&forged).expect_err("forged token"),
            TokenError::Invalid
        );
    }

    #[test]
    fn rejects_an_expired_token() {
        let jwt = Jwt::new(KEY).expect("keys");
        let token = jwt.sign(&claims("42", -30)).expect("sign");
        assert_eq!(
            jwt.verify(&token).expect_err("expired token"),
            TokenError::Expired
        );
    }

    #[test]
    fn a_token_is_still_valid_just_before_it_expires() {
        let jwt = Jwt::new(KEY).expect("keys");
        let token = jwt.sign(&claims("42", 5)).expect("sign");
        assert!(jwt.verify(&token).is_ok());
    }

    #[test]
    fn rejects_a_token_signed_with_another_key() {
        let token = Jwt::new(KEY)
            .expect("keys")
            .sign(&claims("42", 60))
            .expect("sign");
        assert_eq!(
            Jwt::new(OTHER_KEY)
                .expect("keys")
                .verify(&token)
                .expect_err("foreign key"),
            TokenError::Invalid
        );
    }

    #[test]
    fn rejects_a_token_whose_header_names_another_algorithm() {
        // Signed with our key, but announcing HS512: the header must not get
        // to choose how the signature is checked.
        let key = jsonwebtoken::EncodingKey::from_secret(KEY.as_bytes()).expect("key");
        let token = encode(&Header::new(Algorithm::HS512), &claims("42", 60), &key).expect("sign");
        assert_eq!(
            Jwt::new(KEY)
                .expect("keys")
                .verify(&token)
                .expect_err("other algorithm"),
            TokenError::Invalid
        );
    }

    #[test]
    fn rejects_garbage() {
        let jwt = Jwt::new(KEY).expect("keys");
        // A valid header without a payload or signature is still invalid.
        let signed = jwt.sign(&claims("42", 60)).expect("sign");
        let header = signed.split_once('.').expect("JWT header").0;
        let incomplete = format!("{header}..");
        for garbage in ["", "a.b.c", "not a token", &incomplete] {
            assert_eq!(jwt.verify(garbage).expect_err(garbage), TokenError::Invalid);
        }
    }

    #[test]
    fn refuses_a_key_that_is_too_short() {
        assert!(Jwt::new("only-sixteen-char").is_err());
    }
}
