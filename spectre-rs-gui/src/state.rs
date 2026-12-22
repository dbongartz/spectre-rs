//! What the app knows and how it reacts to input, kept free of egui so it can be tested.
//!
//! The model never acts on the outside world itself. Its methods return an [`Effect`] for the app
//! to carry out, and take the current time as an argument.
//!
//! The user key is derived on a worker thread (see [`crate::derive`]). Each request carries a
//! revision, and results for anything but the latest one are dropped.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use secstr::{SecStr, SecUtf8};
use spectre_rs_core::{NameTooLong, Purpose, ResultType, UserKey, identicon::Identicon};
use zeroize::Zeroize;

use crate::derive::{DeriveRequest, DerivedKey};
use crate::sites::Site;

/// Room for the secret before the field has to reallocate, leaving an unwiped copy behind.
const SECRET_CAPACITY: usize = 256;
/// How long typing must pause before the credentials are used; see [`KeyState::Settling`].
const SETTLE_DELAY: Duration = Duration::from_millis(600);
/// How long the app may sit unused before it forgets the secret.
const LOCK_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long a stale password may show at full contrast while its replacement is derived.
const STALE_DELAY: Duration = Duration::from_millis(250);
/// How long a copy is confirmed on the button.
const COPIED_FEEDBACK: Duration = Duration::from_secs(2);

/// What to generate for a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    pub purpose: Purpose,
    pub result_type: ResultType,
}

impl Output {
    pub const LOGIN_NAME: Self = Self::standard(Purpose::Identification);
    pub const SECURITY_ANSWER: Self = Self::standard(Purpose::Recovery);

    const fn standard(purpose: Purpose) -> Self {
        Self {
            purpose,
            result_type: purpose.default_type(),
        }
    }

    pub const fn password(result_type: ResultType) -> Self {
        Self {
            purpose: Purpose::Authentication,
            result_type,
        }
    }

    /// Everything the app offers. Names and phrases are left out as passwords, being weak ones.
    pub fn choices() -> impl Iterator<Item = Self> {
        ResultType::ALL
            .into_iter()
            .filter(|kind| !matches!(kind, ResultType::Name | ResultType::Phrase))
            .map(Self::password)
            .chain([Self::LOGIN_NAME, Self::SECURITY_ANSWER])
    }

    /// The name to save this choice under. Unique, as passwords are never names or phrases.
    pub fn id(self) -> &'static str {
        self.result_type.name()
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::choices().find(|choice| choice.id() == id)
    }

    pub fn is_password(self) -> bool {
        self.purpose == Purpose::Authentication
    }
}

/// What the user typed or picked.
pub struct Input {
    pub user_name: String,
    pub user_secret: String,
    pub site_name: String,
    pub output: Output,
    pub counter: NonZeroU32,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            user_name: String::new(),
            user_secret: String::with_capacity(SECRET_CAPACITY),
            site_name: String::new(),
            output: Output::standard(Purpose::Authentication),
            counter: NonZeroU32::MIN,
        }
    }
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("user_name", &self.user_name)
            .field("user_secret", &"***SECRET***")
            .field("site_name", &self.site_name)
            .field("output", &self.output)
            .field("counter", &self.counter)
            .finish()
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.user_secret.zeroize();
    }
}

/// Something for the app to do on the model's behalf.
#[must_use]
pub enum Effect {
    /// Have the worker derive a key, and pass the result to [`Model::key_derived`].
    Derive(DeriveRequest),
    /// Put this on the clipboard.
    Copy(SecUtf8),
    /// The secret was forgotten: clear what else depends on it.
    Lock,
}

/// Where the user key stands.
enum KeyState {
    /// The user name or secret is empty, so there is no key.
    Missing,
    /// The credentials are still being typed. Nothing derived from them is shown until typing
    /// pauses or the field is left: a picture or password for every keystroke would let someone
    /// watching the screen work out the secret one character at a time.
    Settling {
        since: Instant,
        due: Instant,
    },
    /// A key for the current credentials is being derived.
    Deriving {
        /// When the user started changing the credentials; see [`Model::is_stale`].
        since: Instant,
        /// A copy was asked for meanwhile; [`Model::key_derived`] makes it once the key is in.
        copy_pending: bool,
    },
    Ready(UserKey),
    Failed,
}

