//! The portable service-plan bundle (PRD FR-139, ClickUp 86ak0qn15): one file that carries a
//! plan from one SelahCue install to another.
//!
//! # The format (version 1)
//!
//! A bundle is a ZIP archive (conventionally `*.selahplan`) holding exactly two STORED entries,
//! in this order, and nothing else:
//!
//! - `manifest.json`: `{"format": "selahcue.plan-bundle", "format_version": 1, "item_count": N,
//!   "media": "not_carried", "app_version": "..."}`.
//! - `plan.json`: `{"name": "...", "items": [ ... ]}`, one object per item in run-sheet order:
//!   `kind` (the `ItemKind` tag), `title`, and the optional `planned_secs`, `owner`, `theme`,
//!   `lyrics` (the stanza text format, `stanzas_to_text`) and `link`. A `link` is one of
//!   - `{"type": "scripture", "reference", "translation"?, "verses_per_slide"?, "verse_numbers"?}`
//!   - `{"type": "deck", "uid"?, "label"?, "slide_count"?}`: the presentation's IDENTITY,
//!     produced by `DeckLibrary::export_link` (ADR-0031). There is **no field for a local deck
//!     number** and every object is parsed with unknown fields refused, so a bundle that names
//!     one is rejected rather than read.
//!   - `{"type": "media", "name"?}`: the asset's display name only.
//!
//! Item ids are not carried: the receiving plan mints its own. Export is deterministic (fixed
//! entry order, fixed timestamps, stable JSON field order), so exporting the same plan twice
//! gives byte-identical files.
//!
//! # Media: referenced by name, never embedded, never by number
//!
//! The documented rule for version 1: **a bundle carries no media bytes and no media id.** A media
//! id is a per-library counter exactly like a deck number (17tnw2b9ahh), so carrying it would show
//! the receiving machine's unrelated asset of the same number on the audience output. Until media
//! has a portable identity, a media link travels as its display name, imports **unlinked** (the
//! item keeps its kind and title) and is listed by name in the import preview and its result, so
//! the operator relinks it knowingly. That is FR-139 criterion 2's "re-linked with an explicit
//! missing-media report"; it is never a silent broken item.
//!
//! # Presentations are not part of the bundle
//!
//! Decks are operator-owned and no deck travels in a bundle. A deck link binds on import through
//! `DeckLibrary::import_link` to the receiving library's own presentation with the same uid, or
//! to the existing "Presentation missing" state keeping only its exported name (deck id 0). Today
//! no production path gives two machines a deck with the same uid, so in practice every deck link
//! imports as missing, and the preview says "presentations are not part of the bundle".
//!
//! Round-trip (criterion 3, qualified by the owner decision of 2026-11-29): export, import, export
//! gives a byte-identical bundle when every deck link bound to a local presentation and the plan
//! has no media link. A deck link that imported as missing keeps only its name, so the second
//! export carries no uid for it; a media link imports unlinked, so the second export has no link
//! for that item. Both are stated in the preview, not discovered later.
//!
//! # Safety
//!
//! Every read goes through the FR-138 choke point, [`crate::safe_extract_zip_within`], with
//! tighter output budgets than a presentation's. Any refused entry (an unsafe name, a symlink, a
//! bomb, a corrupt member) rejects the whole bundle: a plan is all or nothing. Parsing builds
//! values only; nothing is applied until the caller installs the [`BoundPlan`] whole, and the
//! caller's install path ([`bind`] produces a fresh plan) cannot touch an existing one. No error
//! message quotes the bundle's content.
//!
//! This module names no local deck number anywhere in its code; `tests/test_plan_bundle.rs`
//! reads this file and fails if it ever does.

use crate::error::ImportError;
use crate::safe_extract::{safe_extract_zip_within, ExtractLimits, RefusalReason};
use crate::source::ByteSource;
use selahcue_core::deck_ref::{DeckLinkMatch, PortableDeckLink};
use selahcue_core::media::normalize_media_name;
use selahcue_core::plan::{
    plan_label_valid, stanzas_from_text, stanzas_to_text, ItemContent, ItemKind, ServicePlan,
    VerseNumbers, MAX_IMPORT_STANZA_BYTES, MAX_PLAN_ITEMS,
};
use serde::{Deserialize, Serialize};

