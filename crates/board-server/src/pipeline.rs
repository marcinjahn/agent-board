//! What every request goes through, in this order and for unknown paths too: the body is read, and
//! its input is taken from the query of a GET or the JSON of a POST or PATCH; then the `Host`
//! guard; then the fixed pages; then the route table; then a 404. A request to open a session's
//! terminal is handed over before all of that, and checks the `Host` itself.

use std::net::IpAddr;
use std::sync::Arc;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, HOST, IF_NONE_MATCH};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use board_core::board::Fields;
use board_core::config::{HOST_NAMES_VARIABLE, is_host_name};
use board_core::json::to_compact_text;
use board_core::listen::is_proxy_name;
use serde_json::{Value, json};

use crate::assets;
use crate::caller::Caller;
use crate::error::{Error, chain};
use crate::handlers;
use crate::python;
use crate::routes::{Route, starting_terminal, terminal_session};
use crate::state::AppState;
use crate::terminal;

/// The largest request body that is read. The board's requests are small JSON objects.
pub(crate) const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

const JSON: &str = "application/json";
const HTML: &str = "text/html; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const SVG: &str = "image/svg+xml";
const ICO: &str = "image/x-icon";
const PNG: &str = "image/png";
const TTF: &str = "font/ttf";
const WEB_MANIFEST: &str = "application/manifest+json";

/// A reply: its status, the type of its body, the body and, for a file that is revalidated rather
/// than fetched again, its `ETag`.
struct Reply {
    status: StatusCode,
    content_type: &'static str,
    body: Vec<u8>,
    etag: Option<String>,
}

impl Reply {
    fn json(status: StatusCode, body: &Value) -> Self {
        Self {
            status,
            content_type: JSON,
            body: to_compact_text(body).into_bytes(),
            etag: None,
        }
    }

    fn error(status: StatusCode, message: &str) -> Self {
        Self::json(status, &json!({"error": message}))
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            [(CONTENT_TYPE, HeaderValue::from_static(self.content_type))],
            self.body,
        )
            .into_response();
        if let Some(etag) = self.etag.and_then(|etag| HeaderValue::from_str(&etag).ok()) {
            response.headers_mut().insert(ETAG, etag);
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        }
        response
    }
}

/// Answers every request of the board.
pub(crate) async fn handle(State(app): State<Arc<AppState>>, request: Request) -> Response {
    let (mut parts, body) = request.into_parts();
    let (method, path) = (&parts.method, parts.uri.path());
    let opened = if let Some(sid) = terminal_session(method, path) {
        Some(terminal::open(&app, &mut parts, &sid).await)
    } else if let Some(name) = starting_terminal(method, path) {
        Some(terminal::open_by_name(&app, &mut parts, &name).await)
    } else {
        None
    };
    if let Some(opened) = opened {
        return opened.unwrap_or_else(|error| failure(&parts, &error).into_response());
    }
    let reply = match respond(&app, &parts, body).await {
        Ok(reply) => reply,
        Err(error) => failure(&parts, &error),
    };
    reply.into_response()
}

/// The reply to a failed request: the one the failure carries, or for one that is the server's
/// own, a generic one after the failure is logged.
fn failure(parts: &Parts, error: &Error) -> Reply {
    if let Some((status, message)) = error.reply() {
        let mut body = json!({"error": message});
        if let Some(output) = error.output() {
            body["output"] = output.into();
        }
        if let Some(sid) = error.sid() {
            body["sid"] = sid.into();
        }
        return Reply::json(status, &body);
    }
    let (method, path) = (&parts.method, parts.uri.path());
    tracing::error!("{method} {path} failed:\n{}", chain(error));
    Reply::error(
        StatusCode::INTERNAL_SERVER_ERROR,
        &format!("the board server failed on {method} {path}; see its log"),
    )
}

