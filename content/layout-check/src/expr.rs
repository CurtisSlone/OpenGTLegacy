//! Fill expressions: a layout field's `fill` (the value its path gets, when the rule is more than scale and
//! offset, e.g. GT1's 13-point load curve `y = scale x b x 4096 / 76500`). Numbers, the structure's field names
//! (their typed values), `raw(name)`, `+ - * /`, unary minus, parentheses, `min`, `max`, `abs`, `floor`, `round`,
//! and one comparison (`== != < <= > >=`, 1 when it holds, else 0) for a field's `when`.
//! Parsed once, checked against the structure's fields, and emitted as Rust in the generated reader.

/// A parsed expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// A constant.
    Num(f64),
    /// A field's typed value.
    Field(String),
    /// A field's raw integer.
    Raw(String),
    /// A binary operation (`+ - * /`), or a comparison (`=` for `==`, `!` for `!=`, `<`, `l` for `<=`, `>`, `g` for
    /// `>=`).
    Bin(char, Box<Expr>, Box<Expr>),
    /// Unary minus.
    Neg(Box<Expr>),
    /// A function of one or two arguments.
    Call(String, Vec<Expr>),
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn cmp(&mut self) -> Result<Expr, String> {
        let a = self.expr()?;
        self.ws();
        let rest = &self.s[self.i..];
        let (op, n) = match rest {
            [b'=', b'=', ..] => ('=', 2),
            [b'!', b'=', ..] => ('!', 2),
            [b'<', b'=', ..] => ('l', 2),
            [b'>', b'=', ..] => ('g', 2),
            [b'<', ..] => ('<', 1),
            [b'>', ..] => ('>', 1),
            _ => return Ok(a),
        };
        self.i += n;
        Ok(Expr::Bin(op, Box::new(a), Box::new(self.expr()?)))
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut a = self.term()?;
        while let Some(c @ (b'+' | b'-')) = self.peek() {
            self.i += 1;
            a = Expr::Bin(c as char, Box::new(a), Box::new(self.term()?));
        }
        Ok(a)
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        while let Some(c @ (b'*' | b'/')) = self.peek() {
            self.i += 1;
            a = Expr::Bin(c as char, Box::new(a), Box::new(self.unary()?));
        }
        Ok(a)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat(b'-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(b'(') => {
                self.i += 1;
                let e = self.expr()?;
                if !self.eat(b')') {
                    return Err("missing )".into());
                }
                Ok(e)
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => {
                let start = self.i;
                while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'.') {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?;
                let v = if let Some(h) = t.strip_prefix("0x") {
                    i64::from_str_radix(h, 16)
                        .map(|x| x as f64)
                        .map_err(|e| format!("{t}: {e}"))?
                } else {
                    t.parse::<f64>().map_err(|e| format!("{t}: {e}"))?
                };
                Ok(Expr::Num(v))
            }
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => {
                let start = self.i;
                while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') {
                    self.i += 1;
                }
                let name = String::from_utf8_lossy(&self.s[start..self.i]).to_string();
                if !self.eat(b'(') {
                    return Ok(Expr::Field(name));
                }
                let mut args = vec![self.expr()?];
                while self.eat(b',') {
                    args.push(self.expr()?);
                }
                if !self.eat(b')') {
                    return Err(format!("{name}(: missing )"));
                }
                match (name.as_str(), args.as_slice()) {
                    ("raw", [Expr::Field(f)]) => Ok(Expr::Raw(f.clone())),
                    ("min" | "max", [_, _]) | ("abs" | "floor" | "round", [_]) => Ok(Expr::Call(name, args)),
                    _ => Err(format!("unknown function {name} with {} arguments", args.len())),
                }
            }
            o => Err(format!("unexpected {:?}", o.map(|c| c as char))),
        }
    }
}

/// Parses an expression.
pub fn parse(t: &str) -> Result<Expr, String> {
    let mut p = P { s: t.as_bytes(), i: 0 };
    let e = p.cmp()?;
    if p.peek().is_some() {
        return Err(format!("{t:?}: trailing text at {}", p.i));
    }
    Ok(e)
}

/// The field names an expression reads.
pub fn names(e: &Expr, out: &mut Vec<String>) {
    match e {
        Expr::Num(_) => {}
        Expr::Field(n) | Expr::Raw(n) => out.push(n.clone()),
        Expr::Bin(_, a, b) => {
            names(a, out);
            names(b, out);
        }
        Expr::Neg(a) => names(a, out),
        Expr::Call(_, args) => args.iter().for_each(|a| names(a, out)),
    }
}

/// The expression as Rust (an `f64`), with `field(name, raw)` giving each field's access.
pub fn rust(e: &Expr, field: &dyn Fn(&str, bool) -> String) -> String {
    match e {
        Expr::Num(v) => format!("{v:?}_f64"),
        Expr::Field(n) => field(n, false),
        Expr::Raw(n) => field(n, true),
        Expr::Bin(op, a, b) => match op {
            '+' | '-' | '*' | '/' => format!("({} {op} {})", rust(a, field), rust(b, field)),
            _ => {
                let o = match op {
                    '=' => "==",
                    '!' => "!=",
                    'l' => "<=",
                    'g' => ">=",
                    '<' => "<",
                    _ => ">",
                };
                format!(
                    "(if {} {o} {} {{ 1.0_f64 }} else {{ 0.0_f64 }})",
                    rust(a, field),
                    rust(b, field)
                )
            }
        },
        Expr::Neg(a) => format!("(-{})", rust(a, field)),
        Expr::Call(f, args) => match f.as_str() {
            "min" | "max" => format!("{}.{f}({})", rust(&args[0], field), rust(&args[1], field)),
            _ => format!("{}.{f}()", rust(&args[0], field)),
        },
    }
}

/// The expression's value with `field(name, raw)` giving each field's value (layout-check's census of fills).
pub fn eval(e: &Expr, field: &dyn Fn(&str, bool) -> f64) -> f64 {
    match e {
        Expr::Num(v) => *v,
        Expr::Field(n) => field(n, false),
        Expr::Raw(n) => field(n, true),
        Expr::Bin(op, a, b) => {
            let (x, y) = (eval(a, field), eval(b, field));
            match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '/' => x / y,
                '=' => f64::from(u8::from(x == y)),
                '!' => f64::from(u8::from(x != y)),
                '<' => f64::from(u8::from(x < y)),
                'l' => f64::from(u8::from(x <= y)),
                '>' => f64::from(u8::from(x > y)),
                _ => f64::from(u8::from(x >= y)),
            }
        }
        Expr::Neg(a) => -eval(a, field),
        Expr::Call(f, args) => {
            let x = eval(&args[0], field);
            match f.as_str() {
                "min" => x.min(eval(&args[1], field)),
                "max" => x.max(eval(&args[1], field)),
                "abs" => x.abs(),
                "floor" => x.floor(),
                _ => x.round(),
            }
        }
    }
}

#[cfg(test)]
mod tests;