/// The `format` string every bundle's manifest carries.
pub const BUNDLE_FORMAT: &str = "selahcue.plan-bundle";
/// The newest bundle format this build reads and the one it writes. A bundle with a larger
/// `format_version` is refused before its plan is even looked at.
pub const BUNDLE_FORMAT_VERSION: u32 = 1;
/// The conventional file extension (without the dot).
pub const BUNDLE_EXTENSION: &str = "selahplan";
/// The manifest entry's name.
pub const MANIFEST_ENTRY: &str = "manifest.json";
/// The plan entry's name.
pub const PLAN_ENTRY: &str = "plan.json";
/// The value of the manifest's `media` field in version 1: media is not carried (see the module
/// docs for the rule).
pub const MEDIA_NOT_CARRIED: &str = "not_carried";

/// Largest bundle FILE admitted, checked against the source's length before a byte is read. A
/// 500-item plan of maximal lyrics is about 4.5 MiB of JSON; this leaves room for escaping.
pub const MAX_BUNDLE_BYTES: u64 = 9 * 1024 * 1024;
/// Most bytes any one entry may inflate to.
pub const MAX_BUNDLE_ENTRY_BYTES: usize = 9 * 1024 * 1024;
/// Most bytes the whole extraction pass may hold, however many entries the archive names. This,
/// plus the file itself, is the importer's memory bound for a bundle.
pub const MAX_BUNDLE_EXTRACT_BYTES: usize = 9 * 1024 * 1024 + 64 * 1024;
/// Most items a bundle may hold: the plan's own cap, so a bundle can never build a plan the
/// domain would refuse to load.
pub const MAX_BUNDLE_ITEMS: usize = MAX_PLAN_ITEMS;

// The caps must stay tighter than the generic reader's, or the bundle's own budget is vacuous and
// a bundle could hold as much as a 512 MiB presentation.
const _: () = assert!(MAX_BUNDLE_ENTRY_BYTES < crate::limits::MAX_ENTRY_INFLATED_BYTES);
const _: () = assert!(MAX_BUNDLE_EXTRACT_BYTES < crate::limits::MAX_TOTAL_INFLATED_BYTES);
const _: () = assert!((MAX_BUNDLE_ENTRY_BYTES as u64) <= MAX_BUNDLE_BYTES);
// A maximal plan must fit: every item at the lyrics cap, with room for its other fields.
const _: () = assert!(MAX_BUNDLE_ITEMS * (MAX_IMPORT_STANZA_BYTES + 1024) < MAX_BUNDLE_ENTRY_BYTES);

/// What is wrong in a bundle, in fixed words. Never a quote of the bundle's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    /// The archive has no `manifest.json`.
    MissingManifest,
    /// The archive has no `plan.json`.
    MissingPlan,
    /// The archive holds an entry that is not part of the format.
    UnexpectedEntry,
    /// The manifest is not valid JSON of the expected shape.
    Manifest,
    /// The manifest names a format version this format never had (0).
    Version,
    /// The plan entry is not valid JSON of the expected shape (including a field the format does
    /// not have, such as a local deck number).
    Plan,
    /// The manifest's item count disagrees with the plan.
    ItemCount,
    /// The plan's name is blank, too long or carries control characters.
    PlanName,
    /// An item's type is not one this build knows.
    Kind,
    /// An item's title, owner, theme or translation is blank, too long or carries control
    /// characters.
    Label,
    /// An item's lyrics are longer than [`MAX_IMPORT_STANZA_BYTES`].
    Lyrics,
    /// A scripture link's reference does not parse.
    Reference,
    /// A section divider carries an owner, a duration or a link (a divider cannot hold one).
    Divider,
}