async fn respond(app: &Arc<AppState>, parts: &Parts, body: Body) -> Result<Reply, Error> {
    let method = &parts.method;
    if ![Method::GET, Method::POST, Method::PATCH].contains(method) {
        return Ok(Reply::error(
            StatusCode::NOT_IMPLEMENTED,
            &format!("unsupported method {method}"),
        ));
    }
    let raw = to_bytes(body, MAX_BODY_BYTES)
        .await
        .map_err(|_| Error::bad_request("the request body could not be read"))?;
    let input = if method == Method::GET {
        query_input(parts.uri.query())
    } else {
        json_input(&parts.headers, &raw)?
    };
    check_host(&parts.headers, app)?;

    let path = parts.uri.path();
    if method == Method::GET {
        match path {
            "/" => return fixed_page(assets::PAGE, HTML),
            "/styles/tokens.css" => return fixed_page(assets::TOKENS_STYLE, CSS),
            "/styles/base.css" => return fixed_page(assets::BASE_STYLE, CSS),
            "/styles/layout.css" => return fixed_page(assets::LAYOUT_STYLE, CSS),
            "/styles/components.css" => return fixed_page(assets::COMPONENTS_STYLE, CSS),
            "/board.js" => return fixed_page(assets::PAGE_SCRIPT, JAVASCRIPT),
            "/deploy-hub.user.js" => return fixed_page(assets::USERSCRIPT, JAVASCRIPT),
            "/terminal-queue.js" => return fixed_page(assets::TERMINAL_QUEUE, JAVASCRIPT),
            "/terminal-size.js" => return fixed_page(assets::TERMINAL_SIZE, JAVASCRIPT),
            "/storage-carry-over.js" => {
                return fixed_page(assets::STORAGE_CARRY_OVER, JAVASCRIPT);
            }
            "/page-layout.js" => return fixed_page(assets::PAGE_LAYOUT, JAVASCRIPT),
            "/session-follow.js" => return fixed_page(assets::SESSION_FOLLOW, JAVASCRIPT),
            "/session-starting.js" => return fixed_page(assets::SESSION_STARTING, JAVASCRIPT),
            "/item-rules.js" => return fixed_page(assets::ITEM_RULES, JAVASCRIPT),
            "/session-state.js" => return fixed_page(assets::SESSION_STATE, JAVASCRIPT),
            "/mirrored-items.js" => return fixed_page(assets::MIRRORED_ITEMS, JAVASCRIPT),
            "/notification-rules.js" => {
                return fixed_page(assets::NOTIFICATION_RULES, JAVASCRIPT);
            }
            "/push-rules.js" => return fixed_page(assets::PUSH_RULES, JAVASCRIPT),
            "/list-update.js" => return fixed_page(assets::LIST_UPDATE, JAVASCRIPT),
            "/image-attach.js" => return fixed_page(assets::IMAGE_ATTACH, JAVASCRIPT),
            "/views.js" => return fixed_page(assets::VIEWS, JAVASCRIPT),
            "/initiative-section.js" => {
                return fixed_page(assets::INITIATIVE_SECTION, JAVASCRIPT);
            }
            "/service-worker.js" => return fixed_page(assets::SERVICE_WORKER, JAVASCRIPT),
            "/manifest.webmanifest" => return fixed_page(assets::MANIFEST, WEB_MANIFEST),
            "/favicon.svg" => return fixed_page(assets::FAVICON, SVG),
            "/favicon-badge.svg" => return fixed_page(assets::FAVICON_BADGE, SVG),
            "/favicon.ico" => return fixed_page(assets::FAVICON_ICO, ICO),
            "/apple-touch-icon.png" => return fixed_page(assets::APPLE_TOUCH_ICON, PNG),
            "/xterm.js" => return vendored_file(parts, assets::TERMINAL_SCRIPT, JAVASCRIPT),
            "/xterm.css" => return vendored_file(parts, assets::TERMINAL_STYLE, CSS),
            "/symbols.ttf" => return vendored_file(parts, assets::SYMBOLS_FONT, TTF),
            "/api/qr" => return qr_code(app, &input),
            "/health" => {
                return Ok(Reply::json(
                    StatusCode::OK,
                    // The name from before the board was renamed stays: a binary from before the
                    // rename and one from after it have to recognise each other's server.
                    &json!({"service": "session-board"}),
                ));
            }
            _ => {
                if let Some(module) = path.strip_prefix("/views/").and_then(assets::view_module) {
                    return Ok(page(JAVASCRIPT, module.into_owned()));
                }
            }
        }
    }
    let route = Route::parse(method, path).ok_or_else(|| unknown_path(parts))?;
    let caller = Caller::of(parts, app.config.port);
    let value = route
        .serve(Arc::clone(app), input, &parts.headers, caller)
        .await?;
    Ok(Reply::json(StatusCode::OK, &value))
}

