use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use my_http_utils::encryption::{
    EncryptedBody, HttpBodyDecryptError, HttpBodyEncryptionKey, HttpBodyEncryptionKeyError,
    AES128GCM_CONTENT_ENCODING,
};
use rust_extensions::date_time::DateTimeAsMicroseconds;

use crate::replay_guard::{Replay, ReplayGuard};

/// A key for `Content-Encoding: aes128gcm` bodies with the id the application knows it by: an
/// [`HttpBodyEncryptionKey`] of my-http-utils (32 random bytes, `openssl rand -base64 32`) and a
/// name. It derefs to that key, so `key.encrypt(..)` and `key.decrypt(..)` are the standard's own,
/// and it goes wherever an `&HttpBodyEncryptionKey` does -
/// [`HttpResultBuilder::encode`](crate::HttpResultBuilder::encode) among them.
///
/// Cloning it is cheap and does not copy the key: every clone shares it, and its bytes are wiped
/// once the last clone is dropped. `Debug` shows the id, never the key.
#[derive(Clone)]
pub struct BodyEncryptionKey {
    inner: Arc<BodyEncryptionKeyInner>,
}

struct BodyEncryptionKeyInner {
    id: String,
    key: HttpBodyEncryptionKey,
}

impl BodyEncryptionKey {
    /// The length of a key, in bytes.
    pub const LEN: usize = HttpBodyEncryptionKey::LEN;

    pub fn new(id: impl Into<String>, key: HttpBodyEncryptionKey) -> Self {
        Self {
            inner: Arc::new(BodyEncryptionKeyInner { id: id.into(), key }),
        }
    }

    /// The key written as standard base64, 44 characters. Whitespace around it is not part of it:
    /// a key pasted from a password manager often ends with a line break. The error never repeats
    /// what it was given.
    pub fn from_base64(
        id: impl Into<String>,
        text: &str,
    ) -> Result<Self, HttpBodyEncryptionKeyError> {
        Ok(Self::new(id, HttpBodyEncryptionKey::from_base64(text)?))
    }

    /// Exactly 32 bytes.
    pub fn from_bytes(
        id: impl Into<String>,
        bytes: &[u8],
    ) -> Result<Self, HttpBodyEncryptionKeyError> {
        Ok(Self::new(id, HttpBodyEncryptionKey::from_bytes(bytes)?))
    }

    pub fn get_id(&self) -> &str {
        &self.inner.id
    }
}

impl std::ops::Deref for BodyEncryptionKey {
    type Target = HttpBodyEncryptionKey;

    fn deref(&self) -> &HttpBodyEncryptionKey {
        &self.inner.key
    }
}

impl std::fmt::Debug for BodyEncryptionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BodyEncryptionKey")
            .field("id", &self.inner.id)
            .finish_non_exhaustive()
    }
}

/// The keys a request body announced with `Content-Encoding: aes128gcm` is decrypted with.
/// There can be several at once: one per client, or an old one and a new one while a key is
/// being rotated. Each is tried in turn until one opens the body.
///
/// Handed to the server with
/// [`MyHttpServer::set_body_encryption_keys`](crate::MyHttpServer::set_body_encryption_keys), as an
/// `Arc` the application keeps too: [`set`](Self::set) replaces the keys while the server runs, so
/// keys that only arrive after the start are used from the next body read on.
///
/// It also refuses replays. A request body carries the sender's clock and a fresh salt, and a body
/// is accepted only when its clock is within [`max_clock_skew`](Self::with_max_clock_skew) of the
/// server's (10 seconds by default, in the past or in the future) and its salt has not been
/// accepted before. A salt is kept with its timestamp until a copy would fail the clock check
/// anyway. Every server this `Arc` is handed to shares those salts.
///
/// An action that answers encrypted takes the key it wants by id and hands it to
/// [`HttpResultBuilder::encode`](crate::HttpResultBuilder::encode).
pub struct BodyEncryptionKeys {
    keys: RwLock<Arc<Vec<BodyEncryptionKey>>>,
    replay_guard: Arc<ReplayGuard>,
}

impl BodyEncryptionKeys {
    /// How far the sender's clock may be from the server's, either way, unless
    /// [`with_max_clock_skew`](Self::with_max_clock_skew) says otherwise.
    pub const DEFAULT_MAX_CLOCK_SKEW: Duration = Duration::from_secs(10);