/// Why a bundle was refused. Every variant means **nothing was applied**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleError {
    /// The file is larger than [`MAX_BUNDLE_BYTES`]; nothing was read.
    TooLarge { limit: u64 },
    /// The file is not a readable ZIP archive at all (empty, truncated or another kind of file).
    NotABundle,
    /// The archive is a ZIP but not a SelahCue plan bundle (its manifest names another format).
    WrongFormat,
    /// The bundle was written by a newer SelahCue in a format this build cannot read.
    VersionTooNew { found: u64, supported: u32 },
    /// An entry was refused by the FR-138 safe-extraction checks (an unsafe name, a symlink, a
    /// compression bomb, a corrupt member); the bundle is refused whole.
    Unsafe(RefusalReason),
    /// More items than a plan may hold.
    TooManyItems { limit: usize },
    /// The bundle's content is malformed. `item` is the 1-based item number when one item is at
    /// fault.
    Invalid { what: Invalid, item: Option<usize> },
    /// The read was cancelled.
    Cancelled,
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BundleError::TooLarge { limit } => write!(
                f,
                "this file is larger than a plan bundle can be ({} MiB at most)",
                limit / (1024 * 1024)
            ),
            BundleError::NotABundle => write!(
                f,
                "this file isn't a readable plan bundle (it may be truncated or another kind of file)"
            ),
            BundleError::WrongFormat => write!(f, "this file isn't a SelahCue plan bundle"),
            BundleError::VersionTooNew { found, supported } => write!(
                f,
                "this plan bundle was made by a newer version of SelahCue (bundle format {found}; \
                 this version reads up to {supported}). Update SelahCue to import it"
            ),
            BundleError::Unsafe(reason) => write!(
                f,
                "this plan bundle contains an entry that isn't safe to read ({})",
                refusal_words(*reason)
            ),
            BundleError::TooManyItems { limit } => {
                write!(f, "this plan bundle has more than {limit} items")
            }
            BundleError::Invalid { what, item } => {
                let words = match what {
                    Invalid::MissingManifest => "it has no manifest",
                    Invalid::MissingPlan => "it has no plan",
                    Invalid::UnexpectedEntry => "it contains a file that isn't part of a plan bundle",
                    Invalid::Manifest => "its manifest can't be read",
                    Invalid::Version => "its format version is not valid",
                    Invalid::Plan => "its plan can't be read",
                    Invalid::ItemCount => "its manifest and its plan disagree about the number of items",
                    Invalid::PlanName => "the plan's name is blank, too long or contains control characters",
                    Invalid::Kind => "an item has a type this version doesn't know",
                    Invalid::Label => "a title, owner, theme or translation is blank, too long or contains control characters",
                    Invalid::Lyrics => "an item's lyrics are too long",
                    Invalid::Reference => "a scripture reference can't be read",
                    Invalid::Divider => "a section divider carries an owner, a duration or a link",
                };
                match item {
                    Some(n) => write!(f, "this plan bundle is damaged: item {n}: {words}"),
                    None => write!(f, "this plan bundle is damaged: {words}"),
                }
            }
            BundleError::Cancelled => write!(f, "the plan bundle import was cancelled"),
        }
    }
}

impl std::error::Error for BundleError {}

fn refusal_words(reason: RefusalReason) -> &'static str {
    match reason {
        RefusalReason::UnsafeName => "a file name that could escape its folder",
        RefusalReason::Duplicate => "a duplicated file name",
        RefusalReason::Symlink => "a symbolic link",
        RefusalReason::Encrypted => "a password-protected file",
        RefusalReason::UnsupportedMethod => "an unsupported compression method",
        RefusalReason::EntryTooLarge => "a file that is too large",
        RefusalReason::RatioExceeded => "a file that expands suspiciously far",
        RefusalReason::ExtractionBudgetExhausted => "more content than a bundle may hold",
        RefusalReason::Malformed => "a corrupt or truncated file",
    }
}

// --- the on-disk JSON shapes -----------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestDoc {
    format: String,
    format_version: u32,
    item_count: u32,
    media: String,
    app_version: String,
}

