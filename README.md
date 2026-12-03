# HTTP Actions Design Pattern

This document describes the HTTP action architecture used in this project. Follow this pattern when creating new HTTP endpoints or building similar projects.

## Overview

HTTP actions are organized using a controller-based architecture where each action is:
- A self-contained struct with its own route, input model, and handler
- Registered through a centralized builder
- Automatically documented via Swagger/OpenAPI through macro annotations
- Separated from business logic (which lives in `scripts/`)

## Architecture Components

### 1. Directory Structure

```
src/
├── http/
│   ├── mod.rs                 # HTTP module exports
│   ├── builder.rs             # Controller registration
│   ├── start_up.rs            # HTTP server initialization
│   ├── errors.rs              # HTTP error types (if needed)
│   └── controllers/
│       ├── mod.rs             # Controller module exports
│       └── {controller_group}/
│           ├── mod.rs         # Group module exports
│           └── {action_name}_action.rs  # Individual action
├── scripts/                   # Business logic (called by actions)
└── app/
    └── app_ctx.rs             # Application context
```

### 2. Action Structure

Each HTTP action follows this pattern:

```rust
use std::sync::Arc;
use my_http_server::macros::*;
use my_http_server::*;
use crate::app::AppContext;

#[http_route(
    method: "GET" | "POST" | "PUT" | "DELETE" | "OPTIONS",
    route: "/api/{controller}/v1/{action-name}",
    deprecated_routes: ["/api/old-route"],  // Optional: legacy routes that still work
    summary: "Brief summary",
    description: "Detailed description",
    controller: "ControllerName",
    input_data: "InputModelName",
    authorized: Yes | No | YesWithClaims(["claim1", "claim2"]),  // Optional: authorization config
    cross_origin: ["same-origin", "none", "null"] | ["*"],  // Optional: the Sec-Fetch-Site values taken ("null": no header, "*": any request); default: "same-origin", "null"
    result: [
        {status_code: 200, description: "Success description", model: "OptionalModel"},
        {status_code: 404, description: "Not found description"},
        {status_code: 500, description: "Error description"},
    ]
)]
pub struct ActionName {
    _app: Arc<AppContext>,
}

impl ActionName {
    pub fn new(app: Arc<AppContext>) -> Self {
        Self { _app: app }
    }
}

async fn handle_request(
    _action: &ActionName,
    input_data: InputModelName,
    _ctx: &HttpContext,
) -> Result<HttpOkResult, HttpFailResult> {
    // Call business logic from scripts/
    let result = crate::scripts::business_function(input_data.field).await;

    match result {
        Ok(output) => {
            // Return success response
            HttpOutput::as_json(output_model).into_ok_result(true).into()
            // OR for text:
            // HttpOutput::as_text(output).into_ok_result(true).into()
        }
        Err(error) => {
            // Handle different error types
            if error.contains("not found") {
                return HttpFailResult::as_not_found(error, false).into_err();
            }
            return HttpFailResult::as_fatal_error(error).into_err();
        }
    }
}
```

**Important Notes:**
- All fields in the `http_route` macro must be separated by commas (including the last field before `summary`, `description`, etc.)
- When using `model:` in the `result:` field, the model **MUST** derive `MyHttpObjectStructure` (see Section 4 for details)

### 3. Input Models

Input models use the `MyHttpInput` derive macro and specify where data comes from. You can mix different input sources in a single model.

**Available Input Sources:**

1. **Query Parameters** (`#[http_query]`) - For GET requests and URL query strings
2. **Path Parameters** (`#[http_path]`) - For route path variables like `/api/users/{id}`
3. **HTTP Headers** (`#[http_header]`) - For reading HTTP headers
4. **Body Data** (`#[http_body]`) - For JSON body (`Content-Type: application/json`) in POST/PUT/DELETE requests
5. **Form Data** (`#[http_form_data]`) - For multipart/form-data requests
6. **Raw Body** (`#[http_body_raw]`) - For raw body content (only one field allowed)
7. **Streamed Body** (`#[http_body_as_stream]`) - Reads the body in chunks instead of materializing it (uploads, proxying)

**For POST/PUT requests (body data):**
```rust
#[derive(MyHttpInput)]
pub struct AddDomainInputModel {
    #[http_body(name = "domain", description = "Domain name to add certificate for")]
    pub domain: String,

    #[http_body(name = "email", description = "Email address for certificate registration")]
    pub email: String,
}
```

**For GET requests (query parameters):**
```rust
#[derive(MyHttpInput)]
pub struct GetCertInfoInputModel {
    #[http_query(name = "domain", description = "Domain name")]
    pub domain: String,
}
```

**Path Parameters:**
```rust
#[derive(MyHttpInput)]
pub struct GetUserInputModel {
    #[http_path(name = "id", description = "User ID")]
    pub id: String,
    
    #[http_query(name = "include_details", description = "Include user details", default = false)]
    pub include_details: bool,
}
```

**HTTP Headers:**
```rust
#[derive(MyHttpInput)]
pub struct ApiKeyInputModel {
    #[http_header(name = "X-API-Key", description = "API key for authentication")]
    pub api_key: String,
    
    #[http_header(name = "X-Request-ID", description = "Request ID for tracking", default = "")]
    pub request_id: Option<String>,
}
```

**Form Data (multipart/form-data):**
```rust
#[derive(MyHttpInput)]
pub struct UploadFileInputModel {
    #[http_form_data(name = "file", description = "File to upload")]
    pub file: Vec<u8>,  // File content
    
    #[http_form_data(name = "description", description = "File description")]
    pub description: String,
}
```

**File Uploads with FileContent:**

For file uploads, you can use `FileContent` to access file metadata (filename, content type) along with the content:

```rust
use my_http_server::FileContent;

#[derive(MyHttpInput)]
pub struct UploadFileWithMetadataInputModel {
    #[http_form_data(name = "file", description = "File to upload")]
    pub file: FileContent,  // Contains file_name, content_type, and content
    
    #[http_form_data(name = "description", description = "File description")]
    pub description: String,
}

async fn handle_request(
    _action: &ActionName,
    input_data: UploadFileWithMetadataInputModel,
    _ctx: &HttpContext,
) -> Result<HttpOkResult, HttpFailResult> {
    // Access file metadata
    let file_name = input_data.file.file_name;
    let content_type = input_data.file.content_type;
    let content = input_data.file.content;
    
    // Process the file...
    
    HttpOutput::as_json(result).into_ok_result(true).into()
}
```

**FileContent Structure:**
```rust
pub struct FileContent {
    pub content_type: String,  // MIME type (e.g., "image/png", "application/pdf")
    pub file_name: String,     // Original filename
    pub content: Vec<u8>,      // File content as bytes
}
```

**Note:** `FileContent` can only be used with `#[http_form_data]` attributes and only works with actual file uploads in multipart/form-data requests. It cannot be used with query parameters, headers, or JSON body data.

**Raw Body:**
```rust
#[derive(MyHttpInput)]
pub struct RawDataInputModel {
    #[http_body_raw(description = "Raw request body")]
    pub content: Vec<u8>,
}
```

**Streamed Body:**

Every body kind above puts the whole body in memory before the handler runs. `#[http_body_as_stream]` hands the handler a reader instead, so an upload of any size costs a bounded amount of memory:

