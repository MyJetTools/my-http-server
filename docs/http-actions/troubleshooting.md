# Troubleshooting

## Common Compilation Errors

### Error: `no function or associated item named 'get_http_data_structure' found for struct`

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

### Error: Missing comma in `http_route` macro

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

### Error: `MyHttpObjectStructure` not found

**Cause:** The `MyHttpObjectStructure` trait is not in scope.

**Solution:** Ensure you have `use my_http_server::macros::*;` at the top of your file, which brings `MyHttpObjectStructure` into scope.

## Common Runtime Responses

### `415 Unsupported Media Type` from a route that takes JSON

**Cause:** The route is a `POST` / `PUT` / `DELETE` whose model reads a JSON body (`#[http_body]` fields or `#[http_body_raw] RawDataTyped<T>`), and the request did not say `Content-Type: application/json`: it sent `text/plain` (what `fetch` and `navigator.sendBeacon` put on a string body), a form, multipart, or no `Content-Type` at all. The action was not called. See "A JSON body comes as `application/json`" in [`input-models`](input-models.md).

**Solution:** Send the body with `Content-Type: application/json` (`; charset=utf-8` may follow). In a browser: `fetch(url, { method: "POST", headers: { "Content-Type": "application/json" }, body })`; for `sendBeacon`, a `Blob` with `type: "application/json"`. A request with no body to such a route needs the header as well.

### `403 Forbidden`: `The route does not take a request with Sec-Fetch-Site: '...'`

**Cause:** By default a route takes only a page of its own origin and a client without the header (a mobile app, a script). The action was not called. See [`cross-site-requests`](cross-site-requests.md).
- `'none'`: the user opened the URL themselves: typed in, from a bookmark, or from a link in a mail client or a messenger.
- `'same-site'`: a page of another host of the same site (`ui.example.com` calling `api.example.com`).
- `'cross-site'`: a page of another site, or a navigation through one. That includes a link on another site or in a web mail, a redirect back from an OAuth login or a payment page, an `<img>` or a `fetch` on another domain, and a dev frontend on `localhost` calling a deployed API.

**Solution:** If the route is meant to be reached that way, list what it takes. For a page or a file opened by hand, use `cross_origin: ["same-origin", "none", "null"]`. For anything at all, use `cross_origin: ["*"]`. A `fetch` from that site also has to be let through by my-reverse-proxy: list the site in the endpoint's `allowed_origins`. The proxy answers its CORS, so the route needs no `OPTIONS`. A bare `403 Forbidden: cross-site request` comes from the proxy, not from here: the site is not in `allowed_origins`. `The route does not take a request without Sec-Fetch-Site` comes from a route whose `cross_origin` has no `"null"`: a client that is not a browser, or a browser over plain `http`, sends no such header.