/// Read FIRST, with unknown fields allowed, so a newer manifest (which may well add fields) is
/// refused as "too new" rather than as "damaged".
#[derive(Deserialize)]
struct VersionProbe {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    format_version: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanDoc {
    name: String,
    items: Vec<ItemDoc>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemDoc {
    kind: String,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    planned_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lyrics: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<LinkDoc>,
}

/// A link as it is written in a bundle. The `Deck` variant's fields are exactly
/// [`PortableDeckLink`]'s: identity, last known name, slide-count hint, and nothing else.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum LinkDoc {
    Scripture {
        reference: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        translation: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        verses_per_slide: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        verse_numbers: Option<String>,
    },
    Deck {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uid: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slide_count: Option<u32>,
    },
    Media {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

// --- the parsed form -------------------------------------------------------------------------

/// A bundle link after validation, before it is bound to the receiving machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundleLink {
    /// A scripture passage: needs no library, so it is carried as the plan content itself.
    Scripture(ItemContent),
    /// A presentation, by identity. Bound by the caller's `import_link`.
    Deck(PortableDeckLink),
    /// A media asset, by display name only. Imports unlinked (see the module docs).
    Media { name: Option<String> },
}

/// One validated item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleItem {
    pub kind: ItemKind,
    pub title: String,
    pub planned_secs: Option<u32>,
    pub owner: Option<String>,
    pub theme: Option<String>,
    /// The stanza text ([`stanzas_to_text`] form), `None` for a title-only item.
    pub lyrics: Option<String>,
    pub link: Option<BundleLink>,
}

/// A bundle that passed every check, not yet applied to anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBundle {
    pub format_version: u32,
    /// The exporting app's version, as written (bounded, display only).
    pub app_version: String,
    pub name: String,
    pub items: Vec<BundleItem>,
}

/// How one deck link bound on import, for the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeckBinding {
    /// 1-based item number.
    pub item: usize,
    /// The item's title.
    pub title: String,
    /// The presentation's name: the LOCAL deck's name when bound, else the exported name.
    pub label: Option<String>,
    /// Whether it bound to a presentation in this library.
    pub in_library: bool,
}

/// One media link that the bundle does not carry, for the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaNotCarried {
    /// 1-based item number.
    pub item: usize,
    pub title: String,
    /// The asset's name on the exporting machine, when it was known.
    pub name: Option<String>,
}

/// What an import will create, shown to the operator before anything changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportPreview {
    pub name: String,
    pub item_count: usize,
    /// `(item-kind tag, count)` for every kind present, in `ItemKind` order.
    pub kinds: Vec<(&'static str, usize)>,
    pub decks: Vec<DeckBinding>,
    pub media_not_carried: Vec<MediaNotCarried>,
    /// Items carrying a per-item theme override. The receiving HOST drops an override naming a
    /// theme it does not hold (the item then uses the default theme, and the setting is not
    /// kept: a later install of that theme does not bring it back).
    pub themed_items: usize,
    pub format_version: u32,
    pub app_version: String,
}

/// A parsed bundle bound to the receiving machine: the plan to install whole, and its preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundPlan {
    pub plan: ServicePlan,
    pub preview: ImportPreview,
}

// --- reading ---------------------------------------------------------------------------------

