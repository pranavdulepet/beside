use super::{count_subject, fact_lines, question_clause, sentences, topics};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

pub(crate) const UNKNOWN: &str = "Your saved sources don’t say how many you own.";
pub(crate) const INSTRUCTION: &str = " For a personal count, use an explicit count or enough information to calculate the user's count. Someone else's count and a mention of the item do not establish ownership. If the sources don't say how many the user has, give that as the answer. Report zero only if the sources establish that none remain.";

static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:none|zero|0)\b").unwrap());
static EMPTY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(i|we|you) (?:now |currently )?(?:(?:own|have|keep) (?:no|none|zero|0)|(?:don['’]t|do not|no longer) (?:own|have|keep) (?:any|a single)|(?:own|have|keep) (?:nothing))\b"
).unwrap()
});
static DISPOSAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(?:i|we) (?:sold|returned|lost|donated|gave away) (?:(?P<them>them all|all of them)|(?:(?:my |our |the )?(?:very )?(?:last|only)|all(?: of)?(?: my| our| the)?)\s+)"
).unwrap()
});
static NONASSERTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(?:if|unless|maybe|might|could|possibly|suppose|assuming|would|used to|hypothetically|not sure)\b"
).unwrap()
});

fn count_follows(rest: &str, subject: &HashSet<String>) -> bool {
    let rest = rest.trim_start_matches(['*', '_']).trim_start();
    if rest.is_empty() || rest.starts_with(['.', '!', '?', ',', ';', ':', '—', '–', '(', ')', '\n'])
    {
        return true;
    }
    let first = rest
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    first.eq_ignore_ascii_case("left")
        || rest.to_lowercase().starts_with("of them")
        || !topics(first).is_disjoint(subject)
}

fn empty_clause(line: &str, subject: &HashSet<String>, personal_source: bool) -> bool {
    let plain = line.trim_start_matches([' ', '*', '_', '-', '•', '>']);
    if NONASSERTION.is_match(plain) {
        return false;
    }
    if !personal_source
        && BARE
            .find(plain)
            .is_some_and(|m| count_follows(&plain[m.end()..], subject))
    {
        return true;
    }
    EMPTY.captures_iter(plain).any(|parts| {
        (!personal_source || !parts[1].eq_ignore_ascii_case("you"))
            && count_follows(&plain[parts.get(0).unwrap().end()..], subject)
    })
}

pub(crate) fn claims_zero(question: &str, text: &str) -> bool {
    let subject = count_subject(question_clause(question));
    text.lines()
        .flat_map(sentences)
        .any(|line| empty_clause(line, &subject, false))
}

pub(crate) fn evidence_of_zero<'a>(
    question: &str,
    evidence: impl IntoIterator<Item = &'a str>,
) -> bool {
    let subject = count_subject(question_clause(question));
    if subject.is_empty() {
        return false;
    }
    evidence.into_iter().any(|body| {
        let mut previous_named_subject = false;
        fact_lines(body, question).any(|(line, _)| {
            let named = !topics(line).is_disjoint(&subject);
            let related = named || previous_named_subject;
            previous_named_subject = named;
            related
                && !NONASSERTION.is_match(line)
                && (empty_clause(line, &subject, true)
                    || DISPOSAL.captures(line).is_some_and(|parts| {
                        parts.name("them").is_some()
                            || count_follows(&line[parts.get(0).unwrap().end()..], &subject)
                    }))
        })
    })
}

// Release complete sentences as they arrive. A possible zero stays buffered
// until we can verify it against the passages admitted on this inference hop.
#[derive(Default)]
pub(crate) struct CountStream {
    pending: String,
    released: String,
    held: bool,
}

impl CountStream {
    pub(crate) fn push(&mut self, question: &str, delta: &str, sink: &mut dyn FnMut(&str)) {
        self.pending.push_str(delta);
        while !self.held {
            let Some(end) = self.pending.find(['.', '!', '?', '\n']) else {
                break;
            };
            let end = end + 1;
            if claims_zero(question, &self.pending[..end]) {
                self.held = true;
                break;
            }
            sink(&self.pending[..end]);
            self.released.push_str(&self.pending[..end]);
            self.pending.drain(..end);
        }
    }

    pub(crate) fn finish(self, supported: bool, answer: &mut String, sink: &mut dyn FnMut(&str)) {
        if supported {
            sink(&self.pending);
            return;
        }
        let lead = if answer.starts_with(&self.released) {
            self.released.as_str()
        } else {
            ""
        };
        let separator = if lead.is_empty() || lead.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let rest = format!("{separator}{UNKNOWN}");
        sink(&rest);
        *answer = format!("{lead}{rest}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const Q: &str = "How many binoculars do I own?";

    #[test]
    fn unknown_counts_preserve_uncertainty() {
        for text in [
            "Zero. There is no personal count.",
            "You own zero binoculars.",
            "I don't own any binoculars.",
            "None left.",
        ] {
            assert!(claims_zero(Q, text), "{text}");
        }
        for text in [
            "I have no idea how many binoculars you own.",
            "There are zero records.",
            "None of the notes say how many.",
            "I have no more than seven binoculars.",
            "You have no record of your binoculars.",
        ] {
            assert!(!claims_zero(Q, text), "{text}");
        }
        for text in [
            "My neighbor owns no binoculars.",
            "I have no record of my binoculars.",
            "If I have no binoculars, I'll buy them.",
            "I sold my last camera.",
            "I sold my last camera while wearing my binoculars.",
            "I polished the binoculars on 17 May.",
        ] {
            assert!(!evidence_of_zero(Q, [text]), "{text}");
        }
        for text in [
            "I no longer have any binoculars.",
            "I returned my last binoculars.",
            "I owned three binoculars. I returned them all.",
            "I own zero binoculars.",
        ] {
            assert!(evidence_of_zero(Q, [text]), "{text}");
        }
    }

    #[test]
    fn streaming_never_releases_the_unsupported_claim() {
        let mut stream = CountStream::default();
        let mut shown = String::new();
        let mut sink = |s: &str| shown.push_str(s);
        stream.push(Q, "The count is missing. Ze", &mut sink);
        stream.push(Q, "ro. That is what I think.", &mut sink);
        let mut answer = "The count is missing. Zero. That is what I think.".to_owned();
        stream.finish(false, &mut answer, &mut sink);
        assert_eq!(shown, format!("The count is missing. {UNKNOWN}"));
        assert_eq!(answer, shown);
        let mut stream = CountStream::default();
        let mut shown = String::new();
        stream.push(Q, "Seven. Here is why", &mut |s| shown.push_str(s));
        assert_eq!(shown, "Seven.");
        let mut answer = "Seven. Here is why".to_owned();
        stream.finish(true, &mut answer, &mut |s| shown.push_str(s));
        assert_eq!(shown, answer);
    }
}
