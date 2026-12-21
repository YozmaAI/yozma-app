//! The 2026 alphabet on a computer keyboard, laid out as on Yozma's Android keyboard: the keys
//! right after P become ö and ğ, the keys right after L become ş and ç. The tick ʼ takes the key
//! left of 1, because the key after M is the comma, which nobody can do without.
//!
//! Which key it is comes from what the person's own layout writes there, not from its position:
//! on a Russian layout the same key is х, and it stays х. So the letters only appear where the
//! layout would have written `[ ] ; ' \``, which is US, UK and the Uzbek Latin layout.
//!
//! Plain logic, so it is tested on any machine. Windows and macOS only feed it the character.

/// What a key that writes `base` writes instead, with the new alphabet on. `upper` is Shift or
/// Caps Lock. `base` may come shifted already (`{` for the key of `[`), as it does on a Mac.
pub fn new_letter(base: char, upper: bool) -> Option<char> {
    let (lower, capital) = match base {
        '[' | '{' => ('ö', 'Ö'),
        ']' | '}' => ('ğ', 'Ğ'),
        ';' | ':' => ('ş', 'Ş'),
        '\'' | '"' => ('ç', 'Ç'),
        // The tick has no capital.
        '`' | '~' => ('ʼ', 'ʼ'),
        _ => return None,
    };
    let shifted = matches!(base, '{' | '}' | ':' | '"' | '~');
    Some(if upper || shifted { capital } else { lower })
}

/// What the key wrote before, for Right Alt (Right Option on a Mac) and the key, so that brackets,
/// semicolons and quotes stay one press away for code and English. `base` is unshifted.
pub fn original(base: char, shift: bool) -> Option<char> {
    let (plain, shifted) = match base {
        '[' => ('[', '{'),
        ']' => (']', '}'),
        ';' => (';', ':'),
        '\'' => ('\'', '"'),
        '`' => ('`', '~'),
        _ => return None,
    };
    Some(if shift { shifted } else { plain })
}

/// The unshifted character of a key that the new alphabet takes over, from what a Mac's own layout
/// would have written, shifted or not.
pub fn unshifted(written: char) -> Option<char> {
    match written {
        '[' | '{' => Some('['),
        ']' | '}' => Some(']'),
        ';' | ':' => Some(';'),
        '\'' | '"' => Some('\''),
        '`' | '~' => Some('`'),
        _ => None,
    }
}

/// The setting, as the Hub keeps it.
pub const SETTING: &str = "new_alphabet_keyboard";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_after_p_and_l_write_the_new_letters_as_on_android() {
        assert_eq!(new_letter('[', false), Some('ö'));
        assert_eq!(new_letter(']', false), Some('ğ'));
        assert_eq!(new_letter(';', false), Some('ş'));
        assert_eq!(new_letter('\'', false), Some('ç'));
        assert_eq!(new_letter('`', false), Some('ʼ'));
    }

    #[test]
    fn shift_or_caps_lock_gives_capitals_and_the_tick_stays_a_tick() {
        assert_eq!(new_letter('[', true), Some('Ö'));
        assert_eq!(new_letter('{', false), Some('Ö'));
        assert_eq!(new_letter(':', false), Some('Ş'));
        assert_eq!(new_letter('"', true), Some('Ç'));
        assert_eq!(new_letter('~', false), Some('ʼ'));
    }

    #[test]
    fn letters_digits_and_the_comma_are_left_alone() {
        for key in ['a', 'o', 'g', 's', 'c', '1', ',', '.', '/', 'х', 'ж', 'э'] {
            assert_eq!(new_letter(key, false), None, "{key}");
        }
    }

    #[test]
    fn right_alt_still_writes_the_old_symbol() {
        assert_eq!(original('[', false), Some('['));
        assert_eq!(original('[', true), Some('{'));
        assert_eq!(original(';', true), Some(':'));
        assert_eq!(original('\'', true), Some('"'));
        assert_eq!(original('a', false), None);
        assert_eq!(unshifted('"'), Some('\''));
        assert_eq!(unshifted('х'), None);
    }
}
