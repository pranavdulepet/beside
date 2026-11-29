use super::excerpts::{self, fact_lines, model_passage, question_clause, topics};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::LazyLock,
    time::{Duration, Instant},
};

static CURRENCY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<symbol>[$£€¥])\s*(?P<amount>[0-9]+(?:,[0-9]{3})*(?:\.[0-9]+)?)\b").unwrap()
});
static PAID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:i|we) (?:(?:just|already) )?(?:paid|spent|was charged|were charged)|amount paid|payment (?:received|accepted|successful))\b").unwrap()
});
static RECEIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\breceipt\b").unwrap());
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:name of|(?:what|which) [^?!]{0,70}(?:called|named)|what did (?:you|i) call)\b",
    )
    .unwrap()
});

struct Focus {
    terms: HashSet<String>,
    asks_paid: bool,
}

impl Focus {
    fn new(question: &str) -> Self {
        let mut terms = topics(question);
        for word in [
            "where", "which", "when", "who", "does", "pay", "paid", "spend", "spent", "cost",
            "price", "amount", "payment", "purchase", "will", "get",
        ] {
            terms.remove(word);
        }
        let asks_paid = ["did i pay", "did we pay", "did i spend", "did we spend"]
            .iter()
            .any(|cue| question.to_lowercase().contains(cue));
        Self { terms, asks_paid }
    }

    fn overlap(&self, text: &str) -> usize {
        topics(text).intersection(&self.terms).count()
    }

    fn money_line<'a>(
        &self,
        question: &str,
        title: &str,
        body: &'a str,
        value: Option<&str>,
    ) -> Option<&'a str> {
        if self.terms.is_empty() || self.overlap(body).max(self.overlap(title)) == 0 {
            return None;
        }
        let minimum = self.terms.len().min(2);
        let nearby = topics(title);
        fact_lines(body, question)
            .map(|(line, _)| line)
            .filter_map(|line| {
                let terms = topics(line);
                let overlap = terms.intersection(&self.terms).count();
                (overlap > 0
                    && self
                        .terms
                        .iter()
                        .filter(|word| terms.contains(*word) || nearby.contains(*word))
                        .count()
                        >= minimum
                    && (!self.asks_paid || PAID.is_match(line) || RECEIPT.is_match(title))
                    && currency_values(line).any(|(_, amount)| value.is_none_or(|v| v == amount)))
                .then_some((overlap, line))
            })
            .max_by_key(|(overlap, _)| *overlap)
            .map(|(_, line)| line)
    }
}

fn money_question(question: &str) -> bool {
    let lower = question.to_lowercase();
    lower.contains("how much")
        && [
            "pay", "paid", "cost", "spend", "spent", "discount", "price", "fee", "refund",
            "deposit", "charge",
        ]
        .iter()
        .any(|word| {
            lower
                .split(|c: char| !c.is_alphabetic())
                .any(|term| term == *word)
        })
}

fn currency_values(text: &str) -> impl Iterator<Item = (&str, String)> {
    CURRENCY.captures_iter(text).map(|parts| {
        let original = parts.get(0).unwrap().as_str();
        let digits = parts.name("amount").unwrap().as_str().replace(',', "");
        let (integer, decimal) = digits.split_once('.').unwrap_or((&digits, ""));
        let integer = integer.trim_start_matches('0');
        let decimal = decimal.trim_end_matches('0');
        let mut normalized = format!(
            "{}{}",
            parts.name("symbol").unwrap().as_str(),
            if integer.is_empty() { "0" } else { integer }
        );
        if !decimal.is_empty() {
            normalized.push('.');
            normalized.push_str(decimal);
        }
        (original, normalized)
    })
}

pub(super) enum BriefAnswer {
    Amount(String),
    Name(Regex),
}

pub(super) fn labeled_values(text: &str) -> impl Iterator<Item = (String, &str)> {
    static LABELED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(\p{L}{3,})\s+([0-9]+(?:[:./,-][0-9]+)*)\b").unwrap());
    LABELED.captures_iter(text).filter_map(|parts| {
        let label = crate::conversation::words(parts.get(1)?.as_str())
            .into_iter()
            .next()?;
        Some((label, parts.get(2)?.as_str()))
    })
}

