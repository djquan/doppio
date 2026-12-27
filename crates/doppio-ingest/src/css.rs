//! Simple style declarations used to decide what is visible before removing the styles.

use std::borrow::Cow;

pub fn declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').filter_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        let value = match value.rsplit_once('!') {
            Some((value, flag)) if flag.trim().eq_ignore_ascii_case("important") => value,
            _ => value,
        };
        Some((name.trim(), value.trim()))
    })
}

pub fn without_comments(css: &str) -> Cow<'_, str> {
    if !css.contains("/*") {
        return Cow::Borrowed(css);
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    Cow::Owned(out)
}
