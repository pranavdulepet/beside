use crate::{conversation::words, desk_tools::asked_speaker};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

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

// The date still accompanies the model question. A separate as-of date is not
// a keyword to match against every timestamp in the notebook.
static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\s*\(today is +(\d{4}[-/]\d{2}[-/]\d{2}",
        r"(?: +\([a-z]{3}\))?(?: +\d{1,2}:\d{2}(?: +[ap]m)?)?)\.?\)\s*$"
    ))
    .unwrap()
});

pub(super) fn lookup_question(question: &str) -> &str {
    CLOCK
        .find(question)
        .map_or(question, |stamp| question[..stamp.start()].trim_end())
}

pub(super) fn reference_time(question: &str) -> Option<&str> {
    Some(CLOCK.captures(question)?.get(1)?.as_str())
}

fn topics(text: &str) -> HashSet<String> {
    let mut topics = words(text);
    for word in [
        "many",
        "number",
        "own",
        "have",
        "today",
        "currently",
        "typical",
        "still",
        "actually",
        "exact",
        "called",
        "name",
        "remind",
    ] {
        topics.remove(word);
    }
    if topics.remove("classe") {
        topics.insert("class".into());
    }
    topics
}

pub(crate) fn quantity_question(question: &str) -> bool {
    let lower = question.to_lowercase();
    [
        "how many ",
        "how much ",
        "how often ",
        "how old ",
        "how long ",
        "what time ",
        "ratio",
    ]
    .iter()
    .any(|cue| lower.contains(cue))
}

const NUMBER_WORDS: &str = "zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|half|quarter";

static QUANTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)\b(?:[0-9]+|{NUMBER_WORDS}|once|twice|daily|weekly|monthly|every (?:other )?(?:day|week|month|year))\b"
    ))
    .unwrap()
});

fn count_subject(question: &str) -> HashSet<String> {
    static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bhow many ([^?]+?)\s+(?:do|did|does|are|is|was|were|have|has|will|would|can|could|should)\b").unwrap()
    });
    SUBJECT
        .captures(question)
        .and_then(|parts| parts.get(1))
        .map_or_else(HashSet::new, |subject| topics(subject.as_str()))
}

fn states_count(line: &str, subject: &HashSet<String>) -> bool {
    // "37 coins", "Mummies (4)", or "three of them" about the stated subject.
    // A year, date, or identifier near the subject is not a count.
    static COUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)\b(?:[0-9]+(?:,[0-9]{{3}})*|{NUMBER_WORDS})\s+(?P<unit>[\p{{L}}]+)\b|\b(?P<label>[\p{{L}}]+)\s*\(\s*(?:[0-9]+|{NUMBER_WORDS})\s*\)"
        ))
        .unwrap()
    });
    if subject.is_empty() {
        return false;
    }
    COUNT.captures_iter(line).any(|parts| {
        let whole = parts.get(0).unwrap();
        if line[..whole.start()].ends_with(['-', '–', '—', '/', ':']) {
            return false;
        }
        let unit = parts.name("unit").or_else(|| parts.name("label")).unwrap();
        !topics(unit.as_str()).is_disjoint(subject)
            || (unit.as_str().eq_ignore_ascii_case("of")
                && line[unit.end()..]
                    .split(|c: char| !c.is_alphabetic())
                    .find(|word| !word.is_empty())
                    .is_some_and(|word| word.eq_ignore_ascii_case("them"))
                && !topics(&line[..whole.start()]).is_disjoint(subject))
    })
}

// End a sentence at punctuation followed by whitespace. This leaves decimals,
// URLs and times intact and lets the model quote the original statement.
fn sentences(line: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    line.match_indices(['.', '?', '!'])
        .filter_map(|(index, punctuation)| {
            let end = index + 1;
            let after = line[end..].chars().next();
            if after.is_some_and(|ch| !ch.is_whitespace()) {
                return None;
            }
            if punctuation == "." && after.is_some() {
                let word = line[..index].split_whitespace().next_back().unwrap_or("");
                if ["dr", "mr", "mrs", "ms", "prof", "st", "vs"]
                    .iter()
                    .any(|abbreviation| word.eq_ignore_ascii_case(abbreviation))
                {
                    return None;
                }
            }
            Some(end)
        })
        .chain(std::iter::once(line.len()))
        .map(move |end| {
            let sentence = line[start..end].trim();
            start = end;
            sentence
        })
        .filter(|sentence| !sentence.is_empty())
}

