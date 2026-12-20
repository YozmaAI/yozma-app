//! Ready-made edits of selected text, on Win+Alt+digit, and the ones people write themselves.

use crate::ports::RewriteTask;

pub const POLISH: &str = "polish";
pub const FORMAL: &str = "formal";
pub const SCRIPT: &str = "script";
/// Latin text between the 2026 alphabet (ö ğ ş ç) and the 1995 one (oʻ gʻ sh ch), by rule.
pub const ALPHABET: &str = "alphabet";
/// The digit the alphabet transform takes when no transform of the person's own has it already:
/// it came after people could pick 4, so theirs keeps it.
pub const ALPHABET_DIGIT: u8 = 4;

const MAX_DIGIT: u8 = 9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transform {
    pub key: String,
    pub name: String,
    /// The digit in Win+Alt+digit.
    pub digit: Option<u8>,
    /// What the person asked for. Empty for the built-in ones, whose wording the Hub translates.
    pub prompt: String,
    pub custom: bool,
}

/// What running a transform comes down to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformAction {
    /// By rule, with no model: to the other alphabet.
    OtherScript,
    /// By rule, with no model: Latin between the new and the old Uzbek alphabet.
    OtherLatin,
    Edit(RewriteTask),
}

impl Transform {
    pub fn action(&self) -> TransformAction {
        match self.key.as_str() {
            SCRIPT => TransformAction::OtherScript,
            ALPHABET => TransformAction::OtherLatin,
            POLISH => TransformAction::Edit(RewriteTask::Style("smooth")),
            FORMAL => TransformAction::Edit(RewriteTask::Style("formal_uz")),
            _ => TransformAction::Edit(RewriteTask::Instruction(self.prompt.clone())),
        }
    }
}

fn builtin(key: &str, digit: u8) -> Transform {
    Transform { key: key.into(), name: key.into(), digit: Some(digit), prompt: String::new(), custom: false }
}

pub fn builtin_transforms() -> Vec<Transform> {
    vec![builtin(POLISH, 1), builtin(FORMAL, 2), builtin(SCRIPT, 3), builtin(ALPHABET, ALPHABET_DIGIT)]
}

pub fn is_builtin(key: &str) -> bool {
    matches!(key, POLISH | FORMAL | SCRIPT | ALPHABET)
}

/// Digits no transform of one's own may take. The alphabet's 4 is not among them, so one saved
/// with 4 before the alphabet transform came keeps working, here and from another device.
pub fn digit_reserved(digit: u8) -> bool {
    builtin_transforms().iter().any(|transform| transform.digit == Some(digit) && transform.key != ALPHABET)
}

/// The built-in ones and the person's own, together. The alphabet transform gives up its digit
/// when one of the person's own already uses it.
pub fn with_builtins(own: Vec<Transform>) -> Vec<Transform> {
    let mut all = builtin_transforms();
    if own.iter().any(|transform| transform.digit == Some(ALPHABET_DIGIT)) {
        for transform in all.iter_mut().filter(|transform| transform.key == ALPHABET) {
            transform.digit = None;
        }
    }
    all.extend(own);
    all
}

pub fn is_valid_digit(digit: u8) -> bool {
    (1..=MAX_DIGIT).contains(&digit)
}

/// One bit per digit, for the keyboard hook, which may not wait for anything.
pub fn digit_mask(transforms: &[Transform]) -> u32 {
    transforms.iter().filter_map(|transform| transform.digit).fold(0, |mask, digit| mask | (1 << digit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_transforms_keep_their_own_keys_and_digits() {
        let all = builtin_transforms();
        assert_eq!(all.iter().map(|transform| transform.digit).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), Some(4)]);
        assert!(all.iter().all(|transform| is_builtin(&transform.key) && !transform.custom));
        assert!(!is_builtin("custom-1"));
    }

    #[test]
    fn each_kind_of_transform_knows_what_it_comes_down_to() {
        let all = builtin_transforms();
        assert_eq!(all[0].action(), TransformAction::Edit(RewriteTask::Style("smooth")));
        assert_eq!(all[1].action(), TransformAction::Edit(RewriteTask::Style("formal_uz")));
        assert_eq!(all[2].action(), TransformAction::OtherScript);
        assert_eq!(all[3].action(), TransformAction::OtherLatin);
        let mine = Transform { key: "custom-1".into(), name: "Qisqa".into(), digit: None, prompt: "Qisqartir".into(), custom: true };
        assert_eq!(mine.action(), TransformAction::Edit(RewriteTask::Instruction("Qisqartir".into())));
    }

    #[test]
    fn the_mask_has_a_bit_for_each_digit_in_use() {
        assert_eq!(digit_mask(&builtin_transforms()), 0b11110);
        assert_eq!(digit_mask(&[]), 0);
    }

    #[test]
    fn an_own_transform_on_4_keeps_it_and_the_alphabet_goes_without() {
        let mine = Transform { key: "custom-1".into(), name: "Qisqa".into(), digit: Some(4), prompt: "Qisqartir".into(), custom: true };
        let all = with_builtins(vec![mine.clone()]);
        assert_eq!(all.iter().find(|transform| transform.key == ALPHABET).unwrap().digit, None);
        assert_eq!(all.last(), Some(&mine));
        assert_eq!(with_builtins(Vec::new()), builtin_transforms());
        assert!(digit_reserved(1) && digit_reserved(3));
        assert!(!digit_reserved(4), "one's own may still have 4");
    }

    #[test]
    fn digits_stay_within_what_a_keyboard_has() {
        assert!(is_valid_digit(1) && is_valid_digit(9));
        assert!(!is_valid_digit(0) && !is_valid_digit(10));
    }
}
