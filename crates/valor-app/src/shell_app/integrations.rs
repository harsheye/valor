//! Read-only service checks. Each worker receives just its own credential.
use super::{trakt_client_id, url_encode_query, VALOR_USER_AGENT};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use valor_ui::shell::ApiConnectionStatus as Status;

#[derive(Debug)]
pub(super) struct RejectedTraktSession;

pub(super) type CheckResult = Result<Status, RejectedTraktSession>;

pub(super) fn check(service: &str, credential: &str) -> CheckResult {
    let key = credential.trim();
    if key.is_empty() && !matches!(service, "introdb" | "theintrodb") {
        return Ok(Status::Invalid("Open Connect and enter your credentials.".into()));
    }
    let agent = https_agent();
    check_with_agent(service, key, agent)
}

pub(super) fn https_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(VALOR_USER_AGENT)
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into()
}

fn check_with_agent(service: &str, key: &str, agent: ureq::Agent) -> CheckResult {
    let request = match service {
        "tmdb" if key.contains('.') => agent
            .get("https://api.themoviedb.org/3/configuration")
            .header("Authorization", format!("Bearer {key}")),
        "tmdb" => agent.get(format!(
            "https://api.themoviedb.org/3/configuration?api_key={}",
            url_encode_query(key)
        )),
        "omdb" => agent.get(format!(
            "https://www.omdbapi.com/?apikey={}&t=Inception",
            url_encode_query(key)
        )),
        "opensubtitles" => agent
            .get("https://api.opensubtitles.com/api/v1/infos/languages")
            .header("Api-Key", key),
        "trakt" => agent
            .get("https://api.trakt.tv/users/me")
            .header("Authorization", format!("Bearer {key}"))
            .header("trakt-api-version", "2")
            .header("trakt-api-key", trakt_client_id()),
        "introdb" => {
            agent.get("https://api.introdb.app/segments?imdb_id=tt0903747&season=1&episode=1")
        }
        "theintrodb" => {
            agent.get("https://api.theintrodb.org/v4/media?tvdb_id=71663&season=1&episode=1")
        }
        _ => return Ok(Status::Invalid("Unsupported connection check.".into())),
    };
    // Never echo a provider error, request URL or header containing a key.
    let Ok(mut response) = request.header("Accept", "application/json").call() else {
        return Ok(Status::Unreachable(
            "Could not reach the service. Check your connection and retry.".into(),
        ));
    };
    let code = response.status().as_u16();
    let data = response
        .body_mut()
        .with_config()
        .limit(1_000_000)
        .read_to_vec()
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null);
    check_result(service, code, &data)
}

fn check_result(service: &str, code: u16, data: &Value) -> CheckResult {
    // A forbidden resource or a proxy error does not invalidate an OAuth session.
    if service == "trakt" && code == 401 {
        return Err(RejectedTraktSession);
    }
    Ok(classify(service, code, data))
}

fn classify(service: &str, code: u16, data: &Value) -> Status {
    if code == 429 {
        return Status::Unreachable("Request limit reached. Try again later.".into());
    }
    if code >= 500 || code == 408 {
        return Status::Unreachable(format!("Service returned HTTP {code}. Try again later."));
    }
    if matches!(code, 401 | 403) || data["success"] == false || data["Response"] == "False" {
        return Status::Invalid(
            match service {
                "trakt" => "Access denied. Check your Trakt account permissions.",
                "introdb" | "theintrodb" => "Service declined the request. Try again later.",
                _ => "Request rejected. Select the service to review your key and account access.",
            }
            .into(),
        );
    }
    let valid = match service {
        "tmdb" => data["images"].is_object(),
        "omdb" => data["Response"] == "True" && data["imdbID"].is_string(),
        "opensubtitles" => data["data"].is_array(),
        "trakt" => data["username"].is_string(),
        "introdb" => data["imdb_id"] == "tt0903747",
        "theintrodb" => data["tvdb_id"] == 71663,
        _ => false,
    };
    if (200..300).contains(&code) && valid {
        Status::Active
    } else {
        Status::Unreachable(format!(
            "Unexpected response (HTTP {code}). Try again later."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_trakt_unauthorized_disconnects_the_session() {
        assert!(check_result("trakt", 401, &Value::Null).is_err());
        for code in [200, 403, 408, 429, 500, 503] {
            assert!(check_result("trakt", code, &json!({"success": false})).is_ok());
        }
        assert!(check_result("tmdb", 401, &Value::Null).is_ok());
    }

    #[test]
    fn status_requires_a_successful_provider_response() {
        for (id, body) in [
            ("tmdb", json!({"images": {}})),
            ("omdb", json!({"Response":"True","imdbID":"tt1375666"})),
            ("trakt", json!({"username":"viewer"})),
            ("opensubtitles", json!({"data":[]})),
            ("introdb", json!({"imdb_id":"tt0903747"})),
            ("theintrodb", json!({"tvdb_id":71663})),
        ] {
            assert!(matches!(classify(id, 200, &body), Status::Active));
            assert!(matches!(classify(id, 401, &body), Status::Invalid(_)));
            assert!(matches!(classify(id, 503, &body), Status::Unreachable(_)));
            assert!(!matches!(classify(id, 200, &Value::Null), Status::Active));
        }
        assert!(matches!(
            classify("tmdb", 200, &json!({"success":false})),
            Status::Invalid(_)
        ));
        assert!(matches!(
            classify("omdb", 200, &json!({"Response":"False"})),
            Status::Invalid(_)
        ));
    }

    #[test]
    #[ignore = "requires live timestamp services"]
    fn public_timestamp_services() {
        for id in ["introdb", "theintrodb"] {
            assert!(matches!(check(id, ""), Ok(Status::Active)), "{id}");
        }
    }
}
