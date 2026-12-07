use super::*;
use crate::providers::native::FileStep;
use tinychannels_bus::MediaKind;
use tinychannels_bus::channel::{ConversationKind, ConversationRef};

fn channel() -> LarkChannel {
    LarkChannel::new(
        "app".into(),
        "secret".into(),
        "verify".into(),
        None,
        vec!["*".into()],
    )
}

fn target() -> Target {
    Target {
        channel: tinychannels_bus::ChannelRef {
            id: "lark".into(),
            account_id: None,
        },
        conversation: ConversationRef {
            kind: ConversationKind::Group,
            id: "oc_chat".into(),
            ..Default::default()
        },
        reply_to: None,
        thread: None,
    }
}

fn file(kind: MediaKind, size: u64, caption: Option<&str>) -> FileStep {
    FileStep {
        kind,
        bytes: vec![1; size as usize],
        mime: "application/pdf".into(),
        name: "report.pdf".into(),
        caption: caption.map(str::to_owned),
        duration_ms: None,
    }
}

#[tokio::test]
async fn oversized_images_are_refused_before_upload() {
    let error = deliver(
        &channel(),
        &target(),
        &Step::File(file(MediaKind::Image, IMAGE_LIMIT + 1, None)),
    )
    .await
    .err()
    .expect("delivery should fail");

    assert!(error.message.contains("10 MiB"));
    assert!(!error.sent_before_error);
}

#[tokio::test]
async fn captioned_files_and_voice_notes_are_unsupported() {
    for step in [
        Step::File(file(MediaKind::Document, 4, Some("notes"))),
        Step::Voice(file(MediaKind::Audio, 4, Some("notes"))),
    ] {
        let error = deliver(&channel(), &target(), &step)
            .await
            .err()
            .expect("delivery should fail");

        assert!(error.unsupported);
        assert!(!error.sent_before_error);
    }
}

#[tokio::test]
async fn oversized_files_are_refused_before_upload() {
    let error = deliver(
        &channel(),
        &target(),
        &Step::File(file(MediaKind::Document, FILE_LIMIT + 1, Some("  "))),
    )
    .await
    .err()
    .expect("delivery should fail");

    assert!(error.message.contains("30 MiB"));
    assert!(!error.sent_before_error);
}
