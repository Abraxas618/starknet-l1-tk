use super::*;

#[tokio::test(start_paused = true)]
async fn is_healthy_until_the_node_is_silent_for_too_long() {
    let max_silence = Duration::from_secs(60);
    let (answered, last_answer) = watch::channel(Instant::now());
    let health = FaucetHealth::new(last_answer, max_silence);
    let ok = (StatusCode::OK, String::from(r#"{"status":"ok"}"#));

    tokio::time::advance(max_silence).await;
    assert_eq!(health.check().await, ok);

    tokio::time::advance(Duration::from_millis(1)).await;
    assert_eq!(
        health.check().await,
        (
            StatusCode::SERVICE_UNAVAILABLE,
            String::from(r#"{"status":"node_silent"}"#)
        )
    );

    answered.send(Instant::now()).unwrap();
    assert_eq!(health.check().await, ok);
}
