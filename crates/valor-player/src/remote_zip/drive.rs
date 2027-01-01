// Only recognize Drive's own scan warning. Never submit arbitrary form actions.
use super::{origin, PreviewCancel, Result, WEB_PAGE};

pub const WARNING: &str =
    "Google Drive couldn’t scan this file for viruses. Only stream it if you trust the source.";

fn endpoint(input: &str) -> Option<url::Url> {
    let u = url::Url::parse(input).ok()?;
    (u.scheme() == "https"
        && u.host_str() == Some("drive.usercontent.google.com")
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.path() == "/download")
        .then_some(u)
}

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn file_id(input: &str) -> Option<String> {
    let u = endpoint(input)?;
    let mut ids = u.query_pairs().filter(|(k, _)| k == "id");
    let id = ids.next()?.1.into_owned();
    (valid(&id) && ids.next().is_none()).then_some(id)
}

pub(super) fn confirmation(input: &str, p: &origin::ProbeResponse) -> Option<String> {
    if p.status != 200
        || !p
            .content_type
            .as_deref()?
            .to_ascii_lowercase()
            .starts_with("text/html")
    {
        return None;
    }
    form(input, &p.final_url, std::str::from_utf8(&p.body).ok()?)
}

fn form(input: &str, final_url: &str, html: &str) -> Option<String> {
    let id = file_id(input)?;
    if file_id(final_url)? != id || !html.contains("Google Drive - Virus scan warning") {
        return None;
    }
    let fields = html.split_once(r#"<form id="download-form" action="https://drive.usercontent.google.com/download" method="get">"#)?.1.split_once("</form>")?.0;
    let value = |key: &str| {
        fields
            .split_once(&format!(r#"name="{key}" value=""#))?
            .1
            .split_once('"')
            .map(|v| v.0)
    };
    let uuid = value("uuid")?;
    if value("id")? != id
        || value("confirm")? != "t"
        || value("export")? != "download"
        || !valid(uuid)
    {
        return None;
    }
    let mut u = endpoint(input)?;
    let query: Vec<_> = u
        .query_pairs()
        .filter(|(k, _)| !matches!(k.as_ref(), "confirm" | "uuid" | "export"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    u.query_pairs_mut()
        .clear()
        .extend_pairs(query)
        .append_pair("export", "download")
        .append_pair("confirm", "t")
        .append_pair("uuid", uuid);
    Some(u.to_string())
}

// Read the warning form only. The caller must obtain consent before using its URL.
pub fn confirmed_url(input: &str, stop: &PreviewCancel) -> Result<String> {
    file_id(input).ok_or(WEB_PAGE)?;
    let p = origin::probe_range(input, "bytes=0-31", 8, false, 16384, Some(stop))?;
    confirmation(input, &p).ok_or(WEB_PAGE)
}

#[test]
fn drive_warning_stays_bound_to_original_file() {
    let input = "https://drive.usercontent.google.com/download?id=abc&authuser=0&confirm=old";
    let html = r#"Google Drive - Virus scan warning<form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input name="id" value="abc"><input name="export" value="download"><input name="confirm" value="t"><input name="uuid" value="fresh-1"></form>"#;
    assert_eq!(form(input,input,html).unwrap(),"https://drive.usercontent.google.com/download?id=abc&authuser=0&export=download&confirm=t&uuid=fresh-1");
    assert!(form(input, input, &html.replace("abc", "other")).is_none());
    assert!(form(input, input, &html.replace("google.com", "example.org")).is_none());
    assert!(form(input, &input.replace("google.com", "example.org"), html).is_none());
    assert!(form(input, input, "Sign in").is_none());
}

#[test]
#[ignore = "requires a Drive test link that returns a virus scan warning"]
fn drive_warning_live_probe() {
    let input = std::env::var("VALOR_DRIVE_TEST_URL").unwrap();
    assert_eq!(super::inspect_source(input.clone()).err(), Some(WARNING));
    let target = confirmed_url(&input, &PreviewCancel::new()).unwrap();
    assert_eq!(file_id(&target), file_id(&input));
    assert!(target.contains("confirm=t&uuid="));
}
