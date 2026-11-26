use super::{reader, writer, FakeUnit};
use crate::samples::{create_sample, get_sample};

#[tokio::test]
async fn reuses_the_same_sample_for_the_same_key() {
    let mut uow = FakeUnit::default();
    let first = create_sample(&mut uow, &writer(), "alpha", "k-1", "hash")
        .await
        .unwrap();
    let second = create_sample(&mut uow, &writer(), "alpha", "k-1", "hash")
        .await
        .unwrap();
    assert!(!first.replayed);
    assert!(second.replayed);
    assert_eq!(first.sample.id, second.sample.id);
    assert_eq!(uow.events.len(), 1);
}

#[tokio::test]
async fn rejects_the_same_key_with_another_body() {
    let mut uow = FakeUnit::default();
    create_sample(&mut uow, &writer(), "alpha", "k-1", "hash-a")
        .await
        .unwrap();
    let error = create_sample(&mut uow, &writer(), "beta", "k-1", "hash-b")
        .await
        .unwrap_err();
    assert_eq!(error.code, "idempotency-key-reused");
}

#[tokio::test]
async fn a_reader_cannot_create() {
    let mut uow = FakeUnit::default();
    let error = create_sample(&mut uow, &reader(), "alpha", "k-9", "hash")
        .await
        .unwrap_err();
    assert_eq!(error.code, "permission-denied");
    assert!(uow.samples.is_empty());
    assert!(uow.events.is_empty());
}

#[tokio::test]
async fn reads_a_sample_back() {
    let mut uow = FakeUnit::default();
    let created = create_sample(&mut uow, &writer(), "alpha", "k-2", "hash")
        .await
        .unwrap();
    let sample = get_sample(&uow, &reader(), &created.sample.id)
        .await
        .unwrap();
    assert_eq!(sample.name, "alpha");
}

#[tokio::test]
async fn missing_sample_is_not_found() {
    let uow = FakeUnit::default();
    let error = get_sample(&uow, &writer(), "nope").await.unwrap_err();
    assert_eq!(error.status, 404);
}
