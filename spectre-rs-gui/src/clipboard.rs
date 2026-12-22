//! Copies passwords to the system clipboard and wipes them again after a while.

use std::error::Error;
use std::time::{Duration, Instant};

use secstr::SecStr;

/// What [`PasswordClipboard`] needs from the system clipboard; a trait so tests can fake it.
trait SystemClipboard {
    /// Puts `text` on the clipboard, marked as secret so clipboard managers leave it out of
    /// their history.
    fn set_secret(&mut self, text: &str) -> Result<(), Box<dyn Error>>;
    fn holds(&mut self, text: &SecStr) -> Result<bool, Box<dyn Error>>;
    fn clear(&mut self) -> Result<(), Box<dyn Error>>;
}

/// The clipboard, holding at most one password at a time.
///
/// Uses `arboard` directly rather than egui's clipboard, for two things egui can't do: read the
/// clipboard back, so a wipe never destroys something the user copied afterwards, and mark the
/// password as secret.
pub struct PasswordClipboard {
    /// `None` if the system clipboard is unavailable; egui's clipboard is used instead.
    system: Option<Box<dyn SystemClipboard>>,
    copied: Option<Copied>,
}

struct Copied {
    password: SecStr,
    clear_at: Instant,
    /// Whether egui's clipboard had to be used, so the same one is wiped.
    through_egui: bool,
}

impl PasswordClipboard {
    pub fn new() -> Self {
        let system = arboard::Clipboard::new()
            .inspect_err(|error| {
                log::warn!("System clipboard unavailable, using egui's instead: {error}");
            })
            .ok()
            .map(|clipboard| Box::new(clipboard) as Box<dyn SystemClipboard>);
        Self {
            system,
            copied: None,
        }
    }

    /// Puts `password` on the clipboard, to be wiped at `clear_at`.
    pub fn copy(&mut self, ctx: &egui::Context, password: &str, clear_at: Instant) {
        let through_egui = !self.system.as_mut().is_some_and(|clipboard| {
            clipboard
                .set_secret(password)
                .inspect_err(|error| log::warn!("Failed to copy to the system clipboard: {error}"))
                .is_ok()
        });
        if through_egui {
            ctx.copy_text(password.to_owned());
        }
        self.copied = Some(Copied {
            password: SecStr::from(password),
            clear_at,
            through_egui,
        });
    }

    /// Wipes the password once it is due.
    pub fn clear_when_due(&mut self, ctx: &egui::Context, now: Instant) {
        if self.clear_at().is_some_and(|clear_at| now >= clear_at) {
            self.clear(ctx);
        }
    }

    /// Wipes the password now, if it is still on the clipboard.
    pub fn clear(&mut self, ctx: &egui::Context) {
        if self
            .copied
            .as_ref()
            .is_some_and(|copied| copied.through_egui)
        {
            // egui can't read the clipboard back, so it can only wipe it unconditionally.
            ctx.copy_text(String::new());
            self.copied = None;
        }
        self.clear_system();
    }

    /// Wipes the password on shutdown, when egui's clipboard no longer works.
    pub fn clear_on_exit(&mut self) {
        self.clear_system();
    }

    fn clear_system(&mut self) {
        let (Some(copied), Some(system)) = (self.copied.take(), &mut self.system) else {
            return;
        };
        // If the clipboard can't be read, wipe it anyway: losing something the user copied is
        // better than leaving a password behind.
        let still_there = system.holds(&copied.password).unwrap_or_else(|error| {
            log::warn!("Failed to read the clipboard back: {error}");
            true
        });
        if still_there && let Err(error) = system.clear() {
            log::warn!("Failed to clear the clipboard: {error}");
        }
    }

    /// When the clipboard will be wiped, while a password is on it.
    pub fn clear_at(&self) -> Option<Instant> {
        self.copied.as_ref().map(|copied| copied.clear_at)
    }

    /// The time left until then.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        Some(self.clear_at()?.saturating_duration_since(now))
    }
}

