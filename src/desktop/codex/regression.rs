//! Protocol tests never call Session::start or resolve a local Codex installation.
use super::*;
use std::{fs, time::Duration};

// Keep both halves of a local channel alive so poll() sees a connected server.
pub(super) struct Fixture(Session, Receiver<Value>, Sender<Value>);
impl Fixture {
    fn confirm_initialization(&mut self) {
        assert_eq!(self.packet()["method"], "initialized");
        #[cfg(target_os = "macos")]
        {
            let account = self.packet();
            assert_eq!(account["method"], "account/read");
            assert_eq!(account["params"]["refreshToken"], false);
            self.reply(&account, json!({"requiresOpenaiAuth":false}));
        }
    }

    fn packet(&self) -> Value {
        self.1.try_recv().expect("outgoing RPC")
    }
    fn reply(&mut self, request: &Value, result: Value) {
        self.2
            .send(json!({"id":request["id"],"result":result}))
            .unwrap();
        self.poll();
    }
}

#[test]
fn unconfirmed_new_cannot_rebind_the_saved_thread_or_accept_a_stale_stop() {
    let mut s = active();
    let _ = resume(&mut s);
    s.resume_failed("timeout");
    s.command(&json!({"kind":"new"}), false);
    let stale = s.action;
    send(&mut s);
    let req = s.packet();
    s.command(&json!({"kind":"stop","action":stale}), false);
    assert!(s.busy);
    let same = confirmed(&s.cwd, "T");
    s.reply(&req, same);
    assert!(!s.ready && s.accepted.is_none() && s.1.try_recv().is_err());
    assert_eq!(s.saved_thread().as_deref(), Some("T"));
}

#[cfg(target_os = "macos")]
#[test]
fn mac_sign_in_is_checked_before_restoring_or_sending() {
    for account in [json!({"requiresOpenaiAuth":true,"account":null}), json!({})] {
        let mut s = active();
        end(&mut s, "completed");
        s.ready = false;
        s.call(Call::Init, json!({}));
        let init = s.packet();
        s.reply(&init, json!({}));
        assert_eq!(s.packet()["method"], "initialized");
        let check = s.packet();
        assert_eq!(check["method"], "account/read");
        s.reply(&check, account);
        assert!(s.pipe.is_none() && !s.ready && !s.error.is_empty());
        assert!(s.1.try_recv().is_err());
    }
}

#[test]
fn a_summary_allows_one_later_full_transcript_without_reopening_the_turn() {
    let mut s = active();
    end(&mut s, "completed");
    for text in ["full", "stale"] {
        s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"R","status":"completed","itemsView":"full","items":[
            {"type":"agentMessage","id":"m","text":text}]}}}));
    }
    assert!(!s.busy && s.status == "已完成");
    assert_eq!(s.messages, vec![json!({"role":"bot","text":"full"})]);
}

fn policy_update(s: &Session) -> Value {
    json!({"method":"thread/settings/updated","params":{"threadId":"T","threadSettings":{
        "cwd":s.cwd,"sandboxPolicy":{"type":"readOnly","networkAccess":false},"approvalPolicy":"never"}}})
}

// 仅在内存通道上模拟已经核验的轮次，不启动进程、不修改本机授权。
fn approving() -> Fixture {
    let mut s = active();
    s.policy.verified = true;
    s.policy.saved = Some(serde_json::from_value(json!({"volume":1,"file":1})).unwrap());
    s.policy.confirmed = s.policy.saved.clone();
    s.policy.active = true;
    s
}

fn approval(s: &Session, rpc: Value) -> Value {
    json!({"id":rpc,"method":"item/commandExecution/requestApproval",
        "params":{"threadId":"T","turnId":"R","itemId":"command","kind":"command",
                  "command":"echo ok","cwd":s.cwd,"availableDecisions":["accept","decline"]}})
}

fn decide(s: &mut Session, key: &Value, decision: &str, tip: bool) {
    s.command(
        &json!({"kind":"decideApproval","action":s.action,"key":key,"decision":decision}),
        tip,
    );
}

#[test]
fn approvals_are_bound_to_one_request_and_never_replayed() {
    let mut s = approving();
    let request = approval(&s, json!("rpc-a"));
    s.handle(request);
    let a = s.snapshot(true)["approval"].clone();
    assert!(a["accept"] == true && a.get("detail").is_none());
    assert!(s.snapshot(false)["question"].is_null() && s.awaiting.is_none());
    s.command(
        &json!({"kind":"answer","key":a["key"],"text":"accept"}),
        false,
    );
    decide(&mut s, &a["key"], "acceptForSession", false);
    assert!(s.1.try_recv().is_err());
    decide(&mut s, &a["key"], "accept", true);
    decide(&mut s, &a["key"], "decline", false);
    assert_eq!(
        s.packet(),
        json!({"id":"rpc-a","result":{"decision":"accept"}})
    );
    assert!(s.1.try_recv().is_err() && !s.waiting());
    let mut second = approval(&s, json!(42));
    second["params"]["approvalId"] = json!("retry");
    s.handle(second);
    let b = s.snapshot(false)["approval"].clone();
    assert_ne!(a["key"], b["key"]);
    decide(&mut s, &a["key"], "accept", true);
    s.handle(
        json!({"method":"serverRequest/resolved","params":{"threadId":"T","requestId":"rpc-a"}}),
    );
    assert!(s.waiting());
    decide(&mut s, &b["key"], "decline", false);
    assert_eq!(s.packet(), json!({"id":42,"result":{"decision":"decline"}}));
    s.disconnect("lost");
    let mut replacement = approving();
    let request = approval(&replacement, json!(42));
    replacement.handle(request);
    decide(&mut replacement, &b["key"], "accept", true);
    assert!(replacement.waiting() && replacement.1.try_recv().is_err());
}

#[test]
fn file_details_arriving_later_rotate_the_key_and_require_full_review() {
    let mut s = approving();
    s.handle(json!({"id":31,"method":"item/fileChange/requestApproval",
        "params":{"threadId":"T","turnId":"R","itemId":"files"}}));
    let first = s.snapshot(false)["approval"].clone();
    assert_eq!(first["accept"], false);
    s.handle(
        json!({"method":"item/started","params":{"threadId":"T","turnId":"R",
        "item":{"type":"fileChange","id":"files","changes":[
        {"path":"one","kind":{"type":"update","move_path":"two"},"diff":"secret-placeholder"},
        {"path":"three","kind":{"type":"delete"}}]}}}),
    );
    let next = s.snapshot(false)["approval"].clone();
    assert!(next["accept"] == true && next["key"] != first["key"]);
    assert!(next["detail"].as_str().unwrap().contains("two"));
    assert!(!next.to_string().contains("secret-placeholder"));
    decide(&mut s, &first["key"], "accept", false);
    decide(&mut s, &next["key"], "accept", true);
    assert!(s.1.try_recv().is_err());
    s.handle(
        json!({"method":"item/completed","params":{"threadId":"T","turnId":"R",
        "item":{"type":"fileChange","id":"files","status":"failed"}}}),
    );
    decide(&mut s, &next["key"], "accept", false);
    assert!(!s.waiting() && s.1.try_recv().is_err());
}

