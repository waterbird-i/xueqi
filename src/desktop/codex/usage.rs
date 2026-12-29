use super::*;

#[derive(Default)]
pub(super) struct Usage {
    owner: String,
    started: Option<Instant>,
    context: Option<(u64, u64)>,
    sample: Option<(u64, f64)>,
}

impl Usage {
    // 使用相邻用量回报的间隔，包含首字等待和工具时间，因此只展示估算速度。
    pub(super) fn begin(&mut self, owner: &str, measured: bool) {
        self.owner = owner.into();
        self.started = measured.then(Instant::now);
        self.sample = None;
    }
    pub(super) fn update(&mut self, p: &Value) -> bool {
        if self.owner.is_empty() || p["turnId"] != self.owner {
            return false;
        }
        let usage = &p["tokenUsage"];
        let last = &usage["last"];
        let (Some(used), Some(output)) =
            (last["totalTokens"].as_u64(), last["outputTokens"].as_u64())
        else {
            return false;
        };
        if output > used {
            return false;
        }
        self.context = usage["modelContextWindow"]
            .as_u64()
            .filter(|n| *n > 0)
            .map(|n| (used, n));
        let now = Instant::now();
        if let Some(start) = self.started.replace(now) {
            let elapsed = now.duration_since(start).as_secs_f64();
            if output > 0 && elapsed >= 0.1 {
                self.sample = Some((output, elapsed));
            }
        }
        true
    }
    pub(super) fn snapshot(&self) -> Value {
        json!({"context":self.context.map(|(used,size)|json!({"used":used,"size":size})),
            "speed":self.sample.map(|(tokens,seconds)|json!({"tokens":tokens,"seconds":seconds}))})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_usage_cannot_cross_threads_or_accounts() {
        let mut session = Session::new(Path::new("test"));
        session.thread = "mine".into();
        session.usage.begin("r", true);
        let mut packet = json!({"method":"thread/tokenUsage/updated","params":{
            "threadId":"other","turnId":"r","tokenUsage":{
                "last":{"totalTokens":200,"outputTokens":24},"modelContextWindow":1000}}});
        assert!(!session.handle(packet.clone()));
        assert!(session.usage.snapshot()["context"].is_null());
        packet["params"]["threadId"] = json!("mine");
        assert!(session.handle(packet.clone()));
        assert_eq!(session.usage.snapshot()["context"]["used"], 200);
        packet["params"]["tokenUsage"]["last"]["totalTokens"] = json!(60);
        assert!(session.handle(packet.clone()));
        assert_eq!(session.usage.snapshot()["context"]["used"], 60);
        session.account = Some("first".into());
        session.read_limits(&json!({"accountId":"second"}));
        assert!(!session.handle(packet));
        assert!(session.usage.snapshot()["context"].is_null());
    }

    #[test]
    fn context_uses_last_request_and_ignores_foreign_turns() {
        let mut usage = Usage::default();
        usage.begin("right", true);
        usage.started = Some(Instant::now() - std::time::Duration::from_secs(2));
        let mut p = json!({"turnId":"wrong","tokenUsage":{"last":{"totalTokens":123,"outputTokens":24},"total":{"totalTokens":9999},"modelContextWindow":200}});
        assert!(!usage.update(&p));
        p["turnId"] = json!("right");
        assert!(usage.update(&p));
        assert_eq!(usage.snapshot()["speed"]["tokens"], 24);
        assert_eq!(usage.snapshot()["context"]["used"], 123);
        p["tokenUsage"]["modelContextWindow"] = Value::Null;
        assert!(usage.update(&p));
        assert!(usage.snapshot()["context"].is_null());
        usage.begin("next", true);
        assert!(usage.snapshot()["speed"].is_null());
        assert!(!usage.update(&p));
    }
}
