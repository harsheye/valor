
use crate::discovery::{extract_xml_tag, parse_http_url};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

pub fn set_av_transport_uri(
    control_url: &str,
    media_url: &str,
    title: &str,
    mime: &str,
    subtitle_url: Option<&str>,
) -> Result<(), String> {
    let sub_meta = subtitle_url
        .map(|s| format!(r#"<sec:CaptionInfoEx sec:type="srt">{}</sec:CaptionInfoEx>"#, escape_xml(s)))
        .unwrap_or_default();
    let didl = format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:sec="http://www.sec.co.kr/" xmlns:dlna="urn:schemas-dlna-org:metadata-1-0/"><item id="0" parentID="-1" restricted="1"><dc:title>{}</dc:title><upnp:class>object.item.videoItem</upnp:class><res protocolInfo="http-get:*:{}:*">{}</res>{}</item></DIDL-Lite>"#,
        escape_xml(title),
        escape_xml(mime),
        escape_xml(media_url),
        sub_meta
    );
    let body = format!(
        r#"<u:SetAVTransportURI xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID><CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData></u:SetAVTransportURI>"#,
        escape_xml(media_url),
        escape_xml(&didl)
    );
    soap_post(
        control_url,
        "urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI",
        &body,
    )?;
    Ok(())
}

pub fn play(control_url: &str) -> Result<(), String> {
    let body = r#"<u:Play xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID><Speed>1</Speed></u:Play>"#;
    soap_post(control_url, "urn:schemas-upnp-org:service:AVTransport:1#Play", body)?;
    Ok(())
}

pub fn pause(control_url: &str) -> Result<(), String> {
    let body = r#"<u:Pause xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID></u:Pause>"#;
    soap_post(control_url, "urn:schemas-upnp-org:service:AVTransport:1#Pause", body)?;
    Ok(())
}

pub fn stop(control_url: &str) -> Result<(), String> {
    let body = r#"<u:Stop xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID></u:Stop>"#;
    soap_post(control_url, "urn:schemas-upnp-org:service:AVTransport:1#Stop", body)?;
    Ok(())
}

pub fn seek(control_url: &str, seconds: f64) -> Result<(), String> {
    let target = format_hms(seconds);
    let body = format!(
        r#"<u:Seek xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID><Unit>REL_TIME</Unit><Target>{target}</Target></u:Seek>"#
    );
    soap_post(control_url, "urn:schemas-upnp-org:service:AVTransport:1#Seek", &body)?;
    Ok(())
}

pub fn get_position_info(control_url: &str) -> Option<(f64, f64)> {
    let body = r#"<u:GetPositionInfo xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID></u:GetPositionInfo>"#;
    let resp = soap_post(
        control_url,
        "urn:schemas-upnp-org:service:AVTransport:1#GetPositionInfo",
        body,
    )
    .ok()?;
    let rel = extract_xml_tag(&resp, "RelTime").and_then(|s| parse_hms(&s))?;
    let dur = extract_xml_tag(&resp, "TrackDuration")
        .and_then(|s| parse_hms(&s))
        .unwrap_or(0.0);
    Some((rel, dur))
}

pub fn get_transport_state(control_url: &str) -> Option<String> {
    let body = r#"<u:GetTransportInfo xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><InstanceID>0</InstanceID></u:GetTransportInfo>"#;
    let resp = soap_post(
        control_url,
        "urn:schemas-upnp-org:service:AVTransport:1#GetTransportInfo",
        body,
    )
    .ok()?;
    extract_xml_tag(&resp, "CurrentTransportState")
}

pub fn set_volume(rendering_url: &str, volume_0_100: u8) -> Result<(), String> {
    let v = volume_0_100.min(100);
    let body = format!(
        r#"<u:SetVolume xmlns:u="urn:schemas-upnp-org:service:RenderingControl:1"><InstanceID>0</InstanceID><Channel>Master</Channel><DesiredVolume>{v}</DesiredVolume></u:SetVolume>"#
    );
    soap_post(
        rendering_url,
        "urn:schemas-upnp-org:service:RenderingControl:1#SetVolume",
        &body,
    )?;
    Ok(())
}

pub fn set_mute(rendering_url: &str, muted: bool) -> Result<(), String> {
    let m = if muted { 1 } else { 0 };
    let body = format!(
        r#"<u:SetMute xmlns:u="urn:schemas-upnp-org:service:RenderingControl:1"><InstanceID>0</InstanceID><Channel>Master</Channel><DesiredMute>{m}</DesiredMute></u:SetMute>"#
    );
    soap_post(
        rendering_url,
        "urn:schemas-upnp-org:service:RenderingControl:1#SetMute",
        &body,
    )?;
    Ok(())
}

fn soap_post(control_url: &str, action: &str, inner_xml: &str) -> Result<String, String> {
    let (host, port, path) =
        parse_http_url(control_url).ok_or_else(|| format!("Invalid UPnP URL: {control_url}"))?;
    let envelope = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body>{inner_xml}</s:Body></s:Envelope>"#
    );
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|e| format!("Invalid address: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("DLNA connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPACTION: \"{action}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{envelope}",
        envelope.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("DLNA write failed: {e}"))?;
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    let txt = String::from_utf8_lossy(&resp).to_string();
    if txt.starts_with("HTTP/1.") && !txt.contains(" 200 ") {
        return Err(format!(
            "DLNA error: {}",
            txt.lines().next().unwrap_or("HTTP error")
        ));
    }
    Ok(txt)
}

pub(crate) fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn format_hms(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn parse_hms(hms: &str) -> Option<f64> {
    let mut parts = hms.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_parses_dlna_hms() {
        assert_eq!(format_hms(3725.0), "01:02:05");
        assert_eq!(parse_hms("01:02:05"), Some(3725.0));
    }
}
