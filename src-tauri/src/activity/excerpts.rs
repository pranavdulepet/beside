#[path = "excerpts/inventory.rs"]
pub(crate) mod inventory;

use crate::{conversation::words, desk_tools::asked_speaker};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

// Choose within the caller's actual budget. Cutting a larger winning window
// afterward can remove the only sentence that caused the passage to match.
pub(crate) fn window(text: &str, query: &HashSet<String>, size: usize) -> String {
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

pub(super) fn topics(text: &str) -> HashSet<String> {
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

fn counted_subject(line: &str, subject: &HashSet<String>) -> Option<usize> {
    // "37 coins", "Mummies (4)", or "three of them" about the stated subject.
    // A year, date, or identifier near the subject is not a count.
    static COUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"(?i)\b(?:[0-9]+(?:,[0-9]{{3}})*|{NUMBER_WORDS})\s+(?P<unit>[\p{{L}}]+)\b|\b(?P<label>[\p{{L}}]+)\s*\(\s*(?:[0-9]+|{NUMBER_WORDS})\s*\)"
        ))
        .unwrap()
    });
    if subject.is_empty() {
        return None;
    }
    COUNT.captures_iter(line).find_map(|parts| {
        let whole = parts.get(0).unwrap();
        if line[..whole.start()].ends_with(['-', '–', '—', '/', ':']) {
            return None;
        }
        let unit = parts.name("unit").or_else(|| parts.name("label")).unwrap();
        let relevant = !topics(unit.as_str()).is_disjoint(subject)
            || (unit.as_str().eq_ignore_ascii_case("of")
                && line[unit.end()..]
                    .split(|c: char| !c.is_alphabetic())
                    .find(|word| !word.is_empty())
                    .is_some_and(|word| word.eq_ignore_ascii_case("them"))
                && !topics(&line[..whole.start()]).is_disjoint(subject));
        relevant.then_some(whole.start())
    })
}

// End a sentence at punctuation followed by whitespace. This leaves decimals,
// URLs and times intact and lets the model quote the original statement.
pub(crate) fn sentences(line: &str) -> impl Iterator<Item = &str> {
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

pub(super) fn question_clause(question: &str) -> &str {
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

pub(super) fn fact_lines<'a>(
    body: &'a str,
    question: &str,
) -> impl Iterator<Item = (&'a str, Option<&'a str>)> {
    let speaker = asked_speaker(question);
    let relevant_role = speaker != "both"
        && (speaker == "assistant" || personal_question(question))
        && body.lines().any(|line| role(line) == Some(speaker));
    let mut current = None;
    let mut heading = None;
    body.lines()
        .filter_map(move |line| {
            let label = line.trim().trim_start_matches('#').trim();
            let date = label.strip_prefix("Date:").unwrap_or(label).trim();
            if !date.is_empty() && date.len() <= 10 && record_date(date).is_some() {
                heading = Some(label);
                return None;
            }
            if let Some(author) = role(line) {
                current = Some(author);
            }
            (!relevant_role || current == Some(speaker)).then_some((line, heading))
        })
        .flat_map(|(line, heading)| sentences(line).map(move |text| (text, heading)))
        .filter(|(text, _)| !text.ends_with('?'))
}

// Only take the one-call shortcut when the sentence asserts the requested fact.
// A nearby number can belong to someone else or describe a purchase, a plan, or a date.
static POSSESSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:i|we)(?:(?:['’]ve| have) got| (?:now |currently |still )?(?:own|have|keep))(?: (?:now|currently|exactly|only|just|a total of))?\s*$").unwrap()
});
static QUALIFIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:no longer|not|never|missing|lost|unsure|unknown|maybe|might|could|if|will|used to|can['’]t|don['’]t|couldn['’]t|didn['’]t)\b").unwrap()
});
static REVISION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:now|currently|correction|corrected|instead|no longer|moved|updated)\b")
        .unwrap()
});
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:is|are|keep|kept|store|stored|put|left|leave|collect|retrieve|pick up)\b[^.!?]*?\b(?P<place>in|on|at|under|inside|behind|from)|moved\b[^.!?]*?\b(?P<to>to))\s+(?:the |a |my |our )?[\p{L}\d]+").unwrap()
});

fn continues_fact(text: &str) -> bool {
    static BACK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:it|them|those|any|none)\b").unwrap());
    static ACTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:i|we) (?:[\p{L}]+ ){1,2}(?:it|them)\b").unwrap());
    BACK.is_match(text)
        && (REVISION.is_match(text) || QUALIFIED.is_match(text) || ACTION.is_match(text))
}

fn record_date(text: &str) -> Option<chrono::NaiveDate> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^(?:(?:user|me|human|date):\s*)?|\b(?:as of|on|by|updated|dated)\s+)[\[(]?(\d{4}[-/]\d{2}[-/]\d{2})\b").unwrap()
    });
    let date = DATE.captures(text)?.get(1)?.as_str();
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .or_else(|_| chrono::NaiveDate::parse_from_str(date, "%Y/%m/%d"))
        .ok()
}