    pub fn new(keys: Vec<BodyEncryptionKey>) -> Self {
        Self {
            keys: RwLock::new(Arc::new(keys)),
            replay_guard: Arc::new(ReplayGuard::new(Self::DEFAULT_MAX_CLOCK_SKEW)),
        }
    }

    /// How far the sender's clock (the timestamp a request body starts with) may be from the
    /// server's, in the past or in the future. A body further off is refused with `403`. The
    /// salts are kept that much longer too: a salt goes once its timestamp is `max` behind the
    /// server's clock, so a wider window costs memory for every body accepted in it.
    ///
    /// Both clocks are wall clocks: keep the clients and the server synchronised (NTP).
    pub fn with_max_clock_skew(mut self, max: Duration) -> Self {
        self.replay_guard = Arc::new(ReplayGuard::new(max));
        self
    }

    pub fn get_max_clock_skew(&self) -> Duration {
        self.replay_guard.max_clock_skew()
    }

    /// Replaces every key. A body that is being decrypted right now finishes with the keys it
    /// started with.
    pub fn set(&self, keys: Vec<BodyEncryptionKey>) {
        *self.keys.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(keys);
    }

    /// The key with this id. Ids are meant to be unique; if two keys share one, the first of them
    /// is given.
    pub fn get_by_id(&self, id: &str) -> Option<BodyEncryptionKey> {
        self.snapshot()
            .iter()
            .find(|key| key.get_id() == id)
            .cloned()
    }

    pub fn len(&self) -> usize {
        self.snapshot().len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshot().is_empty()
    }

    /// A plain aes128gcm `body` - an answer encrypted with
    /// [`encode`](crate::HttpResultBuilder::encode), say - decrypted with the first key that opens
    /// it, the keys tried in their order: what
    /// [`HttpBodyEncryptionKey::decrypt_with_any`] does with the keys of this list. With no keys
    /// at all nothing opens it: [`HttpBodyDecryptError::WrongKeyOrDamaged`].
    ///
    /// A request body is not plain aes128gcm: it starts with the sender's clock, and the server
    /// opens it as an [`EncryptedBody`].
    pub fn decrypt(&self, body: &[u8]) -> Result<Vec<u8>, HttpBodyDecryptError> {
        try_each_key(&self.snapshot(), |key| key.decrypt(body)).map(|(_, plain)| plain)
    }

    /// A request body opened the way the server opens one before an action runs - for whoever
    /// reads a body sent with `Content-Encoding: aes128gcm` itself (a proxy which decrypts what it
    /// passes on, say), so that it is accepted and refused exactly as the server would do it:
    /// decrypted as the standard's [`EncryptedBody`] with the first key of the list which opens
    /// it, then checked for a replay against the salts every server these keys are handed to
    /// keeps - a body opened here is a replay to them, and the other way round.
    ///
    /// `bytes` is the body as it came over the wire. Empty bytes are refused as
    /// [`HttpBodyDecryptError::NotEncrypted`]: the standard has an empty body be empty bytes, with
    /// nothing encrypted in them, so the caller hands one on as it is before it gets here.
    ///
    /// Decrypting is CPU work: open a large body on the blocking pool.
    pub fn open_request_body(
        &self,
        bytes: &[u8],
    ) -> Result<OpenedRequestBody, RequestBodyRefusal> {
        if bytes.is_empty() {
            return Err(RequestBodyRefusal::DoesNotOpen(
                HttpBodyDecryptError::NotEncrypted,
            ));
        }

        open_and_accept(&self.snapshot(), &self.replay_guard, bytes)
    }

