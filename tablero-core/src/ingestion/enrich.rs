use chrono::Utc;
use url::Url;

use crate::event::{DeviceType, EventType, ProcessedEvent, RawEvent};

/// Known referrer sources and their medium classification.
fn classify_referrer(referrer_host: &str) -> (Option<String>, Option<String>) {
    let host = referrer_host.strip_prefix("www.").unwrap_or(referrer_host);

    let (source, medium) = match host {
        h if h.contains("google.") || h == "google.com" => ("Google", "search"),
        h if h.contains("bing.") || h == "bing.com" => ("Bing", "search"),
        h if h.contains("duckduckgo.") || h == "duckduckgo.com" => ("DuckDuckGo", "search"),
        h if h.contains("yahoo.") || h == "yahoo.com" => ("Yahoo", "search"),
        h if h.contains("yandex.") => ("Yandex", "search"),
        h if h.contains("baidu.") || h == "baidu.com" => ("Baidu", "search"),
        "t.co" | "twitter.com" | "x.com" => ("Twitter", "social"),
        h if h.contains("facebook.") || h == "facebook.com" || h == "fb.com" => {
            ("Facebook", "social")
        }
        h if h.contains("instagram.") || h == "instagram.com" => ("Instagram", "social"),
        h if h.contains("linkedin.") || h == "linkedin.com" => ("LinkedIn", "social"),
        h if h.contains("reddit.") || h == "reddit.com" => ("Reddit", "social"),
        h if h.contains("youtube.") || h == "youtube.com" || h == "youtu.be" => {
            ("YouTube", "social")
        }
        "github.com" => ("GitHub", "social"),
        h if h.contains("tiktok.") || h == "tiktok.com" => ("TikTok", "social"),
        h if h.contains("pinterest.") || h == "pinterest.com" => ("Pinterest", "social"),
        _ => return (Some(host.to_owned()), Some("referral".to_owned())),
    };

    (Some(source.to_owned()), Some(medium.to_owned()))
}

/// Extract UTM parameters from a URL's query string.
struct UtmParams {
    source: Option<String>,
    medium: Option<String>,
    campaign: Option<String>,
    term: Option<String>,
    content: Option<String>,
}

fn extract_utm_params(url: &Url) -> UtmParams {
    let mut params = UtmParams {
        source: None,
        medium: None,
        campaign: None,
        term: None,
        content: None,
    };

    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "utm_source" => params.source = Some(value.into_owned()),
            "utm_medium" => params.medium = Some(value.into_owned()),
            "utm_campaign" => params.campaign = Some(value.into_owned()),
            "utm_term" => params.term = Some(value.into_owned()),
            "utm_content" => params.content = Some(value.into_owned()),
            _ => {}
        }
    }

    params
}

/// Strip non-UTM query parameters from a URL path, returning only the path.
/// If `strip_query_params` is false, return the full path+query.
fn clean_url_path(url: &Url, strip_query_params: bool) -> String {
    if strip_query_params {
        url.path().to_owned()
    } else {
        let path = url.path().to_owned();
        match url.query() {
            Some(q) => format!("{path}?{q}"),
            None => path,
        }
    }
}

/// Parse a user-agent string into browser/OS information using woothee.
struct UaInfo {
    browser: Option<String>,
    browser_version: Option<String>,
    os: Option<String>,
    os_version: Option<String>,
}

fn parse_user_agent(user_agent: &str) -> UaInfo {
    let parser = woothee::parser::Parser::new();
    match parser.parse(user_agent) {
        Some(result) => UaInfo {
            browser: if result.name == woothee::woothee::VALUE_UNKNOWN {
                None
            } else {
                Some(result.name.to_owned())
            },
            browser_version: if result.version == woothee::woothee::VALUE_UNKNOWN {
                None
            } else {
                Some(result.version.to_owned())
            },
            os: if result.os == woothee::woothee::VALUE_UNKNOWN {
                None
            } else {
                Some(result.os.to_owned())
            },
            os_version: if result.os_version == woothee::woothee::VALUE_UNKNOWN {
                None
            } else {
                Some(result.os_version.into_owned())
            },
        },
        None => UaInfo {
            browser: None,
            browser_version: None,
            os: None,
            os_version: None,
        },
    }
}

