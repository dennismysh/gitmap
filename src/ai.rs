//! Recognizes commits made by, or with the help of, AI coding tools, going by
//! the marks those tools leave in git. Work without a mark can't be recognized.

/// An AI tool that worked on a commit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AiMark {
    pub tool: &'static str,
    /// The model, if the commit names it, such as "Opus 4.6"
    pub model: Option<String>,
}

/// Author and co-author emails
const EMAILS: &[(&str, &str)] = &[
    ("noreply@anthropic.com", "Claude"),
    ("copilot@github.com", "GitHub Copilot"),
    ("cursoragent@cursor.com", "Cursor"),
    ("noreply@openai.com", "Codex"),
    ("codex@openai.com", "Codex"),
    ("openhands@all-hands.dev", "OpenHands"),
    ("noreply@opencode.ai", "opencode"),
    ("amp@ampcode.com", "Amp"),
    ("agent@warp.dev", "Warp"),
    ("junie@jetbrains.com", "Junie"),
    ("crush@charm.land", "Crush"),
    ("roomote@roocode.com", "Roo Code"),
    ("aider@aider.chat", "aider"),
    ("noreply@aider.chat", "aider"),
];

/// GitHub accounts, without "[bot]"
const ACCOUNTS: &[(&str, &str)] = &[
    ("claude", "Claude"),
    ("copilot", "GitHub Copilot"),
    ("copilot-swe-agent", "GitHub Copilot"),
    ("cursor", "Cursor"),
    ("chatgpt-codex-connector", "Codex"),
    ("devin-ai-integration", "Devin"),
    ("google-labs-jules", "Jules"),
    ("gemini-code-assist", "Gemini"),
    ("gemini-cli", "Gemini"),
    ("lovable-dev", "Lovable"),
    ("codegen-sh", "Codegen"),
    ("sweep-ai", "Sweep"),
    ("coderabbitai", "CodeRabbit"),
    ("sourcery-ai", "Sourcery"),
];

/// Lines some tools add to the message instead of a co-author
const FOOTERS: &[(&str, &str)] = &[
    ("generated with [claude code]", "Claude"),
    ("generated with claude code", "Claude"),
    ("made with cursor", "Cursor"),
    ("made with [cursor]", "Cursor"),
    ("made-with: cursor", "Cursor"),
];

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(name, _)| key.eq_ignore_ascii_case(name)).map(|(_, tool)| *tool)
}

/// The AI tool behind an author or co-author, if it is one.
///
/// A name alone is not enough unless it can only be a tool: people are called
/// Claude and Devin too.
pub fn identify(name: &str, email: &str) -> Option<AiMark> {
    let bot_name = name.strip_suffix("[bot]");
    // GitHub's private addresses look like 123+account@users.noreply.github.com.
    // Bots have "[bot]" there, except for Copilot.
    let bot_email = email
        .strip_suffix("@users.noreply.github.com")
        .map(|local| local.split_once('+').map_or(local, |(_, account)| account))
        .and_then(|account| match account {
            "Copilot" => Some(account),
            _ => account.strip_suffix("[bot]"),
        });
    let unmistakable = lookup(ACCOUNTS, name).filter(|_| name.contains('-'));
    let tool = lookup(EMAILS, email)
        .or_else(|| bot_email.and_then(|account| lookup(ACCOUNTS, account)))
        .or_else(|| bot_name.and_then(|account| lookup(ACCOUNTS, account)))
        .or(unmistakable)
        .or_else(|| (name.starts_with("aider (") || name.ends_with(" (aider)")).then_some("aider"))?;
    Some(AiMark {
        tool,
        model: model(tool, name),
    })
}

/// The model in names like "Claude Opus 4.6 (1M context)" and "aider (gpt-4o)".
fn model(tool: &str, name: &str) -> Option<String> {
    let model = match tool {
        "Claude" => name.strip_prefix("Claude ")?.split(" (").next()?,
        "aider" => name.strip_prefix("aider (")?.strip_suffix(')')?,
        _ => return None,
    };
    let model = model.trim();
    (!model.is_empty() && model != "Code").then(|| model.to_string())
}

/// Every AI tool that a commit names as its author, as a co-author or in a
/// footer. Each model is listed once.
pub fn marks(author_name: &str, author_email: &str, message: &str) -> Vec<AiMark> {
    let mut marks: Vec<AiMark> = message.lines().filter_map(mark_in_line).collect();
    marks.extend(identify(author_name, author_email));

    // One mark can name the model and another only the tool
    let named: Vec<&str> = marks.iter().filter(|m| m.model.is_some()).map(|m| m.tool).collect();
    let mut unique: Vec<AiMark> = Vec::new();
    for mark in &marks {
        let is_vague = mark.model.is_none() && named.contains(&mark.tool);
        if !is_vague && !unique.contains(mark) {
            unique.push(mark.clone());
        }
    }
    unique
}

/// The people a message names as co-authors, without AIs and bots.
pub fn human_co_authors(message: &str) -> impl Iterator<Item = (&str, &str)> {
    message
        .lines()
        .filter_map(co_author)
        .filter(|(name, email)| !name.ends_with("[bot]") && identify(name, email).is_none())
}

/// The name and email in a "Co-authored-by: Name <email>" line.
fn co_author(line: &str) -> Option<(&str, &str)> {
    const CO_AUTHOR: &str = "co-authored-by:";
    let line = line.trim();
    if !line.get(..CO_AUTHOR.len())?.eq_ignore_ascii_case(CO_AUTHOR) {
        return None;
    }
    let (name, email) = line[CO_AUTHOR.len()..].rsplit_once('<')?;
    Some((name.trim(), email.trim_end_matches('>').trim()))
}

fn mark_in_line(line: &str) -> Option<AiMark> {
    if let Some((name, email)) = co_author(line) {
        return identify(name, email);
    }
    let text = line.trim().trim_start_matches(|c: char| !c.is_alphanumeric()).to_ascii_lowercase();
    FOOTERS
        .iter()
        .find(|(footer, _)| text.starts_with(footer))
        .map(|(_, tool)| AiMark { tool, model: None })
}
