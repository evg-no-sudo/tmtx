// SPDX-License-Identifier: GPL-3.0-or-later
use matrix_sdk::ruma::exports::serde_json::{self, Value, json};

// Element Call refreshes a delayed empty membership event. A short link loss
// plus DHCP and a retry can exhaust its 18 s lease before media reconnects.
// Only extend this device's crash cleanup. Explicit hangup still fires it now.
const GRACE_MS: u64 = 45_000;

#[derive(Default)]
pub(super) struct DelayedLeave {
    pending: Option<(String, String)>,
    use_widget_delay: bool,
}

impl DelayedLeave {
    pub(super) fn request(
        &mut self,
        v: &mut Value,
        original: &str,
        member: &str,
    ) -> Option<String> {
        if self.use_widget_delay
            || self.pending.is_some()
            || v["api"] != "fromWidget"
            || v["action"] != "send_event"
            || v.get("response").is_some()
        {
            return None;
        }
        let data = &v["data"];
        let key = data["state_key"].as_str()?;
        if !matches!(
            data["type"].as_str()?,
            "org.matrix.msc3401.call.member" | "m.call.member"
        ) || !(key == member || key.strip_prefix('_') == Some(member))
            || !data["content"].as_object()?.is_empty()
            || !(1..GRACE_MS).contains(&data["delay"].as_u64()?)
        {
            return None;
        }
        self.pending = Some((v["requestId"].as_str()?.to_owned(), original.to_owned()));
        v["data"]["delay"] = json!(GRACE_MS);
        Some(v.to_string())
    }

    // Only retry a definitive rejection. A lost HTTP response may already
    // have scheduled the leave, so a blind retry could disconnect a live call.
    pub(super) fn retry(&mut self, response: &str) -> Option<String> {
        let (id, _) = self.pending.as_ref()?;
        let v: Value = serde_json::from_str(response).ok()?;
        if v["api"] != "fromWidget"
            || v["action"] != "send_event"
            || v["requestId"].as_str()? != id
            || v.get("response").is_none()
        {
            return None;
        }
        let (_, original) = self.pending.take()?;
        let error = &v["response"]["error"]["matrix_api_error"];
        if error["http_status"] == 400 {
            self.use_widget_delay = true;
            return Some(original);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MEMBER: &str = "@me:example.org_DEVICE_m.call";

    fn leave() -> Value {
        json!({"api":"fromWidget","action":"send_event","requestId":"one",
              "data":{"type":"org.matrix.msc3401.call.member","state_key":format!("_{MEMBER}"),
                      "delay":18000,"content":{}}})
    }

    #[test]
    fn only_own_delayed_empty_membership_is_extended() {
        let mut policy = DelayedLeave::default();
        for (field, value) in [
            ("delay", json!(0)),
            ("delay", json!(60000)),
            ("delay", Value::Null),
            ("state_key", json!("@someone:example.org")),
            ("type", json!("m.room.message")),
            ("content", json!({"application":"m.call"})),
        ] {
            let mut v = leave();
            v["data"][field] = value;
            assert!(policy.request(&mut v, "", MEMBER).is_none());
        }
        let mut v = leave();
        assert!(policy.request(&mut v, "", MEMBER).is_some());
        assert_eq!(v["data"]["delay"], GRACE_MS);
        assert!(policy.retry(r#"{"api":"fromWidget","action":"send_event","requestId":"one","response":{"delay_id":"ok"}}"#).is_none());
        assert!(policy.pending.is_none());
    }

    #[test]
    fn server_limit_falls_back_once_and_network_error_never_duplicates() {
        for status in [400, 503] {
            let mut policy = DelayedLeave::default();
            let original = leave().to_string();
            policy.request(&mut leave(), &original, MEMBER).unwrap();
            let mut res = json!({"api":"fromWidget","action":"send_event","requestId":"other",
                "response":{"error":{"matrix_api_error":{"http_status":status}}}});
            assert!(policy.retry(&res.to_string()).is_none());
            res["requestId"] = json!("one");
            let retry = policy.retry(&res.to_string());
            assert_eq!(retry, (status == 400).then_some(original));
            assert!(policy.retry(&res.to_string()).is_none());
            assert_eq!(
                policy.request(&mut leave(), "", MEMBER).is_none(),
                status == 400
            );
        }
    }
}
