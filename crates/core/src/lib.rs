//! Modèle et règles de pasty. Rust pur : ne dépend ni de GPUI ni de macOS (ADR 0001).

pub mod day;
pub mod item;
pub mod kind;
pub mod language;
pub mod retention;
pub mod size;

pub use day::{DayBucket, DayGroup, day_bucket, group_by_day};
pub use item::{
    AppSource, ImageFiles, Item, ItemId, Timestamp, fingerprint, fingerprint_bytes, is_capturable,
    join_paths,
};
pub use kind::{
    ItemKind, MAX_BINARY_BYTES, THUMBNAIL_PIXELS, Thumbnail, classify, keeps_binary, thumbnail,
};
pub use language::{Language, resolve_language};
pub use retention::{
    Exemption, RetentionCandidate, RetentionPeriod, RetentionPolicy, items_to_delete,
};
pub use size::{SizeUnit, human_size};
