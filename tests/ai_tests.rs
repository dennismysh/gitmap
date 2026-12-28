use gitmap::ai::{identify, marks, AiMark};

fn mark(tool: &'static str, model: Option<&str>) -> AiMark {
    AiMark { tool, model: model.map(str::to_string) }
}

#[test]
fn co_author_names_tool_and_model() {
    let message = "feat: x\n\nCo-Authored-By: Claude Opus 4.6 (1M context) <noreply@anthropic.com>";
    assert_eq!(marks("Me", "me@example.com", message), [mark("Claude", Some("Opus 4.6"))]);

    let message = "x\n\nco-authored-by: Cursor <cursoragent@cursor.com>\n\
        Co-authored-by: Copilot <copilot@github.com>";
    assert_eq!(
        marks("Me", "me@example.com", message),
        [mark("Cursor", None), mark("GitHub Copilot", None)]
    );
}

#[test]
fn author_can_be_an_ai() {
    for (name, email, tool) in [
        ("Claude", "noreply@anthropic.com", "Claude"),
        ("claude[bot]", "209825114+claude[bot]@users.noreply.github.com", "Claude"),
        ("Copilot", "198982749+Copilot@users.noreply.github.com", "GitHub Copilot"),
        ("google-labs-jules[bot]", "1+google-labs-jules[bot]@users.noreply.github.com", "Jules"),
        ("devin-ai-integration[bot]", "anything@example.com", "Devin"),
    ] {
        assert_eq!(identify(name, email), Some(mark(tool, None)), "{name} <{email}>");
    }
    assert_eq!(identify("Me (aider)", "me@example.com"), Some(mark("aider", None)));
    assert_eq!(identify("aider (gpt-4o)", "x@example.com"), Some(mark("aider", Some("gpt-4o"))));
}

#[test]
fn people_with_the_same_name_are_people() {
    for (name, email) in [
        ("Claude", "claude@example.com"),
        ("Claude Monet", "monet@example.com"),
        ("Devin", "devin@example.com"),
        ("cursor", "12+cursor@users.noreply.github.com"),
        ("dependabot[bot]", "49699333+dependabot[bot]@users.noreply.github.com"),
    ] {
        assert_eq!(identify(name, email), None, "{name} <{email}>");
    }
    assert!(marks("Me", "me@example.com", "Explain how pages made with cursor work").is_empty());
}

#[test]
fn a_tool_marked_twice_counts_once() {
    let message = "x\n\n\u{1f916} Generated with [Claude Code](https://claude.com/claude-code)\n\n\
        Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>";
    let expected = [mark("Claude", Some("Opus 5.6"))];
    assert_eq!(marks("Claude", "noreply@anthropic.com", message), expected);
}