/// The refusal of a request for a path that is nothing the board serves.
pub(crate) fn unknown_path(parts: &Parts) -> Error {
    nothing_at(&parts.method, parts.uri.path())
}

/// [`unknown_path`] for code that has the method and the path but not the request.
pub(crate) fn nothing_at(method: &Method, path: &str) -> Error {
    Error::not_found(format!("nothing at {method} {path}"))
}

/// The peer's address as the event log writes it: an IPv4 address mapped into IPv6 as IPv4.
pub(crate) fn remote_text(remote: IpAddr) -> String {
    remote.to_canonical().to_string()
}

fn qr_code(app: &AppState, input: &Fields) -> Result<Reply, Error> {
    let address = input.get("address").and_then(Value::as_str);
    Ok(Reply {
        status: StatusCode::OK,
        content_type: SVG,
        body: handlers::qr::svg(app, address)?.into_bytes(),
        etag: None,
    })
}

fn fixed_page(name: &'static str, content_type: &'static str) -> Result<Reply, Error> {
    Ok(page(content_type, assets::get(name)?.data.into_owned()))
}

/// A file that is fetched again every time.
fn page(content_type: &'static str, body: Vec<u8>) -> Reply {
    Reply {
        status: StatusCode::OK,
        content_type,
        body,
        etag: None,
    }
}

/// A vendored file. It is never replaced without a new build, but a device keeps no copy it has not
/// asked about: the reply carries a strong `ETag` of the file's content and `Cache-Control:
/// no-cache`, and a request that already holds that content gets an empty 304.
fn vendored_file(
    parts: &Parts,
    name: &'static str,
    content_type: &'static str,
) -> Result<Reply, Error> {
    let asset = assets::get(name)?;
    let etag = etag_of(&asset.sha256);
    let held = parts
        .headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .any(|value| matches_etag(value, &etag));
    Ok(Reply {
        status: if held {
            StatusCode::NOT_MODIFIED
        } else {
            StatusCode::OK
        },
        content_type,
        body: if held {
            Vec::new()
        } else {
            asset.data.into_owned()
        },
        etag: Some(etag),
    })
}

fn etag_of(sha256: &[u8]) -> String {
    let digits =
        |byte: u8| [byte >> 4, byte & 0xf].map(|nibble| char::from_digit(nibble.into(), 16));
    let hex: String = sha256
        .iter()
        .flat_map(|&byte| digits(byte))
        .flatten()
        .collect();
    format!("\"{hex}\"")
}

/// Whether an `If-None-Match` value names `etag`: `*`, or a list of entity tags among which one is
/// `etag` (compared weakly, as the header is defined).
fn matches_etag(value: &HeaderValue, etag: &str) -> bool {
    value.to_str().is_ok_and(|list| {
        list.split(',').map(str::trim).any(|candidate| {
            candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == etag
        })
    })
}

/// The input of a GET: its query as `parse_qsl` reads it. Percent-escapes and `+` are decoded,
/// a field without a value is dropped, and of a field that comes twice the last one is kept.
fn query_input(query: Option<&str>) -> Fields {
    form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| (name.into_owned(), Value::String(value.into_owned())))
        .collect()
}

/// The input of a POST or PATCH: its body, which must be a JSON object, and which is `{}` when
/// there is none. Requiring JSON keeps other web pages from writing here: a browser asks
/// permission (a CORS preflight, which is never granted) before sending this content type
/// cross-site.
fn json_input(headers: &HeaderMap, raw: &Bytes) -> Result<Fields, Error> {
    let sent = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(python::strip);
    if sent != Some(JSON) {
        return Err(Error::rejected(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send application/json",
        ));
    }
    if raw.is_empty() {
        return Ok(Fields::new());
    }
    match serde_json::from_slice(raw) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => Err(Error::bad_request("the body must be a JSON object")),
        Err(_) => Err(Error::bad_request("the body is not valid JSON")),
    }
}

