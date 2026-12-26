//! Отказ при неоднозначности с сохранением всех исходных файлов.

use crate::journal_input_fixture::Fixture;

#[test]
fn specific_lock_error_preserves_every_active_source_on_both_attempts() {
    Fixture::seed().verify_locked_twice();
}

#[test]
fn intact_tail_keeps_exact_projection_twice() {
    let mut fixture = Fixture::seed();
    let track = fixture.tracks[1];
    fixture.edit(|core| core.like(track).unwrap());
    fixture.verify_twice(false);
}

#[test]
fn intact_empty_projection_with_history_stays_empty_twice() {
    let mut fixture = Fixture::seed();
    fixture.delete_last_data();
    fixture.verify_twice(false);
}

fn stale_sql_with_damaged_snapshot(compact_after_deletions: bool) {
    let mut fixture = Fixture::seed();
    let stale = fixture.database();
    fixture.delete_last_data();
    let track = fixture.tracks[1];
    fixture.edit(|core| core.like(track).unwrap());
    if compact_after_deletions {
        fixture.compact();
    }
    assert_ne!(fixture.database(), stale);
    fixture.replace("library.db", &stale);
    fixture.damage_snapshot();
    fixture.verify_twice(true);
}

#[test]
fn damaged_snapshot_with_stale_sql_and_newer_tail_deletions_preserves_all_inputs_twice() {
    stale_sql_with_damaged_snapshot(false);
}

#[test]
fn damaged_compacted_deletions_with_stale_sql_preserves_all_inputs_twice() {
    stale_sql_with_damaged_snapshot(true);
}

fn tail_loss(last_byte_only: bool) {
    let mut fixture = Fixture::seed();
    let track = fixture.tracks[1];
    fixture.edit(|core| core.like(track).unwrap());
    let before_last_frame = fixture.bytes("journal/tail");
    let before_mark = fixture.mark();
    let track = fixture.tracks[2];
    fixture.edit(|core| core.like(track).unwrap());
    assert_eq!(fixture.mark().journal, before_mark.journal);
    assert_eq!(fixture.mark().seq, before_mark.seq + 1, "потерян ровно один подтверждённый кадр");
    let complete = fixture.bytes("journal/tail");
    assert!(complete.starts_with(&before_last_frame));
    assert!(complete.len() > before_last_frame.len() + 1);
    let damaged = if last_byte_only { &complete[..complete.len() - 1] } else { &before_last_frame };
    fixture.replace("journal/tail", damaged);
    fixture.verify_twice(true);
}

#[test]
fn missing_whole_last_frame_preserves_latest_projection_and_all_inputs_twice() {
    tail_loss(false);
}

#[test]
fn missing_last_tail_byte_preserves_latest_projection_and_all_inputs_twice() {
    tail_loss(true);
}

fn equal_mark_forks(use_deleted_sql: bool) {
    let seed = Fixture::seed();
    let mut left = seed.fork();
    let mut right = seed.fork();
    let track = left.tracks[0];
    left.edit(|core| core.unlike(track).unwrap());
    let track = right.tracks[1];
    right.edit(|core| core.like(track).unwrap());
    left.assert_equal_marks_but_divergent(&right);
    let (sql, journal) = if use_deleted_sql { (&left, &right) } else { (&right, &left) };
    sql.replace("journal/tail", &journal.bytes("journal/tail"));
    // Сохранение байтов не означает разрешённого обычного открытия этих ветвей.
    sql.verify_twice(true);
}

#[test]
fn equal_marks_deleted_sql_with_other_tail_preserves_all_inputs_twice() {
    equal_mark_forks(true);
}

#[test]
fn equal_marks_liked_sql_with_other_tail_preserves_all_inputs_twice() {
    equal_mark_forks(false);
}

#[test]
fn empty_projection_after_deletions_with_missing_journal_preserves_all_inputs_twice() {
    let mut fixture = Fixture::seed();
    fixture.delete_last_data();
    fixture.withhold_journal();
    fixture.verify_twice(true);
}

#[test]
fn empty_projection_after_deletions_with_damaged_snapshot_preserves_all_inputs_twice() {
    let mut fixture = Fixture::seed();
    fixture.delete_last_data();
    fixture.compact();
    fixture.damage_snapshot();
    fixture.verify_twice(true);
}

#[test]
fn empty_projection_after_deletions_with_lost_tail_preserves_all_inputs_twice() {
    let mut fixture = Fixture::seed();
    let before_deletions = fixture.bytes("journal/tail");
    fixture.delete_last_data();
    assert!(fixture.bytes("journal/tail").starts_with(&before_deletions));
    fixture.replace("journal/tail", &before_deletions);
    fixture.verify_twice(true);
}
