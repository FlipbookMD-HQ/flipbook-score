//! The formula language: numbers, four names, `+ - * / ^` and eight functions. A formula becomes a
//! short list of steps on a stack of numbers. It can calculate, and nothing else.

use crate::ScoreError;

const MAX_LENGTH: usize = 256;
const NAMES: &str = "Use t, beat, freq, velocity, sin, cos, exp, log, abs, min or max.";

/// What a formula can read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vars {
    /// Seconds since the note began.
    pub t: f64,
    /// Beats since the track began.
    pub beat: f64,
    /// The note's frequency in Hz.
    pub freq: f64,
    pub velocity: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Number(f64),
    Time,
    Beat,
    Freq,
    Velocity,
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Negate,
    Sin,
    Cos,
    Exp,
    Log,
    Abs,
    Min,
    Max,
}

#[derive(Debug, Clone)]
pub struct Formula {
    text: String,
    steps: Vec<Step>,
}

impl Formula {
    pub fn parse(text: &str) -> Result<Self, ScoreError> {
        if text.chars().count() > MAX_LENGTH {
            return Err(ScoreError::formula(
                "The formula is too long.",
                format!("Use at most {MAX_LENGTH} characters."),
            ));
        }
        let mut parser = Parser {
            text: text.chars().collect(),
            at: 0,
            steps: Vec::new(),
        };
        parser.sum()?;
        if parser.peek().is_some() {
            return Err(parser.unexpected());
        }
        Ok(Self {
            text: text.to_string(),
            steps: parser.steps,
        })
    }

    /// Every step must give a normal number, so an infinite value cannot hide inside `min`.
    pub fn value(&self, vars: &Vars) -> Result<f64, ScoreError> {
        // Each step adds at most one value.
        let mut stack = [0.0f64; MAX_LENGTH];
        let mut top = 0;
        for step in &self.steps {
            let inputs = match step {
                Step::Number(_) | Step::Time | Step::Beat | Step::Freq | Step::Velocity => 0,
                Step::Negate | Step::Sin | Step::Cos | Step::Exp | Step::Log | Step::Abs => 1,
                _ => 2,
            };
            top -= inputs;
            let (a, b) = (stack[top], stack[top + inputs.max(1) - 1]);
            let value = match step {
                Step::Number(value) => *value,
                Step::Time => vars.t,
                Step::Beat => vars.beat,
                Step::Freq => vars.freq,
                Step::Velocity => vars.velocity,
                Step::Add => a + b,
                Step::Subtract => a - b,
                Step::Multiply => a * b,
                Step::Divide if b == 0.0 => return Err(self.fails("divides by zero", vars)),
                Step::Divide => a / b,
                Step::Power => libm::pow(a, b),
                Step::Negate => -a,
                Step::Sin => libm::sin(a),
                Step::Cos => libm::cos(a),
                Step::Exp => libm::exp(a),
                Step::Log => libm::log(a),
                Step::Abs => a.abs(),
                Step::Min => a.min(b),
                Step::Max => a.max(b),
            };
            if !value.is_finite() {
                return Err(self.fails("has no usable value", vars));
            }
            stack[top] = value;
            top += 1;
        }
        Ok(stack[0])
    }

    pub fn fails(&self, problem: &str, vars: &Vars) -> ScoreError {
        ScoreError::formula(
            format!("{:?} {problem} {:.3} s into a note.", self.text, vars.t),
            "Change the formula so it works at every moment; for example, use 1 / (t + 0.1) instead of 1 / t.",
        )
    }
}

struct Parser {
    text: Vec<char>,
    at: usize,
    steps: Vec<Step>,
}

impl Parser {
    fn peek(&mut self) -> Option<char> {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }

    fn take(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        self.at += usize::from(found);
        found
    }

    fn unexpected(&mut self) -> ScoreError {
        match self.peek() {
            Some(c) => ScoreError::formula(
                format!(
                    "Unexpected {:?} at character {}.",
                    c.to_string(),
                    self.at + 1
                ),
                "Write multiplication with *, and check the parentheses.",
            ),
            None => ScoreError::formula(
                "The formula ends too early.",
                "Add the missing number, name or parenthesis.",
            ),
        }
    }