#[test]
fn approval_restrictions_and_logs_do_not_expose_secrets() {
    for (field, value) in [
        ("command", json!("echo token=SECRET_SENTINEL")),
        ("kind", json!("writeStdin")),
        ("availableDecisions", json!(["decline"])),
        ("additionalPermissions", json!({"network":true})),
        (
            "networkApprovalContext",
            json!({"host":"example.test","protocol":"https"}),
        ),
    ] {
        let mut s = approving();
        let mut request = approval(&s, json!(1));
        request["params"][field] = value;
        s.handle(request);
        let a = s.snapshot(false)["approval"].clone();
        assert!(a["accept"] == false && !a.to_string().contains("SECRET_SENTINEL"));
        decide(&mut s, &a["key"], "accept", false);
        assert!(s.1.try_recv().is_err());
        decide(&mut s, &a["key"], "decline", true);
        assert_eq!(s.packet()["result"]["decision"], "decline");
        assert!(
            !json!(s.approvals.events)
                .to_string()
                .contains("SECRET_SENTINEL")
        );
    }
}

#[test]
fn backlog_and_stop_retire_clicks_before_resolution() {
    let mut s = approving();
    let request = approval(&s, json!(34));
    s.handle(request);
    let key = s.snapshot(true)["approval"]["key"].clone();
    for _ in 0..100 {
        s.2.send(json!({"method":"irrelevant"})).unwrap();
    }
    s.2.send(json!({"method":"serverRequest/resolved","params":{"threadId":"T","requestId":34}}))
        .unwrap();
    s.poll();
    decide(&mut s, &key, "accept", true);
    assert!(s.1.try_recv().is_err());
    s.poll();
    assert!(!s.waiting());
    let next = approval(&s, json!(35));
    s.handle(next);
    let key = s.snapshot(true)["approval"]["key"].clone();
    s.set_grant(None);
    assert!(s.policy.active && s.waiting() && s.1.try_recv().is_err());
    s.stop();
    s.stop();
    decide(&mut s, &key, "accept", true);
    assert_eq!(s.packet()["method"], "turn/interrupt");
    assert!(!s.waiting() && s.1.try_recv().is_err());
    end(&mut s, "interrupted");
    assert!(s.pipe.is_none() && s.policy.reconnect);
    assert!(s.policy.desired().is_none() && !s.policy.active && !s.ready);
    assert!(s.saved_session().is_none());
}

#[test]
fn resolution_before_request_and_writer_loss_never_reopen_a_decision() {
    let mut s = approving();
    s.handle(
        json!({"method":"serverRequest/resolved","params":{"threadId":"T","requestId":"old"}}),
    );
    let req = approval(&s, json!("old"));
    s.handle(req);
    assert!(!s.waiting() && s.pipe.is_none());
    let mut s = approving();
    let req = approval(&s, json!("new"));
    s.handle(req);
    s.2.send(Value::Null).unwrap();
    s.poll();
    assert!(!s.waiting() && !s.policy.active && s.pipe.is_none());
}

#[test]
fn active_revocation_preserves_this_turn_but_never_reuses_the_pipe() {
    let mut s = approving();
    let mut params = json!({});
    s.turn_policy(&mut params);
    params["cwd"] = json!(s.cwd);
    assert!(s.valid_settings(&params));
    s.set_grant(None);
    assert!(s.valid_settings(&params));
    let mut changed = params.clone();
    changed["approvalsReviewer"] = json!("auto_review");
    assert!(!s.valid_settings(&changed));
    assert!(s.1.try_recv().is_err());
    end(&mut s, "completed");
    assert!(!s.policy.active && !s.ready && s.pipe.is_none());
    assert!(!s.valid_settings(&params));
}

