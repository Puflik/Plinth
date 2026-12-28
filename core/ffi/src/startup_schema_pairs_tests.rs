//! Protected runtime regressions for released schemas and committed WAL.
use crate::startup_schema_pairs_fixture::{healthy_twice, independent_journal_oracle, tampered_twice};

#[test]
fn journal_snapshot_and_tail_match_handwritten_recipe() {
    independent_journal_oracle();
}

macro_rules! version_tests {
    ($healthy:ident,$tampered:ident,$version:literal,$good:literal,$bad:literal) => {
        #[test]
        fn $healthy() {
            healthy_twice($good, $version);
        }
        #[test]
        fn $tampered() {
            tampered_twice($bad);
        }
    };
}
version_tests!(v1_healthy_opens_twice, v1_tampered_refuses_twice, 1, "v1-healthy", "v1-tampered");
version_tests!(v2_healthy_opens_twice, v2_tampered_refuses_twice, 2, "v2-healthy", "v2-tampered");
version_tests!(v3_healthy_opens_twice, v3_tampered_refuses_twice, 3, "v3-healthy", "v3-tampered");
version_tests!(v4_healthy_opens_twice, v4_tampered_refuses_twice, 4, "v4-healthy", "v4-tampered");
version_tests!(
    committed_wal_healthy_opens_twice,
    committed_wal_tampered_refuses_twice,
    4,
    "wal-healthy",
    "wal-tampered"
);
