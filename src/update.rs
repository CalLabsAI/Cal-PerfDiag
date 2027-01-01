// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Asks GitHub for the newest release, only when the user presses the button for it. Nothing about
//! this PC is sent, and nothing is downloaded: a newer version is shown on its page in the browser.
use crate::web;

/// This version.
pub const OWN: &str = env!("CARGO_PKG_VERSION");
/// The page of the newest release.
pub const PAGE: &str = "https://github.com/CalLabsAI/Cal-PerfDiag/releases/latest";

/// How it stands with the look for a newer version.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Update {
    #[default]
    Unasked,
    Asking,
    Newest,
    /// A newer version, such as "0.3.1".
    Newer(String),
    Failed,
}

/// Asks GitHub, which can take several seconds.
pub fn look() -> Update {
    answer(get().as_deref())
}

fn answer(json: Option<&str>) -> Update {
    let Some(version) = json.and_then(tag) else { return Update::Failed };
    match (numbers(version), numbers(OWN)) {
        (Some(theirs), Some(own)) if theirs > own => Update::Newer(version.into()),
        (Some(_), Some(_)) => Update::Newest,
        _ => Update::Failed,
    }
}

/// The version in GitHub's answer. Quotes inside other texts there have a backslash before them,
/// so release notes cannot be taken for the tag.
fn tag(json: &str) -> Option<&str> {
    let rest = json.split_once("\"tag_name\"")?.1.trim_start().strip_prefix(':')?.trim_start();
    let tag = rest.strip_prefix('"')?.split_once('"')?.0;
    Some(tag.strip_prefix('v').unwrap_or(tag))
}

/// `None` unless it is exactly three numbers with dots between them.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())?);
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

fn get() -> Option<String> {
    web::get("api.github.com", "/repos/CalLabsAI/Cal-PerfDiag/releases/latest", "Accept: application/vnd.github+json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(numbers("0.10.0") > numbers("0.9.9") && numbers("1.0.0") > numbers("0.99.99"));
        for wrong in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1..3", "+1.2.3", "1.2.3-beta", "99999999999.0.0"] {
            assert_eq!(numbers(wrong), None, "{wrong}");
        }
        assert!(numbers(OWN).is_some());
    }

    #[test]
    fn the_answer_of_github_is_understood() {
        let with = |tag: &str| answer(Some(&format!(r#"{{"id":1,"tag_name": "{tag}","name":"x"}}"#)));
        assert_eq!(with("v999.0.1"), Update::Newer("999.0.1".into()));
        assert_eq!(with("999.0.1"), Update::Newer("999.0.1".into()));
        assert_eq!([with(&format!("v{OWN}")), with("v0.0.75")], [Update::Newest, Update::Newest]);
        for wrong in ["nightly", "", "v1.2", "v9.9.9 & calc"] {
            assert_eq!(with(wrong), Update::Failed, "{wrong}");
        }
        let notes = r#"{"body":"a \"tag_name\": \"v999.0.0\" b","tag_name":"v0.0.1"}"#;
        assert_eq!(answer(Some(notes)), Update::Newest, "words in the notes are not the tag");
        assert_eq!([answer(None), answer(Some("")), answer(Some("<html>"))], [Update::Failed, Update::Failed, Update::Failed]);
    }

    /// Asks the real GitHub: `.\build.ps1 test github -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn github_answers() {
        let json = get().expect("no answer from GitHub");
        println!("newest release: {:?}, so {:?}", tag(&json), answer(Some(&json)));
        assert!(tag(&json).and_then(numbers).is_some());
    }
}
