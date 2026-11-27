//! The launcher's calculator: `2+2`, `(3,5 * 4)^2`, `sqrt(2)`, `2pi`, `17 % 5`.

/// The result of `input`, if it is a calculation (a lone number isn't one).
pub fn eval(input: &str) -> Option<f64> {
    let src = input.trim().trim_start_matches('=').replace(',', ".");
    if !src.chars().any(|c| c.is_ascii_digit()) && !src.contains("pi") {
        return None;
    }
    let tokens = lex(&src)?;
    let is_calculation = tokens.iter().any(|t| matches!(t, Tok::Op(_) | Tok::Open | Tok::Ident(_)));
    if !is_calculation {
        return None;
    }
    let mut p = Parser { tokens, pos: 0 };
    let v = p.expr()?;
    (p.pos == p.tokens.len() && v.is_finite()).then_some(v)
}

/// Like a pocket calculator: integers without decimals, the rest rounded to
/// 10 places.
pub fn format(v: f64) -> String {
    if v.abs() < 1e15 && (v - v.round()).abs() < 1e-9 {
        return format!("{}", v.round() as i64);
    }
    if v.abs() >= 1e15 || v.abs() < 1e-6 {
        return format!("{v:e}");
    }
    let s = format!("{v:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    Open,
    Close,
    Ident(String),
}

fn lex(s: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '_' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                out.push(Tok::Num(chars[start..i].iter().collect::<String>().parse().ok()?));
            }
            '+' | '-' | '*' | '/' | '^' | '%' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '×' | 'x' if !matches!(chars.get(i + 1), Some(c) if c.is_alphabetic()) && !out.is_empty() => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '÷' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            c if c.is_alphabetic() || c == 'π' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == 'π') {
                    i += 1;
                }
                out.push(Tok::Ident(chars[start..i].iter().collect::<String>().to_lowercase()));
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser {
    tokens: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn eat_op(&mut self, ops: &[char]) -> Option<char> {
        match self.peek() {
            Some(Tok::Op(c)) if ops.contains(c) => {
                let c = *c;
                self.pos += 1;
                Some(c)
            }
            _ => None,
        }
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(op) = self.eat_op(&['+', '-']) {
            let r = self.term()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if let Some(op) = self.eat_op(&['*', '/', '%']) {
                let r = self.unary()?;
                v = match op {
                    '*' => v * r,
                    '/' => v / r,
                    _ => v % r,
                };
            } else if matches!(self.peek(), Some(Tok::Open | Tok::Ident(_) | Tok::Num(_))) {
                // implicit multiplication: 2pi, 3(4+1), 2 sqrt(9)
                v *= self.unary()?;
            } else {
                return Some(v);
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        match self.eat_op(&['-', '+']) {
            Some('-') => Some(-self.unary()?),
            Some(_) => self.unary(),
            None => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        if self.eat_op(&['^']).is_some() {
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        let tok = self.peek()?.clone();
        self.pos += 1;
        match tok {
            Tok::Num(n) => Some(n),
            Tok::Open => {
                let v = self.expr()?;
                // a missing closing parenthesis at the very end is fine while typing
                if self.peek() == Some(&Tok::Close) {
                    self.pos += 1;
                } else if self.peek().is_some() {
                    return None;
                }
                Some(v)
            }
            Tok::Ident(name) => match name.as_str() {
                "pi" | "π" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                "tau" => Some(std::f64::consts::TAU),
                f => {
                    let arg = if self.peek() == Some(&Tok::Open) { self.primary()? } else { self.power()? };
                    Some(match f {
                        "sqrt" => arg.sqrt(),
                        "cbrt" => arg.cbrt(),
                        "abs" => arg.abs(),
                        "ln" => arg.ln(),
                        "log" => arg.log10(),
                        "sin" => arg.sin(),
                        "cos" => arg.cos(),
                        "tan" => arg.tan(),
                        "asin" => arg.asin(),
                        "acos" => arg.acos(),
                        "atan" => arg.atan(),
                        "exp" => arg.exp(),
                        "round" => arg.round(),
                        "floor" => arg.floor(),
                        "ceil" => arg.ceil(),
                        _ => return None,
                    })
                }
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculations() {
        assert_eq!(eval("2+2"), Some(4.0));
        assert_eq!(eval("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval("(2+3)*4"), Some(20.0));
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("-2^2"), Some(-4.0));
        assert_eq!(eval("3,5*2"), Some(7.0));
        assert_eq!(eval("17 % 5"), Some(2.0));
        assert_eq!(eval("sqrt(16)"), Some(4.0));
        assert_eq!(eval("2(3+4)"), Some(14.0));
        assert_eq!(eval("3x4"), Some(12.0));
        assert_eq!(eval("(1+2"), Some(3.0));
        assert!((eval("2pi").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn not_calculations() {
        assert_eq!(eval("42"), None);
        assert_eq!(eval("firefox"), None);
        assert_eq!(eval("excel 2016"), None);
        assert_eq!(eval("1/0"), None);
        assert_eq!(eval(""), None);
    }

    #[test]
    fn formatting() {
        assert_eq!(format(4.0), "4");
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1.0 / 3.0), "0.3333333333");
    }
}
