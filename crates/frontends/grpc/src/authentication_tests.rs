use super::*;
use grpc::dengjen_grpc_client::DengjenGrpcClient;
use tonic::metadata::MetadataValue;

const TOKEN: &str = "test-token-value";

async fn serve(token: Option<&'static str>) -> String {
    let authenticator = Authenticator::from_lookup(|name| match name {
        auth::AUTH_TOKEN_VAR => Ok(token.map(str::to_owned)),
        _ => Ok(Some("1".to_owned())),
    })
    .unwrap();
    let server = with_authentication(
        DengjenGrpcServer::new(DengjenGrpcService::new()),
        authenticator,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(
        Server::builder()
            .add_service(server)
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    format!("http://{address}")
}

async fn fetch_catalogue_code(url: String, bearer: Option<&str>) -> tonic::Code {
    let mut client = DengjenGrpcClient::connect(url).await.unwrap();
    let mut request = Request::new(grpc::Empty {});
    if let Some(token) = bearer {
        let value = MetadataValue::try_from(format!("Bearer {token}")).unwrap();
        request.metadata_mut().insert("authorization", value);
    }
    client.fetch_catalogue(request).await.unwrap_err().code()
}

#[tokio::test]
async fn a_configured_token_gates_every_call_on_the_wire() {
    let url = serve(Some(TOKEN)).await;
    assert_eq!(
        fetch_catalogue_code(url.clone(), None).await,
        tonic::Code::Unauthenticated
    );
    assert_eq!(
        fetch_catalogue_code(url.clone(), Some("wrong")).await,
        tonic::Code::Unauthenticated
    );
    assert_eq!(
        fetch_catalogue_code(url, Some(TOKEN)).await,
        tonic::Code::FailedPrecondition,
        "an authenticated call must reach the handler, which has no voice manager configured"
    );
}

#[tokio::test]
async fn with_the_opt_out_and_no_token_calls_pass_through_unchanged() {
    let url = serve(None).await;
    assert_eq!(
        fetch_catalogue_code(url, None).await,
        tonic::Code::FailedPrecondition
    );
}
