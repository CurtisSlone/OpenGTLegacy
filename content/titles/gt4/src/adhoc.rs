//! GT4's compiled Adhoc scripts (`ADCH`, version 5) as far as the career data needs them: the constants a script's
//! top level builds (`name = [..]`, `name = 3`, `name.push(v)`, per module) and the constant calls inside them
//! (`EventInfo("am_sunday_0000")`). Nothing is run: functions are skipped, a value that is not constant is
//! [`Const::Other`].

use std::collections::BTreeMap;

use ovol::format::Error;

/// A constant of a script's top level.
#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    /// `nil`.
    Nil,
    /// An integer.
    Int(i32),
    /// A float.
    Float(f32),
    /// A string.
    Text(String),
    /// An array.
    List(Vec<Const>),
    /// A call of a named function with constant arguments: (its name, the arguments).
    Call(String, Vec<Const>),
    /// Anything else.
    Other,
}

impl Const {
    /// The text of a string.
    pub fn text(&self) -> Option<&str> {
        match self {
            Const::Text(t) => Some(t),
            _ => None,
        }
    }
    /// The items of an array.
    pub fn list(&self) -> Option<&[Const]> {
        match self {
            Const::List(l) => Some(l),
            _ => None,
        }
    }
}

struct Reader<'a> {
    d: &'a [u8],
    o: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let b = self
            .o
            .checked_add(n)
            .and_then(|e| self.d.get(self.o..e))
            .ok_or_else(|| Error(format!("ADCH: {n} bytes at {:#x} past the end", self.o)))?;
        self.o += n;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// A u16 length and the text.
    fn name(&mut self) -> Result<String, Error> {
        let b = self.take(2)?;
        let n = usize::from(u16::from_le_bytes([b[0], b[1]]));
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    /// A counted list of names; the last is the qualified one.
    fn path(&mut self) -> Result<String, Error> {
        let n = self.u32()?;
        let mut last = String::new();
        for _ in 0..n {
            last = self.name()?;
        }
        Ok(last)
    }
}

/// The instructions the constants are built from; every other one is `Skip`.
enum Op {
    ArrayPush(usize),
    Assign,
    AttributePush(String),
    Call(usize),
    Const(Const),
    ModuleDefine(String),
    Pop,
    SetState(u8),
    VariablePush(String),
    Skip,
}

/// A code block: its source name, parameters, frame sizes, then its instructions (line, opcode, operands).
fn block(r: &mut Reader, depth: usize) -> Result<Vec<Op>, Error> {
    if depth > 64 {
        return Err(Error("ADCH: functions nested too deep".into()));
    }
    r.name()?;
    for _ in 0..r.u32()? {
        r.name()?;
    }
    r.u32()?;
    r.u32()?;
    let n = r.u32()?;
    let mut out = Vec::new();
    for _ in 0..n {
        r.u32()?;
        let at = r.o;
        out.push(match r.u8()? {
            0 => Op::ArrayPush(r.u32()? as usize),
            1 => Op::Assign,
            3 => Op::AttributePush(r.name()?),
            6 => Op::Call(r.u32()? as usize),
            // attribute and static definitions, operators
            2 | 4 | 5 | 28 | 33 | 34 => {
                r.name()?;
                Op::Skip
            }
            7 => {
                r.name()?;
                r.path()?;
                Op::Skip
            }
            9 => Op::Const(Const::Float(f32::from_bits(r.u32()?))),
            // a function's or method's body
            10 | 20 => {
                r.name()?;
                block(r, depth + 1)?;
                Op::Skip
            }
            11 => {
                r.path()?;
                r.name()?;
                Op::Skip
            }
            12 => Op::Const(Const::Int(r.u32()?.cast_signed())),
            // jumps, list assignment, logical operators, print, string building, try
            13 | 14 | 15 | 16 | 18 | 19 | 25 | 30 | 32 => {
                r.u32()?;
                Op::Skip
            }
            17 => {
                r.name()?;
                r.u32()?;
                Op::Skip
            }
            21 => Op::ModuleDefine(r.path()?),
            22 => Op::Const(Const::Nil),
            24 => Op::Pop,
            27 => Op::SetState(r.u8()?),
            29 => Op::Const(Const::Text(r.name()?)),
            35 => {
                r.path()?;
                Op::Skip
            }
            36 => {
                let p = r.path()?;
                r.u32()?;
                Op::VariablePush(p)
            }
            8 | 23 | 26 | 31 => Op::Skip,
            x => return Err(Error(format!("ADCH: opcode {x} at {at:#x}"))),
        });
    }
    Ok(out)
}

fn last(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// What the stack holds while the top level is read.
enum Slot {
    /// A variable, `Module.name`.
    Ref(String),
    /// An attribute of a variable (`name.push`).
    Attr(Option<String>, String),
    Value(Const),
}

impl Slot {
    fn value(self) -> Const {
        match self {
            Slot::Value(v) => v,
            _ => Const::Other,
        }
    }
}

/// The constants of a script's top level: `Module.name` -> value (the last one assigned). An error when the file is
/// not version 5 or its top block does not end at the file's end.
pub fn constants(d: &[u8]) -> Result<BTreeMap<String, Const>, Error> {
    if d.get(..7) != Some(b"ADCH005") {
        return Err(Error("not an ADCH version 5 script".into()));
    }
    let mut r = Reader { d, o: 8 };
    let ops = block(&mut r, 0)?;
    if r.o != d.len() {
        return Err(Error(format!(
            "ADCH: the top block ends at {:#x} of {:#x}",
            r.o,
            d.len()
        )));
    }
    let mut env: BTreeMap<String, Const> = BTreeMap::new();
    let mut modules: Vec<String> = Vec::new();
    let mut st: Vec<Slot> = Vec::new();
    let args = |st: &mut Vec<Slot>, n: usize| -> Vec<Const> {
        let at = st.len().saturating_sub(n);
        st.split_off(at).into_iter().map(Slot::value).collect()
    };
    for op in ops {
        match op {
            Op::ModuleDefine(p) => modules.push(last(&p).to_string()),
            Op::SetState(0) => {
                modules.pop();
            }
            Op::VariablePush(p) => {
                let mut name = modules.join(".");
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(last(&p));
                st.push(Slot::Ref(name));
            }
            Op::AttributePush(a) => {
                let of = match st.pop() {
                    Some(Slot::Ref(n)) => Some(n),
                    _ => None,
                };
                st.push(Slot::Attr(of, a));
            }
            Op::Const(c) => st.push(Slot::Value(c)),
            Op::ArrayPush(n) => {
                let v = args(&mut st, n);
                st.push(Slot::Value(Const::List(v)));
            }
            Op::Assign => {
                let v = st.pop().map_or(Const::Other, Slot::value);
                if let Some(Slot::Ref(name)) = st.pop() {
                    env.insert(name, v.clone());
                }
                st.push(Slot::Value(v));
            }
            Op::Call(n) => {
                let a = args(&mut st, n);
                let made = match st.pop() {
                    Some(Slot::Attr(Some(of), f)) if f == "push" => {
                        if let (Some(Const::List(l)), Some(v)) = (env.get_mut(&of), a.into_iter().next()) {
                            l.push(v);
                        }
                        Const::Other
                    }
                    Some(Slot::Ref(f)) => Const::Call(f.rsplit('.').next().unwrap_or("").to_string(), a),
                    _ => Const::Other,
                };
                st.push(Slot::Value(made));
            }
            Op::Pop => {
                st.pop();
            }
            Op::SetState(_) | Op::Skip => {}
        }
    }
    Ok(env)
}

#[cfg(test)]
mod tests;
