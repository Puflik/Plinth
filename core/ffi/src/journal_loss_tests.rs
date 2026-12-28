//! Защищённый runtime RED: консервативный отказ при неоднозначных данных библиотеки.
//! Способ исправления и будущий API выбора версии здесь не задаются.

use crate::StartupReport;
use crate::journal_loss_fixture::{Compact, Fault, Fixture, ordinary_report};

fn retained(compact: Compact, fault: Fault, deletions: bool, reports: Option<[StartupReport; 2]>) {
    let mut fixture = Fixture::populated(compact, deletions);
    fixture.fault(fault);
    fixture.verify_twice(reports);
}

fn refused(compact: Compact, fault: Fault, deletions: bool) {
    let mut fixture = Fixture::populated(compact, deletions);
    fixture.fault(fault);
    fixture.verify_refusal_twice();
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
fn damaged_snapshot_refuses_and_preserves_latest_sql_inputs_twice() {
    refused(Compact::AfterLatest, Fault::DamagedSnapshot, false);
}

#[test]
fn missing_journal_directory_refuses_and_preserves_latest_sql_inputs_twice() {
    refused(Compact::AfterLatest, Fault::MissingDirectory, false);
}

#[test]
fn empty_replacement_journal_refuses_and_stays_empty_twice() {
    refused(Compact::AfterLatest, Fault::EmptyDirectory, false);
}

#[test]
fn missing_compacted_snapshot_refuses_and_preserves_all_inputs_twice() {
    refused(Compact::AfterLatest, Fault::MissingSnapshot, false);
}

#[test]
fn missing_only_tail_refuses_without_creating_a_snapshot_or_tail_twice() {
    refused(Compact::Never, Fault::MissingTail, false);
}

#[test]
fn missing_snapshot_with_newer_tail_refuses_and_preserves_all_inputs_twice() {
    refused(Compact::BeforeLatest, Fault::MissingSnapshot, false);
}

#[test]
fn missing_newer_tail_above_old_snapshot_refuses_and_preserves_latest_sql_twice() {
    refused(Compact::BeforeLatest, Fault::MissingTail, false);
}

#[test]
fn new_empty_installation_stays_empty_without_recovery_twice() {
    Fixture::empty().verify_twice(Some([ordinary_report(); 2]));
}

#[test]
fn lagging_sqlite_with_new_operations_refuses_and_preserves_both_versions_twice() {
    let fixture = Fixture::populated(Compact::BeforeLatest, false);
    fixture.rewind_database();
    fixture.verify_refusal_twice();
}

#[test]
fn lagging_sqlite_with_deletions_in_newer_tail_refuses_and_preserves_inputs_twice() {
    let fixture = Fixture::populated(Compact::BeforeLatest, true);
    fixture.rewind_database();
    fixture.verify_refusal_twice();
}

#[test]
fn lagging_sqlite_with_deletions_in_newer_snapshot_refuses_and_preserves_inputs_twice() {
    let fixture = Fixture::populated(Compact::AfterLatest, true);
    fixture.rewind_database();
    fixture.verify_refusal_twice();
}

#[test]
fn missing_tail_after_deletions_refuses_and_preserves_latest_sql_twice() {
    refused(Compact::BeforeLatest, Fault::MissingTail, true);
}

#[test]
fn missing_journal_after_deletions_refuses_and_preserves_latest_sql_twice() {
    refused(Compact::AfterLatest, Fault::MissingDirectory, true);
}

#[test]
fn damaged_snapshot_after_deletions_refuses_and_preserves_latest_sql_twice() {
    refused(Compact::AfterLatest, Fault::DamagedSnapshot, true);
}