#[test]
fn workspace_scope_is_checked_at_create_and_each_send() {
    let mut s = active();
    end(&mut s, "completed");
    let profile = s.cwd.clone();
    let dir = profile.join("project");
    fs::create_dir(&dir).unwrap();
    assert!(crate::folders::hold_workspace(&profile, &dir).is_err());
    let id = crate::folders::hold_workspace(&dir, &profile).unwrap().0;
    s.cwd = dir.clone();
    s.policy.verified = true;
    s.policy.saved = Some(id);
    s.command(&json!({"kind":"new"}), false);
    send(&mut s);
    let create = s.packet();
    assert_eq!(create["params"]["sandbox"], "workspace-write");
    assert_eq!(
        create["params"]["config"]["sandbox_workspace_write"]["network_access"],
        true
    );
    let mut confirmed = confirmed(&dir, "fresh");
    confirmed["approvalPolicy"] = json!("on-request");
    confirmed["approvalsReviewer"] = json!("user");
    confirmed["sandbox"] = json!({"type":"workspaceWrite","writableRoots":[dir],"networkAccess":true,
        "excludeTmpdirEnvVar":true,"excludeSlashTmp":true});
    s.reply(&create, confirmed.clone());
    let turn = s.packet();
    assert_eq!(turn["params"]["sandboxPolicy"], confirmed["sandbox"]);
    s.reply(&turn, json!({"turn":{"id":"R","status":"completed"}}));
    fs::rename(&dir, profile.join("retired")).unwrap();
    fs::create_dir(&dir).unwrap();
    s.command(
        &json!({"kind":"send","text":"another","token":"different"}),
        false,
    );
    assert!(!s.ready && s.pipe.is_none() && s.1.try_recv().is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn mac_workspace_rejects_aliases_and_profile_ancestors() {
    use crate::folders::hold_workspace;
    let s = active();
    let profile = s.cwd.join("profile");
    let project = s.cwd.join("project");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&project).unwrap();
    let alias = s.cwd.join("alias");
    std::os::unix::fs::symlink(&project, &alias).unwrap();
    assert!(hold_workspace(&alias, &profile).is_err());
    assert!(hold_workspace(&profile, &profile).is_err());
    assert!(hold_workspace(&s.cwd, &profile).is_err());
    assert!(hold_workspace(&project, &profile).is_ok());
}

#[test]
fn policy_changes_require_reconfirmation_and_interrupt_once() {
    for (field, value) in [
        ("sandboxPolicy", json!({"type":"workspaceWrite"})),
        (
            "sandboxPolicy",
            json!({"type":"readOnly","networkAccess":true}),
        ),
        ("approvalPolicy", json!("on-request")),
        ("cwd", json!("elsewhere")),
        ("cwd", Value::Null),
    ] {
        let mut s = active();
        let safe = policy_update(&s);
        let mut change = safe.clone();
        change["params"]["threadSettings"][field] = value;
        s.handle(change.clone());
        s.handle(change);
        let stop = s.packet();
        assert_eq!(stop["method"], "turn/interrupt");
        assert_eq!(stop["params"]["turnId"], "R");
        end(&mut s, "completed");
        s.handle(safe);
        send(&mut s);
        assert!(s.policy_blocked && !s.ready && s.can_new() && s.1.try_recv().is_err());
    }
}

#[test]
fn settings_can_change_before_either_start_response() {
    for creating in [true, false] {
        let mut s = active();
        end(&mut s, "completed");
        if creating {
            s.command(&json!({"kind":"new"}), false);
        }
        send(&mut s);
        let req = s.packet();
        s.handle(json!({"method":"thread/settings/updated","params":{"threadId":"T","threadSettings":{}}}));
        if creating {
            let r = confirmed(&s.cwd, "T");
            s.reply(&req, r);
        } else {
            assert_eq!(
                req["params"]["sandboxPolicy"],
                json!({"type":"readOnly","networkAccess":false})
            );
            assert_eq!(req["params"]["approvalPolicy"], "never");
            assert_eq!(req["params"]["cwd"], json!(s.cwd));
            s.reply(&req, json!({"turn":{"id":"S","status":"inProgress"}}));
            assert_eq!(s.packet()["params"]["turnId"], "S");
        }
        assert!(s.accepted.is_none() && !s.ready && s.1.try_recv().is_err());
    }
}

fn active_notice() -> Value {
    json!({"method":"thread/status/changed","params":{"threadId":"T","status":{"type":"active"}}})
}
#[test]
fn live_turn_on_either_side_of_idle_resume_owns_the_prompt() {
    for before in [true, false] {
        let mut s = active();
        let req = resume(&mut s);
        let idle = confirmed(&s.cwd, "T");
        if !before {
            s.reply(&req, idle.clone());
        }
        s.handle(active_notice());
        send(&mut s);
        s.handle(json!({"method":"turn/started","params":{"threadId":"T","turn":{"id":"S","status":"inProgress","items":[
            {"type":"agentMessage","id":"a","completedAtMs":1,"text":"closed"}]}}}));
        s.handle(delta("S", "a", "late"));
        s.handle(delta("S", "b", "current"));
        s.handle(choice("S"));
        if before {
            s.reply(&req, idle);
        }
        send(&mut s);
        assert!(s.busy && !s.can_new() && s.waiting() && s.1.try_recv().is_err());
        assert_eq!(s.messages[0]["text"], "closed");
        assert_eq!(s.messages[1]["text"], "current");
        let key = s.snapshot(false)["question"]["key"].clone();
        s.command(&json!({"kind":"answer","key":key,"text":"B"}), true);
        assert_eq!(s.packet()["id"], 42);
        stop(&mut s);
        assert_eq!(s.packet()["params"]["turnId"], "S");
    }
}

#[test]
fn unresolved_activity_forces_a_fresh_read_before_send() {
    let mut s = active();
    end(&mut s, "completed");
    s.handle(active_notice());
    s.checking_activity = Some(Instant::now() - Duration::from_secs(1));
    s.poll();
    send(&mut s);
    assert_eq!(s.packet()["method"], "thread/resume");
    assert!(!s.ready && !s.can_new() && s.1.try_recv().is_err());
}

#[test]
fn new_intent_and_old_pointer_survive_a_rejected_first_turn_and_disconnect() {
    let mut s = active();
    let _ = resume(&mut s);
    let old = fs::read(&s.saved).unwrap();
    s.resume_failed("timeout");
    s.command(&json!({"kind":"new"}), false);
    send(&mut s);
    let req = s.packet();
    let result = confirmed(&s.cwd, "B");
    s.reply(&req, result);
    let turn = s.packet();
    s.handle(json!({"id":turn["id"],"error":{"message":"rejected"}}));
    s.command(&json!({"kind":"new"}), false);
    s.disconnect("closed");
    let (tx, out) = mpsc::channel();
    let (incoming, rx) = mpsc::channel();
    s.pipe = Some(Pipe {
        child: None,
        tx,
        rx,
    });
    s.1 = out;
    s.2 = incoming;
    s.error.clear();
    s.call(Call::Init, json!({}));
    let init = s.packet();
    s.reply(&init, json!({}));
    s.confirm_initialization();
    assert_eq!(s.packet()["method"], "account/rateLimits/read");
    assert!(s.ready && s.thread.is_empty() && s.accepted.is_none() && s.1.try_recv().is_err());
    assert_eq!(fs::read(&s.saved).unwrap(), old);
}

#[test]
fn display_restriction_removes_stream_and_blocks_late_replacement() {
    for mode in ["hide", "block"] {
        let mut s = active();
        s.handle(delta("R", "a", "restricted"));
        s.handle(delta("R", "b", "normal"));
        let item = json!({"type":"agentMessage","id":"a","text":"","moderation":{"display":{"mode":mode}}});
        s.handle(
            json!({"method":"item/completed","params":{"threadId":"T","turnId":"R","item":item}}),
        );
        s.handle(delta("R", "a", "late"));
        s.handle(delta("R", "b", "!"));
        s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"R","status":"completed","itemsView":"full",
            "items":[{"type":"agentMessage","id":"a","text":"restricted"}]}}}));
        assert_eq!(s.messages, vec![json!({"role":"bot","text":"normal!"})]);
    }
}

#[test]
fn terminal_messages_correct_order_and_survive_early_error_or_summary() {
    for direct in [true, false] {
        let mut s = active();
        let turn = json!({"id":if direct {"S"}else{"R"},"itemsView":"full","status":"failed",
            "error":{"message":"failure"},"items":[{"type":"agentMessage","id":"a","text":"first"},
            {"type":"agentMessage","id":"b","text":"second"}]});
        if direct {
            end(&mut s, "completed");
            send(&mut s);
            let req = s.packet();
            s.handle(json!({"method":"item/completed","params":{"threadId":"T","turnId":"S","item":{"type":"agentMessage","id":"b","text":"sec"}}}));
            s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"S","status":"failed","itemsView":"notLoaded"}}}));
            s.reply(&req, json!({"turn":turn}));
        } else {
            s.handle(delta("R", "b", "sec"));
            s.handle(json!({"method":"error","params":{"threadId":"T","turnId":"R","willRetry":false,"error":{"message":"failure"}}}));
            s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":turn}}));
        }
        let bodies: Vec<_> = s
            .messages
            .iter()
            .filter(|m| m["role"] == "bot")
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        assert_eq!(bodies, ["first", "second"]);
        assert!(!s.busy && s.error == "failure");
    }
}

#[test]
fn retired_denials_never_consume_the_new_turn_request_id() {
    for method in [
        "item/commandExecution/requestApproval",
        "item/fileChange/requestApproval",
        "item/tool/call",
    ] {
        let mut s = active();
        let old = json!({"id":42,"method":method,"params":{"threadId":"T","turnId":"R","tool":"unknown"}});
        s.handle(old.clone());
        let denial = s.packet();
        assert!(denial["result"]["decision"] == "decline" || denial["error"]["code"] == -32601);
        end(&mut s, "completed");
        send(&mut s);
        let req = s.packet();
        s.handle(old.clone());
        s.handle(choice("S"));
        s.reply(&req, json!({"turn":{"id":"S"}}));
        s.handle(old);
        let key = s.snapshot(false)["question"]["key"].clone();
        s.command(&json!({"kind":"answer","key":key,"text":" A "}), true);
        assert_eq!(
            s.1.try_iter().collect::<Vec<_>>(),
            vec![json!({"id":42,"result":{"answers":{"a":{"answers":[" A "]}}}})]
        );
    }
}