impl BriefAnswer {
    pub(super) fn new(question: &str, answer: &str) -> Option<Self> {
        let answer = answer.trim_matches(['*', '\x60', '“', '”', '"']).trim();
        if money_question(question) {
            if let Some((_, value)) = currency_values(answer).find(|(whole, _)| *whole == answer) {
                return Some(Self::Amount(value));
            }
        }
        if !NAME.is_match(question)
            || !answer.chars().next().is_some_and(char::is_uppercase)
            || !(4..=70).contains(&answer.chars().count())
            || !(1..=3).contains(&answer.split_whitespace().count())
            || !answer
                .chars()
                .all(|ch| ch.is_alphanumeric() || " &’-.".contains(ch))
            || ["unknown", "none", "unavailable", "unsure"]
                .contains(&answer.to_lowercase().as_str())
        {
            return None;
        }
        let name = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(answer))).ok()?;
        (!name.is_match(question)).then_some(Self::Name(name))
    }

    pub(super) fn line<'a>(&self, question: &str, title: &str, body: &'a str) -> Option<&'a str> {
        let clause = question_clause(question);
        let focus = Focus::new(clause);
        match self {
            Self::Amount(value) => focus.money_line(clause, title, body, Some(value)),
            Self::Name(name) => {
                let minimum = focus.terms.len().min(2);
                (minimum > 0).then_some(())?;
                fact_lines(body, question)
                    .map(|(line, _)| line)
                    .filter(|line| name.is_match(line) && focus.overlap(line) >= minimum)
                    .max_by_key(|line| focus.overlap(line))
            }
        }
    }
}

// The ranker already has a bounded pool. Spend a little local CPU inspecting
// that pool, while keeping the number and size of model passages fixed.
pub(super) fn better_passage(
    rows: &[Value],
    question: &str,
    limit: usize,
) -> Option<(usize, String)> {
    if rows.len() <= limit {
        return None;
    }
    let clause = question_clause(question);
    let lower = clause.to_lowercase();
    let money = money_question(clause);
    let exact = excerpts::asks_inventory(question)
        || lower.starts_with("where do i ")
        || lower.starts_with("where did i ");
    let factual = ["what ", "which ", "when ", "who "]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || NAME.is_match(clause);
    if !(money || exact || factual) {
        return None;
    }
    let focus = Focus::new(clause);
    let proof_required = money || exact;
    if !proof_required && focus.terms.len() < 3 {
        return None;
    }
    let started = Instant::now();
    let mut best = if proof_required { 0 } else { 2 };
    let mut promoted = None;
    for (i, row) in rows.iter().enumerate() {
        if started.elapsed() >= Duration::from_millis(50) {
            break;
        }
        let body = row["body"].as_str().unwrap_or("");
        let title = row["title"].as_str().unwrap_or("");
        // A promoted row can fit even in the smaller model payloads.
        let text = if money && i >= limit {
            focus
                .money_line(clause, title, body, None)
                .filter(|line| line.chars().count() <= 360)
                .unwrap_or_default()
                .to_owned()
        } else {
            model_passage(body, question, if i < 2 { 950 } else { 360 })
        };
        let score = if money {
            usize::from(focus.money_line(clause, title, &text, None).is_some())
        } else if exact {
            usize::from(excerpts::supported_lookup(question, [&text[..]]))
        } else {
            fact_lines(&text, question)
                .map(|(line, _)| focus.overlap(line))
                .max()
                .unwrap_or(0)
        };
        let full_match = if proof_required {
            score == 1
        } else {
            score == focus.terms.len()
        };
        if i < limit && full_match {
            return None;
        }
        if score > best {
            best = score;
            if i >= limit {
                promoted = Some((i, text));
                if full_match {
                    break;
                }
            }
        }
    }
    promoted
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_receipt_after_the_first_six_beats_discussion_and_advertised_rates() {
        let question = "How much did I pay for parking?";
        let mut rows =
            vec![json!({"title":"Parking discussion","body":"Let's compare parking options."}); 6];
        rows.push(json!({"title":"Parking guide","body":"Parking costs $50 during events."}));
        rows.push(json!({"title":"Saturday garage","body":"I paid $5.00 for parking."}));
        assert_eq!(
            better_passage(&rows, question, 6),
            Some((7, "I paid $5.00 for parking.".into()))
        );
        rows.swap(0, 7);
        assert_eq!(better_passage(&rows, question, 6), None);
    }

    #[test]
    fn a_short_money_answer_quotes_the_exact_charge() {
        let question = "How much did I pay for parking?";
        let proof = BriefAnswer::new(question, "$5").unwrap();
        let body = "I paid $50 for parking. I paid $5.00 for parking.\nI paid $5 for coffee.";
        assert_eq!(
            proof.line(question, "Trip notes", body),
            Some("I paid $5.00 for parking.")
        );
        assert_eq!(
            proof.line(question, "Fees", "Parking costs $5 at weekend events."),
            None
        );
        assert_eq!(
            proof.line(question, "Garage", "I paid $5.50 for parking."),
            None
        );
        assert_eq!(
            proof.line(question, "Garage", "Sam paid $5 for parking."),
            None
        );
    }

    #[test]
    fn a_short_name_needs_the_subject_on_the_same_line() {
        let question = "What was the name of the online store for traditional embroidery fabrics?";
        let proof = BriefAnswer::new(question, "Nostalgia").unwrap();
        let body = "Nostalgia is a feeling you can use in a story.\nNostalgia is an online store for traditional embroidery fabrics.";
        assert_eq!(
            proof.line(question, "Saved conversation", body),
            Some("Nostalgia is an online store for traditional embroidery fabrics.")
        );
    }
}
