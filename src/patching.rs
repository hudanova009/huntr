//! Pure text logic for reading source files in pages and replacing or restoring
//! a single block of code. Shared by the local-folder and SSH backends so both
//! behave identically.

use crate::tr;
use anyhow::{anyhow, Result};
use std::fmt;

/// Why a block cannot be replaced safely. Messages are shown to the AI (so it
/// can retry) and to the programmer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockError {
    EmptySearch,
    EmptyReplacement,
    Unchanged,
    NotFound,
    Ambiguous(usize),
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            BlockError::EmptySearch => tr!("potongan kode asal kosong", "the original code block is empty"),
            BlockError::EmptyReplacement => tr!(
                "potongan pengganti kosong; sertakan baris di sekitarnya yang tetap dipertahankan",
                "the replacement block is empty; include the surrounding lines that stay"
            ),
            BlockError::Unchanged => {
                tr!("potongan pengganti sama dengan kode asal", "the replacement block equals the original code")
            }
            BlockError::NotFound => tr!("potongan kode tidak ditemukan di file", "the code block was not found in the file"),
            BlockError::Ambiguous(n) => tr!(
                "potongan kode muncul {} kali; sertakan lebih banyak baris di sekitarnya agar unik",
                "the code block appears {} times; include more surrounding lines to make it unique",
                n
            ),
        })
    }
}

impl std::error::Error for BlockError {}

/// One page of a file: whole lines from `start_line` (1-based), at most
/// `max_chars` characters, with a header and a hint for reading further.
pub fn page_text(content: &str, start_line: usize, max_chars: usize) -> Result<String> {
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    if total == 0 {
        return Ok("[file kosong]".to_string());
    }
    let start = start_line.max(1);
    if start > total {
        return Err(anyhow!(tr!("start_line {} melewati akhir file ({} baris)", "start_line {} is past the end of the file ({} lines)", start, total)));
    }

    let mut body = String::new();
    let mut used = 0usize;
    let mut end = start - 1;
    for line in &lines[start - 1..] {
        let len = line.chars().count() + 1;
        if used + len > max_chars {
            if end >= start {
                break;
            }
            // A single line longer than a page: show its beginning and move on.
            body.extend(line.chars().take(max_chars));
            body.push_str(" [baris dipotong]\n");
            end += 1;
            break;
        }
        body.push_str(line);
        body.push('\n');
        used += len;
        end += 1;
    }

    let mut out = format!("[baris {}–{} dari {}]\n{}", start, end, total, body);
    if end < total {
        out.push_str(&format!("[lanjut: panggil lagi dengan start_line={}]", end + 1));
    }
    Ok(out)
}

/// Result of writing one block into a project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Written { backup_rel: String },
    /// The file no longer matches; nothing was written.
    Conflict(String),
}

/// `<file>.haven.bak`: the file as it was before HAVEN first changed it.
pub fn backup_name(rel_path: &str) -> String {
    format!("{}.haven.bak", rel_path.trim().replace('\\', "/").trim_start_matches('/'))
}

fn to_lf(s: &str) -> String {
    s.replace("\r\n", "\n")
}

fn to_crlf(s: &str) -> String {
    to_lf(s).replace('\n', "\r\n")
}

/// Replace the single occurrence of `search` in `current` with `replace`.
/// Line endings of the blocks are adapted to the file.
pub fn apply_block(current: &str, search: &str, replace: &str) -> Result<String, BlockError> {
    if search.trim().is_empty() {
        return Err(BlockError::EmptySearch);
    }
    let lf = to_lf(search);
    let crlf = to_crlf(search);
    let n_lf = current.matches(lf.as_str()).count();
    let n_crlf = if crlf == lf { 0 } else { current.matches(crlf.as_str()).count() };
    match n_lf + n_crlf {
        0 => return Err(BlockError::NotFound),
        1 => {}
        n => return Err(BlockError::Ambiguous(n)),
    }
    // A multi-line block tells us its own line ending; a one-line block follows the file.
    let use_crlf = if crlf == lf { current.contains("\r\n") } else { n_crlf == 1 };
    let (from, to) = if use_crlf { (crlf, to_crlf(replace)) } else { (lf, to_lf(replace)) };
    Ok(current.replacen(from.as_str(), &to, 1))
}