#[test]
fn switching_accounts_discards_timing_secondary_and_inflight_updates() {
    let mut s = active();
    s.read_limits(&json!({"accountId":"A","rateLimits":usage("codex",23)}));
    s.refresh();
    let req = s.packet();
    s.handle(rolling(31));
    s.reply(&req,json!({"accountId":"B","rateLimits":{"limitId":"codex","primary":{"usedPercent":4,"resetsAt":null}}}));
    assert_eq!(
        s.limits,
        json!({"limitId":"codex","primary":{"usedPercent":4}})
    );
    s.refresh();
    let old = s.packet();
    s.handle(json!({"method":"account/updated","params":{}}));
    assert_eq!(s.packet()["method"], "account/rateLimits/read");
    s.reply(
        &old,
        json!({"accountId":"B","rateLimits":usage("codex",50)}),
    );
    assert!(s.limits.is_null() && s.limits_stale);
}
impl std::ops::Deref for Fixture {
    type Target = Session;
    fn deref(&self) -> &Session {
        &self.0
    }
}
impl std::ops::DerefMut for Fixture {
    fn deref_mut(&mut self) -> &mut Session {
        &mut self.0
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.saved);
        let _ = fs::remove_dir(&self.cwd);
    }
}
pub(super) fn active() -> Fixture {
    use std::sync::atomic::{AtomicU64, Ordering};
    // 同一毫秒内可同时存在断线前和重连后的两个测试会话。
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "xueqi-protocol-{}-{:?}-{}-{}",
        std::process::id(),
        thread::current().id(),
        crate::profile::wall_ms(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    // macOS 的 TMPDIR 常以 /var 开头，使用实际目录测试，另测路径别名会被拒绝。
    #[cfg(target_os = "macos")]
    let dir = dir.canonicalize().unwrap();
    let mut s = Session::new(&dir);
    s.cwd = dir;
    s.ready = true;
    s.busy = true;
    s.thread = "T".into();
    s.turn = "R".into();
    let (tx, outgoing) = mpsc::channel();
    let (incoming, rx) = mpsc::channel();
    s.pipe = Some(Pipe {
        child: None,
        tx,
        rx,
    });
    Fixture(s, outgoing, incoming)
}
fn confirmed(cwd: &Path, id: &str) -> Value {
    json!({"cwd":cwd,"sandbox":{"type":"readOnly","networkAccess":false},
           "approvalPolicy":"never","thread":{"id":id,"cwd":cwd,"status":{"type":"idle"},"turns":[]}})
}
fn resume(s: &mut Fixture) -> Value {
    end(s, "completed");
    s.ready = false;
    fs::write(&s.saved, json!({"cwd":s.cwd,"id":"T"}).to_string()).unwrap();
    s.thread_start(true);
    s.packet()
}
fn end(s: &mut Session, status: &str) {
    s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"R","status":status}}}));
}
fn send(s: &mut Session) {
    s.command(
        &json!({"kind":"send","text":"again","token":"page-1"}),
        false,
    );
}
fn stop(s: &mut Session) {
    s.command(&json!({"kind":"stop"}), false);
}
fn choice(turn: &str) -> Value {
    json!({"method":"item/tool/requestUserInput","id":42,"params":{"threadId":"T","turnId":turn,
        "questions":[{"id":"a","question":"Pick","isOther":false,"options":[{"label":" A "},{"label":"B"}]}]}})
}
fn delta(turn: &str, item: &str, text: &str) -> Value {
    json!({"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":turn,"itemId":item,"delta":text}})
}

#[test]
fn old_events_cannot_end_or_pollute_a_pending_send() {
    let mut s = active();
    end(&mut s, "completed");
    send(&mut s);
    s.handle(delta("R", "a", "stale"));
    s.handle(json!({"method":"turn/plan/updated","params":{"threadId":"T","turnId":"R","plan":[{"step":"stale","status":"inProgress"}]}}));
    s.handle(choice("R"));
    end(&mut s, "completed");
    assert!(s.busy && s.turn.is_empty() && !s.waiting() && s.plan.is_null());
    assert!(s.messages.iter().all(|m| m["text"] != "stale"));
    assert_eq!(s.snapshot(false)["canStop"], true);
    let turn = s.packet();
    s.handle(delta("new", "a", "early"));
    s.handle(choice("new"));
    s.reply(&turn, json!({"turn":{"id":"new"}}));
    assert!(s.busy && s.turn == "new" && s.waiting() && s.plan.is_null());
    assert_eq!(s.messages.len(), 2);
    assert_eq!(s.messages[1]["text"], "early");
    assert_eq!(s.snapshot(false)["accepted"], "page-1");
    assert!(s.1.try_recv().is_err());
    let key = s.snapshot(true)["question"]["key"].clone();
    s.command(&json!({"kind":"answer","key":key,"text":"B"}), true);
    assert_eq!(
        s.packet(),
        json!({"id":42,"result":{"answers":{"a":{"answers":["B"]}}}})
    );
    assert!(s.1.try_recv().is_err());
}
#[test]
fn completion_retires_an_unacknowledged_interrupt() {
    let mut s = active();
    stop(&mut s);
    let interrupt = s.packet();
    end(&mut s, "interrupted");
    assert!(!s.busy && s.ready && s.awaiting.is_none());
    send(&mut s);
    s.handle(json!({"id":interrupt["id"],"error":{"message":"old"}}));
    assert!(s.busy && s.awaiting.is_some() && s.error.is_empty());
}
#[test]
fn stopping_twice_is_idempotent() {
    let mut s = active();
    stop(&mut s);
    assert_eq!(s.snapshot(false)["canStop"], false);
    stop(&mut s);
    assert!(s.busy && s.awaiting.is_some());
    let interrupt = s.packet();
    assert_eq!(interrupt["method"], "turn/interrupt");
    assert!(s.1.try_recv().is_err());
    s.reply(&interrupt, json!({}));
    assert!(s.busy && s.stopping.is_some());
    s.stopping = Some(Instant::now() - Duration::from_secs(61));
    assert!(s.poll());
    assert!(!s.busy && !s.ready && s.error.contains("超时"));
}
#[test]
fn cancelling_creation_keeps_the_draft_and_never_starts_a_turn() {
    let mut s = active();
    end(&mut s, "completed");
    s.command(&json!({"kind":"new"}), false);
    send(&mut s);
    let create = s.packet();
    stop(&mut s);
    let cwd = s.cwd.clone();
    s.reply(&create, confirmed(&cwd, "B"));
    assert!(s.1.try_recv().is_err());
    assert!(!s.busy && s.ready && s.thread.is_empty() && s.messages.is_empty());
    assert!(s.snapshot(false)["accepted"].is_null());
}
#[test]
fn questions_are_deduplicated_and_exact_labels_round_trip() {
    let mut s = active();
    s.handle(choice("R"));
    s.handle(choice("R"));
    assert_eq!(s.queue.len(), 1);
    let key = s.snapshot(true)["question"]["key"].clone();
    s.command(&json!({"kind":"answer","key":key,"text":"other"}), true);
    assert!(s.waiting());
    s.command(&json!({"kind":"answer","key":key,"text":" A "}), true);
    assert_eq!(
        s.packet()["result"]["answers"]["a"]["answers"],
        json!([" A "])
    );
    assert!(!s.waiting());
    s.handle(choice("R"));
    assert!(!s.waiting());
    assert_eq!(s.messages.len(), 1);
}
#[test]
fn unrelated_events_and_untagged_deltas_are_ignored() {
    let mut s = active();
    let mut foreign = delta("R", "a", "other");
    foreign["params"]["threadId"] = json!("other");
    s.handle(foreign);
    s.handle(delta("old", "a", "stale"));
    s.handle(json!({"method":"item/agentMessage/delta","params":{"threadId":"T","itemId":"a","delta":"missing"}}));
    assert!(s.messages.is_empty());
}
#[test]
fn interleaved_streams_finish_in_place_even_with_late_deltas() {
    let mut s = active();
    for (id, text) in [("a", "one"), ("b", "two"), ("a", "!")] {
        s.handle(delta("R", id, text));
    }
    assert_eq!(s.messages[0]["text"], "one!");
    for (id, text) in [("a", "first"), ("b", "second"), ("a", "first")] {
        s.handle(json!({"method":"item/completed","params":{"threadId":"T","turnId":"R","item":{"type":"agentMessage","id":id,"text":text}}}));
    }
    s.handle(delta("R", "b", "late"));
    assert_eq!(s.messages.len(), 2);
    assert_eq!(s.messages[0]["text"], "first");
    assert_eq!(s.messages[1]["text"], "second");
}
#[test]
fn activity_and_retry_end_with_the_operation() {
    let mut s = active();
    s.handle(json!({"method":"turn/plan/updated","params":{"threadId":"T","turnId":"R","plan":[{"step":"working","status":"inProgress"}]}}));
    for phase in ["item/started", "item/completed"] {
        s.handle(json!({"method":phase,"params":{"threadId":"T","turnId":"R","item":{"type":"reasoning","id":"a"}}}));
    }
    assert!(s.activity.is_empty());
    s.handle(json!({"method":"error","params":{"threadId":"T","turnId":"R","error":{"message":"network"},"willRetry":true}}));
    assert!(s.busy && s.status.contains("重试"));
    end(&mut s, "interrupted");
    assert!(s.plan.is_null() && s.activity.is_empty() && !s.busy);
}
#[test]
fn rolling_usage_preserves_other_windows_and_excludes_other_buckets() {
    let mut s = active();
    s.limits =
        json!({"limitId":"codex","primary":{"usedPercent":20},"secondary":{"usedPercent":78}});
    for (id, percent) in [("codex", 27), ("another", 99)] {
        s.handle(json!({"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":id,"primary":{"usedPercent":percent},"secondary":null}}}));
    }
    assert_eq!(s.limits["secondary"]["usedPercent"], 78);
    assert_eq!(s.limits["primary"]["usedPercent"], 27);
}