```rust
use my_http_server::HttpBodyAsStream;

#[derive(MyHttpInput)]
pub struct UploadInputModel {
    #[http_header(name = "X-File-Name", description = "File name")]
    pub file_name: String,

    #[http_body_as_stream(description = "File content")]
    pub body: HttpBodyAsStream,
}

// in the handler:
let reader = input_data.body.get_body_reader()?;
let _expected = reader.get_content_length();   // Some(n) with Content-Length, None when chunked

while let Some(chunk) = reader.get_next_chunk().await? {
    // chunk: Vec<u8>
}
```

Works the same for `Transfer-Encoding: chunked` and for a `Content-Length` body. `MyHttpServer::set_body_read_timeout(duration)` (off by default) stops waiting on a client that has gone quiet mid-body — an idle timeout, so a slow but progressing upload is never cut off, and a slow *handler* is not mistaken for a stalled client. The chunks travel through a *bounded* channel, so the cost per request is roughly `BODY_STREAM_DEFAULT_BUFFER × chunk size` and the back-pressure reaches the TCP window; `take_body_stream_with_buffer` changes the capacity. A client that disappears mid-upload produces `Err(HttpParseError::BodyStream(..))` — never a clean end after a partial body. An action may also answer without reading the body at all; the reader is simply dropped and the pump stops. See [`docs/http-actions/streamed-body.md`](docs/http-actions/streamed-body.md) for the full notes.

**Field Options:**

All input field attributes support these optional parameters:
- `name` - Parameter name (defaults to field name if not specified)
- `description` - Description for Swagger documentation
- `default` - Default value if parameter is missing (e.g., `default = "value"`, `default = 0`, `default = false`)
- `validator` - Custom validator function name (must be in scope)
- `to_lowercase` - Convert value to lowercase before parsing
- `to_uppercase` - Convert value to uppercase before parsing
- `trim` - Trim whitespace before parsing
- `print_request_to_console` - Debug flag to print request details

**Optional Fields:**

Fields can be optional by using `Option<T>`:
```rust
#[derive(MyHttpInput)]
pub struct SearchInputModel {
    #[http_query(name = "query", description = "Search query")]
    pub query: String,
    
    #[http_query(name = "limit", description = "Result limit", default = 10)]
    pub limit: Option<u32>,  // Optional field
}
```

**Note:** You cannot mix `http_body`, `http_form_data`, `http_body_raw` and `http_body_as_stream` in the same model - only one body type is allowed per input model.

**How the body is read.** A `#[http_body]` / `#[http_form_data]` body is parsed as it comes off the wire rather than collected first. Of a JSON body only the members the model reads are kept; the rest is still read, and let go, before the action runs — so a body cut short never reaches it, and the connection can be used again. A url-encoded or multipart body can only be parsed whole and is collected first. A body that announced a `Content-Encoding`, or that a middleware has already read, is parsed from the materialized (decoded) bytes instead. `#[http_body_raw]` always gets the whole body. A malformed JSON body is answered `412` as soon as the broken part arrives.

**A JSON body comes as `application/json`.** On a `POST` / `PUT` / `DELETE` route whose model has `#[http_body]` fields or a `#[http_body_raw]` `RawDataTyped<T>`, the request has to say `Content-Type: application/json`; parameters such as `; charset=utf-8` are fine, and case does not matter. Any other type (`text/plain`, a url-encoded form, multipart) or no `Content-Type` at all is answered `415` before the body is read, and the action is not called. Those are the types a page on another site can send without a CORS preflight, so this keeps such requests (CSRF) away from the action; a browser sends `application/json` to another origin only after a preflight the server has allowed. The client built from the model already sends `application/json`. Not checked: a raw `#[http_body_raw]` (`Vec<u8>`, `RawData`, `String`), `#[http_form_data]`, `#[http_body_as_stream]`, and `GET` routes.

**Note on Field Transformations:** The `to_lowercase` and `to_uppercase` attributes work only with `String` types, not with other types like `Option<String>` or numeric types.

### 4. Output Models

**⚠️ CRITICAL: When Using `model:` in Result Field**

When you specify `model: YourResponseModel` in the `result:` field of the `http_route` macro, the response model **MUST** derive `MyHttpObjectStructure` in addition to `Serialize` and `Deserialize`.

**Required Pattern:**
```rust
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, MyHttpObjectStructure)]
pub struct YourResponseModel {
    pub field1: String,
    pub field2: i32,
}
```

**In the http_route macro:**
```rust
#[http_route(
    // ... other fields ...
    result: [
        {status_code: 200, description: "Ok response", model: YourResponseModel},
    ]
)]
```

**Why This Is Required:**

The `model:` field in the result tells the framework to generate Swagger/OpenAPI documentation for your response model. The framework needs `MyHttpObjectStructure` to introspect the model structure and generate the proper schema documentation.

**What Happens If You Forget:**

If you use `model:` without deriving `MyHttpObjectStructure`, you will get a compilation error:

```
error[E0599]: no function or associated item named `get_http_data_structure` found for struct `YourResponseModel` in the current scope
```

**Solution:** Add `MyHttpObjectStructure` to your response model's derive macro.

**When You DON'T Need `MyHttpObjectStructure`:**

If you don't use `model:` in the result field, you can omit `MyHttpObjectStructure`:

```rust
// Simple response without model specification
#[derive(Serialize)]
struct SimpleResponse {
    message: String,
}

// In http_route macro - no model: field
result: [
    {status_code: 200, description: "Ok response"},
]

// In handler - still works fine
HttpOutput::as_json(response).into_ok_result(false)
```

**Complete Example:**

```rust
use serde::{Deserialize, Serialize};

// Response model with MyHttpObjectStructure (required when using model:)
#[derive(Serialize, Deserialize, MyHttpObjectStructure)]
pub struct CertificateInfoHttpModel {
    pub cn: String,
    pub expires: String,
}

#[http_route(
    method: "GET",
    route: "/api/certificates/info",
    input_data: GetCertInfoInput,
    controller: "Certificates",
    summary: "Get certificate information",
    description: "Returns certificate details",
    result: [
        {status_code: 200, description: "Certificate info", model: CertificateInfoHttpModel},
    ]
)]
pub struct GetCertInfoAction {
    // ...
}
```

**Summary:**

| Scenario | Required Derives |
|----------|-----------------|
| Using `model:` in result | `Serialize`, `Deserialize`, `MyHttpObjectStructure` |
| Not using `model:` in result | `Serialize` (or `Serialize, Deserialize` if needed) |

### 5. Response Types

The framework supports multiple response types through `HttpOutput`:

**JSON Response:**
```rust
HttpOutput::as_json(result_model).into_ok_result(true).into()
```

**Text Response:**
```rust
HttpOutput::as_text(output_string).into_ok_result(true).into()
```

**HTML Response:**
```rust
HttpOutput::as_html(html_content).into_ok_result(true).into()
```

**YAML Response:**
```rust
HttpOutput::as_yaml(result_model).into_ok_result(true).into()
```

**Empty Response (204 No Content):**
```rust
HttpOutput::Empty.into_ok_result(true).into()
```

**File Download:**
```rust
HttpOutput::as_file(
    "filename.txt".to_string(),
    file_content_bytes
).into_ok_result(true).into()
```

