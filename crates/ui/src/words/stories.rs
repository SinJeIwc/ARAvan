//! The album of the group.

pub const STORIES: &str = "Истории";
/// Photos that belong to no event.
pub const WITHOUT: &str = "Без события";

pub const COME_AND_SEE: &str = "Первые уже в «Историях».";

/// The title of a notice.
pub fn adds(author: &str, event: &str) -> String {
    format!("{author} добавляет снимки в «{event}»")
}

pub fn too_many(most: usize) -> String {
    format!("За один раз можно добавить {most} снимков. Остальные добавь следом.")
}
