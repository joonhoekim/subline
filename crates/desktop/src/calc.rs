//! Arithmetic typed into a search: `12*34`, `(1+2)^3`, `7 % 3`.

/// The answer to `text` when it reads as arithmetic with at least one operator, written as home
/// shows it; none for words, a lone number, or no number (a division by zero).
pub fn answer(text: &str) -> Option<String> {
    let text = text.trim().strip_prefix('=').unwrap_or(text.trim());
    let tokens = tokens(text)?;
    if !tokens.iter().any(|t| matches!(t, Token::Op(_))) {
        return None;
    }
    let mut parser = Parser {
        tokens: &tokens,
        at: 0,
    };
    let value = parser.sum()?;
    (parser.at == tokens.len() && value.is_finite()).then(|| written(value))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Op(char),
    Open,
    Close,
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' => {
                chars.next();
            }
            '0'..='9' | '.' => {
                let mut number = String::new();
                while let Some(&d) = chars.peek().filter(|d| d.is_ascii_digit() || **d == '.') {
                    number.push(d);
                    chars.next();
                }
                out.push(Token::Number(number.parse().ok()?));
            }
            '+' | '-' | '*' | '/' | '^' | '%' | '×' | '÷' => {
                chars.next();
                out.push(Token::Op(match c {
                    '×' => '*',
                    '÷' => '/',
                    c => c,
                }));
            }
            '(' => {
                chars.next();
                out.push(Token::Open);
            }
            ')' => {
                chars.next();
                out.push(Token::Close);
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl Parser<'_> {
    fn next_op(&mut self, ops: &[char]) -> Option<char> {
        match self.tokens.get(self.at) {
            Some(Token::Op(op)) if ops.contains(op) => {
                self.at += 1;
                Some(*op)
            }
            _ => None,
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(op) = self.next_op(&['+', '-']) {
            let rhs = self.product()?;
            value = if op == '+' { value + rhs } else { value - rhs };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        while let Some(op) = self.next_op(&['*', '/', '%']) {
            let rhs = self.unary()?;
            value = match op {
                '*' => value * rhs,
                _ if rhs == 0.0 => return None,
                '/' => value / rhs,
                _ => value % rhs,
            };
        }
        Some(value)
    }

    /// A sign goes on the power after it: -2^2 is -4.
    fn unary(&mut self) -> Option<f64> {
        match self.next_op(&['-', '+']) {
            Some('-') => Some(-self.unary()?),
            Some(_) => self.unary(),
            None => self.power(),
        }
    }

    /// Right to left: 2^3^2 is 2^9.
    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        match self.next_op(&['^']) {
            Some(_) => Some(base.powf(self.unary()?)),
            None => Some(base),
        }
    }

    fn atom(&mut self) -> Option<f64> {
        let token = *self.tokens.get(self.at)?;
        self.at += 1;
        match token {
            Token::Number(n) => Some(n),
            Token::Open => {
                let value = self.sum()?;
                (self.tokens.get(self.at) == Some(&Token::Close)).then(|| self.at += 1)?;
                Some(value)
            }
            _ => None,
        }
    }
}

/// Up to 12 significant digits, without a point when whole.
fn written(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let digits = (11 - value.abs().log10().floor() as i32).clamp(0, 15) as usize;
    let text = format!("{value:.digits$}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        let a = |t: &str| answer(t);
        assert_eq!(a("12*34").as_deref(), Some("408"));
        assert_eq!(a("1 + 2 * 3").as_deref(), Some("7"), "products first");
        assert_eq!(a("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(a("2^3^2").as_deref(), Some("512"), "powers from the right");
        assert_eq!(a("-2^2").as_deref(), Some("-4"));
        assert_eq!(a("7 % 3").as_deref(), Some("1"));
        assert_eq!(a("10 ÷ 4").as_deref(), Some("2.5"));
        assert_eq!(a("3×3").as_deref(), Some("9"));
        assert_eq!(a("=1/3").as_deref(), Some("0.333333333333"));
        assert_eq!(a("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(a("2/3*3").as_deref(), Some("2"));
        assert_eq!(a("1e3+1"), None, "only digits and points");
    }

    #[test]
    fn not_arithmetic() {
        for t in [
            "", "42", "firefox", "1/0", "(1+2", "1+", "1..2+1", "*2", "2 3+1",
        ] {
            assert_eq!(answer(t), None, "{t:?}");
        }
    }
}
