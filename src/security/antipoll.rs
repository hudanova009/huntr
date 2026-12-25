use crate::tr;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// Detects two runaway agent failure modes ported from ARTEX:
/// 1. Polling loop: repeating the same read-only Bash/WebFetch call interleaved with sleep with identical responses.
/// 2. Failure loop: repeating the exact same tool call and failing with the exact same error N times.
#[derive(Debug)]
pub struct LoopGuard {
    poll_threshold: usize,
    fail_threshold: usize,
    last_poll_sig: String,
    last_poll_resp_hash: String,
    saw_sleep: bool,
    poll_repeats: usize,
    last_fail_sig: String,
    last_fail_err: String,
    fail_repeats: usize,
}

impl Default for LoopGuard {
    fn default() -> Self {
        Self::new(3, 3)
    }
}

impl LoopGuard {
    pub fn new(poll_threshold: usize, fail_threshold: usize) -> Self {
        Self {
            poll_threshold: poll_threshold.clamp(2, 100),
            fail_threshold: fail_threshold.clamp(2, 100),
            last_poll_sig: String::new(),
            last_poll_resp_hash: String::new(),
            saw_sleep: false,
            poll_repeats: 0,
            last_fail_sig: String::new(),
            last_fail_err: String::new(),
            fail_repeats: 0,
        }
    }

    /// Observe one completed tool call and return `Err(reason)` if a runaway loop is detected.
    pub fn observe(
        &mut self,
        tool_name: &str,
        input_json: &str,
        output: &str,
        is_error: bool,
    ) -> Result<(), String> {
        let call_sig = format!("{}:{}", tool_name, canonical_compact(input_json));

        // 1. Failure loop detection
        if is_error {
            let err_hash = sha256_hex(output.trim());
            if call_sig == self.last_fail_sig && err_hash == self.last_fail_err {
                self.fail_repeats += 1;
            } else {
                self.last_fail_sig = call_sig.clone();
                self.last_fail_err = err_hash;
                self.fail_repeats = 1;
            }
            if self.fail_repeats >= self.fail_threshold {
                return Err(tr!(
                    "Dihentikan karena berulang: '{}' gagal {} kali berturut-turut dengan kesalahan yang sama",
                    "Stopped because it repeats: '{}' failed {} times in a row with the same error",
                    tool_name, self.fail_repeats
                ));
            }
        } else {
            self.fail_repeats = 0;
            self.last_fail_sig.clear();
            self.last_fail_err.clear();
        }

        // 2. Polling loop detection
        if tool_name == "sleep" {
            self.saw_sleep = true;
            return Ok(());
        }

        if is_platform_reset_tool(tool_name) || is_mutating_call(tool_name, input_json) {
            self.reset_poll();
            return Ok(());
        }

        if tool_name == "bash_exec" && is_bash_only_sleep(input_json) {
            self.saw_sleep = true;
            return Ok(());
        }
        if tool_name == "bash_exec" && has_bash_sleep(input_json) {
            self.saw_sleep = true;
        }

        let resp_hash = sha256_hex(output.trim());
        if call_sig == self.last_poll_sig && resp_hash == self.last_poll_resp_hash {
            if self.saw_sleep {
                self.poll_repeats += 1;
            }
        } else {
            self.last_poll_sig = call_sig;
            self.last_poll_resp_hash = resp_hash;
            self.poll_repeats = 1;
            self.saw_sleep = false;
        }

        if self.poll_repeats >= self.poll_threshold {
            return Err(tr!(
                "Dihentikan karena berulang: '{}' dipanggil {} kali dan selalu mendapat jawaban yang sama",
                "Stopped because it repeats: '{}' was called {} times and always got the same answer",
                tool_name, self.poll_repeats
            ));
        }

        Ok(())
    }

    fn reset_poll(&mut self) {
        self.last_poll_sig.clear();
        self.last_poll_resp_hash.clear();
        self.saw_sleep = false;
        self.poll_repeats = 0;
    }
}

