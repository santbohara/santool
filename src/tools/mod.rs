use crate::tool::*;
pub mod color;
pub mod convert;
pub mod encode;
pub mod everyday;
pub mod format;
pub mod generate;
mod nepali_table;
pub mod text;

pub const GROUPS: &[&str] = &[
    "Convert",
    "Encode & decode",
    "Format",
    "Generate",
    "Color",
    "Text & test",
    "Nepal & everyday",
];

pub fn all() -> impl Iterator<Item = &'static Tool> {
    [
        convert::TOOLS,
        encode::TOOLS,
        format::TOOLS,
        generate::TOOLS,
        color::TOOLS,
        text::TOOLS,
        everyday::TOOLS,
    ]
    .into_iter()
    .flatten()
}

pub fn find(id: &str) -> Option<&'static Tool> {
    all().find(|t| t.id == id)
}

pub(crate) const fn input(label: &'static str, lang: &'static str) -> Field {
    Field {
        label,
        lang,
        file: true,
        color: false,
    }
}
pub(crate) const fn choice(
    id: &'static str,
    label: &'static str,
    c: &'static [&'static str],
) -> Opt {
    Opt {
        id,
        label,
        kind: Kind::Choice(c),
    }
}
pub(crate) const fn toggle(id: &'static str, label: &'static str, on: bool) -> Opt {
    Opt {
        id,
        label,
        kind: Kind::Toggle(on),
    }
}
pub(crate) const fn number(
    id: &'static str,
    label: &'static str,
    default: i64,
    min: i64,
    max: i64,
) -> Opt {
    Opt {
        id,
        label,
        kind: Kind::Number { default, min, max },
    }
}
pub(crate) const fn entry(
    id: &'static str,
    label: &'static str,
    default: &'static str,
    hint: &'static str,
) -> Opt {
    Opt {
        id,
        label,
        kind: Kind::Text { default, hint },
    }
}