impl SystemClipboard for arboard::Clipboard {
    fn set_secret(&mut self, text: &str) -> Result<(), Box<dyn Error>> {
        #[cfg(target_os = "macos")]
        use arboard::SetExtApple as _;
        #[cfg(all(unix, not(target_os = "macos")))]
        use arboard::SetExtLinux as _;
        #[cfg(windows)]
        use arboard::SetExtWindows as _;
        Ok(self.set().exclude_from_history().text(text)?)
    }

    fn holds(&mut self, text: &SecStr) -> Result<bool, Box<dyn Error>> {
        match self.get_text() {
            Ok(current) => Ok(SecStr::from(current) == *text),
            // Empty, or something other than text.
            Err(arboard::Error::ContentNotAvailable) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn clear(&mut self) -> Result<(), Box<dyn Error>> {
        Ok(self.clear()?)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    struct Fake {
        content: String,
        refuse_writes: bool,
        refuse_reads: bool,
    }

    impl SystemClipboard for Rc<RefCell<Fake>> {
        fn set_secret(&mut self, text: &str) -> Result<(), Box<dyn Error>> {
            if self.borrow().refuse_writes {
                return Err("refused".into());
            }
            self.borrow_mut().content = text.to_owned();
            Ok(())
        }

        fn holds(&mut self, text: &SecStr) -> Result<bool, Box<dyn Error>> {
            if self.borrow().refuse_reads {
                return Err("refused".into());
            }
            Ok(self.borrow().content.as_bytes() == text.unsecure())
        }

        fn clear(&mut self) -> Result<(), Box<dyn Error>> {
            self.borrow_mut().content.clear();
            Ok(())
        }
    }

    /// Copies "hunter2", due to be wiped 30 seconds after the returned time.
    fn copied(fake: Fake) -> (PasswordClipboard, Rc<RefCell<Fake>>, egui::Context, Instant) {
        let fake = Rc::new(RefCell::new(fake));
        let mut clipboard = PasswordClipboard {
            system: Some(Box::new(Rc::clone(&fake))),
            copied: None,
        };
        let ctx = egui::Context::default();
        let now = Instant::now();
        clipboard.copy(&ctx, "hunter2", now + Duration::from_secs(30));
        (clipboard, fake, ctx, now)
    }

    /// What egui was asked to put on the clipboard, oldest first.
    fn egui_copies(ctx: &egui::Context) -> Vec<String> {
        ctx.output(|output| {
            let copies = output.commands.iter().filter_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            });
            copies.collect()
        })
    }

    #[test]
    fn wipes_when_due_and_not_before() {
        let (mut clipboard, fake, ctx, now) = copied(Fake::default());
        clipboard.clear_when_due(&ctx, now + Duration::from_secs(29));
        assert_eq!(fake.borrow().content, "hunter2");
        clipboard.clear_when_due(&ctx, now + Duration::from_secs(30));
        assert_eq!(fake.borrow().content, "");
        assert_eq!(clipboard.remaining(now), None);
    }

    #[test]
    fn leaves_later_copies_alone() {
        let (mut clipboard, fake, ctx, _) = copied(Fake::default());
        fake.borrow_mut().content = "something else".to_owned();
        clipboard.clear(&ctx);
        assert_eq!(fake.borrow().content, "something else");
    }

    #[test]
    fn wipes_an_unreadable_clipboard_to_be_safe() {
        let (mut clipboard, fake, ctx, _) = copied(Fake {
            refuse_reads: true,
            ..Fake::default()
        });
        clipboard.clear(&ctx);
        assert_eq!(fake.borrow().content, "");
    }

    #[test]
    fn wipes_eguis_clipboard_after_falling_back_to_it() {
        let (mut clipboard, _, ctx, _) = copied(Fake {
            refuse_writes: true,
            ..Fake::default()
        });
        assert_eq!(egui_copies(&ctx), ["hunter2"]);
        clipboard.clear(&ctx);
        assert_eq!(egui_copies(&ctx), ["hunter2", ""]);
    }

    #[test]
    fn wipes_on_exit() {
        let (mut clipboard, fake, ..) = copied(Fake::default());
        clipboard.clear_on_exit();
        assert_eq!(fake.borrow().content, "");
    }
}
