//! A small picture derived from the user name and secret, so a typo in the secret is noticed
//! before it produces wrong passwords.
//!
//! It is one fast hash of the secret, so treat it as sensitive: showing it for every keystroke
//! would let an onlooker work out the secret one character at a time, and even a single one lets
//! guesses be checked without the slow key derivation.

use std::fmt;

use secstr::SecStr;

pub const IDENTICON_LEFT_ARMS: &[&str] = &["╔", "╚", "╰", "═"];
pub const IDENTICON_RIGHT_ARMS: &[&str] = &["╗", "╝", "╯", "═"];
pub const IDENTICON_BODIES: &[&str] = &["█", "░", "▒", "▓", "☺", "☻"];
pub const IDENTICON_ACCESSORIES: &[&str] = &[
    "◈", "◎", "◐", "◑", "◒", "◓", "☀", "☁", "☂", "☃", "☄", "★", "☆", "☎", "☏", "⎈", "⌂", "☘", "☢",
    "☣", "☕", "⌚", "⌛", "⏰", "⚡", "⛄", "⛅", "☔", "♔", "♕", "♖", "♗", "♘", "♙", "♚", "♛",
    "♜", "♝", "♞", "♟", "♨", "♩", "♪", "♫", "⚐", "⚑", "⚔", "⚖", "⚙", "⚠", "⌘", "⏎", "✄", "✆", "✈",
    "✉", "✌",
];

/// The identicon's color: one of the seven non-black terminal colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdenticonColor {
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
}

impl IdenticonColor {
    const ALL: [Self; 7] = [
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Blue,
        Self::Magenta,
        Self::Cyan,
        Self::White,
    ];
}

/// Displays as its four glyphs, without color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identicon {
    pub left_arm: &'static str,
    pub body: &'static str,
    pub right_arm: &'static str,
    pub accessory: &'static str,
    pub color: IdenticonColor,
}

impl Identicon {
    #[must_use]
    pub fn new(user_name: &str, user_secret: &SecStr) -> Self {
        let seed = crate::algorithm::hmac_sha256(user_secret.unsecure(), user_name.as_bytes());
        let pick = |options: &[&'static str], byte: u8| options[usize::from(byte) % options.len()];

        Self {
            left_arm: pick(IDENTICON_LEFT_ARMS, seed[0]),
            body: pick(IDENTICON_BODIES, seed[1]),
            right_arm: pick(IDENTICON_RIGHT_ARMS, seed[2]),
            accessory: pick(IDENTICON_ACCESSORIES, seed[3]),
            color: IdenticonColor::ALL[usize::from(seed[4]) % IdenticonColor::ALL.len()],
        }
    }
}

impl fmt::Display for Identicon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}{}",
            self.left_arm, self.body, self.right_arm, self.accessory
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference() {
        let secret = SecStr::from("banana colored duckling");
        let identicon = Identicon::new("Robert Lee Mitchell", &secret);
        assert_eq!(identicon.to_string(), "╚☻╯⛄");
        assert_eq!(identicon.color, IdenticonColor::Green);
    }
}