    /// The keys as they are now. They are read once per body, so a `set` while a body is being
    /// decrypted does not change the keys it is tried with.
    pub(crate) fn snapshot(&self) -> Arc<Vec<BodyEncryptionKey>> {
        self.keys
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What every body decrypted with these keys is checked against, whichever server read it.
    pub(crate) fn replay_guard(&self) -> Arc<ReplayGuard> {
        self.replay_guard.clone()
    }
}

impl Default for BodyEncryptionKeys {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

/// `open` tried with each of `keys` in turn, the way
/// [`HttpBodyEncryptionKey::decrypt_with_any`] does it: only a key that does not open the body
/// sends it on to the next one. A body that is not aes128gcm at all, or that a key opened and
/// that is cut short, malformed or shorter than its clock, is refused on the spot: no other key
/// would do better.
fn try_each_key<T>(
    keys: &[BodyEncryptionKey],
    open: impl Fn(&HttpBodyEncryptionKey) -> Result<T, HttpBodyDecryptError>,
) -> Result<(&BodyEncryptionKey, T), HttpBodyDecryptError> {
    for key in keys {
        match open(key) {
            Ok(opened) => return Ok((key, opened)),
            Err(HttpBodyDecryptError::WrongKeyOrDamaged) => {}
            Err(err) => return Err(err),
        }
    }

    Err(HttpBodyDecryptError::WrongKeyOrDamaged)
}

/// A request body opened as the standard's [`EncryptedBody`] - the salt, the sender's clock and
/// the body - with the first of `keys` that opens it, and that key.
///
/// `bytes` are not empty. Empty bytes are an empty body to the standard, which opens them with
/// any key at all, so the caller hands them on before it gets here.
pub(crate) fn open_with_any_key<'k>(
    keys: &'k [BodyEncryptionKey],
    bytes: &[u8],
) -> Result<(&'k BodyEncryptionKey, EncryptedBody), HttpBodyDecryptError> {
    debug_assert!(!bytes.is_empty(), "empty bytes open with any key");

    try_each_key(keys, |key| EncryptedBody::decrypt(bytes, key))
}

/// `bytes` - not empty - opened with the first of `keys` which opens them, and accepted by
/// `replay_guard`: what the server does with an encrypted request body before the action runs, and
/// what [`BodyEncryptionKeys::open_request_body`] does for whoever opens one itself.
pub(crate) fn open_and_accept(
    keys: &[BodyEncryptionKey],
    replay_guard: &ReplayGuard,
    bytes: &[u8],
) -> Result<OpenedRequestBody, RequestBodyRefusal> {
    let (key, opened) = open_with_any_key(keys, bytes).map_err(RequestBodyRefusal::DoesNotOpen)?;

    let EncryptedBody {
        salt,
        timestamp,
        body,
    } = opened;

    // A replay is refused before anything else is done with the body - before a compressed one
    // is decompressed: a copy costs no more than its decryption.
    replay_guard.accept(salt, timestamp)?;

    Ok(OpenedRequestBody {
        encryption_info: EncryptionInfo::new(key.clone(), bytes, salt, timestamp),
        body,
    })
}

/// A request body [`BodyEncryptionKeys::open_request_body`] opened: how it came encrypted, and the
/// body itself - what the sender encrypted, without the clock it starts with.
///
/// `Debug` shows the length of the body, never the body: it is the plain text of something worth
/// encrypting.
pub struct OpenedRequestBody {
    /// The key which opened the body - to answer with, [`HttpResultBuilder::encode`](crate::HttpResultBuilder::encode)
    /// or [`HttpBodyEncryptionKey::encrypt`] - its salt and the sender's clock.
    pub encryption_info: EncryptionInfo,
    pub body: Vec<u8>,
}

impl std::fmt::Debug for OpenedRequestBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedRequestBody")
            .field("encryption_info", &self.encryption_info)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// Why a request body sent with `Content-Encoding: aes128gcm` was refused. The server answers it
/// before an action runs, and [`BodyEncryptionKeys::open_request_body`] gives it to whoever opens
/// a body itself: [`status_code`](Self::status_code) and the text (`Display`) are those of the
/// server's answer. The text never says how many keys there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestBodyRefusal {
    /// `400`: no key opens the body, it is damaged or cut short, or what opens is shorter than the
    /// sender's clock it starts with.
    DoesNotOpen(HttpBodyDecryptError),
    /// `403`: it opened, and the sender's clock is `off` from the server's - more than `max`, in the
    /// past or in the future.
    ClockOff { off: Duration, max: Duration },
    /// `403`: it opened, and a body with its salt was already accepted.
    SaltSeen,
}

impl RequestBodyRefusal {
    /// `400` for a body which does not open - the way a compressed body which does not decode is
    /// answered - and `403` for a replay.
    pub fn status_code(&self) -> u16 {
        match self {
            Self::DoesNotOpen(_) => 400,
            Self::ClockOff { .. } | Self::SaltSeen => 403,
        }
    }
}

