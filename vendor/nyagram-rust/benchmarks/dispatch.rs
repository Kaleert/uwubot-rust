use nyagram::prelude::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
const PAYLOAD: &str = r#"{"update_id":1,"message":{"message_id":1,"date":1,"from":{"id":7,"is_bot":false,"first_name":"User"},"chat":{"id":7,"type":"private"},"text":"/bench"}}"#;
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    println!(
        "message_bytes={} canonical_message_bytes={} update_bytes={} user_bytes={}",
        std::mem::size_of::<nyagram::api::Message>(),
        std::mem::size_of::<nyagram::api::objects::Message>(),
        std::mem::size_of::<Update>(),
        std::mem::size_of::<nyagram::api::User>()
    );
    let iterations: usize = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "100000".into())
        .parse()
        .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/bench", move |_| {
            let c = c.clone();
            async move {
                c.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }))
        .build()
        .unwrap();
    let start = std::time::Instant::now();
    for _ in 0..iterations {
        let update: Update = serde_json::from_str(PAYLOAD).unwrap();
        let dispatcher = dispatcher.clone();
        assert!(
            tokio::spawn(async move { dispatcher.dispatch(update).await })
                .await
                .unwrap()
                .unwrap()
        );
    }
    assert_eq!(count.load(Ordering::Relaxed), iterations);
    println!(
        "processed={iterations} seconds={:.6}",
        start.elapsed().as_secs_f64()
    );
}
