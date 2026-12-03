//! `cross_origin`: the values of the `Sec-Fetch-Site` request header a route takes.
//!
//! The generated `handle_request` of a `GET` / `POST` / `PUT` / `DELETE` route calls
//! `my_http_server::controllers::check_sec_fetch_site` first: with the route's `cross_origin`, or
//! `SecFetchSitePolicy::DEFAULT` (`same-origin`, no header) when it has none. `["*"]` takes any
//! request: nothing is checked. An `OPTIONS` route is not checked, and `cross_origin` on one is
//! refused.
//!
//! ```ignore
//! #[http_route(
//!     method: "GET",
//!     route: "/report",
//!     cross_origin: ["same-origin", "none", "null"],
//! )]
//! ```
//!
//! The list replaces the default, it does not add to it, so a route that takes another site's
//! requests has to list its own site's too: the list is refused otherwise, and so are an empty
//! list, an unknown value, a value listed twice and `"*"` with anything else.

use proc_macro2::TokenStream;
use types_reader::TokensObject;

use super::action_builder::ActionMethod;

/// The values of a `cross_origin` list: the four of the header, `"null"` for no header, and `"*"`
/// alone for any request.
const SAME_ORIGIN: &str = "same-origin";
const SAME_SITE: &str = "same-site";
const CROSS_SITE: &str = "cross-site";
const NONE: &str = "none";
const NULL: &str = "null";
const ANY: &str = "*";

const VALUES_HELP: &str = "The values: \"same-origin\", \"same-site\", \"cross-site\", \"none\" (the Sec-Fetch-Site header), \"null\" (no Sec-Fetch-Site header), or \"*\" alone (any request, nothing checked)";

/// A `cross_origin` list, read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CrossOrigin {
    pub same_origin: bool,
    pub same_site: bool,
    pub cross_site: bool,
    pub none: bool,
    pub absent: bool,
}

impl CrossOrigin {
    /// `["*"]`: every value of the header, no header, and a value no browser sends.
    const ANY: Self = Self {
        same_origin: true,
        same_site: true,
        cross_site: true,
        none: true,
        absent: true,
    };

    fn takes_everything(&self) -> bool {
        self.same_origin && self.same_site && self.cross_site && self.none && self.absent
    }
}

/// Why a `cross_origin` list is refused.
#[derive(Debug, PartialEq, Eq)]
pub struct CrossOriginError {
    /// The item the error is about, by its place in the list; `None` for the list as a whole.
    pub item: Option<usize>,
    pub message: String,
}

impl CrossOriginError {
    fn of_list(message: String) -> Self {
        Self {
            item: None,
            message,
        }
    }

    fn of_item(item: usize, message: String) -> Self {
        Self {
            item: Some(item),
            message,
        }
    }
}

pub fn parse_cross_origin(items: &[&str]) -> Result<CrossOrigin, CrossOriginError> {
    if items.is_empty() {
        return Err(CrossOriginError::of_list(format!(
            "An empty 'cross_origin' takes no request at all. List the ones the route takes. {}",
            VALUES_HELP
        )));
    }

    // "*": any request. It is the whole list - with anything else listed beside it, one of the two
    // was not meant.
    if let Some(index) = items.iter().position(|item| *item == ANY) {
        if items.len() > 1 {
            return Err(CrossOriginError::of_item(
                index,
                "'*' takes any request, so it is the only value of 'cross_origin'".to_string(),
            ));
        }

        return Ok(CrossOrigin::ANY);
    }

    let mut result = CrossOrigin::default();

    for (index, item) in items.iter().enumerate() {
        let flag = match *item {
            SAME_ORIGIN => &mut result.same_origin,
            SAME_SITE => &mut result.same_site,
            CROSS_SITE => &mut result.cross_site,
            NONE => &mut result.none,
            NULL => &mut result.absent,
            _ => {
                return Err(CrossOriginError::of_item(
                    index,
                    format!("Unknown 'cross_origin' value '{}'. {}", item, VALUES_HELP),
                ));
            }
        };

        if *flag {
            return Err(CrossOriginError::of_item(
                index,
                format!("'{}' is listed twice in 'cross_origin'", item),
            ));
        }

        *flag = true;
    }

    // The list replaces the default (`same-origin`, `null`), it does not add to it:
    // `["cross-site"]` alone would turn away the route's own pages. A route that takes requests
    // from farther away takes them from nearer, so the nearer ones have to be listed.
    if result.cross_site && !(result.same_site && result.same_origin) {
        return Err(CrossOriginError::of_list(format!(
            "'cross_origin' takes \"cross-site\" but not \"same-site\" and \"same-origin\". The list replaces the default, it does not add to it: a route that takes another site's requests takes its own site's too, so list them, and \"null\" for clients that are not browsers, which the default takes as well. Or \"*\" alone: any request. {}",
            VALUES_HELP
        )));
    }

    if result.same_site && !result.same_origin {
        return Err(CrossOriginError::of_list(format!(
            "'cross_origin' takes \"same-site\" but not \"same-origin\". The list replaces the default, it does not add to it: a route that takes the requests of the other hosts of its site takes those of its own host too, so list it. {}",
            VALUES_HELP
        )));
    }

    Ok(result)
}

