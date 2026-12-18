//! Ready-made edits of selected text, on Win+Alt+digit, and the ones people write themselves.

use crate::ports::RewriteTask;

pub const POLISH: &str = "polish";
pub const FORMAL: &str = "formal";
pub const SCRIPT: &str = "script";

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
    Edit(RewriteTask),
}

impl Transform {
    pub fn action(&self) -> TransformAction {
        match self.key.as_str() {
            SCRIPT => TransformAction::OtherScript,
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
    vec![builtin(POLISH, 1), builtin(FORMAL, 2), builtin(SCRIPT, 3)]
}

pub fn is_builtin(key: &str) -> bool {
    matches!(key, POLISH | FORMAL | SCRIPT)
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
        assert_eq!(all.iter().map(|transform| transform.digit).collect::<Vec<_>>(), [Some(1), Some(2), Some(3)]);
        assert!(all.iter().all(|transform| is_builtin(&transform.key) && !transform.custom));
        assert!(!is_builtin("custom-1"));
    }

    #[test]
    fn each_kind_of_transform_knows_what_it_comes_down_to() {
        let all = builtin_transforms();
        assert_eq!(all[0].action(), TransformAction::Edit(RewriteTask::Style("smooth")));
        assert_eq!(all[1].action(), TransformAction::Edit(RewriteTask::Style("formal_uz")));
        assert_eq!(all[2].action(), TransformAction::OtherScript);
        let mine = Transform { key: "custom-1".into(), name: "Qisqa".into(), digit: None, prompt: "Qisqartir".into(), custom: true };
        assert_eq!(mine.action(), TransformAction::Edit(RewriteTask::Instruction("Qisqartir".into())));
    }

    #[test]
    fn the_mask_has_a_bit_for_each_digit_in_use() {
        assert_eq!(digit_mask(&builtin_transforms()), 0b1110);
        assert_eq!(digit_mask(&[]), 0);
    }

    #[test]
    fn digits_stay_within_what_a_keyboard_has() {
        assert!(is_valid_digit(1) && is_valid_digit(9));
        assert!(!is_valid_digit(0) && !is_valid_digit(10));
    }
}
