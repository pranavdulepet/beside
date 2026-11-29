use crate::{conversation::words, desk_tools::asked_speaker};
use std::collections::HashSet;

// Choose within the caller's actual budget. Cutting a larger winning window
// afterward can remove the only sentence that caused the passage to match.
fn window(text: &str, query: &HashSet<String>, size: usize) -> String {
    let chars: Vec<_> = text.chars().collect();
    if chars.len() <= size {
        return text.to_owned();
    }
    let last = chars.len() - size;
    let mut best = (0, 0);
    for start in (0..last)
        .step_by((size / 3).max(1))
        .chain(std::iter::once(last))
    {
        let slice: String = chars[start..start + size].iter().collect();
        let score = words(&slice).intersection(query).count();
        if score > best.0 {
            best = (score, start);
        }
    }
    chars[best.1..best.1 + size].iter().collect()
}

fn role(line: &str) -> Option<&'static str> {
    let (label, _) = line.trim_start().split_once(':')?;
    if label.len() > 9 {
        return None;
    }
    match label.to_ascii_lowercase().as_str() {
        "user" | "me" | "human" => Some("user"),
        "assistant" | "beside" | "chatgpt" | "claude" => Some("assistant"),
        _ => None,
    }
}

pub(crate) fn excerpt(body: &str, question: &str) -> String {
    window(body, &words(question), 950)
}

pub(crate) fn model_passage(body: &str, question: &str, size: usize) -> String {
    if body.chars().take(size + 1).count() <= size {
        return body.to_owned();
    }
    let query = words(question);
    let speaker = asked_speaker(question);
    let asks_about_self = question.split(|c: char| !c.is_alphabetic()).any(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "i" | "my" | "mine" | "me" | "we" | "our"
        )
    });
    let mut turns = Vec::new();
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        if let Some(role) = role(line) {
            turns.push((role, offset));
        }
        offset += line.len();
    }
    // In a transcript the user's own detail can sit between two much longer
    // assistant replies. Respect explicit speakers while leaving plain notes intact.
    if (asks_about_self || speaker == "assistant")
        && turns.iter().any(|t| t.0 == "user")
        && turns.iter().any(|t| t.0 == "assistant")
    {
        let wants_question =
            query.contains("question") || question.to_lowercase().contains("did i ask");
        let mut candidates = Vec::new();
        for (i, &(role, start)) in turns.iter().enumerate() {
            if role != speaker {
                continue;
            }
            let end = turns.get(i + 1).map_or(body.len(), |t| t.1);
            let text = body[start..end].trim();
            let statements: String = text
                .split_inclusive(['.', '!', '?'])
                .filter(|s| wants_question || !s.trim_end().ends_with('?'))
                .collect();
            let supported = words(&statements).intersection(&query).count();
            let overlap = words(text).intersection(&query).count();
            if overlap >= 2 {
                candidates.push(((supported, overlap), i, text));
            }
        }
        candidates.sort_by_key(|&(score, i, _)| (std::cmp::Reverse(score), i));
        if let Some(&(_, first_at, first)) = candidates.first() {
            if let Some(&((weight, _), second_at, second)) = candidates.get(1) {
                if weight >= 2 && first.chars().count() + second.chars().count() + 3 <= size {
                    return if first_at < second_at {
                        format!("{first}\n…\n{second}")
                    } else {
                        format!("{second}\n…\n{first}")
                    };
                }
            }
            return window(first, &query, size);
        }
    }
    window(body, &query, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_tool_excerpt_keeps_the_matching_line_below_the_fold() {
        let body = format!(
            "{}\nThe transfer locker opens with a bronze key.\n{}",
            "静かな部屋 ".repeat(120),
            "End of notes. ".repeat(8)
        );
        let text = model_passage(&body, "Which key opens the transfer locker?", 320);
        assert!(text.contains("bronze key"));
        assert!(text.chars().count() <= 320 && body.contains(&text));
    }

    #[test]
    fn recall_distinguishes_the_authors_choice_from_an_assistants_suggestion() {
        let text = format!("Assistant: For your envelope lining I recommended indigo. {}\nMe: I picked russet for the envelope lining.\nBeside: {}", "Press the flap. ".repeat(60), "Many papers can work. ".repeat(50));
        assert!(model_passage(&text, "Which envelope lining did I pick?", 320).contains("russet"));
        assert!(
            model_passage(&text, "Which envelope lining did you recommend?", 320)
                .contains("indigo")
        );
    }

    #[test]
    fn a_repeated_question_does_not_displace_the_authors_later_answer() {
        let text = format!("User: How many sets of ceramic badges did I order for the welcome table?\nAssistant: {}\nUser: I ordered three sets of ceramic badges for the welcome table.\nAssistant: {}", "Maybe check the order. ".repeat(50), "Thanks. ".repeat(40));
        let passage = model_passage(
            &text,
            "How many sets of ceramic badges did I order for the welcome table?",
            95,
        );
        assert!(passage.contains("three sets"));
    }
}
