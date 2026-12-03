//! End-to-end coverage of the `Content-Type` a JSON body has to come with, against a real server
//! over a raw TCP socket.
//!
//! A `POST` / `PUT` / `DELETE` route whose model reads its body as JSON (`#[http_body]` fields, or
//! a `#[http_body_raw] RawDataTyped<T>`) takes the body only as `application/json`, parameters
//! allowed. Anything else - `text/plain`, a form, multipart, no `Content-Type` at all - is answered
//! `415` and the action is not called. Those are the types another site's page can send without a
//! CORS preflight (a hidden form, a no-cors `fetch`), and the body would otherwise be parsed as JSON
//! all the same.
//!
//! Untouched: a raw byte body (`#[http_body_raw] Vec<u8>`), a `GET` route, and a form-data model.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use my_http_server::controllers::ControllersMiddleware;
use my_http_server::MyHttpServer;
use rust_extensions::{AppStates, Logger};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// What each action saw, keyed by the `X-Test-Id` the request carried: the question under test
/// is whether the action ran at all.
pub static OUTCOMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn set_outcome(test_id: String, value: String) {
    OUTCOMES.lock().unwrap().push((test_id, value));
}

fn take_outcome(test_id: &str) -> Option<String> {
    let mut outcomes = OUTCOMES.lock().unwrap();
    let pos = outcomes.iter().position(|(id, _)| id == test_id)?;
    Some(outcomes.remove(pos).1)
}

// ─────────────────────────────── actions ───────────────────────────────

pub mod json_body {
    use my_http_server::macros::*;
    use my_http_server::*;

    #[derive(MyHttpInput)]
    pub struct JsonBodyHttpInput {
        #[http_header(name = "X-Test-Id", description = "Test id")]
        pub test_id: String,

        #[http_body(name = "email", description = "Email")]
        pub email: String,
    }

    fn echo(input_data: JsonBodyHttpInput) -> Result<HttpOkResult, HttpFailResult> {
        let result = format!("email={}", input_data.email);
        super::set_outcome(input_data.test_id, result.clone());
        HttpOutput::as_text(result).into_ok_result(true).into()
    }

    #[http_route(
        method: "POST",
        route: "/json",
        input_data: "JsonBodyHttpInput",
    )]
    pub struct PostJsonAction;

    async fn handle_request(
        _action: &PostJsonAction,
        input_data: JsonBodyHttpInput,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        echo(input_data)
    }

    pub mod put {
        use super::*;

        #[http_route(
            method: "PUT",
            route: "/json",
            input_data: "JsonBodyHttpInput",
        )]
        pub struct PutJsonAction;

        async fn handle_request(
            _action: &PutJsonAction,
            input_data: JsonBodyHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            echo(input_data)
        }
    }

    pub mod delete {
        use super::*;

        #[http_route(
            method: "DELETE",
            route: "/json",
            input_data: "JsonBodyHttpInput",
        )]
        pub struct DeleteJsonAction;

        async fn handle_request(
            _action: &DeleteJsonAction,
            input_data: JsonBodyHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            echo(input_data)
        }
    }

    /// A `GET` route with the same model: the check is not made for it.
    pub mod get {
        use super::*;

        #[http_route(
            method: "GET",
            route: "/json",
            input_data: "JsonBodyHttpInput",
        )]
        pub struct GetJsonAction;

        async fn handle_request(
            _action: &GetJsonAction,
            input_data: JsonBodyHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            echo(input_data)
        }
    }
}

/// Every body field optional: a request with no body at all parses too, and still has to say
/// `application/json`.
pub mod optional_json_body {
    use my_http_server::macros::*;
    use my_http_server::*;

    #[derive(MyHttpInput)]
    pub struct OptionalJsonBodyHttpInput {
        #[http_header(name = "X-Test-Id", description = "Test id")]
        pub test_id: String,

        #[http_body(name = "note", description = "Note")]
        pub note: Option<String>,
    }

    #[http_route(
        method: "POST",
        route: "/json-optional",
        input_data: "OptionalJsonBodyHttpInput",
    )]
    pub struct PostOptionalJsonAction;

    async fn handle_request(
        _action: &PostOptionalJsonAction,
        input_data: OptionalJsonBodyHttpInput,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        let result = format!("note={:?}", input_data.note);
        super::set_outcome(input_data.test_id, result.clone());
        HttpOutput::as_text(result).into_ok_result(true).into()
    }
}

pub mod typed_body {
    use my_http_server::macros::*;
    use my_http_server::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, MyHttpObjectStructure)]
    pub struct Payload {
        pub email: String,
    }

    #[derive(MyHttpInput)]
    pub struct TypedBodyHttpInput {
        #[http_header(name = "X-Test-Id", description = "Test id")]
        pub test_id: String,

        #[http_body_raw(description = "Payload")]
        pub body: RawDataTyped<Payload>,
    }

    #[http_route(
        method: "POST",
        route: "/typed",
        input_data: "TypedBodyHttpInput",
    )]
    pub struct PostTypedAction;

    async fn handle_request(
        _action: &PostTypedAction,
        input_data: TypedBodyHttpInput,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        let payload = input_data
            .body
            .deserialize_json()
            .map_err(|err| HttpFailResult::as_validation_error(format!("{:?}", err)))?;

        let result = format!("email={}", payload.email);
        super::set_outcome(input_data.test_id, result.clone());
        HttpOutput::as_text(result).into_ok_result(true).into()
    }
}

