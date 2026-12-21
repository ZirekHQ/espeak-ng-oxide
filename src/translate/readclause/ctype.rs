//! Wide-character classes `ReadClause` applies to code points held as `u32` (C `int`).

pub fn ch(c: u32) -> char {
    char::from_u32(c).unwrap_or('\u{fffd}')
}

fn of(c: u32) -> Option<char> {
    char::from_u32(c)
}

pub fn alnum(c: u32) -> bool {
    of(c).is_some_and(char::is_alphanumeric)
}

pub fn alpha(c: u32) -> bool {
    of(c).is_some_and(char::is_alphabetic)
}

pub fn upper(c: u32) -> bool {
    of(c).is_some_and(char::is_uppercase)
}

pub fn lower(c: u32) -> bool {
    of(c).is_some_and(crate::translate::ucd_lower::is_lower)
}

pub fn digit(c: u32) -> bool {
    (0x30..=0x39).contains(&c)
}

pub fn space(c: u32) -> bool {
    of(c).is_some_and(|c| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}'))
}

/// C `iswspace` for a `char`.
pub fn is_blank(c: char) -> bool {
    space(u32::from(c))
}

/// C `iswpunct`, which leaves out format characters.
pub fn punct(c: u32) -> bool {
    of(c).is_some_and(|c| {
        !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control() && !format(c)
    })
}

/// Whether `c` has Unicode general category `Cf`.
pub(crate) fn format(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{600}'..='\u{605}'
            | '\u{61c}'
            | '\u{6dd}'
            | '\u{70f}'
            | '\u{890}'..='\u{891}'
            | '\u{8e2}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{110bd}'
            | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
    )
}

/// C `IsAlpha`.
pub fn is_alpha(c: u32) -> bool {
    of(c).is_some_and(crate::translate::ucd_alpha::is_alpha)
}

/// C `IsBracket`.
pub fn is_bracket(c: u32) -> bool {
    c == 0xe000 + '<' as u32 || of(c).is_some_and(crate::translate::is_bracket)
}