impl std::fmt::Display for RequestBodyRefusal {
    /// What the server answers. For the clock it says by how much: a client whose clock drifts is
    /// refused on every call, and this is how it learns why.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DoesNotOpen(err) => write!(
                f,
                "Can not read the encrypted request body (Content-Encoding: {}): {}",
                AES128GCM_CONTENT_ENCODING, err
            ),
            Self::ClockOff { off, max } => write!(
                f,
                "Refused the encrypted request body (Content-Encoding: {}): the sender's clock (its timestamp) is {:?} off the server's clock, and at most {:?} either way is accepted",
                AES128GCM_CONTENT_ENCODING, off, max
            ),
            Self::SaltSeen => write!(
                f,
                "Refused the encrypted request body (Content-Encoding: {}): a body with this salt was already accepted. A body is accepted once: a retry encrypts it again",
                AES128GCM_CONTENT_ENCODING
            ),
        }
    }
}

impl std::error::Error for RequestBodyRefusal {}

impl From<Replay> for RequestBodyRefusal {
    fn from(replay: Replay) -> Self {
        match replay {
            Replay::ClockOff { off, max } => Self::ClockOff { off, max },
            Replay::SaltSeen => Self::SaltSeen,
        }
    }
}

/// How a request body came encrypted. The server fills it in when it decrypts a body sent with
/// `Content-Encoding: aes128gcm`, and whoever needs it reads it from the request:
/// [`HttpRequest::get_encryption_info`](crate::HttpRequest::get_encryption_info).
///
/// The body is the standard's [`EncryptedBody`]: the salt, the record size and the key id are the
/// first bytes of what came over the wire (RFC 8188 §2.1), and the sender's clock the first 8
/// bytes of what is decrypted. None of them is an HTTP header, so once the body is decrypted, this
/// is the only place they are kept.
#[derive(Debug, Clone)]
pub struct EncryptionInfo {
    /// The key of the server's list that opened the body. To answer with the key the client used,
    /// hand it to [`HttpResultBuilder::encode`](crate::HttpResultBuilder::encode).
    pub key: BodyEncryptionKey,
    /// The salt of the body ([`EncryptedBody::salt`]): 16 random bytes, fresh in every body.
    /// The server has already refused a body whose salt it had accepted before.
    pub salt: [u8; 16],
    /// The record size the body was written with: 4096 from my-http-utils.
    pub record_size: u32,
    /// The key id the sender wrote into the header of the body. Empty from my-http-utils: the key
    /// that opened the body is [`key`](Self::key) either way.
    pub header_key_id: Vec<u8>,
    /// The sender's clock when it encrypted the body ([`EncryptedBody::timestamp`]): unix
    /// microseconds. The server takes it off the body, and has already refused a body whose clock
    /// is too far off its own: see `docs/http-actions/encrypted-requests.md`.
    pub timestamp: DateTimeAsMicroseconds,
}

impl EncryptionInfo {
    /// `key` opened `bytes` - the body as it came over the wire - into `salt` and `timestamp`;
    /// the header of `bytes` gives the rest.
    pub(crate) fn new(
        key: BodyEncryptionKey,
        bytes: &[u8],
        salt: [u8; 16],
        timestamp: DateTimeAsMicroseconds,
    ) -> Self {
        let (record_size, header_key_id) = read_header(bytes);

        Self {
            key,
            salt,
            record_size,
            header_key_id: header_key_id.to_vec(),
            timestamp,
        }
    }
}