pub mod bytes_body {
    use my_http_server::macros::*;
    use my_http_server::*;

    #[derive(MyHttpInput)]
    pub struct BytesBodyHttpInput {
        #[http_header(name = "X-Test-Id", description = "Test id")]
        pub test_id: String,

        #[http_body_raw(description = "Bytes")]
        pub body: Vec<u8>,
    }

    #[http_route(
        method: "POST",
        route: "/bytes",
        input_data: "BytesBodyHttpInput",
    )]
    pub struct PostBytesAction;

    async fn handle_request(
        _action: &PostBytesAction,
        input_data: BytesBodyHttpInput,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        let result = format!("bytes={}", String::from_utf8_lossy(&input_data.body));
        super::set_outcome(input_data.test_id, result.clone());
        HttpOutput::as_text(result).into_ok_result(true).into()
    }
}

// ─────────────────────────────── harness ───────────────────────────────

struct SilentLogger;

impl Logger for SilentLogger {
    fn write_info(&self, _p: String, _m: String, _c: Option<HashMap<String, String>>) {}
    fn write_warning(&self, _p: String, _m: String, _c: Option<HashMap<String, String>>) {}
    fn write_error(&self, _p: String, _m: String, _c: Option<HashMap<String, String>>) {}
    fn write_fatal_error(&self, _p: String, _m: String, _c: Option<HashMap<String, String>>) {}
    fn write_debug_info(&self, _p: String, _m: String, _c: Option<HashMap<String, String>>) {}
}

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn test_id(name: &str) -> String {
    format!("{}-{}", name, free_port())
}

async fn start_server() -> u16 {
    let port = free_port();

    let mut controllers = ControllersMiddleware::new(None, None);
    controllers.register_post_action(Arc::new(json_body::PostJsonAction));
    controllers.register_put_action(Arc::new(json_body::put::PutJsonAction));
    controllers.register_delete_action(Arc::new(json_body::delete::DeleteJsonAction));
    controllers.register_get_action(Arc::new(json_body::get::GetJsonAction));
    controllers.register_post_action(Arc::new(optional_json_body::PostOptionalJsonAction));
    controllers.register_post_action(Arc::new(typed_body::PostTypedAction));
    controllers.register_post_action(Arc::new(bytes_body::PostBytesAction));

    let mut server = MyHttpServer::new(SocketAddr::from(([127, 0, 0, 1], port)));
    server.add_middleware(Arc::new(controllers));
    server.start_h1(
        Arc::new(AppStates::create_initialized()),
        Arc::new(SilentLogger),
    );

    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    port
}

/// Sends one request and returns the status code and the response body.
async fn send(
    port: u16,
    method: &str,
    path: &str,
    id: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> (u16, String) {
    let content_type = match content_type {
        Some(content_type) => format!("Content-Type: {}\r\n", content_type),
        None => String::new(),
    };

    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: localhost\r\nX-Test-Id: {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        method,
        path,
        id,
        content_type,
        body.len()
    )
    .into_bytes();
    request.extend_from_slice(body);

    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(&request).await.unwrap();
    stream.flush().await.unwrap();

    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut buf))
        .await
        .expect("the response never ended")
        .unwrap();

    let response = String::from_utf8_lossy(&buf).to_string();
    let status = response
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or_else(|| panic!("not an HTTP response: {}", response));
    let body = match response.split_once("\r\n\r\n") {
        Some((_, body)) => body.to_string(),
        None => String::new(),
    };

    (status, body)
}

const JSON: &[u8] = br#"{"email":"a@b.c"}"#;

const MULTIPART: &[u8] =
    b"--XyZ\r\nContent-Disposition: form-data; name=\"email\"\r\n\r\na@b.c\r\n--XyZ--\r\n";

/// Asserts the request was turned away with `415` before the action ran.
async fn assert_refused(
    port: u16,
    method: &str,
    path: &str,
    name: &str,
    content_type: Option<&str>,
    body: &[u8],
) {
    let id = test_id(name);

    let (status, response) = send(port, method, path, &id, content_type, body).await;

    assert_eq!(
        status, 415,
        "{} {} with {:?}: {}",
        method, path, content_type, response
    );
    assert!(
        take_outcome(&id).is_none(),
        "{} {} with {:?} reached the action",
        method,
        path,
        content_type
    );
}

