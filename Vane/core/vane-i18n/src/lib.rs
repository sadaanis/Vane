//! Localization & Text Directionality (`vane-i18n`, Phase 34).
//!
//! Uses `fluent-bundle 0.16.0` for plural-aware, gender-safe Fluent `.ftl` message formatting
//! across LTR and RTL (`ar`, `he`, `fa`, `ur`) locales.

use std::collections::BTreeMap;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

/// Writing direction derived from the active locale tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextDirection {
    /// Left-to-right scripts (`en`, `fr`, `de`, `ja`, `zh`, ...).
    Ltr,
    /// Right-to-left scripts (`ar`, `he`, `fa`, `ur`).
    Rtl,
}

/// Multi-locale Fluent message catalog supporting runtime hot-swap.
pub struct LocalizationCatalog {
    bundles: BTreeMap<String, FluentBundle<FluentResource>>,
    /// Active BCP-47 locale tag (e.g. `"en-US"`, `"ar"`).
    pub active_locale: String,
    /// Fallback locale tag used when a message key is missing.
    pub fallback_locale: String,
}

impl LocalizationCatalog {
    /// Creates an empty catalog defaulting to `en-US`.
    pub fn new(active_locale: impl Into<String>, fallback_locale: impl Into<String>) -> Self {
        Self {
            bundles: BTreeMap::new(),
            active_locale: active_locale.into(),
            fallback_locale: fallback_locale.into(),
        }
    }

    /// Parses and registers a Fluent `.ftl` resource for `locale_tag`.
    ///
    /// # Errors
    /// Returns a diagnostic string if the locale tag or `.ftl` syntax is invalid.
    pub fn load_ftl(&mut self, locale_tag: &str, ftl_source: &str) -> Result<(), String> {
        let lang_id: LanguageIdentifier = locale_tag
            .parse()
            .map_err(|e| format!("invalid locale '{locale_tag}': {e}"))?;
        let resource = FluentResource::try_new(ftl_source.to_owned())
            .map_err(|(_, errs)| format!("invalid FTL syntax in '{locale_tag}': {errs:?}"))?;
        let mut bundle = FluentBundle::new(vec![lang_id]);
        bundle
            .add_resource(resource)
            .map_err(|errs| format!("failed to add FTL resource for '{locale_tag}': {errs:?}"))?;
        self.bundles.insert(locale_tag.to_owned(), bundle);
        Ok(())
    }

    /// Returns [`TextDirection::Rtl`] for right-to-left language prefixes.
    pub fn active_direction(&self) -> TextDirection {
        direction_for_locale(&self.active_locale)
    }

    /// Formats message `key` with optional string/numeric arguments, falling back cleanly.
    pub fn format(&self, key: &str, args: &[(&str, FluentValue<'_>)]) -> String {
        for loc in [&self.active_locale, &self.fallback_locale] {
            if let Some(bundle) = self.bundles.get(loc)
                && let Some(msg) = bundle.get_message(key)
                && let Some(pattern) = msg.value()
            {
                let mut fargs = FluentArgs::new();
                for (k, v) in args {
                    fargs.set(*k, v.clone());
                }
                let mut errors = Vec::new();
                let formatted = bundle.format_pattern(pattern, Some(&fargs), &mut errors);
                return formatted.into_owned();
            }
        }
        key.to_owned()
    }
}

/// Infers LTR vs RTL text direction from a BCP-47 locale tag.
pub fn direction_for_locale(locale_tag: &str) -> TextDirection {
    let prefix = locale_tag
        .split(['-', '_'])
        .next()
        .unwrap_or(locale_tag)
        .to_ascii_lowercase();
    match prefix.as_str() {
        "ar" | "he" | "fa" | "ur" | "ps" | "yi" => TextDirection::Rtl,
        _ => TextDirection::Ltr,
    }
}