/// Read and validate a bundle. Applies nothing.
///
/// The size cap is checked against `src.len()` before any read; every entry is then read through
/// [`safe_extract_zip_within`] under the bundle's own budgets.
pub fn read_bundle(
    src: &mut dyn ByteSource,
    cancel: &dyn Fn() -> bool,
) -> Result<ParsedBundle, BundleError> {
    if src.len() > MAX_BUNDLE_BYTES {
        return Err(BundleError::TooLarge {
            limit: MAX_BUNDLE_BYTES,
        });
    }
    let limits = ExtractLimits {
        max_entry_bytes: MAX_BUNDLE_ENTRY_BYTES,
        max_total_bytes: MAX_BUNDLE_EXTRACT_BYTES,
    };
    let extracted = safe_extract_zip_within(src, limits, cancel).map_err(|e| match e {
        ImportError::Cancelled => BundleError::Cancelled,
        ImportError::ArchiveTooLarge { .. } => BundleError::Unsafe(RefusalReason::EntryTooLarge),
        _ => BundleError::NotABundle,
    })?;
    if let Some(refused) = extracted.refused.first() {
        return Err(BundleError::Unsafe(refused.reason));
    }
    let mut manifest: Option<&[u8]> = None;
    let mut plan: Option<&[u8]> = None;
    for file in &extracted.files {
        match file.relative_path.as_str() {
            MANIFEST_ENTRY => manifest = Some(&file.bytes),
            PLAN_ENTRY => plan = Some(&file.bytes),
            _ => return Err(invalid(Invalid::UnexpectedEntry, None)),
        }
    }
    let manifest = manifest.ok_or(invalid(Invalid::MissingManifest, None))?;

    // The version gate comes before anything else is believed about the bundle, and before the
    // plan is parsed at all.
    let probe: VersionProbe =
        serde_json::from_slice(manifest).map_err(|_| invalid(Invalid::Manifest, None))?;
    if probe.format.as_deref() != Some(BUNDLE_FORMAT) {
        return Err(BundleError::WrongFormat);
    }
    let found = probe
        .format_version
        .ok_or(invalid(Invalid::Manifest, None))?;
    if found > u64::from(BUNDLE_FORMAT_VERSION) {
        return Err(BundleError::VersionTooNew {
            found,
            supported: BUNDLE_FORMAT_VERSION,
        });
    }
    if found == 0 {
        return Err(invalid(Invalid::Version, None));
    }
    let manifest: ManifestDoc =
        serde_json::from_slice(manifest).map_err(|_| invalid(Invalid::Manifest, None))?;

    let plan = plan.ok_or(invalid(Invalid::MissingPlan, None))?;
    let doc: PlanDoc = serde_json::from_slice(plan).map_err(|_| invalid(Invalid::Plan, None))?;
    if doc.items.len() > MAX_BUNDLE_ITEMS {
        return Err(BundleError::TooManyItems {
            limit: MAX_BUNDLE_ITEMS,
        });
    }
    if usize::try_from(manifest.item_count).ok() != Some(doc.items.len()) {
        return Err(invalid(Invalid::ItemCount, None));
    }
    if !plan_label_valid(&doc.name) {
        return Err(invalid(Invalid::PlanName, None));
    }
    let mut items = Vec::with_capacity(doc.items.len());
    for (i, item) in doc.items.into_iter().enumerate() {
        items.push(validate_item(item).map_err(|what| invalid(what, Some(i + 1)))?);
    }
    Ok(ParsedBundle {
        format_version: manifest.format_version,
        app_version: manifest.app_version.chars().take(64).collect(),
        name: doc.name.trim().to_string(),
        items,
    })
}

fn invalid(what: Invalid, item: Option<usize>) -> BundleError {
    BundleError::Invalid { what, item }
}

/// A label that must be valid when present; blank is absent.
fn optional_label(v: Option<String>) -> Result<Option<String>, Invalid> {
    match v {
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(s) if plan_label_valid(&s) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(Invalid::Label),
        None => Ok(None),
    }
}

/// THE item rule, shared by import and export, so an exporter can never write a bundle its own
/// importer would refuse.
fn validate_item(item: ItemDoc) -> Result<BundleItem, Invalid> {
    let kind = ItemKind::from_tag(&item.kind).ok_or(Invalid::Kind)?;
    if !plan_label_valid(&item.title) {
        return Err(Invalid::Label);
    }
    let owner = optional_label(item.owner)?;
    let theme = optional_label(item.theme)?;
    let lyrics = match item.lyrics {
        Some(t) if t.len() > MAX_IMPORT_STANZA_BYTES => return Err(Invalid::Lyrics),
        // Normalised through the one stanza parser, exactly as the host does with item content.
        Some(t) => Some(stanzas_to_text(&stanzas_from_text(&t))).filter(|t| !t.is_empty()),
        None => None,
    };
    let link = match item.link {
        None => None,
        Some(LinkDoc::Scripture {
            reference,
            translation,
            verses_per_slide,
            verse_numbers,
        }) => {
            let reference = selahcue_core::plan::sanitize_text(&reference);
            if reference.trim().is_empty() || reference.len() > 256 {
                return Err(Invalid::Reference);
            }
            if selahcue_core::scripture::parse_one(&reference).is_err() {
                return Err(Invalid::Reference);
            }
            Some(BundleLink::Scripture(ItemContent::Scripture {
                reference,
                translation: optional_label(translation)?,
                verses_per_slide,
                // An unknown mode degrades to the plan default, as it does on the wire.
                verse_numbers: verse_numbers.as_deref().and_then(VerseNumbers::from_tag),
            }))
        }
        Some(LinkDoc::Deck {
            uid,
            label,
            slide_count,
        }) => Some(BundleLink::Deck(PortableDeckLink {
            uid,
            slide_count,
            label,
        })),
        Some(LinkDoc::Media { name }) => Some(BundleLink::Media {
            name: name.as_deref().and_then(normalize_media_name),
        }),
    };
    if kind == ItemKind::Section
        && (owner.is_some() || item.planned_secs.is_some() || link.is_some())
    {
        return Err(Invalid::Divider);
    }
    Ok(BundleItem {
        kind,
        title: item.title.trim().to_string(),
        planned_secs: item.planned_secs,
        owner,
        theme,
        lyrics,
        link,
    })
}

