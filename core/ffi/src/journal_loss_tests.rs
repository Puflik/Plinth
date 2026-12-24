//! Защищённый runtime RED: Core::open при потере переносимого журнала.
//! Способ исправления и будущий API выбора версии здесь не задаются.

use crate::StartupReport;
use crate::journal_loss_fixture::{Compact, Fault, Fixture, ordinary_report, restored_report};

fn retained(compact: Compact, fault: Fault, deletions: bool, reports: Option<[StartupReport; 2]>) {
    let mut fixture = Fixture::populated(compact, deletions);
    fixture.fault(fault);
    fixture.verify_twice(reports);
}

#[test]
fn intact_compacted_journal_keeps_exact_data_twice() {
    retained(Compact::AfterLatest, Fault::None, false, Some([ordinary_report(); 2]));
}

#[test]
fn intact_snapshot_and_newer_tail_keep_exact_data_twice() {
    retained(Compact::BeforeLatest, Fault::None, false, Some([ordinary_report(); 2]));
}

#[test]
fn damaged_snapshot_recovers_sqlite_data_and_preserves_input_twice() {
    retained(
        Compact::AfterLatest,
        Fault::DamagedSnapshot,
        false,
        Some([StartupReport { journal_started_over: true, ..restored_report() }, ordinary_report()]),
    );
}

#[test]
fn missing_journal_directory_keeps_intact_sqlite_data_twice() {
    retained(Compact::AfterLatest, Fault::MissingDirectory, false, None);
}

#[test]
fn empty_replacement_journal_keeps_intact_sqlite_data_twice() {
    retained(Compact::AfterLatest, Fault::EmptyDirectory, false, None);
}

#[test]
fn missing_compacted_snapshot_keeps_intact_sqlite_data_twice() {
    retained(Compact::AfterLatest, Fault::MissingSnapshot, false, None);
}

#[test]
fn missing_only_tail_keeps_intact_sqlite_data_twice() {
    retained(Compact::Never, Fault::MissingTail, false, None);
}

#[test]
fn missing_snapshot_with_newer_tail_keeps_intact_sqlite_data_twice() {
    retained(Compact::BeforeLatest, Fault::MissingSnapshot, false, None);
}

#[test]
fn missing_newer_tail_above_old_snapshot_keeps_latest_data_twice() {
    retained(Compact::BeforeLatest, Fault::MissingTail, false, None);
}

#[test]
fn new_empty_installation_stays_empty_without_recovery_twice() {
    Fixture::empty().verify_twice(Some([ordinary_report(); 2]));
}

#[test]
fn lagging_sqlite_recovers_new_operations_from_snapshot_and_tail_twice() {
    let fixture = Fixture::populated(Compact::BeforeLatest, false);
    fixture.rewind_database();
    fixture.verify_twice(Some([restored_report(), ordinary_report()]));
}

#[test]
fn lagging_sqlite_does_not_resurrect_deletions_from_newer_tail_twice() {
    let fixture = Fixture::populated(Compact::BeforeLatest, true);
    fixture.rewind_database();
    fixture.verify_twice(Some([restored_report(), ordinary_report()]));
}

#[test]
fn lagging_sqlite_does_not_resurrect_deletions_from_newer_snapshot_twice() {
    let fixture = Fixture::populated(Compact::AfterLatest, true);
    fixture.rewind_database();
    fixture.verify_twice(Some([restored_report(), ordinary_report()]));
}

#[test]
fn missing_tail_does_not_resurrect_unlike_removed_entry_or_deleted_playlist_twice() {
    retained(Compact::BeforeLatest, Fault::MissingTail, true, None);
}

#[test]
fn missing_journal_keeps_deletions_and_new_operations_in_sqlite_twice() {
    retained(Compact::AfterLatest, Fault::MissingDirectory, true, None);
}

#[test]
fn damaged_snapshot_does_not_resurrect_sqlite_deletions_twice() {
    retained(
        Compact::AfterLatest,
        Fault::DamagedSnapshot,
        true,
        Some([StartupReport { journal_started_over: true, ..restored_report() }, ordinary_report()]),
    );
}
