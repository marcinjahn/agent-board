//! What a question dialog asks and was answered, within the limits of what the board may hold.
//!
//! Every value is made by a constructor that applies the limits, reading included.

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::session_event::{
    ANSWER_MAX_CHARS, Line, OPTION_DESCRIPTION_MAX_CHARS, Passage, QUESTION_MAX_CHARS,
};

/// The most questions of one call, and so the most answers.
pub const MAX_QUESTIONS: usize = 8;

/// The most options of one question.
pub const MAX_OPTIONS: usize = 8;

/// One question of a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    question: Passage,
    options: Vec<QuestionOption>,
}

impl Question {
    /// A question with the first [`MAX_OPTIONS`] of `options`, or `None` without a text.
    #[must_use]
    pub fn new(question: &str, mut options: Vec<QuestionOption>) -> Option<Self> {
        options.truncate(MAX_OPTIONS);
        Some(Self {
            question: Passage::from_start(question, QUESTION_MAX_CHARS)?,
            options,
        })
    }

    /// The first [`MAX_QUESTIONS`] usable questions of a JSON list, none when `value` is not one.
    /// Unknown fields are ignored.
    #[must_use]
    pub fn list_from(value: &Value) -> Vec<Self> {
        entries(value, Self::from_value)
            .take(MAX_QUESTIONS)
            .collect()
    }

    fn from_value(value: &Value) -> Option<Self> {
        let options = value.get("options").map_or_else(Vec::new, |options| {
            entries(options, QuestionOption::from_value).collect()
        });
        Self::new(value.get("question")?.as_str()?, options)
    }

    #[must_use]
    pub fn question(&self) -> &Passage {
        &self.question
    }

    #[must_use]
    pub fn options(&self) -> &[QuestionOption] {
        &self.options
    }
}

/// One option a question offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    label: Line,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<Passage>,
}

impl QuestionOption {
    /// An option, or `None` without a label. An empty description is none.
    #[must_use]
    pub fn new(label: &str, description: Option<&str>) -> Option<Self> {
        Some(Self {
            label: Line::new(label)?,
            description: description
                .and_then(|text| Passage::from_start(text, OPTION_DESCRIPTION_MAX_CHARS)),
        })
    }

    fn from_value(value: &Value) -> Option<Self> {
        Self::new(
            value.get("label")?.as_str()?,
            value.get("description").and_then(Value::as_str),
        )
    }

    #[must_use]
    pub fn label(&self) -> &Line {
        &self.label
    }

    #[must_use]
    pub fn description(&self) -> Option<&Passage> {
        self.description.as_ref()
    }
}

/// The answer one question got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    question: Passage,
    answer: Passage,
}

impl Answer {
    /// An answer, or `None` without the text of the question or of the answer.
    #[must_use]
    pub fn new(question: &str, answer: &str) -> Option<Self> {
        Some(Self {
            question: Passage::from_start(question, QUESTION_MAX_CHARS)?,
            answer: Passage::from_start(answer, ANSWER_MAX_CHARS)?,
        })
    }

    /// The first [`MAX_QUESTIONS`] usable answers of a JSON list, none when `value` is not one.
    #[must_use]
    pub fn list_from(value: &Value) -> Vec<Self> {
        entries(value, Self::from_value)
            .take(MAX_QUESTIONS)
            .collect()
    }

    fn from_value(value: &Value) -> Option<Self> {
        Self::new(
            value.get("question")?.as_str()?,
            value.get("answer")?.as_str()?,
        )
    }

    #[must_use]
    pub fn question(&self) -> &Passage {
        &self.question
    }

    #[must_use]
    pub fn answer(&self) -> &Passage {
        &self.answer
    }
}

/// What `read` makes of the entries of a JSON list, leaving out those it cannot use.
fn entries<T>(value: &Value, read: fn(&Value) -> Option<T>) -> impl Iterator<Item = T> {
    value.as_array().into_iter().flatten().filter_map(read)
}

fn deserialize_with_reader<'de, D: Deserializer<'de>, T>(
    deserializer: D,
    read: fn(&Value) -> Option<T>,
    unusable: &'static str,
) -> Result<T, D::Error> {
    let value = Value::deserialize(deserializer)?;
    read(&value).ok_or_else(|| D::Error::custom(unusable))
}

