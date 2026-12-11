use super::*;
use tinychannels_bus::ChannelIngress;

struct DiscardingSink;

#[async_trait::async_trait]
impl ChannelInboundSink for DiscardingSink {
    async fn push(
        &self,
        envelope: tinychannels_bus::ChannelInboundEnvelope,
    ) -> Result<(), ChannelSendError> {
        self.push_ingress(ChannelIngress::Inbound(envelope)).await
    }

    async fn push_ingress(&self, _ingress: ChannelIngress) -> Result<(), ChannelSendError> {
        Ok(())
    }
}

fn channel_at(path: std::path::PathBuf) -> IMessageChannel {
    let mut channel = IMessageChannel::new(vec!["*".into()]);
    channel.db_path = Some(path);
    channel.poll_interval = std::time::Duration::from_millis(10);
    channel
}

fn poison<T: Send>(mutex: &std::sync::Mutex<T>) {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _guard = mutex.lock().unwrap();
                panic!("poison the listener state");
            })
            .join()
            .unwrap_err();
    });
}

#[tokio::test]
async fn stopping_without_an_active_listener_succeeds() {
    let channel = IMessageChannel::new(vec![]);

    channel.stop_typed_listener().await.unwrap();

    assert!(channel.listener_cancel.lock().unwrap().is_none());
}

#[tokio::test]
async fn poisoned_cancellation_slot_still_stops_and_guards_the_listener() {
    let dir = tempfile::tempdir().unwrap();
    let channel = channel_at(dir.path().join("missing.db"));
    let (cancel, cancellation) = watch::channel(false);
    *channel.listener_cancel.lock().unwrap() = Some((7, cancel));
    poison(&channel.listener_cancel);

    channel.stop_typed_listener().await.unwrap();
    assert!(*cancellation.borrow());

    let busy = channel.listen_typed(&DiscardingSink).await.unwrap_err();
    assert_eq!(busy.kind, SendErrorKind::Transient);
    assert!(busy.message.contains("already running"));

    *channel
        .listener_cancel
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
    let missing = channel.listen_typed(&DiscardingSink).await.unwrap_err();
    assert!(missing.message.contains("does not exist"));
    assert!(
        channel
            .listener_cancel
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_none()
    );
}

#[tokio::test]
async fn unopenable_database_is_a_retryable_listener_failure() {
    let dir = tempfile::tempdir().unwrap();
    let channel = channel_at(dir.path().to_path_buf());

    let error = channel.listen_typed(&DiscardingSink).await.unwrap_err();

    assert_eq!(error.kind, SendErrorKind::Transient);
    assert!(error.retryable);
    assert!(error.message.contains("could not be opened"));
    assert!(channel.listener_cancel.lock().unwrap().is_none());
}

#[tokio::test]
async fn startup_cursor_is_recorded_after_a_poisoned_cursor_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chat.db");
    super::super::db::tests::create_schema(&Connection::open(&path).unwrap());
    let channel = channel_at(path);
    poison(&channel.listener_cursor);
    let (cancel, cancellation) = watch::channel(false);
    let (ready, started) = oneshot::channel();

    let listener = channel.listen_typed_with_ready(&DiscardingSink, cancellation, ready);
    let stop = async {
        started.await.unwrap();
        cancel.send(true).unwrap();
    };
    let (result, ()) = tokio::join!(listener, stop);

    result.unwrap();
    assert!(
        channel
            .listener_cursor
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some()
    );
}
