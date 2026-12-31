//! Stops a turn that keeps making the same calls and getting the same
//! answers. The model already sees a `loop_warning` on the third identical
//! call; this is the hard stop after it: two steps in a row in which every
//! call repeats an earlier one and gets the very same result mean nothing
//! is changing, so the next step runs without tools and sums up.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Steps in a row with nothing new before the turn is wound up.
pub const STUCK_STEPS: u32 = 2;
/// Consecutive failing steps on the same tool (even with tweaked args) before stopping.
pub const MAX_TOOL_ERROR_STREAK: u32 = 3;

#[derive(Default)]
pub struct LoopGuard {
    /// (tool, arguments) → hash of the last result.
    seen: HashMap<(String, String), u64>,
    stuck: u32,
    /// Last single-tool error streak: (tool_name, consecutive_error_steps).
    error_streak: Option<(String, u32)>,
}

fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn is_error_result(result: &str) -> bool {
    result.contains("\"ok\":false") || result.contains("\"ok\": false")
}

impl LoopGuard {
    /// Start counting afresh: the model was told to go another way.
    pub fn forgive(&mut self) {
        self.stuck = 0;
        self.error_streak = None;
    }

    /// Record one step's calls with their result texts; true when the turn
    /// should stop calling tools.
    pub fn step<'a>(
        &mut self,
        calls: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
    ) -> bool {
        let mut any = false;
        let mut all_same = true;
        let mut all_failed_tool: Option<&str> = None;
        let mut mixed_or_ok = false;
        for (name, args, result) in calls {
            any = true;
            let h = hash(result);
            let prev = self.seen.insert((name.to_string(), args.to_string()), h);
            // The same script stopping again is no progress, though the
            // screen it reports has changed meanwhile.
            let stops_again = prev.is_some() && result.contains("\"finished\":false");
            if prev != Some(h) && !stops_again {
                all_same = false;
            }
            if is_error_result(result) {
                match all_failed_tool {
                    None => all_failed_tool = Some(name),
                    Some(prev_name) if prev_name == name => {}
                    Some(_) => mixed_or_ok = true,
                }
            } else {
                mixed_or_ok = true;
            }
        }
        if any && all_same {
            self.stuck += 1;
        } else {
            self.stuck = 0;
        }
        if any && !mixed_or_ok {
            if let Some(tool) = all_failed_tool {
                match &mut self.error_streak {
                    Some((prev, count)) if prev == tool => *count += 1,
                    _ => self.error_streak = Some((tool.to_string(), 1)),
                }
            }
        } else {
            self.error_streak = None;
        }
        self.stuck >= STUCK_STEPS
            || self
                .error_streak
                .as_ref()
                .is_some_and(|(_, c)| *c >= MAX_TOOL_ERROR_STREAK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_only_when_nothing_changes_twice_in_a_row() {
        let mut g = LoopGuard::default();
        assert!(!g.step([("screen_capture", "{}", "a")]));
        // Same call, same result: one stuck step.
        assert!(!g.step([("screen_capture", "{}", "a")]));
        // The result changed: progress, the count starts over.
        assert!(!g.step([("screen_capture", "{}", "b")]));
        assert!(!g.step([("screen_capture", "{}", "b")]));
        assert!(g.step([("screen_capture", "{}", "b")]));
    }

    #[test]
    fn a_script_that_stops_again_is_no_progress() {
        let mut g = LoopGuard::default();
        let args = "{\"lines\":[\"press \\\"Домик\\\"\"]}";
        let at = |screen: &str| {
            format!("{{\"data\":{{\"controls\":\"{screen}\",\"finished\":false}},\"ok\":true}}")
        };
        let (a, b, c) = (at("one"), at("two"), at("three"));
        assert!(!g.step([("computer_do", args, a.as_str())]));
        assert!(!g.step([("computer_do", args, b.as_str())]));
        assert!(g.step([("computer_do", args, c.as_str())]));
    }

    #[test]
    fn a_new_call_in_the_step_counts_as_progress() {
        let mut g = LoopGuard::default();
        g.step([("ui_find", "{\"q\":\"OK\"}", "none")]);
        assert!(!g.step([("ui_find", "{\"q\":\"OK\"}", "none")]));
        assert!(!g.step([
            ("ui_find", "{\"q\":\"OK\"}", "none"),
            ("ui_find", "{\"q\":\"Да\"}", "none")
        ]));
        assert!(!g.step([]));
    }

    #[test]
    fn stops_after_three_consecutive_errors_on_same_tool_even_with_different_args() {
        let mut g = LoopGuard::default();
        assert!(!g.step([(
            "files_search",
            "{\"q\":\"a\"}",
            "{\"ok\":false,\"error\":\"nope\"}"
        )]));
        assert!(!g.step([(
            "files_search",
            "{\"q\":\"b\"}",
            "{\"ok\":false,\"error\":\"nope\"}"
        )]));
        assert!(g.step([(
            "files_search",
            "{\"q\":\"c\"}",
            "{\"ok\":false,\"error\":\"nope\"}"
        )]));
    }
}