fn question_clause(question: &str) -> &str {
    let question = lookup_question(question);
    sentences(question)
        .filter(|part| part.ends_with('?'))
        .last()
        .unwrap_or(question)
}

fn personal_question(question: &str) -> bool {
    question_clause(question)
        .split(|c: char| !c.is_alphabetic())
        .any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "i" | "my" | "mine" | "we" | "our"
            )
        })
}

fn fact_lines<'a>(body: &'a str, question: &str) -> impl Iterator<Item = &'a str> {
    let speaker = asked_speaker(question);
    let relevant_role = speaker != "both"
        && (speaker == "assistant" || personal_question(question))
        && body.lines().any(|line| role(line) == Some(speaker));
    let mut current = None;
    body.lines()
        .filter(move |line| {
            if let Some(author) = role(line) {
                current = Some(author);
            }
            !relevant_role || current == Some(speaker)
        })
        .flat_map(sentences)
        .filter(|sentence| !sentence.ends_with('?'))
}

fn targeted_fact(body: &str, question: &str, budget: usize) -> Option<String> {
    let clause = question_clause(question);
    let query = topics(clause);
    let subject = count_subject(clause);
    // Unrelated numbers are poor evidence. Require a matching subject and keep
    // the full statement that ties the subject to its value.
    let mut lines: Vec<_> = fact_lines(body, question)
        .enumerate()
        .filter_map(|(index, line)| {
            let overlap = topics(line).intersection(&query).count();
            let length = line.chars().count();
            (overlap > 0 && QUANTITY.is_match(line) && length <= budget)
                .then(|| (index, line, states_count(line, &subject), overlap, length))
        })
        .collect();
    lines
        .sort_by_key(|&(index, _, count, overlap, _)| (std::cmp::Reverse((count, overlap)), index));
    let &(index, first, count, overlap, length) = lines.first()?;
    if let Some(&(next, second, direct, hits, other)) = lines.get(1) {
        if ((count && direct) || hits == overlap) && length + other + 3 <= budget && first != second
        {
            return Some(if index < next {
                format!("{first}\n…\n{second}")
            } else {
                format!("{second}\n…\n{first}")
            });
        }
    }
    Some(first.to_owned())
}

pub(super) fn supported_lookup<'a>(
    question: &str,
    passages: impl IntoIterator<Item = &'a str>,
) -> bool {
    static LOCATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^where (?:do|did) i\b").unwrap());
    let plain = lookup_question(question);
    let lower = plain.to_lowercase();
    if question_clause(plain) != plain.trim()
        || !plain.trim_end().ends_with('?')
        || [
            "compare",
            "recommend",
            "suggest",
            "should i",
            "how do i",
            "how can i",
            "in total",
            "total ",
            "typical week",
            "each week",
            "per week",
            "every week",
            "past ",
            "between ",
            "how long ",
            "how often ",
        ]
        .iter()
        .any(|cue| lower.contains(cue))
    {
        return false;
    }
    let is_count = lower.starts_with("how many ") && personal_question(plain);
    let is_location = LOCATION.is_match(plain);
    if !is_count && !is_location {
        return false;
    }
    let subject = count_subject(plain);
    let mut query = topics(plain);
    for word in [
        "where", "pick", "collect", "find", "get", "look", "left", "put", "save", "saved",
    ] {
        query.remove(word);
    }
    let minimum = query.len().saturating_sub(1).max(2);
    passages.into_iter().any(|body| {
        fact_lines(body, plain).any(|line| {
            if is_count {
                states_count(line, &subject)
            } else {
                topics(line).intersection(&query).count() >= minimum
            }
        })
    })
}

pub(crate) fn excerpt(body: &str, question: &str) -> String {
    window(body, &words(question), 950)
}