**Redirect Response:**
```rust
// Permanent redirect (301)
HttpOutput::as_redirect("https://example.com/new-url".to_string(), true)
    .into_ok_result(true).into()

// Temporary redirect (302)
HttpOutput::as_redirect("https://example.com/temp-url".to_string(), false)
    .into_ok_result(true).into()
```

**Not Modified (304) with an ETag:**
```rust
// The exact bytes get a strong ETag; a compressed variant of the same content, weak_etag(&hash)
let etag = strong_etag(&hash);

if ctx.request.if_none_match_matches(&etag) {
    return HttpOutput::as_not_modified()
        .add_header("ETag", etag)
        .add_header("Cache-Control", "no-cache")
        .into_ok_result(false);
}

HttpOutput::from_builder()
    .add_header("ETag", etag)
    .add_header("Cache-Control", "no-cache")
    .set_content_type(WebContentType::Html)
    .set_content(content)
    .into_ok_result(false)
```

- `strong_etag(hash)` gives `"hash"`, `weak_etag(hash)` gives `W/"hash"`. A strong ETag promises the same bytes, so every content-coding of a file (gzip, br, …) needs one of its own, or they all share a weak one.
- `ctx.request.if_none_match_matches(&etag)` evaluates `If-None-Match` the way RFC 9110 §13.1.2 says, with the weak comparison: `*` matches anything; otherwise the field is a list of tags (a comma inside quotes is part of the tag); `W/` is ignored on both sides; a header sent as several lines counts as one list. A tag without quotes is taken as the opaque tag: that is how this library wrote ETags earlier (base64 of a SHA-256, padding stripped, no quotes), so clients holding one still get their `304`. A malformed field matches nothing. `if_none_match_matches(values, &etag)` does the same for header values from anywhere else (`&str`, `&[u8]` or `&HeaderValue`).
- `as_not_modified()` has no body and no `Content-Type`. RFC 9110 §15.4.5 wants a `304` to carry the `ETag`, `Cache-Control`, `Expires`, `Vary` and `Content-Location` the `200` would carry: add them with `add_header`.

