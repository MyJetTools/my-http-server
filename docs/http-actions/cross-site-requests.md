# Cross-site requests — `Sec-Fetch-Site` and `cross_origin`

Every `GET` / `POST` / `PUT` / `DELETE` route checks where a browser request comes from before anything else: before the input model is read and before the action is called. A request the route does not take is answered `403 Forbidden`, and the action is not called.

## The `Sec-Fetch-Site` header

A browser puts it on every request it sends to an `https` (or `localhost`) origin, and a page can neither set nor remove it:

| Value | The request comes from |
| --- | --- |
| `same-origin` | a page of the same origin: the same scheme, host and port |
| `same-site` | a page of another host of the same site: the same scheme and registrable domain (`app.example.com` calling `api.example.com`) |
| `cross-site` | a page of another site, and a navigation that came through one: a link on another site or in a web mail, a redirect back from a login (OAuth) or a payment page |
| `none` | no page: the user opened the URL themselves (the address bar, a bookmark, a link opened from a mail client or a messenger) |

No header at all: not a browser (a mobile app, a script, another service, fl-url, curl), a browser too old to send it (Safari before 16.4), or a page served over plain `http`.

## The default

A route with no `cross_origin` takes a request from a page of its own origin and a request without the header:

| `same-origin` | no header | `same-site` | `cross-site` | `none` |
| --- | --- | --- | --- | --- |
| taken | taken | `403` | `403` | `403` |

A value no browser sends (`Sec-Fetch-Site: evil`) is refused as well.

So a page served from the same host calls its API as before, and so do mobile apps and scripts. A URL a person opens in the browser themselves does not reach a route: typed in, from a bookmark, or from a link in a mail. A route that serves a page or a file meant to be opened that way says so in `cross_origin`.

## `cross_origin`: what a route takes

```rust
#[http_route(
    method: "GET",
    route: "/files/{id}",
    cross_origin: ["*"],
    // ...
)]
```

The values:
- `"same-origin"`, `"same-site"`, `"cross-site"` and `"none"`: the four values of the header;
- `"null"`: a request without the header;
- `"*"` alone: any request. Nothing is checked, so a value no browser sends gets through as well.

The list **replaces** the default; it does not add to it:

- A route that takes `"cross-site"` has to list `"same-site"` and `"same-origin"` too, and one that takes `"same-site"` has to list `"same-origin"`. Otherwise the macro refuses the list: `["cross-site"]` alone would turn away the route's own pages.
- `"*"` is the only value of its list.
- An empty list, an unknown value, and a value listed twice do not compile either.

| `cross_origin` | For |
| --- | --- |
| `["*"]` | Anything goes: a public file or image, a page reached from anywhere, a callback of another service (OAuth, payments) |
| `["same-origin", "none", "null"]` | A page or a file a person opens themselves, by a bookmark or a link from a mail client or a messenger, but not from a page of another site |
| `["same-origin", "same-site", "none", "null"]` | The same, and the pages of the other hosts of the site too (a frontend on `ui.example.com` calling `api.example.com`) |
| `["same-origin", "same-site", "cross-site", "none", "null"]` | Every browser request and every client without the header, but not a value no browser sends |
| `["same-origin"]` | The pages of its own origin only: no client without the header |
| `["null"]` | Only clients that are not browsers: no browser request gets through |

## Which routes are checked

- `GET`, `POST`, `PUT`, `DELETE`.
- `OPTIONS` is not checked: a CORS preflight is the browser's own request, sent without cookies and without a body. `cross_origin` on an `OPTIONS` route does not compile. Put it on the route the preflight is for.
- `HEAD` reaches no action at all: `#[http_route]` has no `HEAD`, and a `HEAD` request to a route is answered `404`.
- Middlewares are not routes, and they are not checked: static files, Swagger, WebSocket upgrades (`my-http-server-web-sockets`, SignalR, socket.io). The `Origin` of a websocket opening is checked by my-reverse-proxy.

## The refusal

`403 Forbidden`, with a text body:

- `The route does not take a request with Sec-Fetch-Site: 'cross-site'` (`'same-site'`, `'none'`)
- `The route does not take a request without Sec-Fetch-Site` (for a list without `"null"`)

The refusal goes to the log as a warning with the path, the method and the ip, so a flow the check cuts off shows up there.

The site is checked first. A request from another site to a JSON route is answered `403`, not `415`. A route open to other sites still takes a JSON body only as `application/json` (see "A JSON body comes as `application/json`" in [`input-models`](input-models.md)).

## With my-reverse-proxy

my-reverse-proxy checks the `Origin` of every request but `GET`, `HEAD` and `OPTIONS`, and of a websocket opening. Only the endpoint's own origin and the origins its `allowed_origins` lists get through; `Origin: null` never does. For the sites listed there (not for `*`) the proxy answers CORS itself: it answers the preflight and puts `Access-Control-Allow-Origin` on the answers, so a route needs no `OPTIONS` of its own. `Sec-Fetch-Site` reaches the server unchanged.

A request has to get past both:

| The page | my-reverse-proxy (`Origin`; not for `GET`) | Here (`Sec-Fetch-Site`, the default) |
| --- | --- | --- |
| The same origin | goes on | `same-origin`: taken |
| Another host of the site (`ui.example.com` → `api.example.com`) | only if `allowed_origins` lists it | `same-site`: refused unless the route's `cross_origin` lists it |
| Another site listed in `allowed_origins` (`http://localhost:3000`, a partner), or any site under `*` | goes on (CORS by the proxy, but not for `*`) | `cross-site`: refused unless the route's `cross_origin` lists it |
| Another site not listed | `403` | `cross-site`: refused |

So a page of another host listed in `allowed_origins` reaches a route only if the route lists it too: `"same-site"` for another host of the site, `"cross-site"` for another site, or `["*"]`. A `GET` is checked here only: the proxy lets it through, because a `GET` that needs no CORS carries no `Origin`.

The two refusals read differently. The proxy answers `403 Forbidden: cross-site request` and logs nothing. Here it is `The route does not take a request with Sec-Fetch-Site: ...`, logged as a warning.

## Why

To stop CSRF: a page on another site, or a link in a mail, making the user's browser send a request to one of our routes, carrying what the browser holds for the host. That is its cookies, and its client certificate, which has no `SameSite`. With the default, an answer that is given because of that cookie or certificate (JSON with the user's data, an action done in their name) goes only to a page of the route's own origin. Clients that are not browsers (mobile apps, scripts) are outside of this and go on.

There are three lines of defence:

1. my-reverse-proxy checks the `Origin` (see above).
2. A JSON body has to come as `application/json`, a type a page sends to another origin only after a CORS preflight.
3. `Sec-Fetch-Site`, here. A `GET` that needs no CORS (an `<img>`, a `<script>`, a no-cors `fetch`, a link) carries no `Origin` and needs no preflight, but it does carry `Sec-Fetch-Site`. For a `GET`, this is the only line.

A request without the header is taken by default. So this line does nothing in a browser that does not send the header (Safari before 16.4), or over plain `http`. The other two lines still apply there.
