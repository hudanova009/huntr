use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

const ARGV_MAX_TOKENS: usize = 8;

/// Port of ARTEX `intercept/argv.go`: arity table mapping program(+subcommands) to prefix token count.
fn arity_table() -> &'static HashMap<&'static str, usize> {
    static TABLE: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    TABLE.get_or_init(|| {
        HashMap::from([
            ("cat", 1),
            ("cd", 1),
            ("ls", 1),
            ("rm", 1),
            ("grep", 1),
            ("head", 1),
            ("tail", 1),
            ("echo", 1),
            ("pwd", 1),
            ("find", 1),
            ("curl", 1),
            ("wget", 1),
            ("nmap", 1),
            ("nuclei", 1),
            ("httpx", 1),
            ("ffuf", 1),
            ("sqlmap", 1),
            ("git", 2),
            ("npm", 2),
            ("docker", 2),
            ("kubectl", 2),
            ("terraform", 2),
            ("cargo", 2),
            ("npm run", 3),
            ("docker compose", 3),
            ("kubectl rollout", 3),
            ("git config", 3),
            ("gcloud", 3),
            ("gh", 3),
            ("aws", 3),
        ])
    })
}

fn is_wrapper_program(prog: &str) -> bool {
    matches!(
        prog,
        "command" | "builtin" | "env" | "exec" | "eval" | "sudo" | "xargs" | "sh" | "bash" | "zsh" | "powershell" | "pwsh" | "cmd"
    )
}

#[derive(Debug, Clone)]
pub struct ArgvWord {
    pub value: String,
    pub literal: bool,
}

/// Strictly parses a single simple shell command.
/// Rejects pipelines (`|`), lists (`;`, `&&`, `||`), redirections (`>`, `<`), background (`&`),
/// command/parameter substitutions (`$`, `` ` ``), subshells (`(`, `)`), prefix env assignments (`FOO=1 cmd`),
/// and wrapper programs (`env`, `sudo`, `eval`, `exec`, `command`, `builtin`, `sh`, `bash`).
pub fn parse_simple_command(command: &str) -> Result<Vec<ArgvWord>> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("empty command"));
    }

    let mut words = Vec::new();
    let mut current = String::new();
    let mut current_literal = true;
    let mut in_word = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = trimmed.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                current.push(c);
            }
            continue;
        }
        if in_double {
            match c {
                '"' => in_double = false,
                '\\' => {
                    current_literal = false;
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                '$' | '`' => {
                    return Err(anyhow!("command contains an expansion or substitution"));
                }
                _ => current.push(c),
            }
            continue;
        }

        match c {
            '\'' => {
                in_single = true;
                in_word = true;
            }
            '"' => {
                in_double = true;
                in_word = true;
            }
            '\\' => {
                in_word = true;
                current_literal = false;
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '|' | ';' | '&' | '>' | '<' | '(' | ')' | '`' | '$' | '\n' | '\r' => {
                return Err(anyhow!(
                    "not a single simple command (metacharacter '{}' forbidden)",
                    c
                ));
            }
            w if w.is_whitespace() => {
                if in_word {
                    words.push(ArgvWord {
                        value: std::mem::take(&mut current),
                        literal: current_literal,
                    });
                    current_literal = true;
                    in_word = false;
                }
            }
            '*' | '?' | '[' | ']' | '{' | '}' | '~' => {
                in_word = true;
                current_literal = false;
                current.push(c);
            }
            _ => {
                in_word = true;
                current.push(c);
            }
        }
    }

    if in_single || in_double {
        return Err(anyhow!("unterminated quote in command"));
    }
    if in_word {
        words.push(ArgvWord {
            value: current,
            literal: current_literal,
        });
    }
    if words.is_empty() {
        return Err(anyhow!("not a single simple command"));
    }

    // Reject prefix assignment like `FOO=bar cmd`
    if words[0].value.contains('=') && !words[0].value.starts_with('=') {
        return Err(anyhow!("command has a prefix assignment"));
    }

    let base_prog = program_name(&words[0].value);
    if is_wrapper_program(base_prog) {
        return Err(anyhow!(
            "program '{}' is a wrapper that executes arguments as another command",
            base_prog
        ));
    }

    Ok(words)
}

fn program_name(tok: &str) -> &str {
    Path::new(tok)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(tok)
}

fn argv_prefix_len(tokens: &[String]) -> usize {
    if tokens.is_empty() {
        return 0;
    }
    let table = arity_table();
    let mut key_tokens = tokens.to_vec();
    key_tokens[0] = program_name(&tokens[0]).to_string();
    for n in (1..=key_tokens.len()).rev() {
        let joined = key_tokens[..n].join(" ");
        if let Some(&arity) = table.get(joined.as_str()) {
            return arity.min(tokens.len());
        }
    }
    1.min(tokens.len())
}

pub fn check_argv_token(tok: &str) -> Result<()> {
    if tok.is_empty() {
        return Err(anyhow!("argv token is empty"));
    }
    if tok.starts_with('-') {
        return Err(anyhow!(
            "token '{}' is a flag; argv prefix only holds program and subcommands",
            tok
        ));
    }
    if tok
        .chars()
        .any(|c| matches!(c, ';' | '&' | '|' | '>' | '<' | '`' | '$' | '(' | ')') || c.is_whitespace())
    {
        return Err(anyhow!("token '{}' contains shell metacharacter or whitespace", tok));
    }
    Ok(())
}

/// Derive the strict argv prefix of a Bash command (e.g. `"git push --force"` -> `["git", "push"]`).
/// Rejects flags before subcommands (`"git -C /repo push"` -> Err), pipelines, substitutions, wrappers.
pub fn argv_prefix(command: &str) -> Result<Vec<String>> {
    let words = parse_simple_command(command)?;
    let tokens: Vec<String> = words
        .iter()
        .map(|w| {
            if w.literal {
                w.value.clone()
            } else {
                "\0".to_string()
            }
        })
        .collect();
    let n = argv_prefix_len(&tokens);
    for w in &words[..n] {
        if !w.literal {
            return Err(anyhow!("prefix token is not literal text"));
        }
        check_argv_token(&w.value)?;
    }
    let mut out = tokens[..n].to_vec();
    out[0] = program_name(&out[0]).to_string();
    Ok(out)
}

/// Validate a JSON array argv rule pattern, e.g. `["git","push"]`.
pub fn parse_argv_pattern(pattern: &str) -> Result<Vec<String>> {
    let tokens: Vec<String> = serde_json::from_str(pattern)
        .map_err(|e| anyhow!("argv pattern must be a JSON string array: {}", e))?;
    if tokens.is_empty() || tokens.len() > ARGV_MAX_TOKENS {
        return Err(anyhow!("argv pattern must have 1..={} tokens", ARGV_MAX_TOKENS));
    }
    for tok in &tokens {
        check_argv_token(tok)?;
    }
    Ok(tokens)
}

pub fn argv_rule_matches(pattern_tokens: &[String], command: &str) -> bool {
    let Ok(prefix) = argv_prefix(command) else {
        return false;
    };
    prefix == pattern_tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_argv_prefix_matching() {
        let pat = parse_argv_pattern(r#"["git","push"]"#).unwrap();
        assert!(argv_rule_matches(&pat, "git push --force origin main"));
        assert!(argv_rule_matches(&pat, "/usr/bin/git push"));
        assert!(!argv_rule_matches(&pat, "git -C /repo push"));
        assert!(!argv_rule_matches(&pat, "git push | cat"));
        assert!(!argv_rule_matches(&pat, "env git push"));
        assert!(!argv_rule_matches(&pat, "git push $(id)"));
    }
}
