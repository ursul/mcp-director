use eventsource_stream::Eventsource;
use futures::StreamExt;
use mcp_director_backends::pool::BackendPool;
use mcp_director_backends::traits::Backend;
use mcp_director_core::registry::Registry;
use mcp_director_core::router::Router;
use mcp_director_protocol::aggregated::AggregatedTool;
use mcp_director_protocol::namespace::NamespaceStrategy;
use mcp_director_transport::http::HttpTransport;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn test_full_http_flow() {
    let registry = Arc::new(Registry::new(NamespaceStrategy::Prefix));
    let pool = Arc::new(BackendPool::new());

    // Add a mock backend
    registry.register_tools(
        "mock",
        vec![AggregatedTool {
            server_name: "mock".to_string(),
            original_name: "hello".to_string(),
            name: "".to_string(),
            title: None,
            description: None,
            input_schema: json!({}),
            icons: None,
        }],
    );

    struct SimpleMockBackend;
    #[async_trait::async_trait]
    impl Backend for SimpleMockBackend {
        fn name(&self) -> &str {
            "mock"
        }
        async fn initialize(&self) -> mcp_director_shared::error::Result<serde_json::Value> {
            Ok(json!({}))
        }
        async fn send_notification(
            &self,
            _method: &str,
            _params: serde_json::Value,
        ) -> mcp_director_shared::error::Result<()> {
            Ok(())
        }
        async fn send_response(
            &self,
            _id: serde_json::Value,
            _result: serde_json::Value,
            _error: Option<serde_json::Value>,
        ) -> mcp_director_shared::error::Result<()> {
            Ok(())
        }
        async fn cancel_request(
            &self,
            _request_id: &str,
            _reason: Option<&str>,
        ) -> mcp_director_shared::error::Result<()> {
            Ok(())
        }
        async fn shutdown(&self) -> mcp_director_shared::error::Result<()> {
            Ok(())
        }
        async fn is_healthy(&self) -> bool {
            true
        }
        async fn send_request(
            &self,
            _method: &str,
            _params: serde_json::Value,
        ) -> mcp_director_shared::error::Result<serde_json::Value> {
            Ok(json!({"content": [{"type": "text", "text": "Hello from HTTP test!"}]}))
        }
        fn set_event_handler(
            &self,
            _handler: Option<
                Arc<dyn mcp_director_backends::traits::BackendEventHandler>,
            >,
        ) {
        }
    }
    pool.add_backend(Arc::new(SimpleMockBackend));

    let router = Arc::new(Router::new(registry, pool));

    // Start HTTP transport on a random port
    let addr = "127.0.0.1:0";
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("Skipping HTTP integration test: {}", err);
            return;
        }
    };
    let local_addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("Skipping HTTP integration test: {}", err);
            return;
        }
    };
    drop(listener); // Close it so HttpTransport can bind to it (race condition possible but unlikely here)

    let transport = HttpTransport::new(&local_addr.to_string());
    let router_clone = router.clone();
    tokio::spawn(async move {
        transport.run(router_clone, None).await.unwrap();
    });

    // Give it a moment to start
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let client = reqwest::Client::new();

    // 1. Connect to SSE
    let sse_url = format!("http://{}/sse", local_addr);
    let mut stream = client
        .get(&sse_url)
        .send()
        .await
        .unwrap()
        .bytes_stream()
        .eventsource();

    // 2. Get sessionId from endpoint event
    let event = stream.next().await.unwrap().unwrap();
    assert_eq!(event.event, "endpoint");
    let endpoint = event.data; // e.g. "/mcp?sessionId=..."

    // 3. Initialize session
    let mcp_url = format!("http://{}{}", local_addr, endpoint);
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "http-test", "version": "1.0"}
        }
    });
    let init_resp: serde_json::Value = client
        .post(&mcp_url)
        .header("MCP-Protocol-Version", "2025-11-25")
        .json(&init_req)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(init_resp["result"]["protocolVersion"], "2025-11-25");

    // 4. Send POST request
    let req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mock__hello",
            "arguments": {}
        }
    });

    let resp: serde_json::Value = client
        .post(&mcp_url)
        .header("MCP-Protocol-Version", "2025-11-25")
        .json(&req)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        resp["result"]["content"][0]["text"],
        "Hello from HTTP test!"
    );
}
