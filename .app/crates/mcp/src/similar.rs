//! «Разрешать подобное»: правило, которое человек дал одному шагу, и проверка по нему следующих.
//!
//! Этот файл общий: программа Polygram составляет правило, а проверка шага его применяет.

const TOOL: &str = "tool ";
const COMMAND: &str = "command ";

/// Части составной команды. Подстановки и запись в файл прячут другой шаг, для них правила нет.
fn parts(command: &str) -> Option<Vec<Vec<&str>>> {
    if command.contains(['>', '<', '`', '$', '(', '{', '%']) {
        return None;
    }
    let parts: Vec<Vec<&str>> = command
        .split(['|', ';', '&', '\n'])
        .map(|part| part.split_whitespace().collect::<Vec<_>>())
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then_some(parts)
}

/// Перезапись чужой истории и удаление без вопросов подобными не считаются.
fn forced(words: &[&str]) -> bool {
    const KEYS: [&str; 9] = [
        "-f", "-rf", "-fr", "-d", "-D", "--delete", "--mirror", "--prune", "--hard",
    ];
    words.iter().any(|word| {
        word.starts_with("--force") || word.starts_with(['+', ':']) || KEYS.contains(word)
    })
}

/// Правило для шагов, подобных этому: действие сервиса целиком или программа с её подкомандой.
#[allow(dead_code)]
pub fn rule(tool: &str, command: &str) -> Option<String> {
    if command.trim().is_empty() {
        return tool.starts_with("mcp__").then(|| format!("{TOOL}{tool}"));
    }
    let parts = parts(command)?;
    // «cd папка && git push»: переход сам по себе ничего не делает.
    let mut real = parts.iter().filter(|words| words[0] != "cd");
    let words = real.next().filter(|_| real.next().is_none())?;
    // «python -c» выполнил бы что угодно, поэтому нужна подкоманда, а не ключ.
    let second = words
        .get(1)
        .filter(|word| !word.starts_with(['-', '/', '"', '\'']))?;
    (!forced(words)).then(|| format!("{COMMAND}{} {second}", words[0]))
}

/// Правило словами человека.
#[allow(dead_code)]
pub fn title(rule: &str) -> String {
    if let Some(command) = rule.strip_prefix(COMMAND) {
        return format!("команды {command}");
    }
    let tool = rule
        .strip_prefix(TOOL)
        .unwrap_or(rule)
        .trim_start_matches("mcp__");
    let (service, action) = tool.split_once("__").unwrap_or(("", tool));
    let service = service.trim_start_matches("claude_ai_").replace('_', " ");
    let action = action.replace('_', " ");
    if service.is_empty() || service.len() > 30 {
        action
    } else {
        format!("{action} в {service}")
    }
}

/// Все части шага человек уже разрешил раньше.
#[allow(dead_code)]
pub fn allowed(
    rules: &[String],
    tool: &str,
    command: &str,
    harmless: impl Fn(&str) -> bool,
) -> bool {
    if command.trim().is_empty() {
        return rules
            .iter()
            .any(|rule| rule.strip_prefix(TOOL) == Some(tool));
    }
    let known = |words: &[&str]| {
        !forced(words)
            && words.len() > 1
            && rules.iter().any(|rule| {
                rule.strip_prefix(COMMAND)
                    .is_some_and(|rule| rule.split(' ').eq(words[..2].iter().copied()))
            })
    };
    parts(command).is_some_and(|parts| {
        parts.iter().any(|words| known(words))
            && parts
                .iter()
                .all(|words| known(words) || harmless(&words.join(" ")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_covers_the_same_step_and_nothing_else() {
        let rule_of = |command: &str| rule("Bash", command);
        let push = rule_of("cd app && git push origin main").unwrap();
        assert_eq!(
            (push.as_str(), title(&push).as_str()),
            ("command git push", "команды git push")
        );
        let ok = |command: &str| {
            allowed(std::slice::from_ref(&push), "Bash", command, |part| {
                part.starts_with("cd ")
            })
        };
        assert!(ok("git push") && ok("cd app && git push origin dev"));
        for command in [
            "git push --force",
            "git push origin :main",
            "git push origin +main",
            "cd app",
            "git push; rm -rf x",
            "git pull",
            "git push $(cat key)",
            "npm publish",
            "git",
        ] {
            assert!(!ok(command), "{command}");
        }
        for command in [
            "python -c 'x'",
            "rm -rf x",
            "git push -f",
            "a b && c d",
            "echo x > y",
        ] {
            assert_eq!(rule_of(command), None, "{command}");
        }
        let post = rule("mcp__claude_ai_Buffer__create_post", "").unwrap();
        assert_eq!(title(&post), "create post в Buffer");
        assert!(allowed(
            &[post.clone()],
            "mcp__claude_ai_Buffer__create_post",
            "",
            |_| false
        ));
        assert!(!allowed(
            &[post],
            "mcp__claude_ai_Buffer__delete_post",
            "",
            |_| false
        ));
    }
}
