use std::ops::Range;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

#[derive(Clone, Copy)]
enum Level {
    Masters,
    Master,
    Slots,
    Slot,
}

impl Level {
    fn can_remove(self, name: &str) -> bool {
        match self {
            Self::Masters | Self::Slots => true,
            Self::Master => name == "decor",
            Self::Slot => matches!(
                name,
                "section"
                    | "heading_style"
                    | "gap"
                    | "accepts"
                    | "required"
                    | "follows"
                    | "valign"
                    | "align"
                    | "max_blocks"
                    | "max_depth"
                    | "layer"
                    | "image"
            ),
        }
    }
    fn nested(self, name: &str) -> Option<Self> {
        match self {
            Self::Masters => Some(Self::Master),
            Self::Master if name == "slots" => Some(Self::Slots),
            Self::Slots => Some(Self::Slot),
            Self::Master | Self::Slot => None,
        }
    }
}

impl<'s> crate::MasterSources<'s> {
    pub(super) fn last_removal(table: &Spanned<DeValue<'_>>) -> Option<Range<usize>> {
        let last = table.get_ref().as_table()?.values().next_back()?;
        (last.get_ref().as_str() == Some("none")).then(|| last.span())
    }

    pub(super) fn merge(
        parent: &mut Spanned<DeValue<'s>>,
        child: &Spanned<DeValue<'s>>,
    ) -> Result<(), Range<usize>> {
        merge(Level::Masters, parent, child)
    }
}

/// Merge named entries in place so a slot keeps its position in the layout.
/// Regions, image settings, and decoration lists replace the entire value.
fn merge<'s>(
    level: Level,
    parent: &mut Spanned<DeValue<'s>>,
    child: &Spanned<DeValue<'s>>,
) -> Result<(), Range<usize>> {
    let (DeValue::Table(items), DeValue::Table(changes)) = (parent.get_mut(), child.get_ref())
    else {
        *parent = child.clone();
        return Ok(());
    };
    let inherited_slot = matches!(level, Level::Slot) && items.contains_key("binds");
    let inherited_section =
        inherited_slot && items.get("binds").and_then(|v| v.get_ref().as_str()) == Some("section");
    for (key, value) in changes {
        let name: &str = key.get_ref();
        if level.can_remove(name) && value.get_ref().as_str() == Some("none") {
            let implicit =
                (name == "gap" && inherited_slot) || (name == "heading_style" && inherited_section);
            if items.remove(name).is_none() && !implicit {
                return Err(value.span());
            }
        } else if let Some(nested) = level.nested(name) {
            let previous = items
                .entry(key.clone())
                .or_insert_with(|| Spanned::new(value.span(), DeValue::Table(DeTable::new())));
            merge(nested, previous, value)?;
        } else {
            items.insert(key.clone(), value.clone());
        }
    }
    Ok(())
}
