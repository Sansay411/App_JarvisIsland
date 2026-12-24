//! Утренняя сводка: the first time each day the user talks to JARVIS, the
//! reply starts with what is on today (planner events and reminders). The
//! day turns over at 4 am, so a late night still counts as the day before.
//! Only a context note for the model: no extra request, no extra wait.

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, Timelike};

use crate::planner::CalEvent;
use crate::store::Reminder;

/// kv key holding the day of the last brief (`YYYY-MM-DD`).
pub const KV_LAST: &str = "brief.last_day";
/// The day starts at this hour for the brief.
const DAY_STARTS_AT: u32 = 4;
/// No brief after this hour: an evening chat doesn't need «план на день».
const LATEST_HOUR: u32 = 18;
const MAX_ITEMS: usize = 7;

/// The brief's day for a local time (before 4 am it is still yesterday).
pub fn brief_day(now: NaiveDateTime) -> NaiveDate {
    if now.hour() < DAY_STARTS_AT {
        now.date() - Duration::days(1)
    } else {
        now.date()
    }
}

/// Whether this turn should carry the brief, given the last brief's day.
pub fn due(now: NaiveDateTime, last: Option<&str>) -> bool {
    let h = now.hour();
    if !(DAY_STARTS_AT..LATEST_HOUR).contains(&h) {
        return false;
    }
    last != Some(brief_day(now).format("%Y-%m-%d").to_string().as_str())
}

fn hm(s: &str) -> &str {
    s.get(11..16).unwrap_or("")
}

/// The context note: today's open events (from now on, plus all-day) and
/// reminders due today, in time order.
pub fn block(now: NaiveDateTime, events: &[CalEvent], reminders: &[Reminder]) -> String {
    let today = now.date();
    let now_s = now.format("%Y-%m-%dT%H:%M").to_string();
    let mut items: Vec<(String, String)> = Vec::new();
    for e in events.iter().filter(|e| !e.done) {
        if e.all_day {
            items.push(("00:00".into(), format!("весь день — {}", e.title.trim())));
        } else if e.end.as_str() > now_s.as_str() {
            items.push((
                hm(&e.start).to_string(),
                format!("{}–{} {}", hm(&e.start), hm(&e.end), e.title.trim()),
            ));
        }
    }
    for r in reminders
        .iter()
        .filter(|r| !r.done && r.fired_at.is_none() && r.kind != "timer")
    {
        let Ok(due) = DateTime::parse_from_rfc3339(&r.due_at) else {
            continue;
        };
        let local = due.with_timezone(&Local).naive_local();
        if local.date() == today && local >= now {
            let t = local.format("%H:%M").to_string();
            items.push((t.clone(), format!("{t} напоминание: {}", r.text.trim())));
        }
    }
    items.sort();
    let more = items.len().saturating_sub(MAX_ITEMS);
    items.truncate(MAX_ITEMS);
    let list = if items.is_empty() {
        "в планах и напоминаниях на сегодня пусто".to_string()
    } else {
        let mut l = items
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join("; ");
        if more > 0 {
            l.push_str(&format!("; и ещё {more}"));
        }
        l
    };
    format!(
        "\n- First talk today: begin the reply with a natural 1–2 sentence brief of the day (no list, mention the nearest item first), then handle the request. Today: {list}. Never repeat the brief later today."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn ev(title: &str, start: &str, end: &str, all_day: bool) -> CalEvent {
        serde_json::from_value(serde_json::json!({
            "id": title, "title": title, "notes": "", "location": "", "start": start, "end": end,
            "allDay": all_day, "color": "", "category": "", "done": false,
            "seriesId": null, "googleId": null, "recurring": false, "updatedAt": ""
        }))
        .unwrap()
    }

    #[test]
    fn once_a_day_from_four_to_six_pm() {
        assert!(due(at("2026-11-30 08:10"), None));
        assert!(due(at("2026-11-30 08:10"), Some("2026-11-29")));
        assert!(!due(at("2026-11-30 08:10"), Some("2026-11-30")));
        assert!(
            !due(at("2026-11-30 02:00"), None),
            "night still belongs to yesterday"
        );
        assert!(!due(at("2026-11-30 19:30"), None));
        assert_eq!(brief_day(at("2026-11-30 03:59")).to_string(), "2026-11-29");
    }

    #[test]
    fn lists_what_is_still_ahead() {
        let now = at("2026-11-30 10:00");
        let events = vec![
            ev("Созвон", "2026-11-30T09:00", "2026-11-30T09:30", false),
            ev("Спортзал", "2026-11-30T18:00", "2026-11-30T19:00", false),
            ev("День рождения мамы", "2026-11-30", "2026-12-01", true),
            ev(
                "Дизайн лендинга",
                "2026-11-30T12:00",
                "2026-11-30T14:00",
                false,
            ),
        ];
        let b = block(now, &events, &[]);
        assert!(!b.contains("Созвон"), "finished events are left out");
        let land = b.find("Дизайн лендинга").unwrap();
        let gym = b.find("Спортзал").unwrap();
        assert!(b.find("мамы").unwrap() < land && land < gym, "{b}");
        assert!(block(now, &[], &[]).contains("пусто"));
    }
}
