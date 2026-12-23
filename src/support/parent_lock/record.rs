use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::domain::parental::Settings;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Parent {
    salt: String,
    rounds: u32,
    key: String,
}

impl Parent {
    /// An unreadable anchor or record parses to one that no password matches.
    pub(crate) fn parse(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "a parental controls key doesn't parse; every limit is on");
            Self::default()
        })
    }

    pub(crate) fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Slow: run it off the GTK thread.
    pub(crate) fn unlock(&self, password: &str) -> Option<Key> {
        if self.key.is_empty() {
            return None;
        }
        let key = Key::derive(password, &self.salt, self.rounds);
        (key.parent.key == self.key).then_some(key)
    }

    fn verifying_key(&self) -> Option<VerifyingKey> {
        let bytes: [u8; 32] = unhex(&self.key)?.try_into().ok()?;
        VerifyingKey::from_bytes(&bytes).ok()
    }
}

pub(crate) struct Key {
    parent: Parent,
    signing: SigningKey,
}

impl Key {
    /// Slow: run it off the GTK thread.
    pub(crate) fn new(password: &str, rounds: u32) -> Self {
        Self::derive(password, &hex(&rand::random::<[u8; 16]>()), rounds)
    }

    fn derive(password: &str, salt: &str, rounds: u32) -> Self {
        let mut seed = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(
            password.as_bytes(),
            salt.as_bytes(),
            rounds,
            &mut seed,
        );
        let signing = SigningKey::from_bytes(&seed);
        seed.fill(0);
        let parent = Parent {
            salt: salt.to_owned(),
            rounds,
            key: hex(signing.verifying_key().as_bytes()),
        };
        Self { parent, signing }
    }

    pub(crate) fn parent(&self) -> &Parent {
        &self.parent
    }

    pub(crate) fn sign(&self, settings: &Settings) -> Record {
        let settings = serde_json::to_string(settings).unwrap_or_default();
        let signature = hex(&self.signing.sign(settings.as_bytes()).to_bytes());
        Record {
            parent: self.parent.clone(),
            settings,
            signature,
        }
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key")
            .field("parent", &self.parent)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    #[serde(flatten)]
    pub(crate) parent: Parent,
    // Signed as text, so a newer build's settings still verify.
    settings: String,
    signature: String,
}

impl Record {
    /// An unreadable item turns every limit on, and no password unlocks it.
    pub(crate) fn parse(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "the parental controls item doesn't parse; every limit is on");
            Self::default()
        })
    }

    fn checked(&self, owner: &Parent) -> Option<Settings> {
        if self.parent != *owner {
            return None;
        }
        let key = owner.verifying_key()?;
        let signature = Signature::from_slice(&unhex(&self.signature)?).ok()?;
        key.verify(self.settings.as_bytes(), &signature).ok()?;
        serde_json::from_str(&self.settings).ok()
    }
}

/// Under an anchor, a record its key didn't sign puts every limit on.
pub(crate) fn effective(anchor: Option<&Parent>, record: Option<&Record>) -> Option<Settings> {
    let owner = anchor.or(record.map(|record| &record.parent))?;
    Some(
        record
            .and_then(|record| record.checked(owner))
            .unwrap_or_default(),
    )
}

pub(crate) fn owner<'a>(
    anchor: Option<&'a Parent>,
    record: Option<&'a Record>,
) -> Option<&'a Parent> {
    anchor.or(record.map(|record| &record.parent))
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::parental::Limit;

    fn loose() -> Settings {
        Settings {
            enabled: false,
            ..Settings::default()
        }
    }

    #[test]
    fn right_password_unlocks() {
        let key = Key::new("hunter22", 10);
        let parent = key.parent().clone();
        assert!(parent.unlock("hunter22").is_some());
        assert!(parent.unlock("hunter23").is_none());
        assert!(parent.unlock("").is_none());
    }

    #[test]
    fn salt_differs_per_key() {
        assert_ne!(Key::new("same", 10).parent(), Key::new("same", 10).parent());
    }

    #[test]
    fn signed_record_round_trips() {
        let key = Key::new("pw", 10);
        let record = key.sign(&loose());
        let bytes = serde_json::to_vec(&record).expect("serializes");
        let read = Record::parse(&bytes);
        assert_eq!(read, record);
        assert_eq!(effective(None, Some(&read)), Some(loose()));
    }

    #[test]
    fn nothing_stored_is_off() {
        assert_eq!(effective(None, None), None);
    }

    #[test]
    fn anchor_alone_turns_all_on() {
        let key = Key::new("pw", 10);
        let settings = effective(Some(key.parent()), None).expect("on");
        assert!(Limit::ALL.iter().all(|limit| settings.blocks(*limit)));
    }

    #[test]
    fn anchor_accepts_its_own_record() {
        let key = Key::new("pw", 10);
        let record = key.sign(&loose());
        assert_eq!(effective(Some(key.parent()), Some(&record)), Some(loose()));
    }

    #[test]
    fn forged_record_ignored_under_anchor() {
        let parent = Key::new("parent", 10);
        let child = Key::new("child", 10);
        let forged = child.sign(&loose());
        assert_eq!(
            effective(Some(parent.parent()), Some(&forged)),
            Some(Settings::default())
        );
        assert_eq!(
            owner(Some(parent.parent()), Some(&forged)),
            Some(parent.parent())
        );
    }

    #[test]
    fn edited_settings_fail_signature() {
        let key = Key::new("pw", 10);
        let mut record = key.sign(&Settings::default());
        record.settings = serde_json::to_string(&loose()).expect("serializes");
        assert_eq!(
            effective(Some(key.parent()), Some(&record)),
            Some(Settings::default())
        );
        assert_eq!(effective(None, Some(&record)), Some(Settings::default()));
    }

    #[test]
    fn corrupt_item_locks_everything() {
        let record = Record::parse(b"not json");
        let settings = effective(None, Some(&record)).expect("on");
        assert!(Limit::ALL.iter().all(|limit| settings.blocks(*limit)));
        assert!(record.parent.unlock("").is_none(), "no password unlocks it");
    }

    #[test]
    fn corrupt_anchor_fails_closed() {
        let anchor = Parent::parse(b"{");
        let record = Key::new("pw", 10).sign(&loose());
        assert_eq!(
            effective(Some(&anchor), Some(&record)),
            Some(Settings::default())
        );
        assert!(anchor.unlock("pw").is_none());
    }

    #[test]
    fn anchor_json_round_trips() {
        let key = Key::new("pw", 10);
        let anchor = Parent::parse(key.parent().to_json().as_bytes());
        assert_eq!(&anchor, key.parent());
        assert!(anchor.unlock("pw").is_some());
    }

    #[test]
    fn unhex_rejects_bad_text() {
        assert_eq!(unhex("0aff"), Some(vec![0x0a, 0xff]));
        assert_eq!(unhex("0af"), None);
        assert_eq!(unhex("zz"), None);
    }
}
