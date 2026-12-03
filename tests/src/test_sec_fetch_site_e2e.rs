//! End-to-end coverage of the `Sec-Fetch-Site` check, against a real server over a raw TCP socket.
//!
//! A `GET` / `POST` / `PUT` / `DELETE` route takes, by default, a request from a page of its own
//! origin (`same-origin`) and a request without the header (not a browser: a mobile app, a script).
//! Another host of the same site (`same-site`), another site (`cross-site`), a URL the user opened
//! themselves (`none`) and a value no browser sends are answered `403`, and the action is not
//! called. A route's `cross_origin` list replaces the default, and `["*"]` takes any request. An
//! `OPTIONS` route is not checked, and a `HEAD` request reaches no action at all.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use my_http_server::controllers::ControllersMiddleware;
use my_http_server::MyHttpServer;
use rust_extensions::{AppStates, Logger};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

// ─────────────────────────────── actions ───────────────────────────────

/// Routes with no `cross_origin`: the default.
pub mod default_policy {
    use my_http_server::macros::*;
    use my_http_server::*;

    #[http_route(method: "GET", route: "/default")]
    pub struct GetAction;

    async fn handle_request(
        _action: &GetAction,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        HttpOutput::as_text("get").into_ok_result(true).into()
    }

    pub mod with_model {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[derive(MyHttpInput)]
        pub struct GetWithModelHttpInput {
            #[http_query(name = "id", description = "Id")]
            pub id: String,
        }

        #[http_route(method: "GET", route: "/default-model", input_data: "GetWithModelHttpInput")]
        pub struct GetWithModelAction;

        async fn handle_request(
            _action: &GetWithModelAction,
            input_data: GetWithModelHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text(format!("id={}", input_data.id))
                .into_ok_result(true)
                .into()
        }
    }

    pub mod json {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[derive(MyHttpInput)]
        pub struct JsonHttpInput {
            #[http_body(name = "email", description = "Email")]
            pub email: String,
        }

        #[http_route(method: "POST", route: "/default-json", input_data: "JsonHttpInput")]
        pub struct PostJsonAction;

        async fn handle_request(
            _action: &PostJsonAction,
            input_data: JsonHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text(format!("email={}", input_data.email))
                .into_ok_result(true)
                .into()
        }
    }

    pub mod put {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(method: "PUT", route: "/default")]
        pub struct PutAction;

        async fn handle_request(
            _action: &PutAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("put").into_ok_result(true).into()
        }
    }

    pub mod delete {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(method: "DELETE", route: "/default")]
        pub struct DeleteAction;

        async fn handle_request(
            _action: &DeleteAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("delete").into_ok_result(true).into()
        }
    }

    pub mod options {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(method: "OPTIONS", route: "/default")]
        pub struct OptionsAction;

        async fn handle_request(
            _action: &OptionsAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("options").into_ok_result(true).into()
        }
    }
}

/// Routes with a `cross_origin` list.
pub mod listed {
    use my_http_server::macros::*;
    use my_http_server::*;

    #[http_route(
        method: "GET",
        route: "/any",
        cross_origin: ["same-origin", "same-site", "cross-site", "none", "null"],
    )]
    pub struct AnyAction;

    async fn handle_request(
        _action: &AnyAction,
        _ctx: &mut HttpContext,
    ) -> Result<HttpOkResult, HttpFailResult> {
        HttpOutput::as_text("any").into_ok_result(true).into()
    }

    pub mod star {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(method: "GET", route: "/star", cross_origin: ["*"])]
        pub struct StarAction;

        async fn handle_request(
            _action: &StarAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("star").into_ok_result(true).into()
        }
    }

    pub mod same_origin_only {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(
            method: "GET",
            route: "/same-origin-only",
            cross_origin: ["same-origin"],
        )]
        pub struct SameOriginOnlyAction;

        async fn handle_request(
            _action: &SameOriginOnlyAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("same-origin-only")
                .into_ok_result(true)
                .into()
        }
    }

    pub mod browser_only {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[http_route(
            method: "GET",
            route: "/browser-only",
            cross_origin: ["same-origin", "same-site", "none"],
        )]
        pub struct BrowserOnlyAction;

        async fn handle_request(
            _action: &BrowserOnlyAction,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text("browser-only")
                .into_ok_result(true)
                .into()
        }
    }

    pub mod cross_site_json {
        use my_http_server::macros::*;
        use my_http_server::*;

        #[derive(MyHttpInput)]
        pub struct CrossSiteJsonHttpInput {
            #[http_body(name = "email", description = "Email")]
            pub email: String,
        }

        #[http_route(
            method: "POST",
            route: "/cross-site-json",
            input_data: "CrossSiteJsonHttpInput",
            cross_origin: ["same-origin", "same-site", "cross-site", "null"],
        )]
        pub struct CrossSiteJsonAction;

        async fn handle_request(
            _action: &CrossSiteJsonAction,
            input_data: CrossSiteJsonHttpInput,
            _ctx: &mut HttpContext,
        ) -> Result<HttpOkResult, HttpFailResult> {
            HttpOutput::as_text(format!("email={}", input_data.email))
                .into_ok_result(true)
                .into()
        }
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