/// A page on another site can reach this port under its own host name (DNS rebinding), so only
/// the loopback names of this machine and the addresses and host names the configuration lists
/// are served.
pub(crate) fn check_host(headers: &HeaderMap, app: &AppState) -> Result<(), Error> {
    let config = &app.config;
    let host = headers.get(HOST).map(HeaderValue::as_bytes);
    if host.is_some_and(|host| config.listen.accepts_host(host, config.port)) {
        return Ok(());
    }
    if let Some(name) = host
        .and_then(|host| admissible_name(host, config.port))
        .and_then(|name| app.refused_names.note(name))
    {
        tracing::warn!(
            "refused a request to the host name {name}; if this name is yours, add it to \
             {HOST_NAMES_VARIABLE} and restart the board"
        );
    }
    Err(Error::rejected(
        StatusCode::FORBIDDEN,
        "open the board at http://127.0.0.1",
    ))
}

/// The name in a refused `Host` value, if it is one to list as a host name.
fn admissible_name(host: &[u8], port: u16) -> Option<&str> {
    let host = std::str::from_utf8(host).ok()?;
    let name = match host.rsplit_once(':') {
        Some((name, host_port)) => (host_port == port.to_string()).then_some(name)?,
        None => host,
    };
    // An address belongs with the listen addresses, and `localhost` is accepted as it is.
    (is_host_name(name) && is_proxy_name(name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    #[test]
    fn a_query_is_read_as_parse_qsl_reads_it() {
        let input = query_input(Some(
            "url=a%20b+c&url=last&gap=&alone&=x&s=%E2%82%AC&bad=%zz",
        ));
        let pairs: Vec<_> = input
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str().unwrap_or_default()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("url", "last"),
                ("", "x"),
                ("s", "\u{20ac}"),
                ("bad", "%zz")
            ]
        );
        assert!(query_input(None).is_empty());
    }

    #[test]
    fn the_content_type_is_matched_before_its_parameters() {
        let with = |value: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(value));
            json_input(&headers, &Bytes::from_static(b"{}"))
        };
        assert!(with("application/json").is_ok());
        assert!(with(" application/json ; charset=utf-8").is_ok());
        assert!(with("Application/JSON").is_err());
        assert!(with("text/plain").is_err());
        assert!(json_input(&HeaderMap::new(), &Bytes::new()).is_err());
    }

    fn parts() -> Parts {
        Request::new(Body::empty()).into_parts().0
    }

    #[test]
    fn a_failure_with_output_answers_it_after_the_message() {
        let error = Error::from(crate::start::StartFailure::Ended {
            exit_code: 0,
            output: "bye\n".to_owned(),
        });

        let reply = failure(&parts(), &error);

        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            reply.body,
            br#"{"error": "the session ended at once with exit status 0", "output": "bye\n"}"#
        );
    }

    #[test]
    fn a_registered_session_is_answered_with_its_sid() {
        let error = Error::Registered {
            sid: "s".to_owned(),
        };

        let reply = failure(&parts(), &error);

        assert_eq!(reply.status, StatusCode::CONFLICT);
        assert_eq!(
            reply.body,
            br#"{"error": "this session has registered", "sid": "s"}"#
        );
    }

    #[test]
    fn a_failure_without_output_answers_the_message_alone() {
        let reply = failure(&parts(), &Error::conflict("no"));

        assert_eq!(reply.status, StatusCode::CONFLICT);
        assert_eq!(reply.body, br#"{"error": "no"}"#);
    }

    #[test]
    fn a_remote_address_is_written_in_canonical_form() {
        assert_eq!(
            remote_text(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))),
            "192.168.1.20"
        );
        assert_eq!(remote_text(IpAddr::V6(Ipv6Addr::LOCALHOST)), "::1");
        assert_eq!(
            remote_text(IpAddr::V6(Ipv4Addr::new(192, 168, 1, 20).to_ipv6_mapped())),
            "192.168.1.20"
        );
        assert_eq!(remote_text("2001:db8::1".parse().unwrap()), "2001:db8::1");
    }
}