/// The record size and the key id of an aes128gcm header:
/// `salt (16) || rs (u32, big-endian) || idlen (1) || keyid (idlen)`. Read from a body a key has
/// opened, so the header is there; a header cut short reads as `0` and no key id.
fn read_header(bytes: &[u8]) -> (u32, &[u8]) {
    const RECORD_SIZE_AT: usize = 16;
    const KEY_ID_LEN_AT: usize = RECORD_SIZE_AT + 4;

    let record_size = bytes
        .get(RECORD_SIZE_AT..KEY_ID_LEN_AT)
        .and_then(|rs| rs.try_into().ok())
        .map(u32::from_be_bytes)
        .unwrap_or(0);

    let key_id = bytes
        .get(KEY_ID_LEN_AT)
        .and_then(|len| bytes.get(KEY_ID_LEN_AT + 1..KEY_ID_LEN_AT + 1 + *len as usize))
        .unwrap_or(&[]);

    (record_size, key_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    use HttpBodyDecryptError::*;

    fn http_key(byte: u8) -> HttpBodyEncryptionKey {
        HttpBodyEncryptionKey::from_bytes(&[byte; HttpBodyEncryptionKey::LEN]).unwrap()
    }

    fn key(id: &str, byte: u8) -> BodyEncryptionKey {
        BodyEncryptionKey::new(id, http_key(byte))
    }

    /// Whether `key` is the key made of `byte`: it opens what that key encrypted.
    fn is_key_of(key: &BodyEncryptionKey, byte: u8) -> bool {
        key.decrypt(&http_key(byte).encrypt(b"probe")).as_deref() == Ok(&b"probe"[..])
    }

    /// The standard key `AAEC...Hh8=`: the bytes 0 to 31.
    const STANDARD_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    #[test]
    fn a_key_is_base64_of_32_bytes() {
        let parsed =
            BodyEncryptionKey::from_base64("proxy", &format!("  {STANDARD_KEY}\n")).unwrap();
        assert_eq!(parsed.get_id(), "proxy");

        let bytes: Vec<u8> = (0..32).collect();
        let body = HttpBodyEncryptionKey::from_bytes(&bytes)
            .unwrap()
            .encrypt(b"data");
        assert_eq!(parsed.decrypt(&body).unwrap(), b"data");

        assert_eq!(
            BodyEncryptionKey::from_base64("proxy", "not base64!").unwrap_err(),
            HttpBodyEncryptionKeyError::NotBase64
        );
        // Base64 of 3 bytes.
        assert_eq!(
            BodyEncryptionKey::from_base64("proxy", "AAAA").unwrap_err(),
            HttpBodyEncryptionKeyError::WrongLength { len: 3 }
        );
        assert_eq!(
            BodyEncryptionKey::from_bytes("proxy", &[0; 31]).unwrap_err(),
            HttpBodyEncryptionKeyError::WrongLength { len: 31 }
        );
        assert!(is_key_of(
            &BodyEncryptionKey::from_bytes("x", &[6; 32]).unwrap(),
            6
        ));
    }

    #[test]
    fn debug_shows_the_id_and_not_the_key() {
        let text = format!("{:?}", key("proxy", 0xAB));

        assert_eq!(text, r#"BodyEncryptionKey { id: "proxy", .. }"#);
    }

    #[test]
    fn a_key_is_found_by_its_id() {
        let keys = BodyEncryptionKeys::new(vec![key("old", 1), key("new", 2)]);

        assert!(is_key_of(&keys.get_by_id("new").unwrap(), 2));
        assert!(is_key_of(&keys.get_by_id("old").unwrap(), 1));
        assert!(keys.get_by_id("other").is_none());
        assert!(keys.get_by_id("NEW").is_none());

        // The first of two keys that share an id.
        keys.set(vec![key("same", 3), key("same", 4)]);
        assert!(is_key_of(&keys.get_by_id("same").unwrap(), 3));
    }

    #[test]
    fn every_key_is_tried_until_one_opens_the_body() {
        let body = http_key(2).encrypt(b"hosts: {}\n");

        let keys = BodyEncryptionKeys::default();
        assert!(keys.is_empty());
        assert_eq!(keys.decrypt(&body), Err(WrongKeyOrDamaged));

        keys.set(vec![key("a", 1), key("b", 2), key("c", 3)]);
        assert_eq!(keys.len(), 3);
        assert_eq!(keys.decrypt(&body).unwrap(), b"hosts: {}\n");

        keys.set(vec![key("a", 1), key("c", 3)]);
        assert_eq!(keys.decrypt(&body), Err(WrongKeyOrDamaged));
    }

    /// A body the right key opened and that turned out cut short is refused on the spot, with
    /// what is wrong with it - not tried with the remaining keys and reported as "no key opens it".
    #[test]
    fn a_body_cut_short_after_the_right_key_opened_it_says_so() {
        let right = key("right", 2);
        let keys = vec![key("wrong", 1), right.clone(), key("another", 3)];

        // Two records; only the first one, whose delimiter says more is coming, is sent.
        let body = EncryptedBody {
            salt: EncryptedBody::random_salt(),
            timestamp: DateTimeAsMicroseconds::now(),
            body: vec![b'x'; 5000],
        }
        .encrypt(&right);
        let cut = &body[..16 + 5 + 4096];

        assert_eq!(open_with_any_key(&keys, cut).unwrap_err(), CutShort);
        assert_eq!(
            open_with_any_key(&keys, b"plain").unwrap_err(),
            NotEncrypted
        );
    }

    /// What was encrypted is shorter than the clock: the right key opened it, so that is the
    /// answer, not "no key opens it".
    #[test]
    fn a_body_shorter_than_the_clock_is_no_timestamp() {
        let keys = vec![key("wrong", 1), key("right", 2)];

        let body = http_key(2).encrypt(b"1234567");

        assert_eq!(open_with_any_key(&keys, &body).unwrap_err(), NoTimestamp);
    }

    /// A body being decrypted keeps the keys it started with.
    #[test]
    fn a_snapshot_is_not_changed_by_a_later_set() {
        let keys = BodyEncryptionKeys::new(vec![key("a", 1)]);

        let snapshot = keys.snapshot();
        keys.set(vec![key("b", 2)]);

        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].get_id(), "a");
        assert_eq!(keys.snapshot()[0].get_id(), "b");
    }

    /// The key that opened the body comes back with what the standard decrypts it into, and the
    /// header of the body gives the rest.
    #[test]
    fn the_encryption_info_names_the_key_that_opened_the_body() {
        let right = key("right", 2);
        let sent = EncryptedBody {
            salt: [5u8; 16],
            timestamp: DateTimeAsMicroseconds::new(1_700_000_000_123_456),
            body: b"data".to_vec(),
        };
        let bytes = sent.encrypt(&right);

        let keys = vec![key("wrong", 1), right, key("another", 3)];
        let (opened_with, opened) = open_with_any_key(&keys, &bytes).unwrap();

        assert_eq!(opened_with.get_id(), "right");
        assert_eq!(opened, sent);

        let info = EncryptionInfo::new(opened_with.clone(), &bytes, opened.salt, opened.timestamp);

        assert_eq!(info.key.get_id(), "right");
        assert_eq!(info.salt, [5u8; 16]);
        assert_eq!(info.record_size, 4096);
        assert!(info.header_key_id.is_empty());
        assert_eq!(info.timestamp.unix_microseconds, 1_700_000_000_123_456);
    }

    /// The format on the wire, put together by hand rather than by `EncryptedBody`: the clock
    /// first, 8 bytes little-endian, then the body.
    #[test]
    fn a_request_body_starts_with_the_clock_of_the_sender() {
        let mut plain = 1_700_000_000_123_456i64.to_le_bytes().to_vec();
        plain.extend_from_slice(br#"{"email":"a@b.com"}"#);

        let keys = vec![key("client", 4)];
        let (_, opened) = open_with_any_key(&keys, &http_key(4).encrypt(&plain)).unwrap();

        assert_eq!(opened.timestamp.unix_microseconds, 1_700_000_000_123_456);
        assert_eq!(opened.body, br#"{"email":"a@b.com"}"#);

        // The clock alone is an empty body.
        let (_, opened) = open_with_any_key(&keys, &http_key(4).encrypt(&[0u8; 8])).unwrap();
        assert!(opened.body.is_empty());
    }

    /// RFC 8188 3.2 writes records of 25 bytes and the key id `a1` into its header. Reading them
    /// takes no key.
    #[test]
    fn the_header_gives_the_record_size_and_the_key_id() {
        let mut bytes = vec![7u8; 16];
        bytes.extend_from_slice(&25u32.to_be_bytes());
        bytes.push(2);
        bytes.extend_from_slice(b"a1");
        bytes.extend_from_slice(&[0xAA; 50]);

        assert_eq!(read_header(&bytes), (25, &b"a1"[..]));

        let info = EncryptionInfo::new(
            key("any", 0),
            &bytes,
            [7u8; 16],
            DateTimeAsMicroseconds::new(0),
        );
        assert_eq!(info.record_size, 25);
        assert_eq!(info.header_key_id, b"a1");

        assert_eq!(read_header(b"short"), (0, &b""[..]));
    }

    /// A request body the way a client sends one: the clock `seconds_ago`, a fresh salt.
    fn request_body(key: &HttpBodyEncryptionKey, seconds_ago: i64, body: &[u8]) -> Vec<u8> {
        let mut timestamp = DateTimeAsMicroseconds::now();
        timestamp.unix_microseconds -= seconds_ago * 1_000_000;

        EncryptedBody {
            salt: EncryptedBody::random_salt(),
            timestamp,
            body: body.to_vec(),
        }
        .encrypt(key)
    }

    #[test]
    fn open_request_body_gives_the_body_and_how_it_came_encrypted() {
        let keys = BodyEncryptionKeys::new(vec![key("old", 1), key("current", 2)]);
        let bytes = request_body(&http_key(2), 0, br#"{"id":5}"#);

        let opened = keys.open_request_body(&bytes).unwrap();

        assert_eq!(opened.body, br#"{"id":5}"#);
        assert_eq!(opened.encryption_info.key.get_id(), "current");
        assert_eq!(opened.encryption_info.salt, bytes[..16]);
        assert_eq!(opened.encryption_info.record_size, 4096);

        // Debug: the length of the body, not the body.
        let shown = format!("{opened:?}");
        assert!(shown.contains("body_len: 8"), "{shown}");
        assert!(!shown.contains("id\\\":5"), "{shown}");
    }

    #[test]
    fn open_request_body_accepts_a_body_once() {
        let keys = BodyEncryptionKeys::new(vec![key("k", 1)]);
        let bytes = request_body(&http_key(1), 0, b"transfer");

        assert!(keys.open_request_body(&bytes).is_ok());

        let refusal = keys.open_request_body(&bytes).unwrap_err();
        assert_eq!(refusal, RequestBodyRefusal::SaltSeen);
        assert_eq!(refusal.status_code(), 403);
        assert_eq!(
            refusal.to_string(),
            "Refused the encrypted request body (Content-Encoding: aes128gcm): a body with this salt was already accepted. A body is accepted once: a retry encrypts it again"
        );

        // The same body encrypted again - a fresh salt - is another body.
        assert!(keys
            .open_request_body(&request_body(&http_key(1), 0, b"transfer"))
            .is_ok());
    }

    #[test]
    fn open_request_body_refuses_a_clock_too_far_off() {
        let keys = BodyEncryptionKeys::new(vec![key("k", 1)]);

        for seconds_ago in [60, -60] {
            let refusal = keys
                .open_request_body(&request_body(&http_key(1), seconds_ago, b"x"))
                .unwrap_err();

            let RequestBodyRefusal::ClockOff { off, max } = refusal else {
                panic!("{refusal:?}");
            };
            assert!(off >= Duration::from_secs(59), "{off:?}");
            assert_eq!(max, BodyEncryptionKeys::DEFAULT_MAX_CLOCK_SKEW);
            assert_eq!(refusal.status_code(), 403);
            assert!(
                refusal.to_string().starts_with(
                    "Refused the encrypted request body (Content-Encoding: aes128gcm): the sender's clock (its timestamp) is "
                ),
                "{refusal}"
            );
        }
    }

    #[test]
    fn open_request_body_refuses_what_does_not_open() {
        let keys = BodyEncryptionKeys::new(vec![key("k", 1)]);

        let refusal = keys
            .open_request_body(&request_body(&http_key(2), 0, b"x"))
            .unwrap_err();
        assert_eq!(refusal, RequestBodyRefusal::DoesNotOpen(WrongKeyOrDamaged));
        assert_eq!(refusal.status_code(), 400);
        assert_eq!(
            refusal.to_string(),
            "Can not read the encrypted request body (Content-Encoding: aes128gcm): a record does not open: the key is wrong or the body is damaged"
        );

        // Empty bytes carry nothing encrypted: the caller hands an empty body on before.
        assert_eq!(
            keys.open_request_body(b"").unwrap_err(),
            RequestBodyRefusal::DoesNotOpen(NotEncrypted)
        );
        assert_eq!(
            keys.open_request_body(b"plain").unwrap_err(),
            RequestBodyRefusal::DoesNotOpen(NotEncrypted)
        );

        // No keys at all: nothing opens it.
        assert_eq!(
            BodyEncryptionKeys::default()
                .open_request_body(&request_body(&http_key(1), 0, b"x"))
                .unwrap_err(),
            RequestBodyRefusal::DoesNotOpen(WrongKeyOrDamaged)
        );
    }

    /// One guard for the keys: a body opened by hand is a replay to the server they are handed
    /// to, which checks with the same guard.
    #[test]
    fn a_body_opened_by_hand_is_a_replay_to_the_server() {
        let keys = BodyEncryptionKeys::new(vec![key("k", 1)]);
        let bytes = request_body(&http_key(1), 0, b"x");

        keys.open_request_body(&bytes).unwrap();

        let refusal = open_and_accept(&keys.snapshot(), &keys.replay_guard(), &bytes).unwrap_err();
        assert_eq!(refusal, RequestBodyRefusal::SaltSeen);
    }
}
