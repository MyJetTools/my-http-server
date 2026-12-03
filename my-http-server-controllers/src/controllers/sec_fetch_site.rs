//! Where a browser request comes from: the `Sec-Fetch-Site` header.
//!
//! The generated `handle_request` of every `GET` / `POST` / `PUT` / `DELETE` route calls
//! [`check_sec_fetch_site`] before anything else, with the values the route takes: its
//! `cross_origin` list, or [`SecFetchSitePolicy::DEFAULT`] when it has none. A request with any
//! other value is answered `403` and the action is not called. An `OPTIONS` route is not checked:
//! that is the browser's own preflight, sent without cookies and without a body.
//!
//! A browser puts the header on every request it sends to an `https` (or `localhost`) origin, and
//! a page can neither set nor remove it (a script may not touch a `Sec-` header):
//! * `same-origin` - from a page of the same origin (scheme, host and port);
//! * `same-site` - from a page of the same site, the same scheme and registrable domain
//!   (`app.example.com` calling `api.example.com`);
//! * `cross-site` - from a page of another site, and a navigation that came through one (a link
//!   on another site, a redirect back from a login or a payment page);
//! * `none` - from no page at all: the user opened the URL themselves (the address bar, a
//!   bookmark, a link opened from another application).
//!
//! No header at all: not a browser (another service, a mobile app, curl), a browser too old to
//! send it (Safari before 16.4), or a page over plain `http`.
//!
//! The point is CSRF, and it is the third line: my-reverse-proxy checks the `Origin`, and a JSON
//! body has to come as `application/json`, which takes a CORS preflight (see
//! [`super::check_json_content_type`]). A simple `GET` - an `<img>`, a `<script>`, a no-cors
//! `fetch` - and a navigation carry no `Origin` and need no preflight; they carry
//! `Sec-Fetch-Site`.

use my_http_server_core::{HttpFailResult, HttpOutput, HttpRequest, HttpRequestHeaders};

const SEC_FETCH_SITE: &str = "sec-fetch-site";

const SAME_ORIGIN: &str = "same-origin";
const SAME_SITE: &str = "same-site";
const CROSS_SITE: &str = "cross-site";
const NONE: &str = "none";

/// The values of `Sec-Fetch-Site` a route takes, and whether it takes a request without the
/// header. A route sets it with `cross_origin` in its `#[http_route]`, where no header is written
/// `"null"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecFetchSitePolicy {
    pub same_origin: bool,
    pub same_site: bool,
    pub cross_site: bool,
    pub none: bool,
    /// No `Sec-Fetch-Site` header: `"null"` in a `cross_origin` list.
    pub absent: bool,
}

impl SecFetchSitePolicy {
    /// What a route takes when its `#[http_route]` has no `cross_origin`: a request from a page of
    /// its own origin (`same-origin`) and a request without the header (not a browser: a mobile
    /// app, a script, another service). Refused: a page of another host of the same site
    /// (`same-site`), of another site (`cross-site`), and a URL the user opened themselves
    /// (`none`: the address bar, a bookmark, a link opened from a mail client or a messenger). A
    /// route that serves a page or a file people open by a link says so in its `cross_origin`.
    pub const DEFAULT: Self = Self {
        same_origin: true,
        same_site: false,
        cross_site: false,
        none: false,
        absent: true,
    };

    /// `sec_fetch_site` is the header's value, `None` when the request has no such header. A
    /// value no browser sends (not one of the four) is not taken.
    pub fn takes(&self, sec_fetch_site: Option<&str>) -> bool {
        let sec_fetch_site = match sec_fetch_site {
            Some(value) => value.trim(),
            None => return self.absent,
        };

        if sec_fetch_site.eq_ignore_ascii_case(SAME_ORIGIN) {
            self.same_origin
        } else if sec_fetch_site.eq_ignore_ascii_case(SAME_SITE) {
            self.same_site
        } else if sec_fetch_site.eq_ignore_ascii_case(CROSS_SITE) {
            self.cross_site
        } else if sec_fetch_site.eq_ignore_ascii_case(NONE) {
            self.none
        } else {
            false
        }
    }
}