**Content types:** `WebContentType::Html`, `Css`, `JavaScript` and `Text` are sent with `; charset=utf-8` (`text/html; charset=utf-8` and so on). `Json` is plain `application/json`: that type has no charset parameter. Any other type goes as `WebContentType::Raw(..)`. For the extensions `WebContentType::detect_by_extension` knows, see [Content-Type](#content-type).

**Custom Status Code and Headers:**
```rust
HttpOutput::from_builder()
    .with_status_code(201)
    .with_header("Location", "/api/resource/123")
    .with_content_type(WebContentType::Json)
    .with_cookie(cookie)
    .with_content(json_bytes)
    .build()
    .into_ok_result(true).into()
```

**Streaming Response:**
```rust
let (output, producer) = HttpOutput::as_stream(100);
// Hand `producer` to a task which sends the chunks: `producer.send(bytes).await`
output
    .with_compression(&ctx.request, CompressionLevel::Fast) // optional: gzip on the fly when the client takes it
    .get_result()
```

The producer always sends plain bytes. With `with_compression`, every chunk is gzipped and flushed under the hood, and the gzip footer is written when the producer is dropped. See [Streaming Response Compression](docs/http-actions/responses.md#streaming-response-compression-gzip).

### 6. Error Handling

Use appropriate error types based on the failure:

```rust
// Not Found (404)
HttpFailResult::as_not_found(error_message, false).into_err()

// Fatal Error (500)
HttpFailResult::as_fatal_error(error_message).into_err()

// Bad Request (400)
HttpFailResult::as_bad_request(error_message, false).into_err()

// Unauthorized (401) - Authentication required
HttpFailResult::as_unauthorized(Some("Authentication required")).into_err()

// Forbidden (403) - Not authorized
HttpFailResult::as_forbidden(error_message, false).into_err()

// Conflict (409)
HttpFailResult::as_conflict(error_message, false).into_err()

// Unprocessable Entity (422)
HttpFailResult::as_unprocessable_entity(error_message, false).into_err()
```

**Error Parameters:**

Most error methods take two parameters:
1. `error_message` - The error message to return
2. `write_log` - Boolean indicating whether to write to log (usually `false` for client errors, `true` for server errors)

**Custom Error with Status Code:**
```rust
HttpFailResult::new(
    HttpOutput::as_text("Custom error message"),
    false,  // write_log
    false   // write_telemetry
).into_err()
```

### 7. Controller Registration

Actions are registered in `src/http/builder.rs`:

```rust
use std::sync::Arc;
use my_http_server::controllers::{
    ControllersMiddleware, 
    ControllersAuthorization, 
    RequiredClaims,
    AuthErrorFactory
};
use crate::app::AppContext;

pub fn build_controllers(app: &Arc<AppContext>) -> ControllersMiddleware {
    // Create middleware with optional authorization
    let authorization = ControllersAuthorization::BearerAuthentication {
        global: true,  // Enable global authorization
        global_claims: RequiredClaims::from_slice_of_str(&["admin", "user"]),
    };
    
    let auth_error_factory: Option<Arc<dyn AuthErrorFactory + Send + Sync>> = 
        Some(Arc::new(crate::http::MyAuthErrorFactory::new()));
    
    let mut result = ControllersMiddleware::new(
        Some(authorization),  // Global authorization config
        auth_error_factory    // Custom error factory for auth failures
    );

    // Register POST actions
    result.register_post_action(Arc::new(
        crate::http::controllers::controller_group::ActionName::new(app.clone()),
    ));

    // Register GET actions
    result.register_get_action(Arc::new(
        crate::http::controllers::controller_group::ActionName::new(app.clone()),
    ));

    // Register PUT actions
    result.register_put_action(Arc::new(
        crate::http::controllers::controller_group::UpdateAction::new(app.clone()),
    ));

    // Register DELETE actions
    result.register_delete_action(Arc::new(
        crate::http::controllers::controller_group::DeleteAction::new(app.clone()),
    ));

    // Register OPTIONS actions (for CORS preflight)
    result.register_options_action(Arc::new(
        crate::http::controllers::controller_group::OptionsAction::new(app.clone()),
    ));

    result
}
```

**Authorization Types:**

The framework supports three authorization types:
- `BasicAuthentication` - HTTP Basic Auth
- `ApiKeys` - API key-based authentication
- `BearerAuthentication` - Bearer token (JWT) authentication

**Authorization Levels:**

In the `http_route` macro, you can specify:
- `authorized: Yes` - Requires authentication (uses global claims)
- `authorized: No` - No authentication required (public endpoint)
- `authorized: YesWithClaims(["claim1", "claim2"])` - Requires specific claims
- Omit `authorized` - Uses global authorization setting

**Deprecated Routes:**

Actions can support deprecated routes for backward compatibility:
```rust
#[http_route(
    method: "GET",
    route: "/api/v2/users/{id}",
    deprecated_routes: ["/api/v1/users/{id}", "/api/users/{id}"],
    // ... other parameters
)]
```
All deprecated routes will still work but may be marked as deprecated in Swagger documentation.

**Cross-Site Requests:**

A `GET` / `POST` / `PUT` / `DELETE` route checks the `Sec-Fetch-Site` header before anything else. By default it takes two kinds of request: from a page of its own origin (`same-origin`), and without the header (not a browser: a mobile app, a script, another service). Everything else is answered `403` and the action is not called:
- a page of another host of the same site (`same-site`);
- a page of another site (`cross-site`), including a link on another site or in a web mail and a redirect back from an OAuth login or a payment page;
- a URL the user opened themselves (`none`): the address bar, a bookmark, a link opened from a mail client or a messenger.

A route that serves a page or a file people open by a link, or that is called from elsewhere, lists what it takes in `cross_origin`. `"null"` stands for no header, and `["*"]` takes any request:
```rust
#[http_route(
    method: "GET",
    route: "/files/{id}",
    cross_origin: ["*"],
    // ... other parameters
)]
```
The list replaces the default; it does not add to it. These do not compile:
- a list that takes `"cross-site"` without `"same-site"` and `"same-origin"`, or `"same-site"` without `"same-origin"`;
- `"*"` with anything else;
- an empty list or an unknown value.

An `OPTIONS` route (a CORS preflight, without cookies) is not checked, `HEAD` reaches no route, and middlewares (static files, Swagger, WebSockets) are not routes.

### 8. Module Organization

**Controller group module (`controllers/{group}/mod.rs`):**
```rust
pub mod action_name_action;
pub use action_name_action::*;
```

**Main controllers module (`controllers/mod.rs`):**
```rust
pub mod controller_group;
```

### 9. Server Startup

HTTP server is initialized in `src/http/start_up.rs`:

```rust
use std::{net::SocketAddr, sync::Arc};
use my_http_server::controllers::swagger::SwaggerMiddleware;
use my_http_server::MyHttpServer;
use crate::app::AppContext;

pub fn start(app: &Arc<AppContext>) {
    let mut http_server = MyHttpServer::new(SocketAddr::from(([0, 0, 0, 0], 8000)));

    let controllers = Arc::new(super::builder::build_controllers(&app));

    let swagger_middleware = SwaggerMiddleware::new(
        controllers.clone(),
        crate::app::APP_NAME.to_string(),
        crate::app::APP_VERSION.to_string(),
    );

    http_server.add_middleware(Arc::new(swagger_middleware));
    http_server.add_middleware(controllers);
    http_server.start(app.app_states.clone(), my_logger::LOGGER.clone());
}
```

Server settings, called before `start`:

| Method | Default | What it does |
|---|---|---|
| `set_tcp_nodelay(bool)` | `true` | Sets `TCP_NODELAY` on every accepted TCP connection, as Go's `net/http` and nginx do. Without it, Nagle's algorithm together with the client's delayed ACK can hold back the end of a response by up to ~40 ms on Linux; HTTP/2 suffers most. `false` leaves Nagle's algorithm on. Unix sockets are not affected. |
| `set_header_read_timeout(duration)` | 30 s | How long an HTTP/1 client has to send the head of a request (the request line and the headers); past it the connection is closed without a response, so a client sending its headers a byte at a time (slowloris) can not hold a connection forever. It is also how long an idle keep-alive connection waits for its next request. The body, the handler, a streamed response, an upgraded connection (websocket) and HTTP/2 are not covered by it. `None` switches it off. |
| `set_body_read_timeout(duration)` | off | Idle timeout for reading a request body — see [`docs/http-actions/streamed-body.md`](docs/http-actions/streamed-body.md). |
| `set_max_decompressed_body_size(bytes)` | 64 MiB | The largest size a compressed request body may decode to — see [Compressed Request Bodies](#compressed-request-bodies). |

A failed `accept()` does not stop the server. An error such as `EMFILE` / `ENFILE` (out of file descriptors) is logged with `write_error`, and the accept loop tries again 100 ms later. A connection the peer dropped before it was accepted is logged at debug level, and the loop goes on at once.

## Design Principles

1. **Separation of Concerns**: HTTP actions are thin wrappers that delegate to business logic in `scripts/`
2. **Type Safety**: Use strongly-typed input/output models
3. **Documentation**: All routes are auto-documented via `http_route` macro
4. **Consistency**: Follow the same pattern for all actions
5. **Error Handling**: Use appropriate HTTP status codes and error types
6. **Modularity**: Group related actions in controller modules

## Creating a New Action

1. **Create the action file**: `src/http/controllers/{group}/{action_name}_action.rs`
2. **Define the action struct** with `#[http_route]` macro
3. **Create input model** with `#[derive(MyHttpInput)]`
4. **Create output model** (if returning JSON):
   - If using `model:` in result: `Serialize`, `Deserialize`, `MyHttpObjectStructure`
   - If NOT using `model:` in result: `Serialize` (or `Serialize, Deserialize` if needed)
5. **Implement `handle_request`** function that calls business logic
6. **Export in module**: Add to `{group}/mod.rs`
7. **Register in builder**: Add registration call in `builder.rs`

## Troubleshooting

### Common Compilation Errors

#### Error: `no function or associated item named 'get_http_data_structure' found for struct`

**Cause:** You're using `model: YourModel` in the `result:` field of `http_route` macro, but `YourModel` doesn't derive `MyHttpObjectStructure`.

**Solution:** Add `MyHttpObjectStructure` to your response model's derive macro:

```rust
// Before (incorrect)
#[derive(Serialize, Deserialize)]
struct MyResponse {
    field: String,
}

// After (correct)
#[derive(Serialize, Deserialize, MyHttpObjectStructure)]
struct MyResponse {
    field: String,
}
```

**Alternative Solution:** If you don't need Swagger documentation for the response model, remove `model:` from the result field:

```rust
// In http_route macro
result: [
    {status_code: 200, description: "Ok response"},  // No model: field
]
```

#### Error: Missing comma in `http_route` macro

**Cause:** Missing comma between fields in the `http_route` macro attributes.

**Solution:** Ensure all fields are separated by commas:

```rust
// Incorrect
controller: "ControllerName"
summary: "Summary",

// Correct
controller: "ControllerName",
summary: "Summary",
```

#### Error: `MyHttpObjectStructure` not found

**Cause:** The `MyHttpObjectStructure` trait is not in scope.

**Solution:** Ensure you have `service_sdk::macros::use_my_http_server!();` at the top of your file, which brings `MyHttpObjectStructure` into scope.

## Example: Complete Action

See `src/http/controllers/certbot/add_domain_action.rs` for a complete POST action example.

See `src/http/controllers/certificates/get_cert_info_action.rs` for a complete GET action example.

## Dependencies

This pattern requires:
- `my_http_server` crate with macros support
- `serde` for serialization
- `tokio` for async runtime
- Application context (`AppContext`) for shared state

## Advanced Features

### Route Path Parameters

Routes can include path parameters using `{param_name}` syntax:
```rust
#[http_route(
    method: "GET",
    route: "/api/users/{userId}/posts/{postId}",
    // ...
)]
```

The corresponding input model must have matching `#[http_path]` fields:
```rust
#[derive(MyHttpInput)]
pub struct GetPostInputModel {
    #[http_path(name = "userId", description = "User ID")]
    pub user_id: String,
    
    #[http_path(name = "postId", description = "Post ID")]
    pub post_id: String,
}
```

### Model Routes

Input models can define alternative route patterns through the `get_model_routes()` function (automatically generated). This allows the same action to handle multiple route patterns that map to the same input model structure.

### Field Validation

You can add custom validators to input fields. Validators can access the HTTP context for more complex validation:

```rust
#[derive(MyHttpInput)]
pub struct CreateUserInputModel {
    #[http_body(
        name = "email", 
        description = "Email address",
        validator = "validate_email"
    )]
    pub email: String,
}

// Simple validator (value only)
fn validate_email(value: &str) -> Result<(), String> {
    if value.contains('@') {
        Ok(())
    } else {
        Err("Invalid email format".to_string())
    }
}

// Validator with HTTP context access
fn validate_email_with_context(ctx: &HttpContext, value: &str) -> Result<(), HttpFailResult> {
    // Can access request headers, path, etc. from ctx
    if value.contains('@') {
        Ok(())
    } else {
        Err(HttpFailResult::as_validation_error(
            "Invalid email format".to_string()
        ))
    }
}
```

**Validator Signatures:**
- Simple: `fn validator_name(value: &str) -> Result<(), String>`
- With context: `fn validator_name(ctx: &HttpContext, value: &str) -> Result<(), HttpFailResult>`

### Debugging Input Models

Add `#[debug]` attribute to a field or use `print_request_to_console` flag to debug request parsing:
```rust
#[derive(MyHttpInput)]
pub struct DebugInputModel {
    #[http_query(
        name = "test",
        description = "Test parameter",
        print_request_to_console
    )]
    pub test: String,
}
```

### OPTIONS Method

The framework supports OPTIONS method for CORS preflight requests. Register OPTIONS actions the same way as other HTTP methods:
```rust
#[http_route(
    method: "OPTIONS",
    route: "/api/cors-endpoint",
    // ...
)]
```

An `OPTIONS` route is not checked for `Sec-Fetch-Site`: the preflight carries no cookies and no body. `cross_origin` on it does not compile; a route meant for other sites lists `"cross-site"` in its own `cross_origin`.

### Enums as Input Types

The framework supports string and integer enums for input models using `MyHttpStringEnum` and `MyHttpIntegerEnum`:

**String Enum:**
```rust
#[derive(Clone, Copy, MyHttpStringEnum)]
pub enum DataSynchronizationPeriod {
    #[http_enum_case(id = "0", value = "i", description = "Immediately Persist")]
    Immediately,
    
    #[http_enum_case(id = "1", value = "1", description = "Persist during 1 sec")]
    Sec1,
    
    #[http_enum_case(id = "5", value = "5", description = "Persist during 5 sec", default)]
    Sec5,
    
    #[http_enum_case(id = "15", value = "15", description = "Persist during 15 sec")]
    Sec15,
}

#[derive(MyHttpInput)]
pub struct SyncInputModel {
    #[http_query(name = "syncPeriod", description = "Synchronization period", default = "Sec5")]
    pub sync_period: DataSynchronizationPeriod,
}
```

**Integer Enum:**
```rust
#[derive(Clone, Copy, MyHttpIntegerEnum)]
pub enum StatusCode {
    #[http_enum_case(id = "200", description = "OK")]
    Ok,
    
    #[http_enum_case(id = "404", description = "Not Found")]
    NotFound,
}
```

**Enum Case Attributes:**
- `id` - Numeric identifier for the enum case (required)
- `value` - String value used in HTTP requests (optional, defaults to variant name)
- `description` - Description for Swagger documentation (required)
- `default` - Marks this case as the default value (optional)

### Custom HttpInputFields

You can create custom input field types based on `String` with additional validation and processing. This is useful for fields like passwords, emails, or other types that need special handling:

```rust
#[http_input_field(open_api_type: "Password")]
pub struct PasswordField(String);

fn process_value(src: &str) -> Result<rust_extensions::StrOrString, HttpFailResult> {
    // Password validation
    if src.len() < 8 {
        return Err(HttpFailResult::as_validation_error(
            "Password must be at least 8 characters long".to_string(),
        ));
    }
    
    let src = src.trim();
    let src = src.to_lowercase();
    Ok(rust_extensions::StrOrString::create_as_string(src))
}
```

**Usage in Input Models:**
```rust
#[derive(MyHttpInput)]
pub struct AuthenticateInputModel {
    #[http_form_data(description = "Email of user")]
    pub email: String,
    
    #[http_form_data(description = "Password of user")]
    pub password: PasswordField,  // Custom field type
}
```

**OpenAPI Types:**
- `String` (default)
- `Password` - Renders as password input in Swagger UI

### Working with Cookies

You can set cookies in responses using `CookieJar`:

```rust
use my_http_server::cookies::{Cookie, CookieJar};

async fn handle_request(
    _action: &ActionName,
    input_data: InputModelName,
    _ctx: &HttpContext,
) -> Result<HttpOkResult, HttpFailResult> {
    let mut cookies = CookieJar::new();
    
    // Set cookie with options
    cookies.set_cookie(
        Cookie::new("SessionId", "abc123")
            .set_domain("/")
            .set_max_age(24 * 60 * 60),  // 24 hours
    );
    
    // Simple cookie setting
    cookies.set_cookie(("Test2".to_string(), "Value".to_string()));
    cookies.set_cookie(("Test3", "Value".to_string()));
    
    HttpOutput::from_builder()
        .with_cookies(cookies)
        .with_content_type(WebContentType::Json)
        .with_content(json_bytes)
        .build()
        .into_ok_result(true).into()
}
```

### Compressed Request Bodies

A request that announces `Content-Encoding` is decoded before the action sees it — the model is
parsed from the decompressed bytes, so nothing in the action changes:

| header | what happens |
|---|---|
| absent / `identity` | the body is taken as it is (the overwhelming majority of requests) |
| `gzip` / `x-gzip` | decoded with `flate2` |
| `br` | decoded with `brotli-decompressor` |
| `zstd` | decoded with `ruzstd` — pure Rust, decoding only, so no C toolchain in the build |
| `deflate` | decoded with `flate2` — as a zlib stream (RFC 1950, what the spec means), falling back to a bare deflate stream (RFC 1951, what some clients send) |
| anything else (`compress`, a list like `gzip, br`) | `400 Validation error: Unsupported content encoding: …` |

Decoding happens on the **materialize** path only — `#[http_body_raw]` and any middleware that
reads the body. A `#[http_body]` / `#[http_form_data]` body is otherwise parsed as it comes off the
wire; one that announced an encoding is materialized and decoded first instead, so the action sees
the same thing either way. A `#[http_body_as_stream]` body is handed on exactly as it arrived,
still compressed: a pass-through action wants the bytes the client sent, and the header is there
for it to act on.

Two details worth knowing:

- The header is parsed when the body is read, not when the request arrives. A request whose body
  nobody reads is never rejected over an encoding, and neither is a streamed one.
- `Content-Length` and the completeness check count the bytes **on the wire**, i.e. the compressed
  ones. Decompression is the last step, after the body is known to be complete.

If the announced codec fails to decode the body, the other ones are tried before giving up — a
body that decodes is the body the client meant to send, whatever the header says. A body that
none of them decodes is the client's mistake, and is answered as one:
`400 Validation error: Can not decompress the request body: it does not decode as gzip, the announced Content-Encoding, nor as any other supported encoding`.

#### The decompressed-size limit

A compressed body is a promise about how much memory it will take, made by the client — 10 MB of
gzipped zeros inflate to about 10 GB, and zstd and brotli do better still. So what a body may
decode to is capped:

```rust
let mut http_server = MyHttpServer::new(addr);
http_server.set_max_decompressed_body_size(16 * 1024 * 1024); // default: 64 MiB
```

- The default is `DEFAULT_MAX_DECOMPRESSED_BODY_SIZE` — 64 MiB. The limit is inclusive: a body that
  decodes to exactly that many bytes is taken.
- Past it the request is answered
  `413 Payload Too Large: the request body decompresses to more than N bytes, the most this server accepts`.
- The decoder is stopped **as it crosses the limit**, not after inflating the whole bomb: the
  output is checked every 8 KiB, and the buffer never grows past the limit either.
- Hitting the limit is final. It does not send the body on to the other codecs the way a failed
  decode does — the bytes are a valid stream of their codec, just too much of it, and trying the
  rest would only inflate the bomb once more per codec.
- Only a **decoded** body is held to it. A body with no `Content-Encoding` (or `identity`) is taken
  as it is, whatever its size, and a `#[http_body_as_stream]` body is never decoded by this server.
- A middleware can raise or lower it for a particular route before the body is read:
  `ctx.request.set_max_decompressed_body_size(..)`.

#### Decoder windows

The limit stops a bomb as it inflates. It can not stop a decoder that allocates from the stream's
header *before* producing anything — so each decoder was checked for that, against the versions
in `Cargo.lock`:

| codec | window | what a hostile header can make it allocate up front |
|---|---|---|
| gzip / zlib / deflate (`flate2` on `miniz_oxide`) | fixed 32 KiB | nothing: the whole decoder stays under ~270 KiB, whatever the header says |
| zstd (`ruzstd`) | declared by the frame | nothing: the window buffer grows with the output, which the limit bounds. A frame declaring more than 100 MiB is refused by `ruzstd` itself. Only the first frame of a body is decoded |
| br (`brotli-decompressor`) | declared by the stream | up to 16 MiB for standard brotli — bounded. "Large Window Brotli" would get up to **1 GiB from a 6-byte body**, so it is refused before decoding (see below) |

`brotli_decompressor::Decompressor` accepts "Large Window Brotli", a non-standard extension that
is not part of the `br` content coding (RFC 7932). A strict decoder rejects its header — the
first byte's low seven bits are `0x11` — and so does this server, before the decoder runs: such a
body is not `br`, and ends in the `400` of a body that does not decode.

#### Decompression runs off the tokio worker

Inflating tens of megabytes is hundreds of milliseconds of CPU — long enough to stall every other
task on the worker thread. So a compressed body is decoded on tokio's blocking pool
(`spawn_blocking`) while the request's task waits. A body that announced no encoding — the
overwhelming majority — never leaves the worker. Should the decoding task itself die (a panic in
a decoder), the request is answered `500`.

**Every codec in this server is pure Rust** — `flate2` on its default `miniz_oxide` backend
(gzip / zlib / deflate), `brotli-decompressor`, `ruzstd`. No `libz-sys`, no `zstd-sys`, no `cc`
in the build: nothing here needs a C toolchain, on any platform. Keep it that way — `flate2`'s
`zlib` / `cloudflare_zlib` backends and the `zstd` crate all pull C in, and feature unification
means one dependency asking for them is enough to change the whole build.

## Notes

- Actions receive `Arc<AppContext>` for shared application state
- The `_app` field is prefixed with `_` if not directly used in the handler
- Swagger documentation is automatically generated from `http_route` annotations
- Business logic should be implemented in `scripts/` module, not directly in actions
- Path parameters in routes must match `#[http_path]` fields in input models
- Only one body type (`http_body`, `http_form_data`, `http_body_raw` or `http_body_as_stream`) can be used per input model
- A `#[http_body]` / `#[http_form_data]` body is parsed as it comes off the wire: of a JSON body only the members the model reads are kept, and the rest is read and let go before the action runs
- A `#[http_body_as_stream]` body is read in chunks and is never materialized; a truncated upload surfaces as an error, not as a short body
- A request body compressed with `gzip` / `deflate` / `br` / `zstd` is decoded before the model is parsed, off the tokio worker and up to `set_max_decompressed_body_size` (64 MiB by default, `413` past it); a streamed body is passed through as it arrived (see [Compressed Request Bodies](#compressed-request-bodies))
- Headers are case-insensitive when reading
- Optional fields use `Option<T>` type
- Default values can be specified for any input field attribute
- Field transformations (`to_lowercase`, `to_uppercase`, `trim`) are applied before parsing
- `to_lowercase` and `to_uppercase` attributes work only with `String` types
- Enums must have at least one case marked with `default` if used with default values
- Custom input fields must implement `TryInto` trait for conversion from HTTP parameter types
- **When using `model:` in result field, always derive `MyHttpObjectStructure`** - this is a common mistake that causes compilation errors

## References

- [GitHub Wiki](https://github.com/MyJetTools/my-http-server/wiki) - Official documentation and examples

---

# `static-files-middleware`

`HttpServerMiddleware` from the [`static-files-middleware`](static-files-middleware/)
crate — serves static assets (HTML / JS / CSS / images / …) from local
folders. Wired up like any other middleware:

```rust
http_server.add_middleware(Arc::new(middleware));
```

## Features

- Multiple URI-prefix → local-directory mappings.
- Default folder `./wwwroot` — works with zero mapping configuration.
- Index files (`index.html`, etc.) for root-like paths.
- SPA fallback: serve a fixed file on any miss.
- Automatic `Content-Type` detection by extension
  (`WebContentType::detect_by_extension`, see [Content-Type](#content-type)).
- ETag + `304 Not Modified` (optional).
- Optional in-memory file cache.
- **Gzip compression of cached files** with a `deflate` fallback for
  clients which do not take gzip (`Accept-Encoding` / `Content-Encoding` /
  `Vary` handled correctly).
- Arbitrary response headers attached to every file.
- Per-path hard `no-cache` (full header set against any proxy/CDN).

## Quick start

```rust
use std::sync::Arc;
use static_files_middleware::StaticFilesMiddleware;

let middleware = StaticFilesMiddleware::new()
    .add_index_file("/index.html")          // candidate index files
    .add_index_path("/")                    // URLs where index files apply
    .set_not_found_file("index.html".into())// SPA fallback
    .enable_files_caching()                 // also enables compression
    .with_etag();                           // ETag + 304

http_server.add_middleware(Arc::new(middleware));
```

The minimal configuration — `StaticFilesMiddleware::new()` — will serve
files out of `./wwwroot` (`StaticFilesMiddleware::DEFAULT_FOLDER`).

## Builder API

Every method consumes `self` and returns `Self`, so calls chain naturally.

| Method | Purpose |
|---|---|
| `new()` | Constructor: no cache, no ETag, no mappings. |
| `add_index_file(name)` | Adds a candidate index-file name (tried in insertion order). |
| `add_index_path(path)` | Path on which index files apply. Defaults to `/`. |
| `add_file_mapping(name)` | Adds a URI-prefix mapping (via `FilesMapping { uri_prefix, folder_path }`). |
| `set_not_found_file(name)` | File for SPA-style fallback. A leading slash is added automatically. |
| `with_etag()` | Enables ETag (SHA-256 + base64, in quotes; weak `W/"…"` for a compressed variant) and `If-None-Match` → `304` — see [ETag](#etag). Also flips ETag computation on in `FilesAccess` so SHA-256 isn't recomputed per request. |
| `enable_files_caching()` | Caches file contents in memory (`HashMap<String, CachedContent>`). Turns on gzip compression of the cached files. |
| `add_no_cache_headers_to_response_by_path(path)` | Path which must never be cached by the client. Matched segment by segment (case-insensitive, trailing slash and query string are ignored). For such a path ETag is not used at all — no `If-None-Match` check, no `304`, no `ETag` header — the content is always served with the full no-cache header set. Works with or without `with_etag()`. |
| `add_header(name, value)` | Arbitrary response header attached to every file. Implements `AddHttpHeaders`. |

Public fields — `file_folders: Vec<FilesMapping>`, `index_paths`,
`index_files`, `not_found_file`, `files_access`, `headers` — are
accessible directly when the builder API isn't enough.

## Path resolution

A path with a `..` segment is answered `403 Forbidden` before any of the
steps below: glued to a folder, `/../../etc/hosts` would be a file out of
it. The segment is refused however it is written — as it is, percent-encoded
(`%2e%2e`, `.%2e`), or set apart by `\`, `%2f` or `%5c` instead of `/`. Two
dots inside a name (`/a..b.txt`) are a part of the name and are served.

1. If the path is registered via
   `add_no_cache_headers_to_response_by_path(...)` — the whole ETag step is
   skipped. Otherwise: if `If-None-Match` is set and matches the ETag
   already known for the requested path — return `304 Not Modified`
   immediately, no I/O (see [ETag](#etag)).
2. For each `FilesMapping`, check whether the URL starts with its
   `uri_prefix`. If so, attempt to serve from the mapped directory,
   offsetting by the number of path segments the prefix consumed.
3. If no mapping matched — same loop against `./wwwroot` with a segment
   offset of `0`.
4. Inside every attempt:
   - If the path is one of the index-paths (default `/`), iterate all
     `index_files` in order.
   - Otherwise try the file itself.
   - If the file isn't found and `not_found_file` is set — serve it
     (SPA fallback). The fallback file can also use ETag / `304`.

## Cache-Control

- Regular path with `with_etag()`: `Cache-Control: no-cache` + ETag →
  clients perform conditional GETs and get `304` on a match.
- Path registered via `add_no_cache_headers_to_response_by_path(...)`:
  - `Cache-Control: no-store, no-cache, must-revalidate, max-age=0`
  - `Pragma: no-cache`
  - `Expires: 0`

  Such a path bypasses ETag entirely: the incoming `If-None-Match` is not
  checked, `304` is never returned and no `ETag` header is emitted — even
  when `with_etag()` is on. The path is matched segment by segment
  (case-insensitive), a trailing slash and the query string do not matter,
  so `/` covers `/`, `/?ver=123` and so on. The SPA fallback file, when it
  is served for such a path, gets the very same headers.
- Regular path without `with_etag()`: no cache-related headers are emitted
  — behavior is left entirely to client/proxy defaults.

## ETag

- The hash: `SHA-256(raw_bytes)`, `base64(STANDARD)` with trailing `=`
  padding stripped. It is always computed from the **raw** (uncompressed)
  content, however the file is stored in the cache.
- The `ETag` header carries it in quotes, as RFC 9110 wants:
  - `ETag: "<hash>"` — strong — for the raw bytes;
  - `ETag: W/"<hash>"` — weak — for the `gzip` and `deflate` variants. A
    strong ETag promises the same bytes, and a compressed variant is other
    bytes of the same content. The hash is the same. nginx does the same
    to an ETag when it compresses on the fly.
- `If-None-Match` is matched by `if_none_match_matches` from
  `my-http-server-core`: RFC 9110 §13.1.2 with the weak comparison — `*`,
  a list of tags, `W/` on either side, a header sent as several lines. A
  tag without quotes is taken as the hash itself: that is how this library
  wrote ETags earlier (the same base64 of a SHA-256, padding stripped, no
  quotes), so a client which cached a file before the upgrade gets a `304`,
  not the whole file again. A malformed field matches nothing, and the file
  is served.
- A `304 Not Modified` carries what the `200` to the same request carries,
  minus what describes a body: the `ETag` of the variant this request would
  get (strong or weak, by its `Accept-Encoding`), `Cache-Control: no-cache`,
  `Vary: Accept-Encoding` and the headers of `add_header`. No
  `Content-Type`, no `Content-Encoding`, no body.
- With cache + `with_etag()` the hash is computed once and stored in
  `CachedContent.etag`.
- `EtagCaches` holds, for every path served, the hash and whether the file
  is stored gzipped (which decides the variant), plus the same for the
  `not_found` file. `If-None-Match` is matched against it first, before any
  I/O. A path it does not know yet — the first request for it after a
  start — is matched once the file has been read, so that request gets its
  `304` too.

## Content-Type

Detected from the extension of the file name, in any letter case, by
`WebContentType::detect_by_extension` (`my-http-server-core`). A file whose
extension is not in the table goes without a `Content-Type`.

| Extension | `Content-Type` |
|---|---|
| `html`, `htm` | `text/html; charset=utf-8` |
| `css` | `text/css; charset=utf-8` |
| `js`, `mjs` | `text/javascript; charset=utf-8` |
| `json`, `map` | `application/json` |
| `txt`, `text` | `text/plain; charset=utf-8` |
| `csv` | `text/csv; charset=utf-8` |
| `xml` | `application/xml` |
| `yaml`, `yml` | `text/yaml` |
| `webmanifest` | `application/manifest+json` |
| `wasm` | `application/wasm` |
| `pdf` | `application/pdf` |
| `png` | `image/png` |
| `svg` | `image/svg+xml` |
| `ico` | `image/x-icon` |
| `jpg`, `jpeg` | `image/jpeg` |
| `gif` | `image/gif` |
| `webp` | `image/webp` |
| `avif` | `image/avif` |
| `woff` | `font/woff` |
| `woff2` | `font/woff2` |
| `ttf` | `font/ttf` |
| `otf` | `font/otf` |
| `mp4` | `video/mp4` |
| `webm` | `video/webm` |
| `mp3` | `audio/mpeg` |
| `ogg` | `audio/ogg` |
| `wav` | `audio/wav` |

Only the last segment of the path counts: a dot in a folder name
(`/v1.2/file`) is not an extension. A module script or worker (`.mjs`)
must come with the JavaScript type, or a browser refuses to run it.

## In-memory cache

Enabled by `enable_files_caching()`. Entry shape:

```rust
pub struct CachedContent {
    pub data: Vec<u8>,      // raw or gzip-compressed
    pub is_gzip: bool,
    pub etag: Option<String>, // the hash, with with_etag()
}
```

- Cache is a `Mutex<HashMap<String, CachedContent>>` keyed by the full
  on-disk path.
- The cache is **not invalidated** on disk changes — intended for
  immutable assets. A process restart is the only reload path.
- Without the cache, files are read from disk on every request and
  compression is **not** attempted (there would be no place to store the
  compressed result).

## Compression: gzip (+ deflate fallback)

When `enable_files_caching()` is on, each file's first cache-miss triggers
a **gzip** compression attempt (level 9 — the file is compressed exactly
once, when it is read from the disk, so the slowest level is affordable):

- Size threshold: file **`> 10 KB`** (`10 * 1024` bytes) — candidate.
- Efficiency threshold: compressed **`≤ 80%`** of the original — store
  the compressed payload with `is_gzip = true`. Otherwise cache raw.

### Serving the client

Both `gzip` and `deflate` tokens are parsed out of `Accept-Encoding` on
every request. The negotiation:

| Cache entry | Client accepts `gzip` | Client accepts `deflate` | Response body | `ETag` |
|---|---|---|---|---|
| raw | — | — | raw bytes, no `Content-Encoding` | strong |
| gzip | yes | — | cached as-is + `Content-Encoding: gzip` | weak |
| gzip | no | yes | decompress cache → `deflate` on the fly + `Content-Encoding: deflate` | weak |
| gzip | no | no | decompress cache → raw, no `Content-Encoding` | strong |

`Vary: Accept-Encoding` is added to **every** response the middleware
produces, `304` included, so intermediate caches/CDNs don't mix
representations.

The `Accept-Encoding` parser is token-based: split by `,`, strip
`;q=...` parameters, compare case-insensitive. Other codings (`br`,
`zstd`, …) are ignored, and neither algorithm is triggered by a
substring (`gzip2`, `deflate-raw`).

### When no compression is applied

- Cache is disabled.
- File `≤ 10 KB`.
- Gzip was ineffective (`> 80%` of raw) — file is stored raw and served
  raw to everyone.

## Arbitrary headers

`.add_header(name, value)` — the header is emitted with every file the
middleware serves (including the SPA fallback; `304` responses carry no
body but share the same header set).

The middleware also implements the `AddHttpHeaders` trait, so it is
compatible with any code that pushes headers through that interface.

## Crate layout

- [static-files-middleware/src/middleware.rs](static-files-middleware/src/middleware.rs)
  — `StaticFilesMiddleware`, path resolution, response assembly,
  `Accept-Encoding` parser.
- [static-files-middleware/src/files_access.rs](static-files-middleware/src/files_access.rs)
  — `FilesAccess` and `CachedContent` (cache + gzip + ETag).
- [static-files-middleware/src/compression.rs](static-files-middleware/src/compression.rs)
  — `try_gzip` (10 KB / 80% thresholds) + `gzip_decompress` for cache,
  `deflate_compress` / `deflate_decompress` for on-the-fly fallback.
- [static-files-middleware/src/etag_caches.rs](static-files-middleware/src/etag_caches.rs)
  — `EtagCaches` (what a `304` is answered from without I/O) and
  `calc_etag`.
- [static-files-middleware/src/no_cache.rs](static-files-middleware/src/no_cache.rs)
  — list of paths flagged as no-cache.
- [static-files-middleware/src/root_paths.rs](static-files-middleware/src/root_paths.rs)
  — `RootPaths` (paths where index files apply; default `/`).
- [static-files-middleware/src/file_mapping.rs](static-files-middleware/src/file_mapping.rs)
  — `FilesMapping { uri_prefix: HttpPath, folder_path: String }`.
- [static-files-middleware/src/parent_segment.rs](static-files-middleware/src/parent_segment.rs)
  — `has_parent_segment`: the check which keeps a request inside its folder.

## Dependencies

`my-http-server-core`, `tokio`, `async-trait`, `rust-extensions`, `sha2`,
`base64`, `flate2`.

---

# Centralized HTTP Error Handling and Conversions (Addendum)

## Goals
- Keep controllers thin: no inline `map_err`.
- Convert domain/script errors to `HttpFailResult` in one place.
- Build HTTP errors via `HttpOutput::from_builder()` + `HttpFailResult::new`.
- Controllers only orchestrate and use `?`.

## File Layout
- `src/http_server/errors.rs`: all HTTP error helpers and `From` conversions.
- `src/http_server/mod.rs`: export `errors`.
- Controllers import helpers from `crate::http_server::errors`.

## Helpers (pattern)
```rust
fn text_error(status: u16, msg: impl Into<String>) -> HttpFailResult;
pub fn bad_request(msg: impl Into<String>) -> HttpFailResult;

pub fn compile_solidity_http(source: &str, contract: Option<&str>)
    -> Result<(String, String), HttpFailResult>;

pub fn encode_constructor_args_http(abi: &str, params: &[String])
    -> Result<String, HttpFailResult>;

pub async fn deploy_contract_http(
    app: &Arc<AppContext>,
    private_key: &str,
    bytecode: &str,
    constructor_args: Option<&str>,
    value_eth: Option<f64>,
) -> Result<(TxHash, Address), HttpFailResult>;

pub fn parse_private_key_http(hex: &str)
    -> Result<B256, HttpFailResult>;

pub fn signer_from_bytes(key: &B256)
    -> Result<PrivateKeySigner, HttpFailResult>;
```

### Domain Error Conversions
Implement `From` for domain/script errors in `errors.rs`, for example:
```rust
impl From<SoliditySourceError> for HttpFailResult {
    match err {
        MissingSource => bad_request("Either solidity_url or solidity_code must be provided"),
        InvalidUrl(msg) => bad_request(format!("Invalid solidity_url: {}", msg)),
        DownloadFailed { status, message } =>
            text_error(status.unwrap_or(400), format!("Failed to download Solidity source: {}", message)),
        ReadFailed(msg) => bad_request(format!("Failed to read Solidity source: {}", msg)),
        Utf8Error(msg) => HttpFailResult::as_fatal_error(
            format!("Failed to decode Solidity source as UTF-8: {}", msg)
        ),
    }
}
```

## Controller Usage Pattern
- Import helpers from `http_server::errors`.
- Use `?` everywhere; avoid inline `map_err`.
- Example flow:
```rust
let src = fetch_solidity_source(...).await?; // uses From<SoliditySourceError>
let (bytecode, abi) = compile_solidity_http(&src, contract_name)?;
let encoded = encode_constructor_args_http(&abi, &params)?;
let (tx_hash, addr) = deploy_contract_http(app, pk, &bytecode, encoded.as_deref(), value).await?;
let signer = signer_from_bytes(&parse_private_key_http(pk)?)?;
Ok(HttpOutput::as_json(resp).into_ok_result(false)?)
```

## Status Code Guidance
- `bad_request` (400): invalid/missing input, download/read failures.
- `text_error(status, msg)`: propagate upstream status (e.g., download HTTP status).
- `HttpFailResult::as_fatal_error(...)`: unexpected/internal (compile, encode, deploy, signing, UTF-8 decode).

## Building Custom Errors
```rust
let out = HttpOutput::from_builder()
    .set_status_code(400)
    .set_content_type(WebContentType::Text)
    .set_content(msg.into_bytes())
    .build();
HttpFailResult::new(out, false, false)
```

## Checklist
- Export `errors` in `http_server/mod.rs`.
- Centralize conversions in `errors.rs`.
- Controllers import helpers; avoid inline `map_err`.
- Business logic stays in `scripts/`; controllers orchestrate only.
- When using `model:` in `http_route`, response structs derive `Serialize`, `Deserialize`, `MyHttpObjectStructure`.
