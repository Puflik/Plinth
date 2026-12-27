//! Runtime-регрессии барьера открытия; production API не расширяется.

use crate::startup_preflight_fixture::{Domain, Fixture, divergent_twice};

#[test]
fn healthy_snapshot_and_tail_open_normally_twice() {
    Fixture::seed().healthy_twice();
}

#[test]
fn m110_returned_snapshot_and_tail_without_sql_or_device_requires_choice_twice() {
    Fixture::seed().returned_journal_requires_choice_twice();
}

macro_rules! domain_tests {
    ($left:ident, $right:ident, $domain:ident) => {
        #[test]
        fn $left() {
            divergent_twice(Domain::$domain, false);
        }

        #[test]
        fn $right() {
            divergent_twice(Domain::$domain, true);
        }
    };
}

domain_tests!(track_user_left_sql_right_tail_twice, track_user_right_sql_left_tail_twice, TrackUser);
domain_tests!(playlist_left_sql_right_tail_twice, playlist_right_sql_left_tail_twice, Playlist);
domain_tests!(playlist_entry_left_sql_right_tail_twice, playlist_entry_right_sql_left_tail_twice, PlaylistEntry);
domain_tests!(play_event_left_sql_right_tail_twice, play_event_right_sql_left_tail_twice, PlayEvent);
domain_tests!(merge_decision_left_sql_right_tail_twice, merge_decision_right_sql_left_tail_twice, MergeDecision);
domain_tests!(subscription_left_sql_right_tail_twice, subscription_right_sql_left_tail_twice, Subscription);
domain_tests!(block_entry_left_sql_right_tail_twice, block_entry_right_sql_left_tail_twice, BlockEntry);
domain_tests!(setting_left_sql_right_tail_twice, setting_right_sql_left_tail_twice, Setting);