pub(crate) fn model_passage(body: &str, question: &str, size: usize) -> String {
    if body.chars().take(size + 1).count() <= size {
        return body.to_owned();
    }
    let query = words(question_clause(question));
    let speaker = asked_speaker(question);
    let asks_about_self = personal_question(question);
    if quantity_question(question) {
        if let Some(fact) = targeted_fact(body, question, size) {
            return fact;
        }
    }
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

    #[test]
    fn a_personal_count_reaches_the_model_with_its_subject_and_value() {
        let body = format!(
            "User: I got an order receipt this morning. Speaking of my glaze brushes, I've got three of them: a fan, a liner and a flat. Can you suggest a holder?\nAssistant: {}\nUser: Which glaze brush is best for long strokes?\nAssistant: {}",
            "Eight ways to store glaze brushes in the workshop. ".repeat(24),
            "The best glaze brushes for long strokes are flexible. ".repeat(18)
        );
        let q = "How many glaze brushes do I own?";
        let quote = model_passage(&body, q, 100);
        assert_eq!(
            quote,
            "Speaking of my glaze brushes, I've got three of them: a fan, a liner and a flat."
        );
        assert!(supported_lookup(q, [quote.as_str()]));
        assert!(!supported_lookup(
            q,
            ["I washed the glaze brushes yesterday."]
        ));
    }

    #[test]
    fn a_year_in_the_subject_does_not_displace_the_actual_count() {
        let body = format!(
            "User: I catalogued my pre-1940 ferry postcards by town. I have a total of 47 postcards in the album.\nAssistant: {}",
            "There are many ways to sort the cards. ".repeat(50)
        );
        let question = "How many pre-1940 ferry postcards do I own?";
        let quote = model_passage(&body, question, 90);
        assert_eq!(quote, "I have a total of 47 postcards in the album.");
        assert!(supported_lookup(question, [quote.as_str()]));
        assert!(!supported_lookup(
            question,
            ["I catalogued my pre-1940 ferry postcards by town."]
        ));
    }

    #[test]
    fn a_request_to_be_reminded_can_use_a_prior_assistant_reply() {
        let body = format!(
            "User: I want to compare tools and shops for restoring woven paper. {}\nAssistant: For woven paper repair, Alder House sells the wheat paste, linen mesh, and tissue.\nUser: {}",
            "I have been reading about papers. ".repeat(20),
            "I would like to practice the technique. ".repeat(20)
        );
        let question = "Back to our earlier discussion. Can you remind me which shop sells wheat paste, linen mesh, and tissue?";
        assert!(model_passage(&body, question, 180).contains("Alder House"));
        assert!(!supported_lookup(question, [body.as_str()]));
    }

    #[test]
    fn an_itemized_count_keeps_the_answer_in_the_old_reply() {
        let body = format!(
            "User: Plan an exhibit of antique framed portraits.\nAssistant: {}\n* Portraits (6): the upstairs landing.\nUser: {}",
            "The exhibit is in the town hall. ".repeat(15),
            "Thank you for organizing the tour. ".repeat(15)
        );
        let question =
            "I'm back to our previous chat about the exhibit. How many portraits will be upstairs?";
        assert_eq!(
            model_passage(&body, question, 180),
            "* Portraits (6): the upstairs landing."
        );
        assert!(!supported_lookup(question, [body.as_str()]));
    }

    #[test]
    fn closed_lookup_uses_retrieved_facts_while_open_requests_can_search() {
        let evidence = ["Collect workshop tokens from the willow cabinet, tray 8."];
        assert!(supported_lookup(
            "Where do I pick up the workshop tokens?",
            evidence
        ));
        assert!(!supported_lookup(
            "Where should I take the workshop next?",
            evidence
        ));
        assert!(!supported_lookup(
            "How many workshop classes do I attend in a typical week?",
            evidence
        ));
        assert!(!supported_lookup("Where is the lettering guide?", evidence));
        assert!(!supported_lookup(
            "Where do I pick up the workshop tokens? Find today's operating hours too.",
            evidence
        ));
    }

    #[test]
    fn an_explicit_clock_context_stays_out_of_search_keywords() {
        let q = "How many times do I take classes each week?";
        assert_eq!(
            lookup_question(&format!("{q} (Today is 2023/05/30 (Tue) 20:00.)")),
            q
        );
        assert_eq!(lookup_question(&format!("{q} (Today is 2026-11-28.)")), q);
        assert_eq!(
            reference_time(&format!("{q} (Today is 2023/05/30 (Tue) 20:00.)")),
            Some("2023/05/30 (Tue) 20:00")
        );
        assert_eq!(reference_time("What did I do on May 30?"), None);
        assert_eq!(
            lookup_question("What did I do on May 30?"),
            "What did I do on May 30?"
        );
    }
}
