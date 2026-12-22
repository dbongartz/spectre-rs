//! The derivation itself: secret to [`UserKey`] to [`SiteKey`] to password.
//!
//! Each step only accepts the previous step's result, so keys can't be mixed up.

use std::fmt;
use std::num::NonZeroU32;

use hmac::{KeyInit, Mac};
use secstr::{SecStr, SecUtf8};
use zeroize::Zeroizing;

use crate::result_type::{ResultType, char_class};

type HmacSha256 = hmac::Hmac<sha2::Sha256>;

/// A name is longer than the 4 GiB its length prefix can describe; holds which name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameTooLong(&'static str);

impl fmt::Display for NameTooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the {} is too long", self.0)
    }
}

impl std::error::Error for NameTooLong {}

/// What a result is for. Each purpose gives unrelated results for the same site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Logging in: a password.
    Authentication,
    /// Naming the account: a login name.
    Identification,
    /// Getting back in: the answer to a security question.
    Recovery,
}

impl Purpose {
    /// The type every Spectre client uses for this purpose unless told otherwise.
    #[must_use]
    pub const fn default_type(self) -> ResultType {
        match self {
            Self::Authentication => ResultType::Long,
            Self::Identification => ResultType::Name,
            Self::Recovery => ResultType::Phrase,
        }
    }

    const fn scope(self) -> &'static [u8] {
        match self {
            Self::Authentication => b"com.lyndir.masterpassword",
            Self::Identification => b"com.lyndir.masterpassword.login",
            Self::Recovery => b"com.lyndir.masterpassword.answer",
        }
    }
}

/// The key for one user, from which the keys for all their sites follow.
#[derive(Debug, Clone)]
pub struct UserKey(SecStr);

impl UserKey {
    /// Derives the key from the user name and secret. This is the slow step (scrypt), so derive
    /// it once and reuse it for every site and purpose.
    ///
    /// # Errors
    ///
    /// [`NameTooLong`] if the user name is 4 GiB or longer.
    ///
    /// # Panics
    ///
    /// Never: the scrypt parameters and key length are fixed, valid constants.
    pub fn derive(user_name: &str, user_secret: &SecStr) -> Result<Self, NameTooLong> {
        const LOG2_N: u8 = 15;
        const R: u32 = 8;
        const P: u32 = 2;
        const KEY_LEN: usize = 64;

        // The algorithm always uses the authentication scope here, whatever the key is for.
        // Only the site key depends on the purpose.
        let salt = name_seed(Purpose::Authentication, user_name, "user name")?;
        let params = scrypt::Params::new(LOG2_N, R, P).expect("the scrypt parameters are valid");
        let mut key = SecStr::new(vec![0u8; KEY_LEN]);
        scrypt::scrypt(user_secret.unsecure(), &salt, &params, key.unsecure_mut())
            .expect("the key length is valid for scrypt");
        Ok(Self(key))
    }

    /// Derives the key for one site. Raise `counter` when the site needs a new password.
    ///
    /// The counter can't be 0, because other Spectre clients take that to mean "use the time".
    ///
    /// # Errors
    ///
    /// [`NameTooLong`] if the site name is 4 GiB or longer.
    pub fn site_key(
        &self,
        site_name: &str,
        purpose: Purpose,
        counter: NonZeroU32,
    ) -> Result<SiteKey, NameTooLong> {
        let mut message = name_seed(purpose, site_name, "site name")?;
        message.extend(counter.get().to_be_bytes());
        Ok(SiteKey(hmac_sha256(self.0.unsecure(), &message)))
    }
}

/// The key for one site, purpose and counter.
pub struct SiteKey(Zeroizing<[u8; 32]>);

impl SiteKey {
    /// Turns the key into a password, login name or answer of the given type.
    #[must_use]
    pub fn result(&self, kind: ResultType) -> SecUtf8 {
        let [template_byte, character_bytes @ ..] = &*self.0;
        let templates = kind.templates();
        let template = templates[usize::from(*template_byte) % templates.len()];

        // Collected straight into its final allocation, so no unprotected copy is left behind.
        let mut result = String::with_capacity(template.len());
        result.extend(template.chars().zip(character_bytes).map(|(class, &byte)| {
            let characters = char_class(class).as_bytes();
            // Character classes are ASCII, so a byte is a whole character.
            char::from(characters[usize::from(byte) % characters.len()])
        }));
        SecUtf8::from(result)
    }
}

impl fmt::Debug for SiteKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SiteKey(***SECRET***)")
    }
}