#[test]
fn deferred_interrupt_targets_the_confirmed_turn_and_can_retry() {
    let mut s = active();
    end(&mut s, "completed");
    send(&mut s);
    let turn = s.packet();
    stop(&mut s);
    assert!(s.1.try_recv().is_err());
    s.reply(&turn, json!({"turn":{"id":"second"}}));
    let interrupt = s.packet();
    assert_eq!(
        interrupt["params"],
        json!({"turnId":"second","threadId":"T"})
    );
    s.handle(json!({"id":interrupt["id"],"error":{"message":"busy"}}));
    assert!(s.busy && s.snapshot(false)["canStop"] == true && s.error.contains("busy"));
    stop(&mut s);
    let retry = s.packet();
    assert_ne!(retry["id"], interrupt["id"]);
    s.reply(&retry, json!({}));
    s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"second","status":"interrupted"}}}));
    assert!(!s.busy && s.ready && s.stopping.is_none());
}

#[test]
fn missing_turn_id_cannot_leave_an_unstoppable_send() {
    let mut s = active();
    end(&mut s, "completed");
    send(&mut s);
    let turn = s.packet();
    s.reply(&turn, json!({"turn":{}}));
    assert!(!s.busy && !s.ready && s.pipe.is_none() && s.error.contains("轮次"));
    assert!(s.messages.is_empty() && s.accepted.is_none());
}

#[test]
fn old_responses_cannot_ack_a_resend_or_clear_its_deadline() {
    let mut s = active();
    end(&mut s, "completed");
    s.push("user", "again");
    send(&mut s);
    let first = s.packet();
    s.handle(json!({"id":first["id"],"error":{"message":"denied"}}));
    assert!(s.ready && !s.busy && s.accepted.is_none() && s.messages.len() == 1);
    send(&mut s);
    let second = s.packet();
    assert_ne!(first["id"], second["id"]);
    s.reply(&first, json!({"turn":{"id":"old"}}));
    assert!(s.busy && s.turn.is_empty() && s.awaiting.is_some());
    s.reply(
        &second,
        json!({"turn":{"id":"current","status":"completed"}}),
    );
    assert_eq!(s.messages.len(), 2);
    assert_eq!(s.status, "已完成");
    send(&mut s);
    assert!(s.1.try_recv().is_err());
}

#[test]
fn failure_and_reconnect_never_copy_history_into_another_thread() {
    for reason in ["error", "wrongId", "wrongCwd", "wrongThreadCwd", "noCwd"] {
        let mut s = active();
        end(&mut s, "completed");
        let cwd = s.cwd.clone();
        s.push("user", "old title");
        s.ready = false;
        s.thread_start(true);
        let resume = s.packet();
        let mut result = confirmed(&cwd, "T");
        result["thread"]["turns"] = json!([{"items":[{"type":"agentMessage","text":"foreign"}]}]);
        match reason {
            "error" => {
                s.handle(json!({"id":resume["id"],"error":{"message":"missing"}}));
            }
            _ => {
                match reason {
                    "wrongId" => result["thread"]["id"] = json!("another"),
                    "wrongCwd" => result["cwd"] = json!("elsewhere"),
                    "wrongThreadCwd" => result["thread"]["cwd"] = json!("elsewhere"),
                    _ => {
                        result["cwd"] = Value::Null;
                        result["thread"]["cwd"] = Value::Null;
                    }
                }
                s.reply(&resume, result);
            }
        }
        assert!(
            !s.ready
                && s.can_new()
                && s.messages.is_empty()
                && s.thread.is_empty()
                && !s.error.is_empty(),
            "{reason}"
        );
        send(&mut s);
        assert!(s.1.try_recv().is_err());
        if reason != "error" {
            // 不可信的恢复回显必须丢弃旧连接。模拟下一次初始化，不能复用旧收发通道。
            assert!(s.pipe.is_none(), "{reason}");
            let (tx, out) = mpsc::channel();
            let (input, rx) = mpsc::channel();
            s.pipe = Some(Pipe {
                child: None,
                tx,
                rx,
            });
            s.1 = out;
            s.2 = input;
            s.recovery = Recovery::Fresh;
            s.error.clear();
            s.call(Call::Init, json!({}));
            let init = s.packet();
            s.reply(&init, json!({}));
            s.confirm_initialization();
            assert_eq!(s.packet()["method"], "account/rateLimits/read");
        }
        s.command(&json!({"kind":"new"}), false);
        send(&mut s);
        let create = s.packet();
        assert_eq!(create["method"], "thread/start");
        s.reply(&create, confirmed(&cwd, "B"));
        let turn = s.packet();
        s.reply(&turn, json!({"turn":{"id":"new"}}));
        assert_eq!(s.thread, "B");
        assert_eq!(s.snapshot(false)["title"], "again");
        assert_eq!(s.messages.len(), 1);
    }
}

#[test]
fn valid_resume_uses_only_the_saved_directory_and_matching_thread() {
    for matching in [false, true] {
        let mut s = active();
        end(&mut s, "completed");
        let cwd = s.cwd.clone();
        s.ready = false;
        let saved_cwd = if matching {
            cwd.clone()
        } else {
            cwd.join("another")
        };
        fs::write(&s.saved, json!({"cwd":saved_cwd,"id":"T"}).to_string()).unwrap();
        s.call(Call::Init, json!({}));
        let init = s.packet();
        s.reply(&init, json!({}));
        s.confirm_initialization();
        assert_eq!(s.packet()["method"], "account/rateLimits/read");
        if matching {
            let resume = s.packet();
            assert_eq!(resume["params"]["threadId"], "T");
            assert_eq!(resume["params"]["approvalPolicy"], "never");
            let mut result = confirmed(&cwd, "T");
            result["thread"]["turns"] = json!([{"status":"completed","items":[
                {"type":"userMessage","content":[{"type":"text","text":"hello"}]},
                {"type":"agentMessage","text":"hi"}
            ]}]);
            s.reply(&resume, result);
            assert_eq!(s.messages.len(), 2);
            assert_eq!(s.snapshot(false)["title"], "hello");
        } else {
            assert!(s.1.try_recv().is_err() && s.messages.is_empty() && s.thread.is_empty());
        }
        assert!(s.ready);
    }
}

