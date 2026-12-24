//! Small cross-cutting helpers.

/// «2 ч 30 мин», «45 мин», «9 ч»: a duration the way the island writes it
/// (the voice pipeline reads the units out in words).
pub fn human_minutes(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} мин"),
        (h, 0) => format!("{h} ч"),
        (h, m) => format!("{h} ч {m} мин"),
    }
}