// --- binding ---------------------------------------------------------------------------------

/// Bind a parsed bundle to the receiving machine and build the plan to install.
///
/// `import_link` is the receiving deck library's `DeckLibrary::import_link`: the ONLY source of a
/// deck link's content. Nothing here builds a deck link from a bundle field. Media links import
/// unlinked and are listed in the preview.
///
/// The plan is built fresh, so it cannot overwrite anything; installing it (and only installing
/// it) replaces the open plan, which is the caller's confirmed step.
pub fn bind(
    parsed: &ParsedBundle,
    import_link: impl Fn(&PortableDeckLink) -> (ItemContent, DeckLinkMatch),
) -> Result<BoundPlan, BundleError> {
    let mut plan = ServicePlan::new(parsed.name.clone());
    let mut decks = Vec::new();
    let mut media_not_carried = Vec::new();
    let mut themed_items = 0usize;
    for (i, item) in parsed.items.iter().enumerate() {
        let n = i + 1;
        let id = plan.add_item(item.kind, item.title.clone());
        let fail = |_| invalid(Invalid::Divider, Some(n));
        plan.set_item_owner(id, item.owner.clone()).map_err(fail)?;
        plan.set_item_planned_secs(id, item.planned_secs)
            .map_err(fail)?;
        plan.set_item_theme(id, item.theme.clone()).map_err(fail)?;
        if item.theme.is_some() {
            themed_items += 1;
        }
        if let Some(text) = &item.lyrics {
            if let Some(it) = plan.get_mut(id) {
                it.stanzas = stanzas_from_text(text);
            }
        }
        let content = match &item.link {
            None => None,
            Some(BundleLink::Scripture(c)) => Some(c.clone()),
            Some(BundleLink::Deck(portable)) => {
                let (bound, how) = import_link(portable);
                decks.push(DeckBinding {
                    item: n,
                    title: item.title.clone(),
                    label: bound.display_label().map(str::to_string),
                    in_library: how == DeckLinkMatch::Matched,
                });
                Some(bound)
            }
            Some(BundleLink::Media { name }) => {
                media_not_carried.push(MediaNotCarried {
                    item: n,
                    title: item.title.clone(),
                    name: name.clone(),
                });
                None
            }
        };
        // Clear first, then set: a link's label is carried forward across a relink to the same
        // deck, and starting from an empty item is what guarantees no earlier link's name can
        // ride onto the imported one (86ak196cr review).
        plan.set_item_content(id, None).map_err(fail)?;
        plan.set_item_content(id, content).map_err(fail)?;
    }
    let kinds = KIND_ORDER
        .iter()
        .filter_map(|k| {
            let count = parsed.items.iter().filter(|it| it.kind == *k).count();
            (count > 0).then_some((k.as_tag(), count))
        })
        .collect();
    let preview = ImportPreview {
        name: parsed.name.clone(),
        item_count: parsed.items.len(),
        kinds,
        decks,
        media_not_carried,
        themed_items,
        format_version: parsed.format_version,
        app_version: parsed.app_version.clone(),
    };
    Ok(BoundPlan { plan, preview })
}

const KIND_ORDER: [ItemKind; 7] = [
    ItemKind::SlideGroup,
    ItemKind::Song,
    ItemKind::Scripture,
    ItemKind::Media,
    ItemKind::Announcement,
    ItemKind::Timer,
    ItemKind::Section,
];

// --- writing ---------------------------------------------------------------------------------

