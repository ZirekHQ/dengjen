use super::*;
use crate::voices::tests::{fixture, KEY};
use tokio_stream::StreamExt;

fn configured() -> (DengjenGrpcService, tempfile::TempDir) {
    let (store, dir) = fixture();
    (DengjenGrpcService::new().with_voice_store(Some(store)), dir)
}

fn empty() -> Request<grpc::Empty> {
    Request::new(grpc::Empty {})
}

fn install_request() -> Request<grpc::InstallVoiceRequest> {
    Request::new(grpc::InstallVoiceRequest { key: KEY.into() })
}

fn remove_request() -> Request<grpc::RemoveVoiceRequest> {
    Request::new(grpc::RemoveVoiceRequest { key: KEY.into() })
}

#[tokio::test]
async fn every_voice_manager_rpc_is_a_failed_precondition_when_unconfigured() {
    let service = DengjenGrpcService::new();
    let list = Request::new(grpc::ListVoicesRequest { language: None });
    let codes = [
        service
            .fetch_catalogue(empty())
            .await
            .err()
            .map(|s| s.code()),
        service.list_voices(list).await.err().map(|s| s.code()),
        service
            .list_installed_voices(empty())
            .await
            .err()
            .map(|s| s.code()),
        service
            .install_voice(install_request())
            .await
            .err()
            .map(|s| s.code()),
        service
            .remove_voice(remove_request())
            .await
            .err()
            .map(|s| s.code()),
    ];
    assert_eq!(codes, [Some(tonic::Code::FailedPrecondition); 5]);
}

#[tokio::test]
async fn listing_after_fetching_describes_each_voice() {
    let (service, _dir) = configured();
    let info = service.fetch_catalogue(empty()).await.unwrap().into_inner();
    assert_eq!(info.voice_count, 1);
    let request = Request::new(grpc::ListVoicesRequest {
        language: Some("ku".into()),
    });
    let list = service.list_voices(request).await.unwrap().into_inner();
    let expected = grpc::CatalogueVoice {
        key: KEY.into(),
        name: "test".into(),
        language_code: "ku_TR".into(),
        language_family: "ku".into(),
        quality: "medium".into(),
        num_speakers: 1,
        total_bytes: 9,
    };
    assert_eq!(list.voices, [expected]);
}

#[tokio::test]
async fn an_install_beyond_the_cap_is_resource_exhausted_and_names_the_limit() {
    let (service, _dir) = configured();
    service.fetch_catalogue(empty()).await.unwrap();
    let _running = service.acquire_install_permit().unwrap();

    let status = service
        .install_voice(install_request())
        .await
        .err()
        .unwrap();

    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
    assert!(status.message().contains('1'), "{}", status.message());
    assert!(service
        .list_installed_voices(empty())
        .await
        .unwrap()
        .get_ref()
        .voices
        .is_empty());
}

fn capped_at(max_voice_bytes: u64) -> (DengjenGrpcService, tempfile::TempDir) {
    let (store, dir) = fixture();
    let limits = Limits {
        max_voice_bytes,
        ..Limits::default()
    };
    let service = DengjenGrpcService::with_limits(limits).with_voice_store(Some(store));
    (service, dir)
}

#[tokio::test]
async fn a_voice_over_the_size_cap_is_refused_before_any_download() {
    let (service, _dir) = capped_at(8);
    service.fetch_catalogue(empty()).await.unwrap();

    let stream = service.install_voice(install_request()).await.unwrap();
    let updates: Vec<_> = stream.into_inner().collect().await;

    let status = updates.last().unwrap().as_ref().unwrap_err();
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
    assert!(status.message().contains("9 bytes"), "{}", status.message());
    assert!(service
        .list_installed_voices(empty())
        .await
        .unwrap()
        .get_ref()
        .voices
        .is_empty());
}

#[tokio::test]
async fn a_voice_exactly_at_the_size_cap_installs() {
    let (service, _dir) = capped_at(9);
    service.fetch_catalogue(empty()).await.unwrap();

    let stream = service.install_voice(install_request()).await.unwrap();
    let updates: Vec<_> = stream.into_inner().collect().await;

    assert!(updates.iter().all(Result::is_ok), "{updates:?}");
}

#[tokio::test]
async fn a_finished_install_frees_its_slot_for_the_next_one() {
    let (service, _dir) = configured();
    service.fetch_catalogue(empty()).await.unwrap();

    for _ in 0..3 {
        let stream = service.install_voice(install_request()).await.unwrap();
        let updates: Vec<_> = stream.into_inner().collect().await;
        assert!(updates.iter().all(Result::is_ok), "{updates:?}");
    }
}

#[tokio::test]
async fn an_installed_voice_streams_progress_is_listed_and_can_be_removed() {
    let (service, _dir) = configured();
    service.fetch_catalogue(empty()).await.unwrap();
    let stream = service.install_voice(install_request()).await.unwrap();
    let updates: Vec<_> = stream.into_inner().collect().await;
    let last = updates.last().expect("a progress update").as_ref().unwrap();
    assert_eq!((last.done_bytes, last.total_bytes), (9, 9));
    let installed = service.list_installed_voices(empty()).await.unwrap();
    let keys: Vec<&str> = installed
        .get_ref()
        .voices
        .iter()
        .map(|v| v.key.as_str())
        .collect();
    assert_eq!(keys, [KEY]);
    service.remove_voice(remove_request()).await.unwrap();
    let after = service.list_installed_voices(empty()).await.unwrap();
    assert!(after.get_ref().voices.is_empty());
}

#[tokio::test]
async fn a_voice_whose_model_was_deleted_is_listed_as_damaged() {
    let (service, dir) = configured();
    service.fetch_catalogue(empty()).await.unwrap();
    let stream = service.install_voice(install_request()).await.unwrap();
    let _: Vec<_> = stream.into_inner().collect().await;
    std::fs::remove_file(dir.path().join("piper").join(KEY).join("a.onnx")).unwrap();

    let listed = service.list_installed_voices(empty()).await.unwrap();

    assert!(listed.get_ref().voices.is_empty());
    assert_eq!(listed.get_ref().damaged, [KEY]);
}