/// Undo `apply_block`, leaving every other change in the file alone.
pub fn revert_block(current: &str, search: &str, replace: &str) -> Result<String, BlockError> {
    apply_block(current, replace, search)
}

/// Check a proposed patch and return the patched text. Only patches that can
/// also be undone with certainty are accepted.
pub fn validate_proposal(current: &str, search: &str, replace: &str) -> Result<String, BlockError> {
    if replace.trim().is_empty() {
        return Err(BlockError::EmptyReplacement);
    }
    if to_lf(search) == to_lf(replace) {
        return Err(BlockError::Unchanged);
    }
    let patched = apply_block(current, search, replace)?;
    let restored = revert_block(&patched, search, replace)?;
    if restored != current {
        return Err(BlockError::Ambiguous(2));
    }
    Ok(patched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_reaches_code_beyond_first_page() {
        let content: String = (1..=500)
            .map(|n| format!("line {n} {}\n", "x".repeat(40)))
            .collect();
        let first = page_text(&content, 1, 10_000).unwrap();
        assert!(first.starts_with("[baris 1–"));
        assert!(first.contains("dari 500]"));
        assert!(!first.contains("line 400 "));
        assert!(first.contains("start_line="));
        let later = page_text(&content, 400, 10_000).unwrap();
        assert!(later.contains("line 400 ") && later.contains("line 500 "));
        assert!(!later.contains("start_line="));
        assert!(page_text(&content, 501, 10_000).is_err());
    }

    #[test]
    fn page_cuts_a_single_huge_line() {
        let out = page_text(&"a".repeat(50_000), 1, 10_000).unwrap();
        assert!(out.chars().count() < 10_300);
        assert!(out.contains("[baris dipotong]"));
    }

    #[test]
    fn page_of_an_empty_file_is_not_an_error() {
        assert!(page_text("", 1, 10_000).unwrap().contains("kosong"));
    }

    #[test]
    fn second_block_keeps_the_first_fix() {
        let v0 = "a = 1\nb = 2\nc = 3\n";
        let v1 = apply_block(v0, "a = 1", "a = 10").unwrap();
        let v2 = apply_block(&v1, "c = 3", "c = 30").unwrap();
        assert_eq!(v2, "a = 10\nb = 2\nc = 30\n");
        assert_eq!(
            revert_block(&v2, "a = 1", "a = 10").unwrap(),
            "a = 1\nb = 2\nc = 30\n"
        );
    }

    #[test]
    fn crlf_file_matches_lf_block_and_stays_crlf() {
        let out = apply_block("x\r\ny\r\nz\r\n", "x\ny", "x\nY2").unwrap();
        assert_eq!(out, "x\r\nY2\r\nz\r\n");
        // A one-line search with a multi-line replacement must follow the file too.
        let out = apply_block("x\r\ny\r\n", "y", "y1\ny2").unwrap();
        assert_eq!(out, "x\r\ny1\r\ny2\r\n");
    }

    #[test]
    fn unsafe_blocks_are_refused() {
        assert_eq!(apply_block("a\na\n", "a", "b"), Err(BlockError::Ambiguous(2)));
        assert_eq!(apply_block("a\n", "zz", "b"), Err(BlockError::NotFound));
        assert_eq!(apply_block("a\n", "", "b"), Err(BlockError::EmptySearch));
        assert_eq!(
            validate_proposal("a\n", "a", "  "),
            Err(BlockError::EmptyReplacement)
        );
        assert_eq!(validate_proposal("a\n", "a", "a"), Err(BlockError::Unchanged));
        // A result that could not be undone with certainty is refused as well.
        assert_eq!(
            validate_proposal("a\nb\n", "a", "b"),
            Err(BlockError::Ambiguous(2))
        );
    }
}