#[test]
fn permissions_and_secrets_never_become_choices() {
    let mut s = active();
    for (id, method) in [
        "item/commandExecution/requestApproval",
        "item/fileChange/requestApproval",
        "item/permissions/requestApproval",
        "item/tool/requestUserInput",
        "item/tool/call",
    ]
    .into_iter()
    .enumerate()
    {
        s.handle(
            json!({"method":method,"id":id,"params":{"threadId":"T","turnId":"R",
            "questions":[{"id":"q","question":"secret","isSecret":true}],"tool":"another"}}),
        );
        let reply = s.packet();
        assert_eq!(reply["id"], id);
        if id < 2 {
            assert_eq!(reply["result"], json!({"decision":"decline"}));
        } else {
            assert_eq!(reply["error"]["code"], -32601);
        }
        assert!(!s.waiting());
    }
    s.command(&json!({"kind":"stop"}), true);
    assert!(s.1.try_recv().is_err());
    end(&mut s, "completed");
    s.command(&json!({"kind":"new"}), false);
    send(&mut s);
    let create = s.packet();
    assert_eq!(create["params"]["sandbox"], "read-only");
    assert_eq!(create["params"]["approvalPolicy"], "never");
    let cwd = s.cwd.clone();
    s.reply(
        &create,
        json!({"cwd":cwd,"thread":{"id":"new"},"sandbox":{"type":"workspaceWrite"}}),
    );
    assert!(!s.ready && !s.busy && s.1.try_recv().is_err());
}

#[test]
fn failed_and_late_usage_reads_are_independent_of_turns() {
    let mut s = active();
    s.refresh();
    let read = s.packet();
    s.reply(&read,json!({"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":0},"secondary":{"usedPercent":15}}},
        "rateLimits":{"limitId":"other","primary":{"usedPercent":99}}}));
    s.refresh();
    let failed = s.packet();
    s.handle(json!({"id":failed["id"],"error":{"message":"refresh failed"}}));
    assert_eq!(s.limits["primary"]["usedPercent"], 0);
    assert!(s.limits_stale && s.error.is_empty());
    stop(&mut s);
    s.refresh();
    s.refreshing.as_mut().unwrap().since = Instant::now() - Duration::from_secs(61);
    assert!(s.poll());
    assert!(s.ready && s.awaiting.is_some() && s.refreshing.is_none());
    assert_eq!(s.limits["secondary"]["usedPercent"], 15);
}

#[test]
fn stream_positions_track_the_history_cap_and_reset_between_turns() {
    let mut s = active();
    for _ in 0..120 {
        s.push("user", "old");
    }
    s.handle(delta("R", "a", "one"));
    s.handle(delta("R", "b", "two"));
    s.push("hint", "choice");
    s.handle(delta("R", "a", "!"));
    assert_eq!(s.messages.len(), 120);
    assert_eq!(s.messages[117]["text"], "one!");
    s.handle(json!({"method":"error","params":{"threadId":"T","turnId":"R","willRetry":false,"error":{"message":"failed"}}}));
    assert!(!s.busy && s.ready && s.error == "failed");
    send(&mut s);
    let turn = s.packet();
    s.reply(&turn, json!({"turn":{"id":"new"}}));
    s.handle(delta("new", "a", "fresh"));
    assert_eq!(s.messages.last().unwrap()["text"], "fresh");
    assert_eq!(s.messages[115]["text"], "one!");
}

#[test]
fn both_policies_are_mandatory_on_create_and_resume() {
    for restoring in [false, true] {
        for (key, bad) in [
            ("sandbox", None),
            ("sandbox", Some(Value::Null)),
            ("sandbox", Some(json!({}))),
            ("sandbox", Some(json!({"type":"workspaceWrite"}))),
            ("approvalPolicy", None),
            ("approvalPolicy", Some(Value::Null)),
            ("approvalPolicy", Some(json!("on-request"))),
            ("both", None),
        ] {
            let mut s = active();
            let rpc = if restoring {
                resume(&mut s)
            } else {
                end(&mut s, "completed");
                s.command(&json!({"kind":"new"}), false);
                send(&mut s);
                s.packet()
            };
            let mut result = confirmed(&s.cwd, "T");
            if let Some(value) = bad {
                result[key] = value;
            } else if key == "both" {
                result.as_object_mut().unwrap().remove("sandbox");
                result.as_object_mut().unwrap().remove("approvalPolicy");
            } else {
                result.as_object_mut().unwrap().remove(key);
            }
            s.reply(&rpc, result);
            send(&mut s);
            assert!(s.pipe.is_none() && s.policy_blocked);
            assert!(!s.ready && !s.busy && s.accepted.is_none() && s.1.try_recv().is_err());
        }
    }
}
#[test]
fn resume_active_buffers_prompts_streams_and_interrupts_the_confirmed_turn() {
    let mut s = active();
    let req = resume(&mut s);
    let mut result = confirmed(&s.cwd, "T");
    result["thread"]["status"] = json!({"type":"active","activeFlags":["waitingOnUserInput"]});
    result["thread"]["turns"] = json!([{"id":"R","status":"inProgress","items":[
        {"type":"agentMessage","id":"m","text":"start"}]}]);
    s.handle(choice("R"));
    s.handle(delta("R", "m", " more"));
    assert!(s.1.try_recv().is_err());
    s.reply(&req, result);
    assert!(s.ready && s.busy && s.waiting() && s.snapshot(false)["canStop"] == true);
    s.handle(delta("R", "m", "!"));
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0]["text"], "start more!");
    send(&mut s);
    s.command(&json!({"kind":"new"}), false);
    let key = s.snapshot(false)["question"]["key"].clone();
    s.command(&json!({"kind":"answer","key":key,"text":"B"}), true);
    assert_eq!(
        s.packet(),
        json!({"id":42,"result":{"answers":{"a":{"answers":["B"]}}}})
    );
    stop(&mut s);
    let stop = s.packet();
    assert_eq!(stop["method"], "turn/interrupt");
    assert_eq!(stop["params"], json!({"threadId":"T","turnId":"R"}));
    end(&mut s, "interrupted");
    assert!(s.ready && !s.busy && s.1.try_recv().is_err());
}
#[test]
fn ambiguous_activity_and_timeout_allow_only_explicit_recovery() {
    let live = json!({"id":"R","status":"inProgress","items":[]});
    for (status, turns) in [
        ("active", json!([])),
        ("active", json!([live, live])),
        ("active", json!([{"id":" ","status":"inProgress"}])),
        ("active", json!([live,{"id":"later","status":"completed"}])),
        ("idle", json!([live])),
        ("notLoaded", json!([])),
        ("systemError", json!([])),
        ("timeout", json!([])),
    ] {
        let mut s = active();
        let req = resume(&mut s);
        let saved = fs::read(&s.saved).unwrap();
        let mut result = confirmed(&s.cwd, "T");
        result["thread"]["status"]["type"] = json!(status);
        result["thread"]["turns"] = turns;
        s.handle(choice("R"));
        if status == "timeout" {
            s.awaiting.as_mut().unwrap().since = Instant::now() - Duration::from_secs(61);
            assert!(s.poll());
        } else {
            s.reply(&req, result);
        }
        assert!(!s.ready && !s.busy && !s.waiting() && s.snapshot(false)["canNew"] == true);
        send(&mut s);
        assert!(s.1.try_recv().is_err());
        s.command(&json!({"kind":"new"}), false);
        assert_eq!(fs::read(&s.saved).unwrap(), saved);
        assert!(s.ready && s.thread.is_empty());
        send(&mut s);
        let create = s.packet();
        let late = confirmed(&s.cwd, "T");
        s.reply(&req, late);
        assert!(s.thread.is_empty() && s.1.try_recv().is_err());
        assert_eq!(create["method"], "thread/start");
        assert_eq!(fs::read(&s.saved).unwrap(), saved);
    }
}

