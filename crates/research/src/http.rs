//! One GET path for every backend, so failures read the same everywhere.

use reqwest::{Client, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::text::{collapse_ws, strip_markup};

/// No backend is asked for more than this many records in one request.
pub(crate) const MAX_RESULTS: usize = 50;

pub(crate) struct Response {
    pub status: StatusCode,
    pub body: String,
}

impl Response {
    /// The body of a 2xx answer; otherwise the status and the start of the body.
    pub(crate) fn success(self) -> Result<String, String> {
        if self.status.is_success() { Ok(self.body) } else { Err(self.failure(&strip_markup(&self.body))) }
    }

    pub(crate) fn failure(&self, detail: &str) -> String {
        let excerpt: String = collapse_ws(detail).chars().take(200).collect();
        if excerpt.is_empty() { format!("HTTP {}", self.status) } else { format!("HTTP {}: {excerpt}", self.status) }
    }
}

/// Sends a GET. An `Err` is a transport failure and never contains the URL,
/// which carries the query and may carry a contact address.
pub(crate) async fn get(
    http: &Client,
    url: &str,
    params: &[(&str, String)],
    bearer: Option<&str>,
) -> Result<Response, String> {
    let url = Url::parse_with_params(url, params).map_err(|e| format!("invalid URL: {e}"))?;
    let mut request = http.get(url);
    if let Some(token) = bearer {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.map_err(describe)?;
    let status = response.status();
    Ok(Response { status, body: response.text().await.map_err(describe)? })
}

/// GETs a JSON document. OpenAlex and Crossref both answer 400 to the whole
/// request when a single `select` field is unknown or retired, so a 400 is
/// retried once without `select` instead of losing the backend.
pub(crate) async fn get_json(
    http: &Client,
    url: &str,
    params: &[(&str, String)],
    bearer: Option<&str>,
) -> Result<Value, String> {
    let mut response = get(http, url, params, bearer).await?;
    if response.status == StatusCode::BAD_REQUEST {
        tracing::warn!(url, status = %response.status, "request rejected; retrying without select");
        let unselected: Vec<_> = params.iter().filter(|(name, _)| *name != "select").cloned().collect();
        response = get(http, url, &unselected, bearer).await?;
    }
    serde_json::from_str(&response.success()?).map_err(|e| format!("invalid JSON: {e}"))
}

/// The records under `pointer`. One malformed record is skipped, not fatal;
/// a page where none parses is reported, since that means the schema moved.
pub(crate) fn records<T: DeserializeOwned>(mut page: Value, pointer: &str) -> Result<Vec<T>, String> {
    let Some(Value::Array(items)) = page.pointer_mut(pointer).map(Value::take) else {
        return Err(format!("unexpected response: no list at {pointer}"));
    };
    let total = items.len();
    let mut last_error = None;
    let parsed: Vec<T> = items
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).map_err(|e| last_error = Some(e)).ok())
        .collect();
    match last_error {
        Some(e) if parsed.is_empty() => Err(format!("unexpected record shape: {e}")),
        Some(e) => {
            tracing::warn!(skipped = total - parsed.len(), total, error = %e, "skipped malformed records");
            Ok(parsed)
        }
        None => Ok(parsed),
    }
}

fn describe(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "request timed out".to_owned()
    } else if error.is_connect() {
        "could not connect".to_owned()
    } else {
        error.without_url().to_string()
    }
}