    fn sum(&mut self) -> Result<(), ScoreError> {
        self.product()?;
        loop {
            let step = if self.take('+') {
                Step::Add
            } else if self.take('-') {
                Step::Subtract
            } else {
                return Ok(());
            };
            self.product()?;
            self.steps.push(step);
        }
    }

    fn product(&mut self) -> Result<(), ScoreError> {
        self.signed()?;
        loop {
            let step = if self.take('*') {
                Step::Multiply
            } else if self.take('/') {
                Step::Divide
            } else {
                return Ok(());
            };
            self.signed()?;
            self.steps.push(step);
        }
    }

    /// `-t ^ 2` is `-(t ^ 2)`, as in mathematics.
    fn signed(&mut self) -> Result<(), ScoreError> {
        if self.take('-') {
            self.signed()?;
            self.steps.push(Step::Negate);
            return Ok(());
        }
        self.value()?;
        if self.take('^') {
            self.signed()?; // Reads from the right: 2 ^ 3 ^ 2 is 2 ^ 9.
            self.steps.push(Step::Power);
        }
        Ok(())
    }

    fn value(&mut self) -> Result<(), ScoreError> {
        match self.peek() {
            Some('(') => {
                self.at += 1;
                self.sum()?;
                self.close()
            }
            Some(c) if c.is_ascii_digit() || c == '.' => self.number(),
            Some(c) if c.is_ascii_alphabetic() => self.name(),
            _ => Err(self.unexpected()),
        }
    }

