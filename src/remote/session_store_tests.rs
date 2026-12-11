use super::*;
use crate::tracing_test_support::capture_logs;
use tinystoragedrivers_api::StorageBackend;
use tinystoragedrivers_testkit::{Failing, MemoryBackend};
use tinystoragedrivers_types::Scope;

fn failing_store() -> (RemoteSessionStore, Failing<dyn DocumentStore>) {
    let backend = MemoryBackend::new();
    let storage = backend
        .for_scope(&Scope::new("tenant:session-store-tests").unwrap())
        .unwrap();
    let docs = Failing::new(Arc::clone(storage.documents()));
    (RemoteSessionStore::new(Arc::new(docs.clone())), docs)
}

fn write_shared_legacy(dir: &Path, raw: &str) {
    let path = dir.join(LEGACY_STORE_FILE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, raw).unwrap();
}

const ONE_BINDING: &str = r#"{"bindings":{"slack:C1":{"thread_id":"t-1","sender_key":"k"}}}"#;

#[tokio::test]
async fn a_failed_collection_setup_is_reported_and_retried_on_the_next_call() {
    let (sessions, docs) = failing_store();
    docs.faults
        .fail_operation_nth("documents.ensure_collection", 1, ErrorKind::Unavailable);

    let error = sessions.binding("slack", "C1").await.unwrap_err();
    assert!(error.to_string().starts_with("Unavailable:"), "{error}");
    assert_eq!(sessions.binding("slack", "C1").await.unwrap(), None);
}

#[tokio::test]
async fn read_and_write_failures_carry_the_storage_error_kind() {
    let (sessions, docs) = failing_store();
    assert!(!sessions.is_busy("slack", "C1").await.unwrap());

    docs.faults
        .fail_operation_nth("documents.get", 1, ErrorKind::Unavailable);
    let error = sessions.binding("slack", "C1").await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("injected failure for documents.get")
    );

    docs.faults
        .fail_operation_nth("documents.get", 1, ErrorKind::Backend);
    let error = sessions.is_busy("slack", "C1").await.unwrap_err();
    assert!(error.to_string().starts_with("Backend:"), "{error}");

    docs.faults
        .fail_operation_nth("documents.put_with", 1, ErrorKind::Unavailable);
    let error = sessions
        .set_binding("slack", "C1", "t".into(), "k".into(), None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("documents.put_with"), "{error}");
    assert_eq!(sessions.binding("slack", "C1").await.unwrap(), None);

    docs.faults
        .fail_operation_nth("documents.get", 1, ErrorKind::Unavailable);
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(dir.path(), ONE_BINDING);
    assert!(sessions.adopt_legacy(dir.path()).await.is_err());
    assert_eq!(sessions.binding("slack", "C1").await.unwrap(), None);
}

#[tokio::test]
async fn a_failed_legacy_binding_write_aborts_the_import_unmarked() {
    let (sessions, docs) = failing_store();
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(dir.path(), ONE_BINDING);
    assert!(!sessions.is_busy("slack", "C1").await.unwrap());

    docs.faults
        .fail_operation_nth("documents.put_with", 1, ErrorKind::Unavailable);
    assert!(sessions.adopt_legacy(dir.path()).await.is_err());
    assert!(
        docs.inner
            .get(META_COLLECTION, LEGACY_MARKER_ID)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(sessions.adopt_legacy(dir.path()).await.unwrap(), 1);
}

#[tokio::test]
async fn a_marker_written_concurrently_still_completes_the_import() {
    let (sessions, docs) = failing_store();
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(dir.path(), ONE_BINDING);
    assert!(!sessions.is_busy("slack", "C1").await.unwrap());
    docs.faults
        .fail_operation_nth("documents.put_with", 2, ErrorKind::Conflict);
    let (logs, _guard) = capture_logs();

    assert_eq!(sessions.adopt_legacy(dir.path()).await.unwrap(), 1);
    assert_eq!(
        sessions
            .binding("slack", "C1")
            .await
            .unwrap()
            .unwrap()
            .thread_id,
        "t-1"
    );
    assert!(
        logs.find(&[
            "adopted 1 legacy binding(s) from",
            &dir.path().display().to_string()
        ])
        .is_some()
    );
}

#[tokio::test]
async fn a_marker_write_failure_fails_the_import() {
    let (sessions, docs) = failing_store();
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(dir.path(), ONE_BINDING);
    assert!(!sessions.is_busy("slack", "C1").await.unwrap());
    docs.faults
        .fail_operation_nth("documents.put_with", 2, ErrorKind::Backend);

    let error = sessions.adopt_legacy(dir.path()).await.unwrap_err();
    assert!(error.to_string().starts_with("Backend:"), "{error}");
}

#[tokio::test]
async fn legacy_keys_without_a_channel_are_skipped_with_a_warning() {
    let (sessions, _docs) = failing_store();
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(
        dir.path(),
        r#"{"bindings":{"no-channel":{"thread_id":"t-x","sender_key":"k"},"slack:C1":{"thread_id":"t-1","sender_key":"k"}}}"#,
    );
    let (logs, _guard) = capture_logs();

    assert_eq!(sessions.adopt_legacy(dir.path()).await.unwrap(), 1);
    assert!(
        logs.find(&["WARN", "legacy binding key is not <channel>:<reply target>"])
            .is_some()
    );
}

#[tokio::test]
async fn a_corrupt_legacy_file_is_logged_and_left_for_a_later_import() {
    let (sessions, _docs) = failing_store();
    let dir = tempfile::tempdir().unwrap();
    write_shared_legacy(dir.path(), "{not json");
    let (logs, _guard) = capture_logs();

    assert_eq!(sessions.adopt_legacy(dir.path()).await.unwrap(), 0);
    let path = dir.path().join(LEGACY_STORE_FILE).display().to_string();
    assert!(
        logs.find(&["WARN", "corrupt legacy session file at", &path])
            .is_some()
    );
    assert!(
        logs.find(&["WARN", "import not marked complete, will retry"])
            .is_some()
    );
}

#[tokio::test]
async fn a_busy_flag_that_cannot_be_stored_is_logged_with_its_chat() {
    let (logs, _guard) = capture_logs();

    mark_turn(
        &RemoteSessionStore::unavailable(),
        "discord",
        "room-4",
        true,
    )
    .await;

    assert!(
        logs.find(&[
            "WARN",
            "busy=true channel=discord reply_target=room-4",
            "host storage is unavailable"
        ])
        .is_some()
    );
}
