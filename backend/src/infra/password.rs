//! Password hashing: Argon2id, stored in the PHC string format.
//!
//! Every hash carries its own random salt and its parameters, so the cost can
//! be raised later without invalidating stored passwords: verification reads
//! the parameters from the hash it checks.
//!
//! The library compares the computed and the stored output in constant time,
//! so a wrong password does not reveal how much of it was right.

use argon2::{
    Algorithm, Argon2, Params, PasswordHasher as _, PasswordVerifier as _, Version,
    password_hash::phc::PasswordHash,
};

use crate::{error::AppError, shared::random};

#[derive(Clone)]
pub struct PasswordHasher {
    argon2: Argon2<'static>,
    /// The hash of a random secret that was thrown away. Checking a password
    /// against it costs exactly what a real check costs.
    decoy: PasswordHash,
}

impl PasswordHasher {
    /// `memory_kib`, `iterations` and `parallelism` are the Argon2 cost
    /// parameters. The configuration has already checked them against the
    /// floor that applies to the environment.
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Result<Self, AppError> {
        let params = Params::new(memory_kib, iterations, parallelism, None)
            .map_err(|error| AppError::bug(format!("unusable Argon2 parameters: {error}")))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let decoy = hash_with(&argon2, &random::hex(32))?;
        Ok(Self { argon2, decoy })
    }

    /// The PHC string to store, in the form `$argon2id$v=19$m=…`.
    pub fn hash(&self, password: &str) -> Result<String, AppError> {
        hash_with(&self.argon2, password).map(|hash| hash.to_string())
    }

    /// Whether `password` matches `stored`. A stored value that is damaged, or
    /// that was not produced by us, never matches.
    pub fn verify(&self, password: &str, stored: &str) -> bool {
        let Ok(hash) = PasswordHash::new(stored) else {
            tracing::warn!("a stored password hash is not in PHC format");
            return false;
        };
        // We only ever write Argon2id. A hash that names another variant was
        // not written by us and is not trusted to be strong enough.
        if hash.algorithm.as_str() != Algorithm::Argon2id.ident().as_str() {
            tracing::warn!("a stored password hash names another Argon2 variant");
            return false;
        }
        self.argon2
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    }

    /// For a login attempt whose username does not exist. Always false, but it
    /// takes as long as [`verify`](Self::verify) does, so a caller cannot
    /// tell "no such user" from "wrong password" by the clock.
    pub fn verify_absent_user(&self, password: &str) -> bool {
        self.argon2
            .verify_password(password.as_bytes(), &self.decoy)
            .is_ok()
    }
}

impl std::fmt::Debug for PasswordHasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Parameters are fine to log; the decoy hash is not.
        let params = self.argon2.params();
        f.debug_struct("PasswordHasher")
            .field("variant", &"argon2id")
            .field(
                "cost",
                &format_args!(
                    "m={},t={},p={}",
                    params.m_cost(),
                    params.t_cost(),
                    params.p_cost()
                ),
            )
            .finish()
    }
}

fn hash_with(argon2: &Argon2<'_>, password: &str) -> Result<PasswordHash, AppError> {
    argon2.hash_password(password.as_bytes()).map_err(|error| {
        AppError::internal(std::io::Error::other(format!(
            "hashing a password failed: {error}"
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A published Argon2id hash of the password `password` (parameters
    /// `m=65536,t=2,p=1`), taken from the `phc-rs` test vectors. Verifying it
    /// proves we read a format other tools produce.
    const PUBLISHED_HASH: &str =
        "$argon2id$v=19$m=65536,t=2,p=1$c29tZXNhbHQ$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc";

    /// Cheap parameters, so most tests stay fast.
    fn fast() -> PasswordHasher {
        PasswordHasher::new(1024, 1, 1).expect("valid parameters")
    }

    #[test]
    fn hash_differs_for_same_password() {
        let hasher = fast();
        let first = hasher.hash("correct horse battery").expect("hash");
        let second = hasher.hash("correct horse battery").expect("hash");
        assert_ne!(first, second, "every hash needs its own random salt");
        for hash in [&first, &second] {
            assert!(
                hash.starts_with("$argon2id$v=19$m=1024,t=1,p=1$"),
                "not a PHC string: {hash}"
            );
            assert!(!hash.contains("correct"), "the password leaked into {hash}");
        }
    }

    #[test]
    fn verify_accepts_the_right_password() {
        let hasher = fast();
        let stored = hasher.hash("correct horse battery").expect("hash");
        assert!(hasher.verify("correct horse battery", &stored));
    }

    #[test]
    fn verify_rejects_a_wrong_password() {
        let hasher = fast();
        let stored = hasher.hash("correct horse battery").expect("hash");
        assert!(!hasher.verify("correct horse batterY", &stored));
        assert!(!hasher.verify("", &stored));
    }

    #[test]
    fn verify_rejects_a_damaged_stored_hash() {
        let hasher = fast();
        for damaged in ["", "not-a-hash", "$argon2id$v=19$m=1024,t=1,p=1$c2FsdA"] {
            assert!(
                !hasher.verify("anything", damaged),
                "a damaged hash must never match: {damaged:?}"
            );
        }
    }

    #[test]
    fn verify_rejects_the_weaker_argon2_variants() {
        // `$argon2i$…` is a published, valid hash of `password`. We only ever
        // create Argon2id, so anything else in the database was not put there
        // by us and must not open a door.
        let argon2i = "$argon2i$v=19$m=65536,t=1,p=1$c29tZXNhbHQAAAAAAAAAAA$+r0d29hqEB0yasKr55ZgICsQGSkl0v0kgwhd+U3wyRo";
        assert!(!fast().verify("password", argon2i));
    }

    #[test]
    fn verifies_a_hash_made_by_another_tool() {
        // The parameters come from the hash, not from our configuration.
        assert!(fast().verify("password", PUBLISHED_HASH));
        assert!(!fast().verify("sassword", PUBLISHED_HASH));
    }

    #[test]
    fn dummy_hash_behaves_like_a_real_one() {
        let hasher = PasswordHasher::new(19 * 1024, 2, 1).expect("valid parameters");
        let stored = hasher.hash("some password").expect("hash");

        let started = Instant::now();
        assert!(hasher.verify("some password", &stored));
        let real = started.elapsed();

        // Nothing a caller sends may ever pass the check against the decoy,
        // and the attempt must cost the same as a real one.
        let started = Instant::now();
        for sent in ["some password", "", "admin", "password"] {
            assert!(
                !hasher.verify_absent_user(sent),
                "{sent:?} passed the decoy"
            );
        }
        let decoy = started.elapsed() / 4;

        let ratio = decoy.as_secs_f64() / real.as_secs_f64();
        assert!(
            (0.2..=5.0).contains(&ratio),
            "a decoy check took {decoy:?} against {real:?} for a real one"
        );
    }

    #[test]
    fn rejects_parameters_argon2_cannot_use() {
        // Argon2 needs at least 8 KiB of memory per thread.
        assert!(PasswordHasher::new(8, 1, 2).is_err());
        assert!(PasswordHasher::new(19 * 1024, 0, 1).is_err());
    }
}