/// Enrich a raw event into a fully processed event ready for storage.
///
/// Performs:
/// - URL parsing and path extraction
/// - UTM parameter extraction
/// - Referrer classification (source + medium)
/// - Device type detection from screen width
/// - User-Agent parsing via woothee
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn enrich_event(
    raw: &RawEvent,
    site_id: i64,
    visitor_hash: String,
    session_hash: String,
    user_agent: &str,
    country_code: Option<String>,
    strip_query_params: bool,
) -> ProcessedEvent {
    let parsed_url = Url::parse(&raw.url).ok();

    let url_path = parsed_url.as_ref().map_or_else(
        || raw.url.clone(),
        |u| clean_url_path(u, strip_query_params),
    );

    let url_host = parsed_url
        .as_ref()
        .and_then(|u| u.host_str().map(ToOwned::to_owned))
        .unwrap_or_default();

    let utm = parsed_url
        .as_ref()
        .map(extract_utm_params)
        .unwrap_or(UtmParams {
            source: None,
            medium: None,
            campaign: None,
            term: None,
            content: None,
        });

    // Classify referrer
    let (referrer_source, referrer_medium) = raw
        .referrer
        .as_ref()
        .filter(|r| !r.is_empty())
        .and_then(|r| Url::parse(r).ok())
        .and_then(|u| u.host_str().map(ToOwned::to_owned))
        .map_or((None, None), |host| classify_referrer(&host));

    let device_type = DeviceType::from_screen_width(raw.screen_width);

    let ua_info = parse_user_agent(user_agent);

    let event_type =
        EventType::from_str_value(&raw.event_type).unwrap_or(EventType::Pageview) as i8;

    ProcessedEvent {
        site_id,
        event_type,
        visitor_hash,
        session_hash,
        timestamp: Utc::now(),
        url_path,
        url_host,
        referrer_source,
        referrer_medium,
        utm_source: utm.source,
        utm_medium: utm.medium,
        utm_campaign: utm.campaign,
        utm_term: utm.term,
        utm_content: utm.content,
        country_code,
        browser: ua_info.browser,
        browser_version: ua_info.browser_version,
        os: ua_info.os,
        os_version: ua_info.os_version,
        device_type: device_type as i8,
        screen_width: raw
            .screen_width
            .map(|w| i16::try_from(w).unwrap_or(i16::MAX)),
        goal_name: raw.goal_name.clone(),
        props: raw.props.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_raw(url: &str) -> RawEvent {
        RawEvent {
            event_type: "pageview".to_owned(),
            url: url.to_owned(),
            referrer: None,
            screen_width: None,
            goal_name: None,
            props: None,
        }
    }

    #[test]
    fn extract_utm_params_from_url() {
        let url = Url::parse(
            "https://example.com/page?utm_source=google&utm_medium=cpc&utm_campaign=spring",
        )
        .unwrap();
        let utm = extract_utm_params(&url);
        assert_eq!(utm.source.as_deref(), Some("google"));
        assert_eq!(utm.medium.as_deref(), Some("cpc"));
        assert_eq!(utm.campaign.as_deref(), Some("spring"));
        assert!(utm.term.is_none());
        assert!(utm.content.is_none());
    }

    #[test]
    fn classify_google_as_search() {
        let (source, medium) = classify_referrer("www.google.com");
        assert_eq!(source.as_deref(), Some("Google"));
        assert_eq!(medium.as_deref(), Some("search"));
    }

    #[test]
    fn classify_twitter_as_social() {
        let (source, medium) = classify_referrer("t.co");
        assert_eq!(source.as_deref(), Some("Twitter"));
        assert_eq!(medium.as_deref(), Some("social"));
    }

    #[test]
    fn classify_x_as_social() {
        let (source, medium) = classify_referrer("x.com");
        assert_eq!(source.as_deref(), Some("Twitter"));
        assert_eq!(medium.as_deref(), Some("social"));
    }

    #[test]
    fn classify_unknown_as_referral() {
        let (source, medium) = classify_referrer("blog.random.io");
        assert_eq!(source.as_deref(), Some("blog.random.io"));
        assert_eq!(medium.as_deref(), Some("referral"));
    }

    #[test]
    fn device_type_mobile() {
        assert_eq!(DeviceType::from_screen_width(Some(375)), DeviceType::Mobile);
    }

    #[test]
    fn device_type_tablet() {
        assert_eq!(DeviceType::from_screen_width(Some(768)), DeviceType::Tablet);
        assert_eq!(
            DeviceType::from_screen_width(Some(1024)),
            DeviceType::Tablet
        );
    }

    #[test]
    fn device_type_desktop() {
        assert_eq!(
            DeviceType::from_screen_width(Some(1920)),
            DeviceType::Desktop
        );
    }

    #[test]
    fn device_type_unknown_when_none() {
        assert_eq!(DeviceType::from_screen_width(None), DeviceType::Unknown);
    }

    #[test]
    fn enrich_strips_query_params() {
        let raw = make_raw("https://example.com/page?secret=123&utm_source=test");
        let event = enrich_event(&raw, 1, "vh".into(), "sh".into(), "", None, true);
        assert_eq!(event.url_path, "/page");
        assert_eq!(event.utm_source.as_deref(), Some("test"));
    }

    #[test]
    fn enrich_keeps_query_params() {
        let raw = make_raw("https://example.com/page?foo=bar");
        let event = enrich_event(&raw, 1, "vh".into(), "sh".into(), "", None, false);
        assert_eq!(event.url_path, "/page?foo=bar");
    }

    #[test]
    fn enrich_classifies_referrer() {
        let mut raw = make_raw("https://example.com/");
        raw.referrer = Some("https://www.google.com/search?q=test".to_owned());
        let event = enrich_event(&raw, 1, "vh".into(), "sh".into(), "", None, true);
        assert_eq!(event.referrer_source.as_deref(), Some("Google"));
        assert_eq!(event.referrer_medium.as_deref(), Some("search"));
    }

    #[test]
    fn enrich_parses_user_agent() {
        let ua = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
        let raw = make_raw("https://example.com/");
        let event = enrich_event(&raw, 1, "vh".into(), "sh".into(), ua, None, true);
        assert!(event.browser.is_some());
        assert!(event.os.is_some());
    }
}
