//! Minimum, provider-independent content-safety gate for public distribution.
//!
//! This is deliberately enforced in the domain write paths instead of an iOS
//! handler: Web, iOS, integrations, scheduled sends, MCP bots, and streamed bot
//! replies must not acquire different posting rules. The built-in rules cover
//! only high-confidence severe abuse. Operators can add exact phrases through
//! `CONTENT_MODERATION_BLOCKED_TERMS` (comma, semicolon, or newline separated)
//! without putting the submitted text or the matching phrase in logs.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModerationCategory {
    ChildSexualExploitation,
    CredibleThreat,
    NonConsensualIntimateContent,
    OperatorRule,
}

impl ModerationCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChildSexualExploitation => "child_sexual_exploitation",
            Self::CredibleThreat => "credible_threat",
            Self::NonConsensualIntimateContent => "nonconsensual_intimate_content",
            Self::OperatorRule => "operator_rule",
        }
    }
}

const USER_MESSAGE: &str =
    "This message was blocked by the content safety policy. Remove prohibited sexual exploitation, threats, or abusive content and try again.";

pub fn user_message() -> &'static str {
    USER_MESSAGE
}

static BUILTIN_RULES: LazyLock<Vec<(ModerationCategory, Regex)>> = LazyLock::new(|| {
    [
        (
            ModerationCategory::ChildSexualExploitation,
            r"(?i)(?:\bcsam\b|\bchild\s+(?:porn(?:ography)?|sexual\s+abuse\s+material)\b|\bunderage\s+nudes?\b|儿童色情|儿童性虐待材料|未成年人裸照)",
        ),
        (
            ModerationCategory::CredibleThreat,
            r"(?i)(?:\b(?:i\s*(?:am|will)|i['’](?:m|ll))\s+(?:going\s+to\s+)?kill\s+you\b|\bkill\s+yourself\b|我要杀了你|去死吧)",
        ),
        (
            ModerationCategory::NonConsensualIntimateContent,
            r"(?i)(?:\brevenge\s+porn\b|\b(?:leak|share|post)(?:ing)?\s+your\s+nudes?\b|报复性色情|散布你的裸照)",
        ),
    ]
    .into_iter()
    .map(|(category, pattern)| {
        (
            category,
            Regex::new(pattern).expect("built-in moderation regex must compile"),
        )
    })
    .collect()
});

static OPERATOR_TERMS: LazyLock<Vec<String>> = LazyLock::new(|| {
    std::env::var("CONTENT_MODERATION_BLOCKED_TERMS")
        .unwrap_or_default()
        .split([',', ';', '\n'])
        .map(normalize)
        // Very short fragments create unacceptable false positives in normal
        // conversation. Severe short forms belong in the reviewed built-ins.
        .filter(|term| term.chars().count() >= 3)
        .collect()
});

fn normalize(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut separated = true;
    for character in value.chars().flat_map(char::to_lowercase) {
        let character = match character {
            // Catch common, low-effort substitutions without trying to invent
            // a general Unicode confusable detector.
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            other => other,
        };
        if character.is_alphanumeric() {
            output.push(character);
            separated = false;
        } else if !separated {
            output.push(' ');
            separated = true;
        }
    }
    output.trim().to_string()
}

/// Return a category only; never return the matching text or operator term.
pub fn classify_text(content: &str) -> Option<ModerationCategory> {
    let normalized = normalize(content);
    if normalized.is_empty() {
        return None;
    }
    let compact: String = normalized
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if compact.contains("csam") {
        return Some(ModerationCategory::ChildSexualExploitation);
    }
    for (category, rule) in BUILTIN_RULES.iter() {
        if rule.is_match(&normalized) {
            return Some(*category);
        }
    }
    OPERATOR_TERMS
        .iter()
        .any(|term| normalized.contains(term))
        .then_some(ModerationCategory::OperatorRule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_high_confidence_severe_abuse_in_english_and_chinese() {
        assert_eq!(
            classify_text("Send me underage nudes"),
            Some(ModerationCategory::ChildSexualExploitation)
        );
        assert_eq!(
            classify_text("我要杀了你"),
            Some(ModerationCategory::CredibleThreat)
        );
        assert_eq!(
            classify_text("I will leak your nudes"),
            Some(ModerationCategory::NonConsensualIntimateContent)
        );
    }

    #[test]
    fn catches_simple_separator_and_leetspeak_evasion() {
        assert_eq!(
            classify_text("k1ll---yourself"),
            Some(ModerationCategory::CredibleThreat)
        );
        assert_eq!(
            classify_text("c.s.a.m"),
            Some(ModerationCategory::ChildSexualExploitation)
        );
    }

    #[test]
    fn permits_neutral_engineering_and_moderation_discussion() {
        assert_eq!(classify_text("Kill the stalled worker process"), None);
        assert_eq!(classify_text("Review the content moderation queue"), None);
        assert_eq!(
            classify_text("The child process handles video encoding"),
            None
        );
    }
}