/// `Ok` when the route takes the request's `Sec-Fetch-Site`; otherwise `403`, which goes to the
/// log, so the flows the policy cuts off are seen there.
///
/// A header that is not text is not taken: no browser sends one.
pub fn check_sec_fetch_site(
    request: &HttpRequest,
    policy: SecFetchSitePolicy,
) -> Result<(), HttpFailResult> {
    let refusal = match request
        .get_headers()
        .try_get_case_insensitive_as_str(SEC_FETCH_SITE)
    {
        Ok(sec_fetch_site) if policy.takes(sec_fetch_site) => return Ok(()),
        Ok(Some(sec_fetch_site)) => format!(
            "The route does not take a request with Sec-Fetch-Site: '{}'",
            sec_fetch_site
        ),
        Ok(None) => "The route does not take a request without Sec-Fetch-Site".to_string(),
        Err(_) => "The route does not take a request whose Sec-Fetch-Site is not text".to_string(),
    };

    Err(HttpOutput::as_forbidden(Some(refusal)).into_http_fail_result(true, true))
}

#[cfg(test)]
mod tests {
    use super::SecFetchSitePolicy;

    const NOTHING: SecFetchSitePolicy = SecFetchSitePolicy {
        same_origin: false,
        same_site: false,
        cross_site: false,
        none: false,
        absent: false,
    };

    #[test]
    fn the_default_takes_its_own_origin_and_no_header() {
        let policy = SecFetchSitePolicy::DEFAULT;

        assert!(policy.takes(Some("same-origin")));
        assert!(policy.takes(None));

        assert!(!policy.takes(Some("same-site")));
        assert!(!policy.takes(Some("cross-site")));
        assert!(!policy.takes(Some("none")));
    }

    #[test]
    fn each_value_answers_to_its_own_flag() {
        let cases: [(&str, SecFetchSitePolicy); 4] = [
            (
                "same-origin",
                SecFetchSitePolicy {
                    same_origin: true,
                    ..NOTHING
                },
            ),
            (
                "same-site",
                SecFetchSitePolicy {
                    same_site: true,
                    ..NOTHING
                },
            ),
            (
                "cross-site",
                SecFetchSitePolicy {
                    cross_site: true,
                    ..NOTHING
                },
            ),
            (
                "none",
                SecFetchSitePolicy {
                    none: true,
                    ..NOTHING
                },
            ),
        ];

        for (value, policy) in cases {
            assert!(policy.takes(Some(value)), "{}", value);
            assert!(!NOTHING.takes(Some(value)), "{}", value);
            assert!(
                !policy.takes(None),
                "{}: no header is a flag of its own",
                value
            );
        }

        assert!(SecFetchSitePolicy {
            absent: true,
            ..NOTHING
        }
        .takes(None));
        assert!(!NOTHING.takes(None));
    }

    #[test]
    fn case_and_surrounding_spaces_do_not_matter() {
        let policy = SecFetchSitePolicy::DEFAULT;

        for value in [
            "Same-Origin",
            "SAME-ORIGIN",
            " same-origin ",
            "\tsame-origin",
        ] {
            assert!(policy.takes(Some(value)), "{:?}", value);
        }
    }

    #[test]
    fn a_value_no_browser_sends_is_not_taken() {
        let everything = SecFetchSitePolicy {
            same_origin: true,
            same_site: true,
            cross_site: true,
            none: true,
            absent: true,
        };

        for value in [
            "",
            "null",
            "same_origin",
            "same-origin, cross-site",
            "same-origin;q=1",
            "sameorigin",
            "same-origin-x",
        ] {
            assert!(!everything.takes(Some(value)), "{:?}", value);
        }
    }
}
