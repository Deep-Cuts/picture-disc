//! Takes: what the rules call a take they turn down (takes.py). The candidates, scores and
//! rules themselves come with task 84cf0d80.

/// The reasons a take is turned down, by a rule or a person's verdict.
pub const REASONS: [&str; 11] = ["blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story", "wrong", "other"];