    fn close(&mut self) -> Result<(), ScoreError> {
        if self.take(')') {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    fn while_true(&mut self, accept: impl Fn(char) -> bool) -> String {
        let from = self.at;
        while self.text.get(self.at).is_some_and(|c| accept(*c)) {
            self.at += 1;
        }
        self.text[from..self.at].iter().collect()
    }

    fn number(&mut self) -> Result<(), ScoreError> {
        let from = self.at;
        let mut text = self.while_true(|c| c.is_ascii_digit() || c == '.');
        // 1e-3, but not the start of a name such as 2exp(t).
        let sign = usize::from(matches!(self.text.get(self.at + 1), Some('-' | '+')));
        let digit = self.text.get(self.at + 1 + sign);
        if self.text.get(self.at) == Some(&'e') && digit.is_some_and(char::is_ascii_digit) {
            text.extend(&self.text[self.at..=self.at + sign]);
            self.at += 1 + sign;
            text += &self.while_true(|c| c.is_ascii_digit());
        }
        match text.parse::<f64>() {
            Ok(value) if value.is_finite() => {
                self.steps.push(Step::Number(value));
                Ok(())
            }
            _ => Err(ScoreError::formula(
                format!("{text:?} at character {} is not a number.", from + 1),
                "Write numbers such as 2, 0.5 or 1e-3.",
            )),
        }
    }

    fn name(&mut self) -> Result<(), ScoreError> {
        let from = self.at;
        let name = self.while_true(|c| c.is_ascii_alphanumeric() || c == '_');
        let (step, inputs) = match name.as_str() {
            "t" => (Step::Time, 0),
            "beat" => (Step::Beat, 0),
            "freq" => (Step::Freq, 0),
            "velocity" => (Step::Velocity, 0),
            "sin" => (Step::Sin, 1),
            "cos" => (Step::Cos, 1),
            "exp" => (Step::Exp, 1),
            "log" => (Step::Log, 1),
            "abs" => (Step::Abs, 1),
            "min" => (Step::Min, 2),
            "max" => (Step::Max, 2),
            _ => {
                return Err(ScoreError::formula(
                    format!("Unknown name {name:?} at character {}.", from + 1),
                    NAMES,
                ))
            }
        };
        if inputs > 0 {
            let needs = |parser: &mut Self, wanted: char| {
                if parser.take(wanted) {
                    return Ok(());
                }
                let example = if inputs == 1 { "(t)" } else { "(t, 1)" };
                let values = if inputs == 1 {
                    "one value"
                } else {
                    "two values"
                };
                Err(ScoreError::formula(
                    format!("{name:?} at character {} needs {values}.", from + 1),
                    format!("Write it like {name}{example}."),
                ))
            };
            needs(self, '(')?;
            self.sum()?;
            if inputs == 2 {
                needs(self, ',')?;
                self.sum()?;
            }
            self.close()?;
        }
        self.steps.push(step);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARS: Vars = Vars {
        t: 0.5,
        beat: 3.0,
        freq: 440.0,
        velocity: 0.8,
    };
    fn value(text: &str) -> f64 {
        Formula::parse(text).unwrap().value(&VARS).unwrap()
    }
    fn mistake(text: &str) -> String {
        let result = Formula::parse(text).and_then(|f| f.value(&VARS));
        let error = result.expect_err(text);
        assert_eq!(error.code, "FORMULA_INVALID");
        error.message
    }

    #[test]
    fn follows_the_order_of_operations() {
        for (text, wanted) in [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("8 - 4 - 2", 2.0),
            ("8 / 4 / 2", 1.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("-2 ^ 2", -4.0),
            ("2 ^ -1", 0.5),
            ("2 * -3", -6.0),
            ("--2", 2.0),
            ("1e-3 * 2.5E", f64::NAN),
            (".5 + 1e2", 100.5),
            ("min(3, 2) + max(1, abs(-5))", 7.0),
            ("beat + freq + velocity * t", 443.4),
        ] {
            if wanted.is_nan() {
                assert!(Formula::parse(text).is_err());
            } else {
                assert!((value(text) - wanted).abs() < 1e-12, "{text}");
            }
        }
        assert!((value("4 * exp(-3 * t)") - 4.0 * (-1.5f64).exp()).abs() < 1e-12);
        assert!((value("sin(1) ^ 2 + cos(1) ^ 2") - 1.0).abs() < 1e-12);
        assert!((value("log(exp(2))") - 2.0).abs() < 1e-12);
    }

    #[test]
    fn says_where_the_mistake_is() {
        assert_eq!(mistake("2 * tt"), "Unknown name \"tt\" at character 5.");
        assert_eq!(mistake("2t"), "Unexpected \"t\" at character 2.");
        assert_eq!(mistake("(1 + 2"), "The formula ends too early.");
        assert_eq!(mistake("1 + 2)"), "Unexpected \")\" at character 6.");
        assert_eq!(mistake(""), "The formula ends too early.");
        assert_eq!(
            mistake("1.2.3"),
            "\"1.2.3\" at character 1 is not a number."
        );
        assert_eq!(mistake("sin t"), "\"sin\" at character 1 needs one value.");
        assert_eq!(
            mistake("min(1)"),
            "\"min\" at character 1 needs two values."
        );
        assert!(mistake("sin(1, 2)").contains("character 6"));
        assert!(mistake("process.exit()").contains("process"));
        assert!(mistake("t; t").contains("\";\""));
    }

    #[test]
    fn refuses_values_that_would_damage_the_sound() {
        assert_eq!(
            mistake("1 / (t - 0.5)"),
            "\"1 / (t - 0.5)\" divides by zero 0.500 s into a note."
        );
        for text in [
            "log(0)",
            "exp(1000)",
            "(-1) ^ 0.5",
            "log(-1)",
            "min(1, exp(1000))",
            "0 ^ -1",
        ] {
            assert!(mistake(text).contains("no usable value"), "{text}");
        }
    }

    #[test]
    fn long_and_deep_formulas_are_safe() {
        assert_eq!(mistake(&"1".repeat(257)), "The formula is too long.");
        let deep = format!("{}1{}", "(".repeat(127), ")".repeat(127));
        assert_eq!(value(&deep), 1.0);
        assert_eq!(value(&format!("{}1", "-".repeat(254))), 1.0);
        let wide = format!("{}1", "1+".repeat(127));
        assert_eq!(value(&wide), 128.0);
        let right = format!("{}1{}", "1+(".repeat(63), ")".repeat(63));
        assert_eq!(value(&right), 64.0);
    }
}
