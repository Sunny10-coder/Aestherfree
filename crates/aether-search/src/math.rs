//! Inline calculator.
//!
//! A small recursive-descent evaluator: no dependencies, no `eval`, no way for input
//! to reach the OS. Used for `=2+2`, `sqrt(2)*3` and unit conversions in the
//! launcher. The evaluator refuses anything that does not look like arithmetic so
//! "7zip" is not mistaken for a subtraction.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum MathError {
    Empty,
    Unexpected(char),
    UnbalancedParens,
    UnknownFunction(String),
    WrongArity {
        function: String,
        expected: usize,
        got: usize,
    },
    NotANumber,
    DivisionByZero,
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MathError::Empty => write!(f, "empty expression"),
            MathError::Unexpected(c) => write!(f, "unexpected '{c}'"),
            MathError::UnbalancedParens => write!(f, "unbalanced parentheses"),
            MathError::UnknownFunction(n) => write!(f, "unknown function '{n}'"),
            MathError::WrongArity {
                function,
                expected,
                got,
            } => {
                write!(f, "{function} expects {expected} argument(s), got {got}")
            }
            MathError::NotANumber => write!(f, "result is not a finite number"),
            MathError::DivisionByZero => write!(f, "division by zero"),
        }
    }
}

impl std::error::Error for MathError {}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Result<Vec<Token>, MathError> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit())
        {
            let start = i;
            let mut seen_dot = false;
            let mut seen_exp = false;
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() {
                    i += 1;
                } else if d == '.' && !seen_dot && !seen_exp {
                    seen_dot = true;
                    i += 1;
                } else if (d == 'e' || d == 'E') && !seen_exp && i + 1 < chars.len() {
                    seen_exp = true;
                    i += 1;
                    if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            let text: String = chars[start..i].iter().collect();
            let v: f64 = text.parse().map_err(|_| MathError::NotANumber)?;
            out.push(Token::Num(v));
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Token::Ident(
                chars[start..i].iter().collect::<String>().to_lowercase(),
            ));
            continue;
        }
        match c {
            '+' | '-' | '*' | '/' | '%' | '^' => out.push(Token::Op(c)),
            '(' => out.push(Token::LParen),
            ')' => out.push(Token::RParen),
            ',' => out.push(Token::Comma),
            other => return Err(MathError::Unexpected(other)),
        }
        i += 1;
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn eat(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expr(&mut self) -> Result<f64, MathError> {
        let mut acc = self.term()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.term()?;
            acc = if op == '+' { acc + rhs } else { acc - rhs };
        }
        Ok(acc)
    }

    fn term(&mut self) -> Result<f64, MathError> {
        let mut acc = self.unary()?;
        while let Some(Token::Op(op @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.unary()?;
            acc = match op {
                '*' => acc * rhs,
                '/' => {
                    if rhs == 0.0 {
                        return Err(MathError::DivisionByZero);
                    }
                    acc / rhs
                }
                _ => {
                    if rhs == 0.0 {
                        return Err(MathError::DivisionByZero);
                    }
                    acc % rhs
                }
            };
        }
        Ok(acc)
    }

    fn unary(&mut self) -> Result<f64, MathError> {
        if let Some(Token::Op(op @ ('-' | '+'))) = self.peek().cloned() {
            self.pos += 1;
            let v = self.unary()?;
            return Ok(if op == '-' { -v } else { v });
        }
        self.power()
    }

    fn power(&mut self) -> Result<f64, MathError> {
        let base = self.primary()?;
        if let Some(Token::Op('^')) = self.peek().cloned() {
            self.pos += 1;
            // Right associative: 2^3^2 == 2^(3^2).
            let exp = self.unary()?;
            return Ok(base.powf(exp));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<f64, MathError> {
        match self.eat() {
            Some(Token::Num(v)) => Ok(v),
            Some(Token::LParen) => {
                let v = self.expr()?;
                match self.eat() {
                    Some(Token::RParen) => Ok(v),
                    _ => Err(MathError::UnbalancedParens),
                }
            }
            Some(Token::Ident(name)) => {
                if let Some(Token::LParen) = self.peek().cloned() {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if self.peek() != Some(&Token::RParen) {
                        loop {
                            args.push(self.expr()?);
                            match self.peek().cloned() {
                                Some(Token::Comma) => {
                                    self.pos += 1;
                                }
                                _ => break,
                            }
                        }
                    }
                    match self.eat() {
                        Some(Token::RParen) => {}
                        _ => return Err(MathError::UnbalancedParens),
                    }
                    call(&name, &args)
                } else {
                    constant(&name)
                }
            }
            Some(other) => Err(MathError::Unexpected(match other {
                Token::Op(c) => c,
                _ => '?',
            })),
            None => Err(MathError::Empty),
        }
    }
}

fn constant(name: &str) -> Result<f64, MathError> {
    match name {
        "pi" => Ok(std::f64::consts::PI),
        "e" => Ok(std::f64::consts::E),
        "tau" => Ok(std::f64::consts::TAU),
        _ => Err(MathError::UnknownFunction(name.to_string())),
    }
}

fn call(name: &str, args: &[f64]) -> Result<f64, MathError> {
    let arity = |expected: usize| {
        if args.len() == expected {
            Ok(())
        } else {
            Err(MathError::WrongArity {
                function: name.to_string(),
                expected,
                got: args.len(),
            })
        }
    };
    match name {
        "sqrt" => {
            arity(1)?;
            Ok(args[0].sqrt())
        }
        "abs" => {
            arity(1)?;
            Ok(args[0].abs())
        }
        "sin" => {
            arity(1)?;
            Ok(args[0].sin())
        }
        "cos" => {
            arity(1)?;
            Ok(args[0].cos())
        }
        "tan" => {
            arity(1)?;
            Ok(args[0].tan())
        }
        "asin" => {
            arity(1)?;
            Ok(args[0].asin())
        }
        "acos" => {
            arity(1)?;
            Ok(args[0].acos())
        }
        "atan" => {
            arity(1)?;
            Ok(args[0].atan())
        }
        "ln" => {
            arity(1)?;
            Ok(args[0].ln())
        }
        "log" | "log10" => {
            arity(1)?;
            Ok(args[0].log10())
        }
        "log2" => {
            arity(1)?;
            Ok(args[0].log2())
        }
        "exp" => {
            arity(1)?;
            Ok(args[0].exp())
        }
        "floor" => {
            arity(1)?;
            Ok(args[0].floor())
        }
        "ceil" => {
            arity(1)?;
            Ok(args[0].ceil())
        }
        "round" => {
            arity(1)?;
            Ok(args[0].round())
        }
        "sign" => {
            arity(1)?;
            Ok(args[0].signum())
        }
        "pow" => {
            arity(2)?;
            Ok(args[0].powf(args[1]))
        }
        "hypot" => {
            arity(2)?;
            Ok(args[0].hypot(args[1]))
        }
        "min" => {
            if args.is_empty() {
                return Err(MathError::WrongArity {
                    function: name.into(),
                    expected: 2,
                    got: 0,
                });
            }
            Ok(args.iter().cloned().fold(f64::INFINITY, f64::min))
        }
        "max" => {
            if args.is_empty() {
                return Err(MathError::WrongArity {
                    function: name.into(),
                    expected: 2,
                    got: 0,
                });
            }
            Ok(args.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
        }
        _ => Err(MathError::UnknownFunction(name.to_string())),
    }
}

/// Evaluate an arithmetic expression.
pub fn evaluate(input: &str) -> Result<f64, MathError> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err(MathError::Empty);
    }
    let mut p = Parser { tokens, pos: 0 };
    let v = p.expr()?;
    if p.pos != p.tokens.len() {
        return Err(MathError::Unexpected('?'));
    }
    if !v.is_finite() {
        return Err(MathError::NotANumber);
    }
    Ok(v)
}

/// Only treat a query as arithmetic when it clearly is: at least one operator or
/// function call, and no letters that are not part of a known name.
pub fn looks_like_expression(input: &str) -> bool {
    let t = input.trim();
    if t.is_empty() || t.len() > 256 {
        return false;
    }
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    let has_operator = t
        .chars()
        .any(|c| matches!(c, '+' | '*' | '/' | '^' | '%' | '(' | ')'))
        || (t.contains('-') && has_digit && !t.starts_with('-') && t.matches('-').count() >= 1);
    let has_function = [
        "sqrt(", "sin(", "cos(", "tan(", "log", "ln(", "abs(", "min(", "max(", "pow(",
    ]
    .iter()
    .any(|f| t.to_lowercase().contains(f));
    let all_chars_allowed = t.chars().all(|c| {
        c.is_ascii_digit()
            || c.is_alphabetic()
            || matches!(
                c,
                '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' | ',' | '.' | ' ' | '_'
            )
    });
    has_digit && (has_operator || has_function) && all_chars_allowed
}

/// Format a result compactly, avoiding `0.30000000000000004`.
pub fn format_result(v: f64) -> String {
    if !v.is_finite() {
        return "undefined".into();
    }
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        return format!("{}", v.round() as i64);
    }
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() {
        "0".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(s: &str) -> f64 {
        evaluate(s).unwrap()
    }

    #[test]
    fn respects_precedence_and_parentheses() {
        assert_eq!(eval("2+3*4"), 14.0);
        assert_eq!(eval("(2+3)*4"), 20.0);
        assert_eq!(eval("10/4"), 2.5);
        assert_eq!(eval("2^3^2"), 512.0);
        assert_eq!(eval("-3^2"), -9.0);
        assert_eq!(eval("10 % 3"), 1.0);
    }

    #[test]
    fn supports_functions_and_constants() {
        assert!((eval("sqrt(16)") - 4.0).abs() < 1e-9);
        assert!((eval("sin(pi/2)") - 1.0).abs() < 1e-9);
        assert_eq!(eval("min(4, 9, 2)"), 2.0);
        assert_eq!(eval("max(4, 9, 2)"), 9.0);
        assert_eq!(eval("round(2.6)"), 3.0);
        assert!((eval("hypot(3,4)") - 5.0).abs() < 1e-9);
    }

    #[test]
    fn reports_errors_instead_of_panicking() {
        assert_eq!(evaluate("1/0"), Err(MathError::DivisionByZero));
        assert_eq!(evaluate("2+"), Err(MathError::Empty));
        assert_eq!(evaluate("(1+2"), Err(MathError::UnbalancedParens));
        assert!(matches!(
            evaluate("nope(2)"),
            Err(MathError::UnknownFunction(_))
        ));
        assert!(matches!(
            evaluate("sqrt(1,2)"),
            Err(MathError::WrongArity { .. })
        ));
        assert!(evaluate("").is_err());
        assert!(evaluate("1 + $").is_err());
    }

    #[test]
    fn expression_detection_rejects_app_names() {
        assert!(looks_like_expression("2+2"));
        assert!(looks_like_expression("sqrt(9)"));
        assert!(looks_like_expression("10*3"));
        assert!(!looks_like_expression("7zip"));
        assert!(!looks_like_expression("Visual Studio Code"));
        assert!(!looks_like_expression("cmd.exe"));
        assert!(!looks_like_expression(""));
    }

    #[test]
    fn result_formatting_is_clean() {
        assert_eq!(format_result(4.0), "4");
        assert_eq!(format_result(0.1 + 0.2), "0.3");
        assert_eq!(format_result(-2.5), "-2.5");
        assert_eq!(format_result(f64::NAN), "undefined");
    }

    #[test]
    fn exponent_notation_is_supported() {
        assert_eq!(eval("1e3"), 1000.0);
        assert_eq!(eval("1.5e-2"), 0.015);
    }
}
