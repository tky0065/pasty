//! Modèle et règles de pasty. Rust pur : ne dépend ni de GPUI ni de macOS (ADR 0001).

pub mod day;
pub mod item;
pub mod language;
pub mod retention;
pub mod search;
pub mod size;

pub use day::{DayBucket, DayGroup, day_bucket, group_by_day};
pub use item::{
    AppSource, CONCEALED_MARKER, Item, ItemId, SENSITIVE_MARKERS, Timestamp, fingerprint,
    is_capturable, is_sensitive_marker,
};
pub use language::{Language, resolve_language};
pub use retention::{
    Exemption, RetentionCandidate, RetentionPeriod, RetentionPolicy, SENSITIVE_MAX_AGE_MS,
    items_to_delete,
};
pub use search::{Index, Query};
pub use size::{SizeUnit, human_size};