/// The first statement of the generated `handle_request`: the `Sec-Fetch-Site` check, or nothing
/// for an `OPTIONS` route and for a route that takes every value and no header.
///
/// `cross_origin_tokens` is the `cross_origin` parameter as written, to point an error at it.
pub fn generate_sec_fetch_site_check(
    method: &ActionMethod,
    cross_origin: Option<&[&str]>,
    cross_origin_tokens: Option<&TokensObject>,
) -> Result<TokenStream, syn::Error> {
    let error_at = |item: Option<usize>, message: &str| -> syn::Error {
        let item_tokens = match (cross_origin_tokens, item) {
            (Some(tokens), Some(item)) => tokens.try_get_vec().and_then(|items| items.get(item)),
            _ => None,
        };

        match item_tokens.or(cross_origin_tokens) {
            Some(tokens) => tokens.throw_error_at_value_token(message),
            None => syn::Error::new(proc_macro2::Span::call_site(), message),
        }
    };

    if !method.checks_sec_fetch_site() {
        return match cross_origin {
            None => Ok(quote::quote!()),
            Some(_) => Err(error_at(
                None,
                "'cross_origin' is not for an OPTIONS route: the preflight is the browser's own request, sent without cookies and without a body, and it is not checked. Put 'cross_origin' on the route it is the preflight of",
            )),
        };
    }

    let Some(cross_origin) = cross_origin else {
        return Ok(quote::quote! {
            my_http_server::controllers::check_sec_fetch_site(
                &ctx.request,
                my_http_server::controllers::SecFetchSitePolicy::DEFAULT,
            )?;
        });
    };

    let cross_origin =
        parse_cross_origin(cross_origin).map_err(|err| error_at(err.item, &err.message))?;

    // Every value and no header: there is nothing to refuse.
    if cross_origin.takes_everything() {
        return Ok(quote::quote!());
    }

    let CrossOrigin {
        same_origin,
        same_site,
        cross_site,
        none,
        absent,
    } = cross_origin;

    Ok(quote::quote! {
        my_http_server::controllers::check_sec_fetch_site(
            &ctx.request,
            my_http_server::controllers::SecFetchSitePolicy {
                same_origin: #same_origin,
                same_site: #same_site,
                cross_site: #cross_site,
                none: #none,
                absent: #absent,
            },
        )?;
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_cross_origin, CrossOrigin};

    #[test]
    fn reads_every_value() {
        assert_eq!(
            parse_cross_origin(&["same-origin", "same-site", "cross-site", "none", "null"]),
            Ok(CrossOrigin {
                same_origin: true,
                same_site: true,
                cross_site: true,
                none: true,
                absent: true,
            })
        );

        assert_eq!(
            parse_cross_origin(&["null", "same-origin"]),
            Ok(CrossOrigin {
                same_origin: true,
                absent: true,
                ..Default::default()
            })
        );

        assert_eq!(
            parse_cross_origin(&["none"]),
            Ok(CrossOrigin {
                none: true,
                ..Default::default()
            })
        );

        assert_eq!(
            parse_cross_origin(&["null"]),
            Ok(CrossOrigin {
                absent: true,
                ..Default::default()
            })
        );
    }

    #[test]
    fn star_takes_any_request() {
        assert_eq!(parse_cross_origin(&["*"]), Ok(CrossOrigin::ANY));
        assert!(CrossOrigin::ANY.takes_everything());
    }

    #[test]
    fn refuses_star_with_anything_else() {
        for (list, star_at) in [
            (&["*", "null"][..], 0),
            (&["same-origin", "*"][..], 1),
            (&["*", "*"][..], 0),
            (
                &[
                    "same-origin",
                    "same-site",
                    "cross-site",
                    "none",
                    "null",
                    "*",
                ][..],
                5,
            ),
        ] {
            let err = parse_cross_origin(list).unwrap_err();
            assert_eq!(err.item, Some(star_at), "{:?}", list);
            assert!(err.message.contains("only value"), "{}", err.message);
        }
    }

    #[test]
    fn refuses_an_empty_list() {
        let err = parse_cross_origin(&[]).unwrap_err();
        assert_eq!(err.item, None);
        assert!(err.message.contains("empty"), "{}", err.message);
    }

    #[test]
    fn refuses_an_unknown_value_at_its_place() {
        for value in [
            "Same-Origin",
            "same_origin",
            "absent",
            "",
            "**",
            "any",
            "cross-origin",
        ] {
            let err = parse_cross_origin(&["same-origin", value]).unwrap_err();
            assert_eq!(err.item, Some(1), "{:?}", value);
            assert!(err.message.contains("Unknown"), "{}", err.message);
        }
    }

    #[test]
    fn refuses_a_value_listed_twice() {
        let err = parse_cross_origin(&["same-origin", "null", "same-origin"]).unwrap_err();
        assert_eq!(err.item, Some(2));
        assert!(err.message.contains("twice"), "{}", err.message);
    }

    #[test]
    fn refuses_a_farther_site_without_the_nearer_ones() {
        for list in [
            &["cross-site"][..],
            &["cross-site", "null"][..],
            &["cross-site", "same-origin"][..],
            &["cross-site", "same-site"][..],
            &["same-site"][..],
            &["same-site", "null", "none"][..],
        ] {
            let err = parse_cross_origin(list).unwrap_err();
            assert_eq!(err.item, None, "{:?}", list);
            assert!(
                err.message.contains("replaces the default"),
                "{}",
                err.message
            );
        }
    }
}