#[test]
fn completed_messages_reconcile_once_with_or_without_item_events() {
    for mode in ["terminal", "delta", "item", "response", "early"] {
        let mut s = active();
        let complete = json!({"id":"R","status":"completed","itemsView":"full","items":[
            {"type":"agentMessage","id":"a","text":"full reply"},
            {"type":"agentMessage","id":"b","text":"next"}]});
        if matches!(mode, "response" | "early") {
            end(&mut s, "completed");
            send(&mut s);
            let req = s.packet();
            let mut done = complete.clone();
            done["id"] = json!("S");
            if mode == "early" {
                s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":{"id":"S","status":"completed"}}}));
            }
            s.reply(&req, json!({"turn":done}));
        } else {
            if mode != "terminal" {
                s.handle(delta("R", "a", "full"));
            }
            if mode == "item" {
                s.handle(json!({"method":"item/completed","params":{"threadId":"T","turnId":"R","item":complete["items"][0]}}));
            }
            s.handle(json!({"method":"turn/completed","params":{"threadId":"T","turn":complete}}));
        }
        let bodies: Vec<_> = s
            .messages
            .iter()
            .filter(|m| m["role"] == "bot")
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        assert_eq!(bodies, ["full reply", "next"], "{mode}");
        assert!(!s.busy && s.streams.is_empty());
    }
}

#[test]
fn replaying_an_answered_prompt_does_not_write_to_a_reused_rpc() {
    let mut s = active();
    s.handle(choice("R"));
    let key = s.snapshot(true)["question"]["key"].clone();
    s.command(&json!({"kind":"answer","key":key,"text":"B"}), true);
    assert_eq!(s.packet()["id"], 42);
    end(&mut s, "completed");
    s.handle(choice("R"));
    send(&mut s);
    let req = s.packet();
    assert_eq!(req["method"], "turn/start");
    s.handle(choice("R"));
    s.reply(&req, json!({"turn":{"id":"next"}}));
    s.handle(choice("R"));
    assert!(s.1.try_recv().is_err() && !s.waiting());
}

#[test]
fn dynamic_choices_preserve_spaces_and_require_a_working_answer_channel() {
    for connected in [true, false] {
        let mut s = active();
        s.handle(json!({"id":17,"method":"item/tool/call","params":{
            "threadId":"T","turnId":"R","tool":"dodo_choose",
            "arguments":{"question":"which","options":[" A ","A"]}}}));
        let q = s.snapshot(true)["question"].clone();
        assert_eq!(q["options"][0]["label"], " A ");
        if !connected {
            s.1 = mpsc::channel().1;
        }
        s.command(&json!({"kind":"answer","key":q["key"],"text":" A "}), true);
        if connected {
            assert_eq!(s.packet()["result"]["contentItems"][0]["text"], " A ");
            assert_eq!(s.messages.len(), 1);
        } else {
            assert!(s.messages.is_empty() && !s.ready && !s.error.is_empty());
        }
    }
}

#[test]
fn completed_work_clears_only_the_transient_stop_failure() {
    let mut s = active();
    stop(&mut s);
    let req = s.packet();
    s.handle(json!({"id":req["id"],"error":{"message":"too late"}}));
    assert!(s.error.contains("too late"));
    end(&mut s, "completed");
    assert!(s.error.is_empty());
    let mut s = active();
    s.error = "save failed".into();
    end(&mut s, "completed");
    assert_eq!(s.error, "save failed");
}

fn usage(id: &str, percent: u64) -> Value {
    json!({"limitId":id,"primary":{"usedPercent":percent,"windowDurationMins":300,"resetsAt":1800200000},
           "secondary":{"usedPercent":72,"windowDurationMins":10080,"resetsAt":1800700000}})
}
fn rolling(percent: u64) -> Value {
    json!({"method":"account/rateLimits/updated","params":{"rateLimits":{
        "limitId":"codex","primary":{"usedPercent":percent,"windowDurationMins":null,"resetsAt":null},"secondary":null}}})
}

#[test]
fn an_unrelated_read_never_replaces_codex_or_redirects_later_updates() {
    let mut s = active();
    s.read_limits(&json!({"rateLimits":usage("codex",23)}));
    let mut other = usage("other", 98);
    other["secondary"]["usedPercent"] = json!(99);
    s.refresh();
    let req = s.packet();
    s.reply(
        &req,
        json!({"rateLimits":other,"rateLimitsByLimitId":{"other":other}}),
    );
    assert!(s.limits_stale);
    assert_eq!(s.limits, usage("codex", 23));
    s.handle(rolling(25));
    assert_eq!(s.limits, usage("codex", 25));
    s.disconnect("offline");
    assert_eq!(s.snapshot(false)["limits"], usage("codex", 25));
    assert!(s.limits_stale);
}
#[test]
fn quota_plan_follows_the_codex_window_and_never_crosses_accounts() {
    let mut s = active();
    let mut bucket = usage("codex", 28);
    bucket["planType"] = json!("pro");
    s.read_limits(&json!({"accountId":"A", "rateLimitsByLimitId":{"codex":bucket}}));
    assert_eq!(s.snapshot(true)["limits"]["planLabel"], "Pro 200");
    s.handle(rolling(29));
    assert_eq!(s.limits["planLabel"], "Pro 200");

    s.refresh();
    let read = s.packet();
    let mut push = rolling(30);
    push["params"]["rateLimits"]["planType"] = json!("plus");
    s.handle(push);
    s.reply(&read, json!({"accountId":"A","rateLimits":bucket}));
    assert_eq!(s.limits["planLabel"], "Plus");
    s.read_limits(&json!({"accountId":"B","rateLimits":usage("codex",2)}));
    assert!(s.limits.get("planLabel").is_none());
    for (plan, expected) in [("prolite", "Pro 100"), ("promax", "Pro 500")] {
        bucket["planType"] = json!(plan);
        s.read_limits(&json!({"accountId":"B","rateLimits":bucket}));
        assert_eq!(s.limits["planLabel"], expected);
    }
    bucket["planType"] = json!("unrecognized");
    s.read_limits(&json!({"rateLimits":bucket}));
    assert_eq!(s.limits, usage("codex", 28));
}
#[test]
fn sparse_windows_keep_metadata_only_for_the_same_duration() {
    let mut s = active();
    s.read_limits(&json!({"rateLimits":usage("codex",23)}));
    s.handle(rolling(24));
    assert_eq!(s.limits, usage("codex", 24));
    let mut shorter = rolling(0);
    shorter["params"]["rateLimits"]["primary"]["windowDurationMins"] = json!(60);
    s.handle(shorter);
    assert_eq!(
        s.limits["primary"],
        json!({"usedPercent":0,"windowDurationMins":60})
    );
}
#[test]
fn rolling_update_beats_an_older_read_and_an_uncontested_refresh_clears_staleness() {
    let mut s = active();
    s.read_limits(&json!({"rateLimits":usage("codex",23)}));
    s.refresh();
    let req = s.packet();
    s.handle(rolling(31));
    s.reply(&req, json!({"rateLimits":usage("codex",23)}));
    assert_eq!(s.limits, usage("codex", 31));
    assert!(s.limits_stale);
    s.refresh();
    let newer = s.packet();
    s.reply(&newer, json!({"rateLimits":usage("codex",32)}));
    assert_eq!(s.limits, usage("codex", 32));
    assert!(!s.limits_stale);
}