fn targeted_fact(body: &str, question: &str, budget: usize) -> Option<String> {
    let clause = question_clause(question);
    let query = topics(clause);
    let subject = count_subject(clause);
    let as_of = record_date(clause);
    let cutoff = as_of.or_else(|| reference_time(question).and_then(record_date));
    let numeric = quantity_question(clause);
    struct Candidate {
        index: usize,
        quote: String,
        length: usize,
        overlap: usize,
        direct: bool,
        revision: bool,
        owned: bool,
        date: Option<chrono::NaiveDate>,
        in_scope: bool,
    }
    let mut lines = Vec::new();
    let mut records = fact_lines(body, question).enumerate().peekable();
    while let Some((index, (text, heading))) = records.next() {
        let overlap = topics(text).intersection(&query).count();
        if overlap == 0 {
            continue;
        }
        // An update can name its subject in the preceding sentence only.
        let follow = records.peek().and_then(|(_, (next, next_heading))| {
            (*next_heading == heading && continues_fact(next)).then_some(*next)
        });
        let revision = REVISION.is_match(text) || follow.is_some();
        if numeric && !revision && !QUANTITY.is_match(text) {
            continue;
        }
        let count = counted_subject(text, &subject);
        let date = record_date(text).or_else(|| heading.and_then(record_date));
        let quote = heading
            .into_iter()
            .chain([text])
            .chain(follow)
            .collect::<Vec<_>>()
            .join("\n");
        let length = quote.chars().count();
        if length > budget {
            continue;
        }
        lines.push(Candidate {
            index,
            quote,
            length,
            overlap,
            date,
            revision,
            direct: count.is_some() || revision || (!numeric && date.is_some()),
            owned: count.is_some_and(|at| POSSESSION.is_match(&text[..at])),
            in_scope: date.zip(cutoff).is_none_or(|(stamp, until)| stamp <= until),
        });
    }
    if !numeric {
        // An unrelated update in a long document must not displace a more
        // specific static answer. Resolve chronology only among equally
        // relevant statements, including a personal choice named by one term.
        let best_overlap = lines.iter().map(|line| line.overlap).max()?;
        let floor = if personal_question(clause) { 1 } else { 2 };
        lines.retain(|line| line.direct && line.overlap >= best_overlap.max(floor));
        if lines.is_empty() {
            return None;
        }
    }
    // A date orders the records even if a recap is pasted in reverse. For a
    // current question, an explicit correction can supersede an undated tie.
    lines.sort_by_key(|line| {
        std::cmp::Reverse((
            line.in_scope,
            line.direct,
            line.date,
            as_of.is_none() && line.revision,
            line.owned,
            line.overlap,
            line.index,
        ))
    });
    let best = lines.first()?;
    let (in_scope, direct, overlap) = (best.in_scope, best.direct, best.overlap);
    let mut remaining = budget;
    let mut selected: Vec<Candidate> = Vec::new();
    for line in lines {
        if line.in_scope != in_scope
            || line.direct != direct
            || (!direct && line.overlap != overlap)
            || selected.iter().any(|prior| prior.quote == line.quote)
        {
            continue;
        }
        let cost = line.length + if selected.is_empty() { 0 } else { 3 };
        if cost <= remaining {
            selected.push(line);
            remaining -= cost;
        }
    }
    selected.sort_by_key(|line| line.index);
    Some(
        selected
            .into_iter()
            .map(|line| line.quote)
            .collect::<Vec<_>>()
            .join("\n…\n"),
    )
}