/// Write `plan` as a bundle.
///
/// `export_link` is the exporting deck library's `DeckLibrary::export_link`: it turns a deck link
/// into its identity. `media_name` names a LOCAL media asset (the exporting machine's own
/// library); only the name travels.
///
/// Refuses (rather than writes) a plan its own importer would refuse, naming the item.
pub fn write_bundle(
    plan: &ServicePlan,
    export_link: impl Fn(&ItemContent) -> Option<PortableDeckLink>,
    media_name: impl Fn(u64) -> Option<String>,
    app_version: &str,
) -> Result<Vec<u8>, BundleError> {
    if plan.len() > MAX_BUNDLE_ITEMS {
        return Err(BundleError::TooManyItems {
            limit: MAX_BUNDLE_ITEMS,
        });
    }
    if !plan_label_valid(&plan.name) {
        return Err(invalid(Invalid::PlanName, None));
    }
    let mut items = Vec::with_capacity(plan.len());
    for (i, it) in plan.items().iter().enumerate() {
        let link = match &it.content {
            None => None,
            Some(ItemContent::Scripture {
                reference,
                translation,
                verses_per_slide,
                verse_numbers,
            }) => Some(LinkDoc::Scripture {
                reference: reference.clone(),
                translation: translation.clone(),
                verses_per_slide: *verses_per_slide,
                verse_numbers: verse_numbers.map(|v| v.as_tag().to_string()),
            }),
            Some(ItemContent::Media { media_id }) => Some(LinkDoc::Media {
                name: media_name(*media_id),
            }),
            // Every other link is a presentation, and it leaves this machine only as the
            // identity the deck library produces.
            Some(other) => export_link(other).map(|p| LinkDoc::Deck {
                uid: p.uid,
                label: p.label,
                slide_count: p.slide_count,
            }),
        };
        let doc = ItemDoc {
            kind: it.kind.as_tag().to_string(),
            title: it.title.clone(),
            planned_secs: it.planned_secs,
            owner: it.owner.clone(),
            theme: it.theme.clone(),
            lyrics: (!it.stanzas.is_empty()).then(|| stanzas_to_text(&it.stanzas)),
            link,
        };
        // Round-trip the item through the import rule now, so a bundle that would be refused on
        // the other machine is refused here instead, where the operator can fix it.
        let json = serde_json::to_vec(&doc).map_err(|_| invalid(Invalid::Plan, Some(i + 1)))?;
        let reparsed: ItemDoc =
            serde_json::from_slice(&json).map_err(|_| invalid(Invalid::Plan, Some(i + 1)))?;
        validate_item(reparsed).map_err(|what| invalid(what, Some(i + 1)))?;
        items.push(doc);
    }
    let manifest = ManifestDoc {
        format: BUNDLE_FORMAT.to_string(),
        format_version: BUNDLE_FORMAT_VERSION,
        item_count: u32::try_from(items.len()).unwrap_or(u32::MAX),
        media: MEDIA_NOT_CARRIED.to_string(),
        app_version: app_version.chars().take(64).collect(),
    };
    let doc = PlanDoc {
        name: plan.name.trim().to_string(),
        items,
    };
    let manifest =
        serde_json::to_vec_pretty(&manifest).map_err(|_| invalid(Invalid::Manifest, None))?;
    let plan_json = serde_json::to_vec_pretty(&doc).map_err(|_| invalid(Invalid::Plan, None))?;
    if plan_json.len() > MAX_BUNDLE_ENTRY_BYTES {
        return Err(BundleError::TooLarge {
            limit: MAX_BUNDLE_BYTES,
        });
    }
    Ok(stored_zip(&[
        (MANIFEST_ENTRY, &manifest),
        (PLAN_ENTRY, &plan_json),
    ]))
}

/// A minimal STORED ZIP (no compression, no extra fields, fixed 1980-01-01 timestamps), so the
/// same input always gives the same bytes. Read back by the same hardened reader every import
/// uses; this writer is never handed untrusted names.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    const DOS_TIME: u16 = 0;
    const DOS_DATE: u16 = (1 << 5) | 1; // 1980-01-01
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc = crc.sum();
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
        // Local file header.
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&DOS_TIME.to_le_bytes());
        out.extend_from_slice(&DOS_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        // Central directory record.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by: MS-DOS, 2.0 (no Unix mode)
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method
        central.extend_from_slice(&DOS_TIME.to_le_bytes());
        central.extend_from_slice(&DOS_DATE.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let cd_size = u32::try_from(central.len()).unwrap_or(u32::MAX);
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    out
}
