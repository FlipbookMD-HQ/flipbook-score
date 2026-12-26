use serde::Serialize;

/// A mistake in the score, in the same shape as the package's issues.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScoreError {
    pub code: &'static str,
    /// The field, for example `sounds.bell.index`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub message: String,
    pub hint: String,
}

impl ScoreError {
    pub fn score(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "SCORE_INVALID",
            path: None,
            message: message.into(),
            hint: hint.into(),
        }
    }

    pub fn formula(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "FORMULA_INVALID",
            ..Self::score(message, hint)
        }
    }

    pub fn at(self, path: &str) -> Self {
        Self {
            path: Some(path.to_string()),
            ..self
        }
    }
}