pub(crate) fn asks_inventory(question: &str) -> bool {
    let lower = question_clause(question).to_lowercase();
    lower.starts_with("how many ")
        && ["do i own", "do i have", "do we own", "do we have"]
            .iter()
            .any(|cue| lower.contains(cue))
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
    let is_count = asks_inventory(plain);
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
    // A newer, uncertain or contradictory statement can invalidate an earlier
    // answer. Inspect every relevant passage before deciding that tools can stop.
    let mut assertion: Option<&str> = None;
    for body in passages {
        let mut previous_matched = false;
        for (line, heading) in fact_lines(body, plain) {
            if previous_matched && continues_fact(line) {
                return false;
            }
            previous_matched = false;
            let relevant = topics(line);
            if is_count && !relevant.is_disjoint(&subject) {
                if QUALIFIED.is_match(line) || heading.is_some() || record_date(line).is_some() {
                    return false;
                }
                let Some(at) = counted_subject(line, &subject) else {
                    if REVISION.is_match(line) {
                        return false;
                    }
                    continue;
                };
                if !POSSESSION.is_match(&line[..at]) {
                    return false;
                }
            } else if is_location && relevant.intersection(&query).count() >= minimum {
                let Some(place) = PLACE.captures(line) else {
                    return false;
                };
                let start = place
                    .name("place")
                    .or_else(|| place.name("to"))
                    .unwrap()
                    .start();
                if QUALIFIED.is_match(line)
                    || topics(&line[..start]).intersection(&query).count() < minimum
                {
                    return false;
                }
            } else {
                continue;
            }
            if assertion.is_some_and(|prior| !prior.eq_ignore_ascii_case(line)) {
                return false;
            }
            assertion = Some(line);
            previous_matched = true;
        }
    }
    assertion.is_some()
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
    if quantity_question(question) || REVISION.is_match(body) || record_date(body).is_some() {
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
    fn current_count_survives_later_mentions_of_old_counts() {
        let body = format!("I owned two lanterns. I then owned three lanterns. I now own seven lanterns. In college I owned one lantern. {}", "Work notes. ".repeat(80));
        let q = "How many lanterns do I own?";
        let text = model_passage(&body, q, 43);
        assert!(text.contains("I now own seven lanterns."), "{text}");
        let all = model_passage(&body, q, 200);
        assert!(
            all.contains("two lanterns")
                && all.contains("three lanterns")
                && all.contains("seven lanterns")
        );
        assert!(!supported_lookup(q, [all.as_str()]));
    }

    #[test]
    fn dated_facts_keep_their_original_headers_in_scope() {
        let body = format!("Date: 2025-05-01\nI own seven lanterns.\nDate: 2025-02-01\nI own three lanterns.\nDate: 2025-01-01\nI own two lanterns.\n{}", "Other supplies. ".repeat(45));
        let old = model_passage(&body, "How many lanterns did I own as of 2025-03-01?", 55);
        assert_eq!(old, "Date: 2025-02-01\nI own three lanterns.");
        let latest = model_passage(&body, "How many lanterns do I own?", 55);
        assert_eq!(latest, "Date: 2025-05-01\nI own seven lanterns.");
    }

    #[test]
    fn a_newer_dated_fact_precedes_older_language_about_now() {
        let body = format!(
            "On 2026-06-10 I own nine bowls.\nOn 2026-03-02 I now own three bowls.\n{}",
            "General notes. ".repeat(30)
        );
        assert_eq!(
            model_passage(&body, "How many bowls do I own?", 46),
            "On 2026-06-10 I own nine bowls."
        );
    }

    #[test]
    fn pronoun_corrections_travel_with_the_count_they_change() {
        let q = "How many lanterns do I own?";
        for change in ["I returned them all.", "I no longer own any."] {
            let body = format!(
                "I own four lanterns. {change} {}",
                "Session ended. ".repeat(40)
            );
            let quote = model_passage(&body, q, 80);
            assert!(
                quote.contains("four lanterns") && quote.contains(change),
                "{quote}"
            );
            assert!(!supported_lookup(q, [quote.as_str()]));
        }
    }

    #[test]
    fn a_fast_lookup_requires_a_resolved_location_or_personal_count() {
        let count = "How many lanterns do I own?";
        assert!(supported_lookup(count, ["I own seven lanterns."]));
        for text in [
            "I polished the lanterns on 12 May.",
            "My neighbor owns two lanterns.",
            "I repaired three lanterns.",
        ] {
            assert!(!supported_lookup(count, [text]));
        }
        assert!(!supported_lookup(
            count,
            ["I own seven lanterns.", "I own eight lanterns."]
        ));
        let place = "Where do I find the kiln key?";
        let drawer = "The kiln key is in the left drawer.";
        assert!(supported_lookup(place, [drawer]));
        for text in [
            "I still can’t find the kiln key.",
            "I left a note in the box about the kiln key.",
            "The kiln key might be in the studio.",
        ] {
            assert!(!supported_lookup(place, [text]));
        }
        assert!(!supported_lookup(
            place,
            ["The kiln key is in the left drawer. I moved it elsewhere."]
        ));
        assert!(!supported_lookup(
            place,
            [drawer, "The kiln key is in the lockbox."]
        ));
    }

    #[test]
    fn inventory_question_distinguishes_ownership_from_general_counts() {
        assert!(asks_inventory("How many binoculars do I own?"));
        assert!(asks_inventory("How many chairs do we have?"));
        assert!(!asks_inventory("How many people own chairs?"));
        assert!(!asks_inventory("Where did I buy my binoculars?"));
    }

    #[test]
    fn incidental_catalog_updates_preserve_a_more_specific_static_answer() {
        let body = format!("{}\nHearth House sells linen mesh, kraft paper and bookbinding paste online.\n{}\nThe shop directory was updated. Binder workshops now offer online classes in bookbinding.", "Bookmarks. ".repeat(160), "Desk details. ".repeat(100));
        let q = "Which online shop sells linen mesh, kraft paper and bookbinding paste?";
        for size in [320, 360, 950] {
            assert!(
                model_passage(&body, q, size).contains("Hearth House"),
                "{size}"
            );
        }
        let body = format!(
            "I picked the honey glaze. {} \nI now use the cobalt glaze.",
            "Studio supplies. ".repeat(80)
        );
        assert!(model_passage(&body, "What glaze did I choose?", 28).contains("cobalt"));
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
