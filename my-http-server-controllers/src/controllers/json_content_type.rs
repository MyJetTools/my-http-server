//! A JSON body comes as `application/json`.
//!
//! The generated `handle_request` of a `POST` / `PUT` / `DELETE` route whose model reads its body
//! as JSON (`#[http_body]` fields, or a `#[http_body_raw]` `RawDataTyped<T>`: the model's
//! `READS_BODY_JSON`) calls [`check_json_content_type`] before it touches the body. Any other
//! `Content-Type`, or none, is answered `415` and the action is not called.
//!
//! The point is CSRF. A page on another site can send a request with no CORS preflight only with
//! a body of `text/plain`, `application/x-www-form-urlencoded` or `multipart/form-data` (a hidden
//! form, a no-cors `fetch`, `sendBeacon`), and the body parser would read JSON fields out of any of
//! them. `application/json` is not one of those types, so a browser sends it to another origin
//! only after a preflight the server has allowed. The `Origin` itself is checked by
//! my-reverse-proxy; here it is only the type of the body.

use my_http_server_core::{HttpFailResult, HttpRequest, HttpRequestHeaders};

const APPLICATION_JSON: &str = "application/json";

/// `true` for `application/json`, in any case, with or without parameters
/// (`application/json; charset=utf-8`). Not for anything else that merely mentions JSON:
/// `text/json`, `application/problem+json`, `text/plain; x=application/json`.
pub fn is_json_content_type(content_type: &str) -> bool {
    let media_type = match content_type.split_once(';') {
        Some((media_type, _parameters)) => media_type,
        None => content_type,
    };

    media_type.trim().eq_ignore_ascii_case(APPLICATION_JSON)
}

/// `Ok` when the request says its body is `application/json`; otherwise `415`, which goes to the
/// log, so a client that sends JSON under another type is seen there.
///
/// A header that is not text counts as no header, as it does for the body parser.
pub fn check_json_content_type(request: &HttpRequest) -> Result<(), HttpFailResult> {
    let content_type = request
        .get_headers()
        .try_get_case_insensitive_as_str("content-type")
        .ok()
        .flatten();

    match content_type {
        Some(content_type) if is_json_content_type(content_type) => Ok(()),
        Some(content_type) => Err(HttpFailResult::as_not_supported_content_type(format!(
            "The body has to be {}. Content-Type: '{}'",
            APPLICATION_JSON, content_type
        ))),
        None => Err(HttpFailResult::as_not_supported_content_type(format!(
            "The body has to be {}. The request has no Content-Type",
            APPLICATION_JSON
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::is_json_content_type;

    #[test]
    fn application_json_with_or_without_parameters() {
        for content_type in [
            "application/json",
            "application/json; charset=utf-8",
            "application/json;charset=UTF-8",
            "application/json ; charset=utf-8",
            "  application/json  ",
            "Application/JSON",
            "APPLICATION/JSON; CHARSET=UTF-8",
        ] {
            assert!(is_json_content_type(content_type), "{}", content_type);
        }
    }

    #[test]
    fn anything_else_is_not() {
        for content_type in [
            "",
            ";",
            "text/plain",
            "text/plain;charset=UTF-8",
            "application/x-www-form-urlencoded",
            "multipart/form-data; boundary=XyZ",
            "text/json",
            "application/jsonp",
            "application/json-patch+json",
            "application/problem+json",
            "application/x-json",
            "text/plain; x=application/json",
            "application/json, text/plain",
            "application / json",
        ] {
            assert!(!is_json_content_type(content_type), "{}", content_type);
        }
    }
}
