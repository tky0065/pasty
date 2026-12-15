//! Modèle et règles de pasty. Rust pur : ne dépend ni de GPUI ni de macOS (ADR 0001).

pub mod collection;
pub mod content;
pub mod day;
pub mod filter;
pub mod item;
pub mod kind;
pub mod language;
pub mod retention;
pub mod rich;
pub mod search;
pub mod size;

pub use collection::{
    Collection, CollectionId, MAX_COLLECTION_NAME, collection_name, find_by_name, matching,
    same_collection_name,
};
pub use content::{
    HTML, KEPT_REPRESENTATIONS, PLAIN_TEXT, PasteFormat, RTF, Representation, Rgba, URL,
    content_fingerprint, detect_item_type, link_domain, parse_color, same_representations,
};
pub use day::{DayBucket, DayGroup, day_bucket, group_by_day};
pub use filter::{Filter, chips, is_link, listed};
pub use item::{
    AppSource, CONCEALED_MARKER, ImageFiles, Item, ItemId, SENSITIVE_MARKERS, Timestamp,
    fingerprint, fingerprint_bytes, is_capturable, is_sensitive_marker, join_paths,
};
pub use kind::{
    ItemKind, MAX_BINARY_BYTES, THUMBNAIL_PIXELS, Thumbnail, classify, keeps_binary, thumbnail,
};
pub use language::{Language, resolve_language};
pub use retention::{
    Exemption, RetentionCandidate, RetentionPeriod, RetentionPolicy, SENSITIVE_MAX_AGE_MS,
    items_to_delete,
};
pub use search::{Index, Query};
pub use size::{SizeUnit, human_size};