pub struct Model {
    pub input: Input,
    key: KeyState,
    /// Revision of the latest credentials; results for older ones are dropped.
    revision: u64,
    /// The password for the current input. Until a new key is in, this is still the previous
    /// one, which is shown (dimmed after a moment) but never copied.
    site_password: Option<SecUtf8>,
    identicon: Option<Identicon>,
    copied_at: Option<Instant>,
    last_activity: Instant,
    /// The settings to return to once the site name is no longer that of a remembered site.
    before_remembered: Option<(Output, NonZeroU32)>,
}

impl Model {
    pub fn new(input: Input, now: Instant) -> Self {
        Self {
            input,
            key: KeyState::Missing,
            revision: 0,
            site_password: None,
            identicon: None,
            copied_at: None,
            last_activity: now,
            before_remembered: None,
        }
    }

    pub fn site_password(&self) -> Option<&SecUtf8> {
        self.site_password.as_ref()
    }

    pub fn identicon(&self) -> Option<&Identicon> {
        self.identicon.as_ref()
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.key, KeyState::Failed)
    }

    /// Whether the password shown has been out of date for long enough to say so. Consecutive
    /// edits count as one, and a short wait is ignored, so typing doesn't flicker.
    pub fn is_stale(&self, now: Instant) -> bool {
        self.stale_at().is_some_and(|at| now >= at)
    }

    fn stale_at(&self) -> Option<Instant> {
        match self.key {
            KeyState::Settling { since, .. } | KeyState::Deriving { since, .. } => {
                Some(since + STALE_DELAY)
            }
            _ => None,
        }
    }

    pub fn was_just_copied(&self, now: Instant) -> bool {
        self.copied_at.is_some_and(|at| now < at + COPIED_FEEDBACK)
    }

    /// The next time something changes by itself, so the app can wake up for it.
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        let settled_at = match self.key {
            KeyState::Settling { due, .. } => Some(due),
            _ => None,
        };
        let feedback_ends = self.copied_at.map(|at| at + COPIED_FEEDBACK);
        [settled_at, self.stale_at(), feedback_ends, self.locks_at()]
            .into_iter()
            .flatten()
            .filter(|at| *at > now)
            .min()
    }

    fn locks_at(&self) -> Option<Instant> {
        (!self.input.user_secret.is_empty()).then(|| self.last_activity + LOCK_AFTER)
    }

    /// The user did something, so the app is not idle.
    pub fn active(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Does whatever has become due since the last call.
    pub fn tick(&mut self, now: Instant) -> Option<Effect> {
        if self.locks_at().is_some_and(|at| now >= at) {
            return Some(self.lock());
        }
        match self.key {
            KeyState::Settling { due, .. } if now >= due => self.settle(),
            _ => None,
        }
    }

    /// Forgets the secret and everything derived from it.
    pub fn lock(&mut self) -> Effect {
        self.input.user_secret.zeroize();
        self.forget_key();
        Effect::Lock
    }

    fn forget_key(&mut self) {
        // Invalidates any result still in flight.
        self.revision = self.revision.wrapping_add(1);
        self.key = KeyState::Missing;
        self.site_password = None;
        self.identicon = None;
        self.copied_at = None;
    }

    /// The user name or secret changed. They take effect once [settled](Model::settle).
    pub fn credentials_changed(&mut self, now: Instant) {
        let since = match self.key {
            KeyState::Settling { since, .. } | KeyState::Deriving { since, .. } => since,
            _ => now,
        };
        // Blank rather than just empty, since the CLI refuses such names too.
        if self.input.user_name.trim().is_empty() || self.input.user_secret.is_empty() {
            self.forget_key();
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.identicon = None;
        self.copied_at = None;
        // The previous password stays up until the new key is in, so typing doesn't flicker.
        self.key = KeyState::Settling {
            since,
            due: now + SETTLE_DELAY,
        };
    }

    /// The user is done typing the credentials, so start using them.
    pub fn settle(&mut self) -> Option<Effect> {
        let KeyState::Settling { since, .. } = self.key else {
            return None;
        };
        self.key = KeyState::Deriving {
            since,
            copy_pending: false,
        };
        let user_secret = SecStr::from(self.input.user_secret.as_str());
        self.identicon = Some(Identicon::new(&self.input.user_name, &user_secret));
        Some(Effect::Derive(DeriveRequest {
            revision: self.revision,
            user_name: self.input.user_name.clone(),
            user_secret,
        }))
    }

    /// The site name changed; `remembered` is the remembered site of that name, if any, whose
    /// settings then apply for as long as the name stays the same.
    pub fn site_name_changed(&mut self, remembered: Option<&Site>) {
        if let Some(site) = remembered {
            let current = (self.input.output, self.input.counter);
            self.before_remembered.get_or_insert(current);
            self.input.output = Output::password(site.result_type);
            self.input.counter = site.counter;
        } else if let Some((output, counter)) = self.before_remembered.take() {
            self.input.output = output;
            self.input.counter = counter;
        }
        self.site_changed();
    }

    /// What the user last chose to generate, leaving aside the settings of a remembered site.
    pub fn chosen_output(&self) -> Output {
        self.before_remembered
            .map_or(self.input.output, |(output, _)| output)
    }

    /// The type or counter changed.
    pub fn site_changed(&mut self) {
        self.copied_at = None;
        match &mut self.key {
            // A copy asked for before the change would copy the wrong password.
            KeyState::Deriving { copy_pending, .. } => *copy_pending = false,
            // The password is recomputed once the key is in.
            KeyState::Settling { .. } => {}
            _ => self.update_site_password(),
        }
    }

    /// The current site with its settings, to be remembered.
    ///
    /// `None` if there is no name, or it isn't a password that is being generated.
    pub fn site(&self) -> Option<Site> {
        let input = &self.input;
        (!input.site_name.trim().is_empty() && input.output.is_password()).then(|| Site {
            name: input.site_name.clone(),
            result_type: input.output.result_type,
            counter: input.counter,
        })
    }

    /// Takes a result from the worker, and makes the copy that was waiting for it, if any.
    pub fn key_derived(&mut self, derived: DerivedKey, now: Instant) -> Option<Effect> {
        if derived.revision != self.revision {
            return None;
        }
        let copy_pending = matches!(
            self.key,
            KeyState::Deriving {
                copy_pending: true,
                ..
            }
        );
        self.key = match derived.user_key {
            Ok(user_key) => KeyState::Ready(user_key),
            Err(error) => {
                log::error!("Failed to derive user key: {error}");
                KeyState::Failed
            }
        };
        self.update_site_password();
        copy_pending.then(|| self.request_copy(now)).flatten()
    }

    /// No result will come for the key being derived.
    pub fn derivation_stopped(&mut self) {
        if matches!(self.key, KeyState::Deriving { .. }) {
            self.key = KeyState::Failed;
            self.site_password = None;
        }
    }

    /// The user asked to copy the password. If the key for it isn't in yet, the copy is left to
    /// [`Model::key_derived`].
    pub fn request_copy(&mut self, now: Instant) -> Option<Effect> {
        let derive = self.settle();
        if let KeyState::Deriving { copy_pending, .. } = &mut self.key {
            *copy_pending = true;
            return derive;
        }
        let password = self.site_password.clone()?;
        self.copied_at = Some(now);
        Some(Effect::Copy(password))
    }

    fn update_site_password(&mut self) {
        self.site_password = match &self.key {
            KeyState::Ready(user_key) if !self.input.site_name.trim().is_empty() => {
                site_password(user_key, &self.input)
                    .inspect_err(|error| log::error!("Failed to generate site password: {error}"))
                    .ok()
            }
            _ => None,
        };
    }
}

fn site_password(user_key: &UserKey, input: &Input) -> Result<SecUtf8, NameTooLong> {
    let Output {
        purpose,
        result_type,
    } = input.output;
    // The counter is for passwords. Login names and answers don't change with it, neither here
    // nor in other Spectre clients.
    let counter = if input.output.is_password() {
        input.counter
    } else {
        NonZeroU32::MIN
    };
    let site_key = user_key.site_key(&input.site_name, purpose, counter)?;
    Ok(site_key.result(result_type))
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use crate::sites::site;

    const USER: &str = "Robert Lee Mitchell";
    const SECRET: &str = "banana colored duckling";
    const SITE: &str = "spectre.app";
    const PASSWORD: &str = "ReqoCenuXonu1?";

    /// The key for [`USER`] and [`SECRET`], and that for another secret. Deriving is slow, so
    /// the tests share them.
    static KEY: LazyLock<UserKey> = LazyLock::new(|| derive_key(SECRET));
    static OTHER_KEY: LazyLock<UserKey> = LazyLock::new(|| derive_key("something else"));

    fn derive_key(secret: &str) -> UserKey {
        UserKey::derive(USER, &SecStr::from(secret)).unwrap()
    }

    /// A model that has just been given credentials and a site, and the time it was.
    fn filled_model() -> (Model, Instant) {
        // `Input` implements `Drop`, so struct update syntax can't build one.
        let mut input = Input::default();
        input.user_name = USER.to_owned();
        input.user_secret = SECRET.to_owned();
        input.site_name = SITE.to_owned();
        let now = Instant::now();
        let mut model = Model::new(input, now);
        model.credentials_changed(now);
        (model, now)
    }

    /// A model that shows [`PASSWORD`].
    fn ready_model() -> (Model, Instant) {
        let (mut model, now) = filled_model();
        let request = expect_request(model.settle());
        let effect = model.key_derived(answer(&request, &KEY), now);
        assert!(effect.is_none());
        assert_eq!(password(&model), Some(PASSWORD));
        (model, now)
    }

    fn expect_request(effect: Option<Effect>) -> DeriveRequest {
        match effect {
            Some(Effect::Derive(request)) => request,
            _ => panic!("expected a derive request"),
        }
    }

    fn expect_copy(effect: Option<Effect>) -> String {
        match effect {
            Some(Effect::Copy(password)) => password.unsecure().to_owned(),
            _ => panic!("expected a copy"),
        }
    }

    fn answer(request: &DeriveRequest, key: &UserKey) -> DerivedKey {
        DerivedKey {
            revision: request.revision,
            user_key: Ok(key.clone()),
        }
    }

    fn password(model: &Model) -> Option<&str> {
        model.site_password().map(SecUtf8::unsecure)
    }

    fn type_into_secret(model: &mut Model, now: Instant) {
        model.input.user_secret.push('!');
        model.credentials_changed(now);
    }

    #[test]
    fn blank_credentials_request_nothing() {
        for (user_name, secret) in [(USER, ""), ("", SECRET), (" ", SECRET)] {
            let (mut model, now) = filled_model();
            model.input.user_name = user_name.to_owned();
            model.input.user_secret = secret.to_owned();
            model.credentials_changed(now);
            assert!(model.settle().is_none());
            assert!(model.identicon().is_none());
        }
    }

    #[test]
    fn settled_credentials_are_derived() {
        let (mut model, _) = filled_model();
        let request = expect_request(model.settle());
        assert_eq!(request.user_name, USER);
        assert_eq!(request.user_secret.unsecure(), SECRET.as_bytes());
        assert_eq!(model.identicon().unwrap().to_string(), "╚☻╯⛄");
        assert!(model.settle().is_none(), "asked for only once");
    }

    /// Anything shown per keystroke would give the secret away one character at a time.
    #[test]
    fn nothing_new_is_shown_while_typing() {
        let (mut model, mut now) = ready_model();
        for _ in 0..10 {
            now += SETTLE_DELAY / 2;
            type_into_secret(&mut model, now);
            assert!(model.tick(now).is_none());
            assert!(model.identicon().is_none());
            assert_eq!(password(&model), Some(PASSWORD), "still the previous one");
        }
        assert!(model.tick(now + SETTLE_DELAY / 2).is_none());
        expect_request(model.tick(now + SETTLE_DELAY));
        assert!(model.identicon().is_some());
    }

    #[test]
    fn outdated_results_are_dropped() {
        let (mut model, now) = filled_model();
        let old = expect_request(model.settle());
        type_into_secret(&mut model, now);
        let new = expect_request(model.settle());

        assert!(model.key_derived(answer(&old, &KEY), now).is_none());
        assert_eq!(password(&model), None);
        assert!(model.key_derived(answer(&new, &OTHER_KEY), now).is_none());
        assert!(password(&model).is_some());
    }

    #[test]
    fn a_result_does_not_end_newer_typing() {
        let (mut model, now) = filled_model();
        let old = expect_request(model.settle());
        type_into_secret(&mut model, now);
        assert!(model.key_derived(answer(&old, &KEY), now).is_none());
        assert_eq!(password(&model), None);
        expect_request(model.settle());
    }

    #[test]
    fn password_turns_stale_once_however_many_edits() {
        let (mut model, start) = ready_model();
        assert!(!model.is_stale(start));
        type_into_secret(&mut model, start);
        assert!(!model.is_stale(start));
        type_into_secret(&mut model, start + STALE_DELAY / 2);
        assert!(model.is_stale(start + STALE_DELAY));
    }

    #[test]
    fn site_changes_apply_at_once_when_the_key_is_ready() {
        let (mut model, _) = ready_model();
        for (output, expected) in [
            (Output::password(ResultType::Pin), "3648"),
            (Output::LOGIN_NAME, "wesruqori"),
            (Output::SECURITY_ANSWER, "zowp quy roxzuyu qim"),
        ] {
            model.input.output = output;
            model.site_changed();
            assert_eq!(password(&model), Some(expected));
        }
        model.input.site_name.clear();
        model.site_name_changed(None);
        assert_eq!(password(&model), None);
    }

    #[test]
    fn counter_only_affects_passwords() {
        let (mut model, _) = ready_model();
        model.input.counter = NonZeroU32::new(7).unwrap();
        model.site_changed();
        assert_ne!(password(&model), Some(PASSWORD));
        model.input.output = Output::LOGIN_NAME;
        model.site_changed();
        assert_eq!(password(&model), Some("wesruqori"));
    }

    #[test]
    fn site_changes_while_deriving_apply_with_the_new_key() {
        let (mut model, now) = filled_model();
        let request = expect_request(model.settle());
        model.input.output = Output::password(ResultType::Pin);
        model.site_changed();
        assert_eq!(password(&model), None);
        assert!(model.key_derived(answer(&request, &KEY), now).is_none());
        assert_eq!(password(&model), Some("3648"));
    }

    #[test]
    fn clearing_the_secret_drops_the_password_at_once() {
        let (mut model, now) = ready_model();
        type_into_secret(&mut model, now);
        let in_flight = expect_request(model.settle());
        model.input.user_secret.clear();
        model.credentials_changed(now);
        assert_eq!(password(&model), None);

        // The key for the secret as it was before must not bring the password back.
        assert!(model.key_derived(answer(&in_flight, &KEY), now).is_none());
        assert_eq!(password(&model), None);
    }

    #[test]
    fn copies_the_current_password() {
        let (mut model, now) = ready_model();
        assert!(!model.was_just_copied(now));
        assert_eq!(expect_copy(model.request_copy(now)), PASSWORD);
        assert!(model.was_just_copied(now));
        assert!(!model.was_just_copied(now + COPIED_FEEDBACK));
    }

    #[test]
    fn copy_waits_for_the_key() {
        let (mut model, now) = filled_model();
        // Asking for a copy also means that typing is done.
        let request = expect_request(model.request_copy(now));
        assert!(model.request_copy(now).is_none());
        let effect = model.key_derived(answer(&request, &KEY), now);
        assert_eq!(expect_copy(effect), PASSWORD);
    }

    #[test]
    fn waiting_copy_is_cancelled_by_changes() {
        for change in [
            |model: &mut Model, _: Instant| model.site_changed(),
            |model: &mut Model, now| type_into_secret(model, now),
        ] {
            let (mut model, now) = filled_model();
            let mut request = expect_request(model.request_copy(now));
            change(&mut model, now);
            if let Some(effect) = model.settle() {
                request = expect_request(Some(effect));
            }
            assert!(model.key_derived(answer(&request, &KEY), now).is_none());
        }
    }

    #[test]
    fn copy_without_a_password_copies_nothing() {
        let now = Instant::now();
        assert!(
            Model::new(Input::default(), now)
                .request_copy(now)
                .is_none()
        );
    }

    #[test]
    fn locks_after_being_idle() {
        let (mut model, start) = ready_model();
        let later = start + LOCK_AFTER / 2;
        model.active(later);
        assert!(model.tick(start + LOCK_AFTER).is_none());
        assert!(matches!(model.tick(later + LOCK_AFTER), Some(Effect::Lock)));
        assert_eq!(model.input.user_secret, "");
        assert_eq!(password(&model), None);
        assert!(model.identicon().is_none());
        assert_eq!(model.input.user_name, USER);
        assert!(
            model.next_change(later).is_none(),
            "nothing left to wake for"
        );
    }

    #[test]
    fn a_result_after_locking_is_dropped() {
        let (mut model, now) = filled_model();
        let request = expect_request(model.request_copy(now));
        let _ = model.lock();
        assert!(model.key_derived(answer(&request, &KEY), now).is_none());
        assert_eq!(password(&model), None);
    }

    #[test]
    fn wakes_for_the_next_thing_due() {
        let (mut model, now) = filled_model();
        assert_eq!(model.next_change(now), Some(now + STALE_DELAY));
        let stale = now + STALE_DELAY;
        assert_eq!(model.next_change(stale), Some(now + SETTLE_DELAY));
        let request = expect_request(model.settle());
        assert!(model.key_derived(answer(&request, &KEY), now).is_none());
        assert_eq!(model.next_change(now), Some(now + LOCK_AFTER));
    }

    #[test]
    fn remembered_settings_apply_only_to_their_site() {
        let (mut model, _) = ready_model();
        let remembered = site("a.com", ResultType::Pin, 3);
        model.input.site_name = "a.com".to_owned();
        model.site_name_changed(Some(&remembered));
        assert_eq!(model.site(), Some(remembered));
        assert_eq!(model.chosen_output(), Output::password(ResultType::Long));

        // Still typing, it turns out: this is a different site.
        model.input.site_name = "a.com.au".to_owned();
        model.site_name_changed(None);
        assert_eq!(model.site(), Some(site("a.com.au", ResultType::Long, 1)));
    }

    #[test]
    fn every_choice_can_be_saved() {
        for choice in Output::choices() {
            assert_eq!(Output::from_id(choice.id()), Some(choice));
        }
        assert_eq!(Output::from_id("no such type"), None);
    }

    #[test]
    fn only_named_passwords_can_be_remembered() {
        let (mut model, _) = ready_model();
        model.input.output = Output::LOGIN_NAME;
        assert_eq!(model.site(), None);
        model.input.output = Output::password(ResultType::Long);
        model.input.site_name = " ".to_owned();
        assert_eq!(model.site(), None);
    }

    #[test]
    fn dead_worker_is_reported() {
        let (mut model, _) = ready_model();
        model.derivation_stopped();
        assert!(!model.has_failed(), "nothing was being derived");
        let (mut model, _) = filled_model();
        expect_request(model.settle());
        model.derivation_stopped();
        assert!(model.has_failed());
    }

    #[test]
    fn debug_output_hides_the_secret() {
        let (model, _) = filled_model();
        assert!(!format!("{:?}", model.input).contains(SECRET));
    }
}
