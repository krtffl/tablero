use std::collections::HashMap;
use std::hash::BuildHasher;

use url::Url;

use crate::error::TableroError;
use crate::event::{EventType, RawEvent};

/// Validate a raw event from the tracking snippet.
///
/// Checks that:
/// 1. The event type is `"pageview"` or `"goal"`.
/// 2. The URL is well-formed.
/// 3. The URL host matches a registered site domain.
///
/// Returns the `site_id` on success.
///
/// # Errors
///
/// Returns [`TableroError::InvalidEvent`] if the event fails validation,
/// or [`TableroError::SiteNotFound`] if the domain is not registered.
pub fn validate_event<S: BuildHasher>(
    event: &RawEvent,
    registered_domains: &HashMap<String, i64, S>,
) -> Result<i64, TableroError> {
    // 1. Validate event type
    if EventType::from_str_value(&event.event_type).is_none() {
        return Err(TableroError::InvalidEvent {
            reason: format!("unknown event type: {}", event.event_type),
        });
    }

    // 2. Validate and parse URL
    let parsed_url = Url::parse(&event.url).map_err(|e| TableroError::InvalidEvent {
        reason: format!("invalid URL: {e}"),
    })?;

    let host = parsed_url
        .host_str()
        .ok_or_else(|| TableroError::InvalidEvent {
            reason: "URL has no host".to_owned(),
        })?;

    // 3. Look up site by domain (strip www. prefix for matching)
    let domain = host.strip_prefix("www.").unwrap_or(host);

    let site_id =
        registered_domains
            .get(domain)
            .copied()
            .ok_or_else(|| TableroError::SiteNotFound {
                domain: domain.to_owned(),
            })?;

    // 4. If goal event, goal_name must be present
    if event.event_type == "goal" && event.goal_name.as_ref().is_none_or(String::is_empty) {
        return Err(TableroError::InvalidEvent {
            reason: "goal event requires a goal name".to_owned(),
        });
    }

    Ok(site_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_domains() -> HashMap<String, i64> {
        let mut m = HashMap::new();
        m.insert("example.com".to_owned(), 1);
        m.insert("mysite.org".to_owned(), 2);
        m
    }

    fn make_raw_event(event_type: &str, url: &str) -> RawEvent {
        RawEvent {
            event_type: event_type.to_owned(),
            url: url.to_owned(),
            referrer: None,
            screen_width: None,
            goal_name: None,
            props: None,
        }
    }

    #[test]
    fn valid_pageview() {
        let domains = make_domains();
        let event = make_raw_event("pageview", "https://example.com/about");
        let site_id = validate_event(&event, &domains).unwrap();
        assert_eq!(site_id, 1);
    }

    #[test]
    fn valid_pageview_with_www() {
        let domains = make_domains();
        let event = make_raw_event("pageview", "https://www.example.com/about");
        let site_id = validate_event(&event, &domains).unwrap();
        assert_eq!(site_id, 1);
    }

    #[test]
    fn unknown_event_type() {
        let domains = make_domains();
        let event = make_raw_event("click", "https://example.com/");
        let result = validate_event(&event, &domains);
        assert!(matches!(result, Err(TableroError::InvalidEvent { .. })));
    }

    #[test]
    fn invalid_url() {
        let domains = make_domains();
        let event = make_raw_event("pageview", "not-a-url");
        let result = validate_event(&event, &domains);
        assert!(matches!(result, Err(TableroError::InvalidEvent { .. })));
    }

    #[test]
    fn unregistered_domain() {
        let domains = make_domains();
        let event = make_raw_event("pageview", "https://unknown.com/page");
        let result = validate_event(&event, &domains);
        assert!(matches!(result, Err(TableroError::SiteNotFound { .. })));
    }

    #[test]
    fn goal_event_requires_name() {
        let domains = make_domains();
        let event = make_raw_event("goal", "https://example.com/");
        let result = validate_event(&event, &domains);
        assert!(matches!(result, Err(TableroError::InvalidEvent { .. })));
    }

    #[test]
    fn valid_goal_event() {
        let domains = make_domains();
        let mut event = make_raw_event("goal", "https://example.com/pricing");
        event.goal_name = Some("signup".to_owned());
        let site_id = validate_event(&event, &domains).unwrap();
        assert_eq!(site_id, 1);
    }
}