fn is_platform_reset_tool(name: &str) -> bool {
    matches!(
        name,
        "record_fact"
            | "report_finding"
            | "insert_assets"
            | "ask_operator"
            | "todo_write"
            | "add_intent"
            | "prove_goal"
    )
}

fn is_mutating_call(tool_name: &str, input_json: &str) -> bool {
    if tool_name == "web_fetch" || tool_name == "raw_http" {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(input_json) {
            if let Some(m) = v.get("method").and_then(|m| m.as_str()) {
                return matches!(
                    m.to_ascii_uppercase().as_str(),
                    "POST" | "PUT" | "PATCH" | "DELETE"
                );
            }
        }
    }
    if tool_name == "bash_exec" {
        static MUTATE_RE: OnceLock<Regex> = OnceLock::new();
        let re = MUTATE_RE.get_or_init(|| {
            Regex::new(r#"(?i)(?:-X|--request)\s*=*\s*['"]?(?:POST|PUT|PATCH|DELETE)\b|(?:-d|--data|-F|--form)\b"#).unwrap()
        });
        return re.is_match(input_json);
    }
    false
}

fn has_bash_sleep(input_json: &str) -> bool {
    static SLEEP_RE: OnceLock<Regex> = OnceLock::new();
    let re = SLEEP_RE.get_or_init(|| Regex::new(r"(?i)(?:^|[;&|\s])sleep\s+[0-9]+").unwrap());
    re.is_match(input_json)
}

fn is_bash_only_sleep(input_json: &str) -> bool {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(input_json) {
        if let Some(cmd) = v.get("command").and_then(|c| c.as_str()) {
            static ONLY_SLEEP_RE: OnceLock<Regex> = OnceLock::new();
            let re = ONLY_SLEEP_RE
                .get_or_init(|| Regex::new(r"(?i)^\s*sleep\s+[0-9]+\s*$").unwrap());
            return re.is_match(cmd);
        }
    }
    false
}

fn canonical_compact(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sha256_hex(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failure_loop_triggers() {
        let mut g = LoopGuard::new(3, 3);
        assert!(g.observe("bash_exec", r#"{"command":"curl x"}"#, "conn refused", true).is_ok());
        assert!(g.observe("bash_exec", r#"{"command":"curl x"}"#, "conn refused", true).is_ok());
        assert!(g.observe("bash_exec", r#"{"command":"curl x"}"#, "conn refused", true).is_err());
    }

    #[test]
    fn stopping_reason_follows_the_language() {
        use crate::i18n::{set_current, Lang};
        for (lang, text) in [(Lang::Id, "gagal 2 kali berturut-turut"), (Lang::En, "failed 2 times in a row")] {
            set_current(lang);
            let mut g = LoopGuard::new(2, 2);
            g.observe("bash_exec", "{}", "conn refused", true).unwrap();
            let reason = g.observe("bash_exec", "{}", "conn refused", true).unwrap_err();
            assert!(reason.contains(text), "{reason}");
            let mut g = LoopGuard::new(2, 2);
            g.observe("web_fetch", "{}", "pending", false).unwrap();
            g.observe("sleep", "{}", "ok", false).unwrap();
            let reason = g.observe("web_fetch", "{}", "pending", false).unwrap_err();
            assert_eq!(reason.contains("jawaban yang sama"), lang == Lang::Id, "{reason}");
        }
    }

    #[test]
    fn test_poll_loop_triggers_with_sleep() {
        let mut g = LoopGuard::new(3, 3);
        assert!(g.observe("web_fetch", r#"{"url":"https://t/status"}"#, "pending", false).is_ok());
        assert!(g.observe("sleep", r#"{"seconds":5}"#, "ok", false).is_ok());
        assert!(g.observe("web_fetch", r#"{"url":"https://t/status"}"#, "pending", false).is_ok());
        assert!(g.observe("sleep", r#"{"seconds":5}"#, "ok", false).is_ok());
        assert!(g.observe("web_fetch", r#"{"url":"https://t/status"}"#, "pending", false).is_err());
    }
}