fn live_start(id: &str, items: Value) -> Value {
    json!({"method":"turn/started","params":{"threadId":"T",
        "turn":{"id":id,"status":"inProgress","items":items}}})
}

#[test]
fn direct_terminal_or_rejection_cannot_erase_a_concurrent_question() {
    for rejected in [true, false] {
        let mut s = active();
        end(&mut s, "completed");
        send(&mut s);
        let req = s.packet();
        s.handle(active_notice());
        s.handle(live_start("U", json!([])));
        s.handle(delta("U", "m", "current"));
        s.handle(choice("U"));
        if rejected {
            s.handle(json!({"id":req["id"],"error":{"message":"refused"}}));
        } else {
            s.reply(&req, json!({"turn":{"id":"S","status":"completed"}}));
        }
        send(&mut s);
        assert!(s.busy && s.waiting() && s.turn == "U" && s.1.try_recv().is_err());
        assert_eq!(s.messages.last().unwrap()["text"], "current");
        assert_eq!(s.accepted.is_some(), !rejected);
        stop(&mut s);
        assert_eq!(s.packet()["params"]["turnId"], "U");
    }
}

#[test]
fn failed_send_with_activity_rechecks_and_keeps_pre_start_events() {
    let mut s = active();
    end(&mut s, "completed");
    send(&mut s);
    let req = s.packet();
    s.handle(active_notice());
    s.handle(json!({"id":req["id"],"error":{"message":"conflict"}}));
    assert!(!s.ready && !s.can_new() && s.accepted.is_none());
    s.handle(delta("S", "m", "before"));
    s.handle(choice("S"));
    s.checking_activity = Some(Instant::now() - Duration::from_secs(1));
    s.poll();
    let read = s.packet();
    assert_eq!(read["method"], "thread/resume");
    s.handle(live_start("S", json!([])));
    let idle = confirmed(&s.cwd, "T");
    s.reply(&read, idle);
    assert!(s.busy && s.waiting() && s.turn == "S");
    assert_eq!(s.messages[0]["text"], "before");
}

#[test]
fn resume_does_not_consume_a_completion_before_it_knows_the_active_turn() {
    let mut s = active();
    let req = resume(&mut s);
    s.handle(choice("R"));
    s.handle(
        json!({"method":"turn/completed","params":{"threadId":"T","turn":{
        "id":"R","status":"completed","itemsView":"full",
        "items":[{"type":"agentMessage","id":"m","text":"final"}]}}}),
    );
    let mut result = confirmed(&s.cwd, "T");
    result["thread"]["status"]["type"] = json!("active");
    result["thread"]["turns"] = json!([{"status":"inProgress","id":"R","items":[]}]);
    s.reply(&req, result);
    assert!(s.can_new() && !s.waiting() && !s.busy);
    assert_eq!(s.messages[0]["text"], "final");
}

#[test]
fn a_late_restriction_only_retracts_the_matching_historical_slot() {
    for mode in ["hide", "block"] {
        let mut s = active();
        let req = resume(&mut s);
        let mut result = confirmed(&s.cwd, "T");
        result["thread"]["turns"] = json!([{"status":"completed","id":"P","items":[
            {"type":"agentMessage","id":"m","text":"previous"}]}]);
        s.reply(&req, result);
        s.handle(live_start("U", json!([])));
        s.handle(delta("U", "m", "first"));
        s.handle(
            json!({"method":"item/completed","params":{"threadId":"T","turnId":"P",
            "item":{"type":"agentMessage","id":"m","moderation":{"display":{"mode":mode}}}}}),
        );
        s.handle(delta("U", "m", " second"));
        assert_eq!(
            s.messages,
            vec![json!({"role":"bot","text":"first second"})]
        );
        assert!(s.busy && s.turn == "U");
    }
}

#[test]
fn live_snapshots_retire_hidden_and_completed_empty_items() {
    for direct in [false, true] {
        let mut s = active();
        end(&mut s, "completed");
        send(&mut s);
        let req = s.packet();
        let notice = live_start(
            "S",
            json!([
                {"type":"agentMessage","id":"m","moderation":{"display":{"mode":"block"}}},
                {"type":"agentMessage","id":"n","text":"","completedAtMs":1}
            ]),
        );
        s.handle(delta("S", "m", "partial"));
        if direct {
            s.reply(&req, json!({"turn":notice["params"]["turn"]}));
        } else {
            s.handle(notice);
            s.reply(&req, json!({"turn":{"id":"S","status":"inProgress"}}));
        }
        for id in ["m", "n"] {
            s.handle(delta("S", id, "late"));
        }
        assert_eq!(s.messages, vec![json!({"role":"user","text":"again"})]);
    }
}

#[test]
fn ordinary_new_replaces_the_pointer_only_when_the_first_turn_is_accepted() {
    for new_id in ["T", "B"] {
        let mut s = active();
        let req = resume(&mut s);
        let idle = confirmed(&s.cwd, "T");
        s.reply(&req, idle);
        s.command(&json!({"kind":"new"}), false);
        assert_eq!(s.saved_thread().as_deref(), Some("T"));
        send(&mut s);
        let create = s.packet();
        let result = confirmed(&s.cwd, new_id);
        s.reply(&create, result);
        assert_eq!(s.saved_thread().as_deref(), Some("T"));
        if new_id == "T" {
            assert!(!s.ready && s.accepted.is_none() && s.1.try_recv().is_err());
        } else {
            let turn = s.packet();
            assert_eq!(turn["params"]["threadId"], "B");
            s.reply(&turn, json!({"turn":{"id":"S","status":"inProgress"}}));
            assert_eq!(s.saved_thread().as_deref(), Some("B"));
        }
    }
}

#[test]
fn identified_usage_never_inherits_unowned_periods_or_push_priority() {
    for switch in [false, true] {
        let mut s = active();
        s.read_limits(
            &json!({"accountId":if switch {Some("A")}else{None},"rateLimits":usage("codex",20)}),
        );
        if switch {
            s.handle(json!({"method":"account/updated","params":{}}));
            s.handle(json!({"method":"account/rateLimits/updated","params":{"rateLimits":usage("codex",31)}}));
        } else {
            s.refresh();
        }
        let req = s.packet();
        let clean =
            json!({"limitId":"codex","primary":{"usedPercent":4},"secondary":{"usedPercent":8}});
        s.reply(&req, json!({"accountId":"B","rateLimits":clean}));
        assert_eq!(s.limits, clean);
        assert!(!s.limits_stale);
    }
}
