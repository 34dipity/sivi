use toml::Spanned;
use toml::de::DeValue;

#[derive(Clone, Copy)]
pub(super) enum Level {
    Masters,
    Master,
    Slots,
    Slot,
}

impl Level {
    fn nested(self, name: &str) -> Option<Self> {
        match self {
            Self::Masters => Some(Self::Master),
            Self::Master if name == "slots" => Some(Self::Slots),
            Self::Slots => Some(Self::Slot),
            Self::Master | Self::Slot => None,
        }
    }
}

/// Merge named entries in place so a slot keeps its position in the layout.
/// Regions, image settings, and decoration lists replace the entire value.
pub(super) fn merge<'s>(
    level: Level,
    parent: &mut Spanned<DeValue<'s>>,
    child: &Spanned<DeValue<'s>>,
) {
    let (DeValue::Table(items), DeValue::Table(changes)) = (parent.get_mut(), child.get_ref())
    else {
        *parent = child.clone();
        return;
    };
    for (key, value) in changes {
        let name: &str = key.get_ref();
        if let Some(nested) = level.nested(name)
            && let Some(previous) = items.get_mut(name)
        {
            merge(nested, previous, value);
        } else {
            items.insert(key.clone(), value.clone());
        }
    }
}