impl<'de> Deserialize<'de> for Question {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_with_reader(deserializer, Self::from_value, "a question without a text")
    }
}

impl<'de> Deserialize<'de> for QuestionOption {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_with_reader(deserializer, Self::from_value, "an option without a label")
    }
}

impl<'de> Deserialize<'de> for Answer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_with_reader(deserializer, Self::from_value, "an answer without a text")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn option(label: &str) -> QuestionOption {
        QuestionOption::new(label, None).expect("a label")
    }

    #[test]
    fn nothing_is_made_without_its_text() {
        assert_eq!(Question::new(" \n ", vec![option("A")]), None);
        assert_eq!(QuestionOption::new("\u{1b}", Some("text")), None);
        assert_eq!(Answer::new("Which one?", " \r\n "), None);
        assert_eq!(Answer::new("", "A"), None);
        assert_eq!(
            QuestionOption::new("A", Some(" \n ")),
            QuestionOption::new("A", None)
        );
    }

    #[test]
    fn every_text_is_held_to_its_limit() {
        let long = "é".repeat(QUESTION_MAX_CHARS + 1);
        let cut = |max| Passage::from_start(&long, max);

        let question = Question::new(&long, Vec::new()).expect("a question");
        let option = QuestionOption::new(&long, Some(&long)).expect("an option");
        let answer = Answer::new(&long, &long).expect("an answer");

        assert_eq!(Some(question.question()), cut(QUESTION_MAX_CHARS).as_ref());
        assert_eq!(Some(option.label()), Line::new(&long).as_ref());
        assert_eq!(
            option.description(),
            cut(OPTION_DESCRIPTION_MAX_CHARS).as_ref()
        );
        assert_eq!(Some(answer.question()), cut(QUESTION_MAX_CHARS).as_ref());
        assert_eq!(Some(answer.answer()), cut(ANSWER_MAX_CHARS).as_ref());
    }

    #[test]
    fn a_question_keeps_its_first_options() {
        let options: Vec<_> = (0..=MAX_OPTIONS).map(|n| option(&n.to_string())).collect();

        let question = Question::new("Which one?", options.clone()).expect("a question");

        assert_eq!(question.options(), &options[..MAX_OPTIONS]);
    }

    #[test]
    fn a_list_leaves_out_what_it_cannot_use_and_keeps_the_rest() {
        let questions = Question::list_from(&json!([
            {"question": 7},
            {"options": []},
            {"question": "First?", "header": "H", "options": [
                {"description": "no label"},
                {"label": "A", "description": 7},
                "B",
            ]},
            {"question": "Second?", "options": "none"},
        ]));
        let answers = Answer::list_from(&json!([
            {"question": "First?", "answer": ["A"]},
            {"question": "Second?", "answer": "B"},
        ]));

        assert_eq!(
            questions,
            [
                Question::new("First?", vec![option("A")]),
                Question::new("Second?", Vec::new()),
            ]
            .map(|question| question.expect("a question"))
        );
        assert_eq!(
            answers,
            Answer::new("Second?", "B").into_iter().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_list_keeps_its_first_usable_entries() {
        let mut entries = vec![json!(null)];
        entries
            .extend((0..=MAX_QUESTIONS).map(|n| json!({"question": n.to_string(), "answer": "A"})));
        let list = Value::from(entries);

        let questions = Question::list_from(&list);
        let answers = Answer::list_from(&list);

        assert_eq!(questions.len(), MAX_QUESTIONS);
        assert_eq!(answers.len(), MAX_QUESTIONS);
        assert_eq!(Some(&questions[0]), Question::new("0", Vec::new()).as_ref());
    }

    #[test]
    fn a_single_value_is_read_through_the_same_limits() {
        let read: Question =
            serde_json::from_value(json!({"question": "Which\u{7} one?\r\n", "options": []}))
                .expect("a question");

        assert_eq!(Some(read), Question::new("Which one?", Vec::new()));
        assert!(serde_json::from_value::<Question>(json!({"question": ""})).is_err());
        assert!(serde_json::from_value::<QuestionOption>(json!({})).is_err());
        assert!(serde_json::from_value::<Answer>(json!({"question": "Q"})).is_err());
    }
}