/// Asserts the request reached the action, which saw `expected`.
async fn assert_accepted(
    port: u16,
    method: &str,
    path: &str,
    name: &str,
    content_type: Option<&str>,
    body: &[u8],
    expected: &str,
) {
    let id = test_id(name);

    let (status, response) = send(port, method, path, &id, content_type, body).await;

    assert_eq!(
        status, 200,
        "{} {} with {:?}: {}",
        method, path, content_type, response
    );
    assert_eq!(take_outcome(&id).as_deref(), Some(expected));
}

// ─────────────────────────────── tests ───────────────────────────────

#[tokio::test]
async fn a_json_route_takes_application_json() {
    let port = start_server().await;

    for (name, content_type) in [
        ("plain", "application/json"),
        ("charset", "application/json; charset=utf-8"),
        ("case", "Application/JSON;Charset=UTF-8"),
        ("spaces", "application/json ; charset=utf-8"),
    ] {
        assert_accepted(
            port,
            "POST",
            "/json",
            name,
            Some(content_type),
            JSON,
            "email=a@b.c",
        )
        .await;
    }
}

#[tokio::test]
async fn a_json_route_refuses_a_json_body_sent_as_text_plain() {
    let port = start_server().await;

    assert_refused(port, "POST", "/json", "text", Some("text/plain"), JSON).await;
    assert_refused(
        port,
        "POST",
        "/json",
        "text-charset",
        Some("text/plain;charset=UTF-8"),
        JSON,
    )
    .await;
}

#[tokio::test]
async fn a_json_route_refuses_a_url_encoded_form() {
    let port = start_server().await;

    assert_refused(
        port,
        "POST",
        "/json",
        "url-encoded",
        Some("application/x-www-form-urlencoded"),
        b"email=a%40b.c",
    )
    .await;
}

#[tokio::test]
async fn a_json_route_refuses_multipart() {
    let port = start_server().await;

    assert_refused(
        port,
        "POST",
        "/json",
        "multipart",
        Some("multipart/form-data; boundary=XyZ"),
        MULTIPART,
    )
    .await;
}

#[tokio::test]
async fn a_json_route_refuses_a_body_with_no_content_type() {
    let port = start_server().await;

    assert_refused(port, "POST", "/json", "none", None, JSON).await;
}

/// "json" somewhere in the header is not `application/json`.
#[tokio::test]
async fn a_json_route_refuses_types_that_only_mention_json() {
    let port = start_server().await;

    for (name, content_type) in [
        ("param", "text/plain; x=application/json"),
        ("text-json", "text/json"),
        ("suffix", "application/jsonp"),
        ("empty", ""),
    ] {
        assert_refused(port, "POST", "/json", name, Some(content_type), JSON).await;
    }
}

/// Every body field optional, so a request with no body would parse. It is refused all the same:
/// with no `Content-Type` it is what a no-cors `fetch` with no body sends.
#[tokio::test]
async fn a_json_route_refuses_an_empty_body_with_no_content_type() {
    let port = start_server().await;

    assert_refused(port, "POST", "/json-optional", "empty-none", None, b"").await;
    assert_refused(
        port,
        "POST",
        "/json-optional",
        "empty-form",
        Some("application/x-www-form-urlencoded"),
        b"",
    )
    .await;

    assert_accepted(
        port,
        "POST",
        "/json-optional",
        "empty-json",
        Some("application/json"),
        b"{}",
        "note=None",
    )
    .await;
}

#[tokio::test]
async fn put_and_delete_check_the_content_type_too() {
    let port = start_server().await;

    for method in ["PUT", "DELETE"] {
        assert_accepted(
            port,
            method,
            "/json",
            &format!("{}-json", method),
            Some("application/json"),
            JSON,
            "email=a@b.c",
        )
        .await;

        assert_refused(
            port,
            method,
            "/json",
            &format!("{}-text", method),
            Some("text/plain"),
            JSON,
        )
        .await;
    }
}

#[tokio::test]
async fn a_raw_data_typed_route_takes_only_application_json() {
    let port = start_server().await;

    assert_accepted(
        port,
        "POST",
        "/typed",
        "typed-json",
        Some("application/json; charset=utf-8"),
        JSON,
        "email=a@b.c",
    )
    .await;

    assert_refused(
        port,
        "POST",
        "/typed",
        "typed-text",
        Some("text/plain"),
        JSON,
    )
    .await;
    assert_refused(port, "POST", "/typed", "typed-none", None, JSON).await;
}

#[tokio::test]
async fn a_raw_bytes_route_takes_any_content_type() {
    let port = start_server().await;

    for (name, content_type) in [
        ("bytes-text", Some("text/plain")),
        ("bytes-form", Some("application/x-www-form-urlencoded")),
        ("bytes-none", None),
    ] {
        assert_accepted(
            port,
            "POST",
            "/bytes",
            name,
            content_type,
            JSON,
            r#"bytes={"email":"a@b.c"}"#,
        )
        .await;
    }
}

#[tokio::test]
async fn a_get_route_is_not_checked() {
    let port = start_server().await;

    assert_accepted(
        port,
        "GET",
        "/json",
        "get-text",
        Some("text/plain"),
        JSON,
        "email=a@b.c",
    )
    .await;
}