async fn start_server() -> u16 {
    let port = free_port();

    let mut controllers = ControllersMiddleware::new(None, None);
    controllers.register_get_action(Arc::new(default_policy::GetAction));
    controllers.register_get_action(Arc::new(default_policy::with_model::GetWithModelAction));
    controllers.register_post_action(Arc::new(default_policy::json::PostJsonAction));
    controllers.register_put_action(Arc::new(default_policy::put::PutAction));
    controllers.register_delete_action(Arc::new(default_policy::delete::DeleteAction));
    controllers.register_options_action(Arc::new(default_policy::options::OptionsAction));
    controllers.register_get_action(Arc::new(listed::AnyAction));
    controllers.register_get_action(Arc::new(listed::star::StarAction));
    controllers.register_get_action(Arc::new(listed::same_origin_only::SameOriginOnlyAction));
    controllers.register_get_action(Arc::new(listed::browser_only::BrowserOnlyAction));
    controllers.register_post_action(Arc::new(listed::cross_site_json::CrossSiteJsonAction));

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
///
/// `sec_fetch_site`: `None` sends no such header.
async fn send(
    port: u16,
    method: &str,
    path: &str,
    sec_fetch_site: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> (u16, String) {
    let sec_fetch_site = match sec_fetch_site {
        Some(value) => format!("Sec-Fetch-Site: {}\r\n", value),
        None => String::new(),
    };

    let content_type = match content_type {
        Some(content_type) => format!("Content-Type: {}\r\n", content_type),
        None => String::new(),
    };

    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: localhost\r\n{}{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        method,
        path,
        sec_fetch_site,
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
        .unwrap_or_else(|| panic!("no status line in {:?}", response));

    let body = match response.split_once("\r\n\r\n") {
        Some((_head, body)) => body.to_string(),
        None => String::new(),
    };

    (status, body)
}

async fn get(port: u16, path: &str, sec_fetch_site: Option<&str>) -> (u16, String) {
    send(port, "GET", path, sec_fetch_site, None, b"").await
}

const JSON: Option<&str> = Some("application/json");

// ─────────────────────────────── tests ───────────────────────────────

#[tokio::test]
async fn the_default_takes_its_own_origin_and_no_header() {
    let port = start_server().await;

    for sec_fetch_site in [Some("same-origin"), None] {
        assert_eq!(
            get(port, "/default", sec_fetch_site).await,
            (200, "get".to_string()),
            "{:?}",
            sec_fetch_site
        );
    }
}

#[tokio::test]
async fn the_default_refuses_other_hosts_other_sites_and_a_url_opened_by_hand() {
    let port = start_server().await;

    for sec_fetch_site in ["same-site", "cross-site", "none"] {
        let (status, body) = get(port, "/default", Some(sec_fetch_site)).await;
        assert_eq!(status, 403, "{}", sec_fetch_site);
        assert!(
            body.contains(&format!("Sec-Fetch-Site: '{}'", sec_fetch_site)),
            "{}: {}",
            sec_fetch_site,
            body
        );
    }
}

#[tokio::test]
async fn a_value_no_browser_sends_is_refused() {
    let port = start_server().await;

    for sec_fetch_site in ["evil", "same-origin, cross-site", "null"] {
        let (status, _) = get(port, "/default", Some(sec_fetch_site)).await;
        assert_eq!(status, 403, "{}", sec_fetch_site);
    }
}

#[tokio::test]
async fn case_does_not_matter() {
    let port = start_server().await;

    assert_eq!(get(port, "/default", Some("Same-Origin")).await.0, 200);
    assert_eq!(get(port, "/default", Some("CROSS-SITE")).await.0, 403);
}

#[tokio::test]
async fn a_route_with_a_model_is_checked_before_the_model_is_read() {
    let port = start_server().await;

    // No `id`: the model could not be read, and it is not tried
    assert_eq!(get(port, "/default-model", Some("cross-site")).await.0, 403);
    assert_eq!(
        get(port, "/default-model?id=5", Some("cross-site")).await.0,
        403
    );

    assert_eq!(
        get(port, "/default-model?id=5", Some("same-origin")).await,
        (200, "id=5".to_string())
    );
}

#[tokio::test]
async fn post_put_and_delete_are_checked() {
    let port = start_server().await;
    let body = br#"{"email":"a@b.c"}"#;

    assert_eq!(
        send(
            port,
            "POST",
            "/default-json",
            Some("cross-site"),
            JSON,
            body
        )
        .await
        .0,
        403
    );
    assert_eq!(
        send(port, "POST", "/default-json", Some("same-site"), JSON, body)
            .await
            .0,
        403
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/default-json",
            Some("same-origin"),
            JSON,
            body
        )
        .await,
        (200, "email=a@b.c".to_string())
    );

    for method in ["PUT", "DELETE"] {
        assert_eq!(
            send(port, method, "/default", Some("cross-site"), None, b"")
                .await
                .0,
            403,
            "{}",
            method
        );
        assert_eq!(
            send(port, method, "/default", Some("same-origin"), None, b"").await,
            (200, method.to_lowercase()),
            "{}",
            method
        );
    }
}

#[tokio::test]
async fn the_site_is_checked_before_the_type_of_the_body() {
    let port = start_server().await;
    let body = br#"{"email":"a@b.c"}"#;
    let text = Some("text/plain");

    assert_eq!(
        send(
            port,
            "POST",
            "/default-json",
            Some("cross-site"),
            text,
            body
        )
        .await
        .0,
        403
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/default-json",
            Some("same-origin"),
            text,
            body
        )
        .await
        .0,
        415
    );
}

#[tokio::test]
async fn options_is_not_checked() {
    let port = start_server().await;

    for sec_fetch_site in [Some("cross-site"), Some("none"), Some("evil"), None] {
        assert_eq!(
            send(port, "OPTIONS", "/default", sec_fetch_site, None, b"").await,
            (200, "options".to_string()),
            "{:?}",
            sec_fetch_site
        );
    }
}

#[tokio::test]
async fn head_reaches_no_action() {
    let port = start_server().await;

    for sec_fetch_site in [Some("same-origin"), Some("cross-site"), None] {
        assert_eq!(
            send(port, "HEAD", "/default", sec_fetch_site, None, b"")
                .await
                .0,
            404,
            "{:?}",
            sec_fetch_site
        );
    }
}

#[tokio::test]
async fn a_list_replaces_the_default() {
    let port = start_server().await;

    // ["same-origin"]: narrower than the default, no client without the header
    for (sec_fetch_site, status) in [
        (Some("same-origin"), 200),
        (None, 403),
        (Some("same-site"), 403),
        (Some("cross-site"), 403),
        (Some("none"), 403),
    ] {
        assert_eq!(
            get(port, "/same-origin-only", sec_fetch_site).await.0,
            status,
            "{:?}",
            sec_fetch_site
        );
    }

    // ["same-origin", "same-site", "none"]: another host of the site and a URL opened by hand as
    // well, but browsers only
    for (sec_fetch_site, status) in [
        (Some("same-origin"), 200),
        (Some("same-site"), 200),
        (Some("none"), 200),
        (None, 403),
        (Some("cross-site"), 403),
    ] {
        assert_eq!(
            get(port, "/browser-only", sec_fetch_site).await.0,
            status,
            "{:?}",
            sec_fetch_site
        );
    }

    let (_, body) = get(port, "/browser-only", None).await;
    assert!(body.contains("without Sec-Fetch-Site"), "{}", body);
}

#[tokio::test]
async fn a_route_that_takes_everything_is_not_checked() {
    let port = start_server().await;

    for sec_fetch_site in [
        Some("same-origin"),
        Some("same-site"),
        Some("cross-site"),
        Some("none"),
        Some("evil"),
        None,
    ] {
        for (path, body) in [("/any", "any"), ("/star", "star")] {
            assert_eq!(
                get(port, path, sec_fetch_site).await,
                (200, body.to_string()),
                "{}: {:?}",
                path,
                sec_fetch_site
            );
        }
    }
}

#[tokio::test]
async fn a_route_open_to_another_site_still_wants_application_json() {
    let port = start_server().await;
    let body = br#"{"email":"a@b.c"}"#;

    assert_eq!(
        send(
            port,
            "POST",
            "/cross-site-json",
            Some("cross-site"),
            JSON,
            body
        )
        .await,
        (200, "email=a@b.c".to_string())
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/cross-site-json",
            Some("cross-site"),
            Some("text/plain"),
            body
        )
        .await
        .0,
        415
    );
    assert_eq!(
        send(port, "POST", "/cross-site-json", Some("none"), JSON, body)
            .await
            .0,
        403
    );
}
