//! The kinds of result a site key can be turned into, and the templates that shape them.

/// What the generated text looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultType {
    Maximum,
    Long,
    Medium,
    Basic,
    Short,
    Pin,
    Name,
    Phrase,
}

impl ResultType {
    /// Every type, in the order they are offered to users.
    pub const ALL: [Self; 8] = [
        Self::Maximum,
        Self::Long,
        Self::Medium,
        Self::Basic,
        Self::Short,
        Self::Pin,
        Self::Name,
        Self::Phrase,
    ];

    /// The lowercase name, as typed on the command line and stored in files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Maximum => "maximum",
            Self::Long => "long",
            Self::Medium => "medium",
            Self::Basic => "basic",
            Self::Short => "short",
            Self::Pin => "pin",
            Self::Name => "name",
            Self::Phrase => "phrase",
        }
    }

    /// The type called `name`; the inverse of [`ResultType::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// How many characters the result has; for a phrase, at most.
    #[must_use]
    pub fn length(self) -> usize {
        self.templates().iter().map(|t| t.len()).max().unwrap_or(0)
    }

    /// What it is made of in a word or two, to help users choose.
    #[must_use]
    pub const fn characters(self) -> &'static str {
        match self {
            Self::Maximum | Self::Long | Self::Medium => "symbols",
            Self::Basic | Self::Short => "no symbols",
            Self::Pin => "digits",
            Self::Name => "letters",
            Self::Phrase => "words",
        }
    }

    /// The templates this type picks from; each character names a [character class](char_class).
    pub(crate) const fn templates(self) -> &'static [&'static str] {
        match self {
            Self::Maximum => &["anoxxxxxxxxxxxxxxxxx", "axxxxxxxxxxxxxxxxxno"],
            Self::Long => &[
                "CvcvnoCvcvCvcv",
                "CvcvCvcvnoCvcv",
                "CvcvCvcvCvcvno",
                "CvccnoCvcvCvcv",
                "CvccCvcvnoCvcv",
                "CvccCvcvCvcvno",
                "CvcvnoCvccCvcv",
                "CvcvCvccnoCvcv",
                "CvcvCvccCvcvno",
                "CvcvnoCvcvCvcc",
                "CvcvCvcvnoCvcc",
                "CvcvCvcvCvccno",
                "CvccnoCvccCvcv",
                "CvccCvccnoCvcv",
                "CvccCvccCvcvno",
                "CvcvnoCvccCvcc",
                "CvcvCvccnoCvcc",
                "CvcvCvccCvccno",
                "CvccnoCvcvCvcc",
                "CvccCvcvnoCvcc",
                "CvccCvcvCvccno",
            ],
            Self::Medium => &["CvcnoCvc", "CvcCvcno"],
            Self::Basic => &["aaanaaan", "aannaaan", "aaannaaa"],
            Self::Short => &["Cvcn"],
            Self::Pin => &["nnnn"],
            Self::Name => &["cvccvcvcv"],
            Self::Phrase => &[
                "cvcc cvc cvccvcv cvc",
                "cvc cvccvcvcv cvcv",
                "cv cvccv cvc cvcvccv",
            ],
        }
    }
}

/// The characters a template character stands for.
///
/// # Panics
///
/// On a character no template uses; a test checks every template.
pub(crate) const fn char_class(template: char) -> &'static str {
    match template {
        'V' => "AEIOU",
        'C' => "BCDFGHJKLMNPQRSTVWXYZ",
        'v' => "aeiou",
        'c' => "bcdfghjklmnpqrstvwxyz",
        'A' => "AEIOUBCDFGHJKLMNPQRSTVWXYZ",
        'a' => "AEIOUaeiouBCDFGHJKLMNPQRSTVWXYZbcdfghjklmnpqrstvwxyz",
        'n' => "0123456789",
        'o' => "@&%?,=[]_:-+*$#!'^~;()/.",
        'x' => "AEIOUaeiouBCDFGHJKLMNPQRSTVWXYZbcdfghjklmnpqrstvwxyz0123456789!@#$%^&*()",
        ' ' => " ",
        _ => panic!("unknown character class in a result template"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for kind in ResultType::ALL {
            assert_eq!(ResultType::from_name(kind.name()), Some(kind));
        }
        assert_eq!(ResultType::from_name("nonsense"), None);
    }

    #[test]
    fn every_template_is_usable() {
        for template in ResultType::ALL.iter().flat_map(|kind| kind.templates()) {
            // Panics on an unknown class.
            assert!(template.chars().all(|class| !char_class(class).is_empty()));
            // The site key is 32 bytes: one picks the template, the rest the characters.
            assert!(template.len() < 32, "{template:?} is too long for the key");
        }
    }
}