/// The purpose's scope, followed by the name, prefixed by its length in bytes.
fn name_seed(
    purpose: Purpose,
    name: &str,
    name_kind: &'static str,
) -> Result<Vec<u8>, NameTooLong> {
    let name_length = u32::try_from(name.len()).map_err(|_| NameTooLong(name_kind))?;
    let mut seed = Vec::with_capacity(purpose.scope().len() + 4 + name.len());
    seed.extend(purpose.scope());
    seed.extend(name_length.to_be_bytes());
    seed.extend(name.bytes());
    Ok(seed)
}

pub(crate) fn hmac_sha256(key: &[u8], message: &[u8]) -> Zeroizing<[u8; 32]> {
    let mac = HmacSha256::new_from_slice(key).expect("HMAC accepts keys of any length");
    Zeroizing::new(mac.chain_update(message).finalize().into_bytes().into())
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;

    const USER: &str = "Robert Lee Mitchell";
    const SECRET: &str = "banana colored duckling";
    const SITE: &str = "spectre.app";

    /// scrypt is deliberately slow, so the tests share one key.
    static USER_KEY: LazyLock<UserKey> = LazyLock::new(|| user_key(USER, SECRET));

    fn user_key(user_name: &str, secret: &str) -> UserKey {
        UserKey::derive(user_name, &SecStr::from(secret)).unwrap()
    }

    fn result(
        key: &UserKey,
        site: &str,
        purpose: Purpose,
        counter: u32,
        kind: ResultType,
    ) -> String {
        let counter = NonZeroU32::new(counter).unwrap();
        let site_key = key.site_key(site, purpose, counter).unwrap();
        site_key.result(kind).unsecure().to_owned()
    }

    fn long(key: &UserKey, site: &str, counter: u32) -> String {
        result(
            key,
            site,
            Purpose::Authentication,
            counter,
            ResultType::Long,
        )
    }

    // The next three tests are the version 3 cases of the official test suite, `spectre_tests.xml`
    // in <https://gitlab.com/spectre.app/cli>. They must never change: a mismatch means every
    // user's passwords would change.

    #[test]
    fn official_vectors_for_every_type() {
        let expected = [
            (ResultType::Maximum, "FB22U#U*LPFWlWxaxK2."),
            (ResultType::Long, "ReqoCenuXonu1?"),
            (ResultType::Medium, "ReqMon0)"),
            (ResultType::Basic, "FLI88cDK"),
            (ResultType::Short, "Req8"),
            (ResultType::Pin, "3648"),
            (ResultType::Name, "reqmonajo"),
            (ResultType::Phrase, "re monnu mit jededda"),
        ];
        assert_eq!(expected.map(|(kind, _)| kind), ResultType::ALL);
        for (kind, expected) in expected {
            let actual = result(&USER_KEY, SITE, Purpose::Authentication, 1, kind);
            assert_eq!(actual, expected, "{kind:?}");
        }
    }

    #[test]
    fn official_vectors_for_every_purpose() {
        for (purpose, expected) in [
            (Purpose::Authentication, "ReqoCenuXonu1?"),
            (Purpose::Identification, "wesruqori"),
            (Purpose::Recovery, "zowp quy roxzuyu qim"),
        ] {
            let actual = result(&USER_KEY, SITE, purpose, 1, purpose.default_type());
            assert_eq!(actual, expected, "{purpose:?}");
        }
    }

    /// Names are length-prefixed by their UTF-8 byte length, not their character count.
    #[test]
    fn official_vectors_for_unusual_input() {
        assert_eq!(long(&user_key("⛄", SECRET), SITE, 1), "Wewa9$YaqdDaje");
        assert_eq!(long(&user_key(USER, "⛄"), SITE, 1), "TeweBacg0$Tobe");
        assert_eq!(long(&USER_KEY, "⛄", 1), "LiheCuwhSerz6)");
        assert_eq!(long(&USER_KEY, SITE, u32::MAX - 1), "LoqiWarcFetd6(");
    }

    /// The vectors of the original Master Password, and values pinned from this implementation.
    #[test]
    fn other_values_are_stable() {
        let site = "masterpasswordapp.com";
        assert_eq!(long(&USER_KEY, site, 1), "Jejr5[RepuSosp");
        assert_eq!(long(&USER_KEY, site, 2), "GornJuci5/Zafs");
        assert_eq!(long(&USER_KEY, site, u32::MAX), "XambHoqo6[Peni");
    }

    #[test]
    fn debug_output_hides_keys() {
        let site_key = USER_KEY
            .site_key(SITE, Purpose::Authentication, NonZeroU32::MIN)
            .unwrap();
        assert_eq!(format!("{site_key:?}"), "SiteKey(***SECRET***)");
        assert!(format!("{:?}", *USER_KEY).contains("SECRET"));
    }
}
