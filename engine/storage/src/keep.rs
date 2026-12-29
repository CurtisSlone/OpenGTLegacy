//! Values written with the names of their fields, to be read back over a value built anew (a race in the
//! middle). A field the bytes lack keeps the value it is read over. A field the reader does not know is stepped
//! over. A value of another kind than its field's is an error. Numbers come back bit for bit. Reading never
//! panics.
//!
//! Each value has a byte in front that says what it is: `b` bool; `1 2 4 8` unsigned and `i j k l` signed of
//! 1, 2, 4 and 8 bytes; `f d` floats as their bits; `[` a count (u32) and values; `{` a count (u16) and fields,
//! each the number of its name (u16) and its value; `E` the number of a variant's name and a `{` of its data;
//! `N` and `S` no value and some value. All little endian.
//!
//! [`Keep`] is the contract: a type says how it is written, read and described. The macros `keep!`,
//! `keep_inside!` and `keep_words!` (at the crate root) write it for a struct, a wrapper and an enum.

/// The most values a list may have, and how deep values may lie in one another.
const LONGEST: u32 = 65_536;
const DEEPEST: usize = 32;

/// Why bytes cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// They end too soon.
    Short,
    /// They are not what this module writes.
    Broken(&'static str),
    /// The value at this place is of another kind than its field, or a list of another length.
    Kind(String),
}

impl core::fmt::Display for Why {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Why::Short => f.write_str("it ends too soon"),
            Why::Broken(what) => write!(f, "it is damaged ({what})"),
            Why::Kind(at) => write!(f, "{at} is of another kind"),
        }
    }
}

/// Values being written.
#[derive(Default)]
pub struct Out {
    body: Vec<u8>,
    names: Vec<&'static str>,
    of: std::collections::HashMap<&'static str, u16>,
}

impl Out {
    fn name(&mut self, n: &'static str) {
        let next = self.names.len() as u16;
        let k = *self.of.entry(n).or_insert(next);
        if k == next {
            self.names.push(n);
        }
        self.body.extend(k.to_le_bytes());
    }

    fn raw(&mut self, kind: u8, b: &[u8]) {
        self.body.push(kind);
        self.body.extend(b);
    }

    /// A struct of `n` fields; each follows by [`Out::field`].
    pub fn fields(&mut self, n: u16) {
        self.raw(b'{', &n.to_le_bytes());
    }

    pub fn field(&mut self, name: &'static str, v: &impl Keep) {
        self.name(name);
        v.put(self);
    }

    /// A field whose value the caller writes next.
    pub fn begin(&mut self, name: &'static str) {
        self.name(name);
    }

    /// A list as a field: what there is one of for each car.
    pub fn each<T: Keep>(&mut self, name: &'static str, l: &[T]) {
        self.name(name);
        self.list(l.iter());
    }

    /// An enum's variant with `n` fields of data, which follow.
    pub fn variant(&mut self, name: &'static str, n: u16) {
        self.body.push(b'E');
        self.name(name);
        self.fields(n);
    }

    fn list<'a, T: Keep + 'a>(&mut self, l: impl ExactSizeIterator<Item = &'a T>) {
        self.raw(b'[', &(l.len() as u32).to_le_bytes());
        l.for_each(|v| v.put(self));
    }

    /// The names met (a count, then each its length and its letters), then the values.
    pub fn bytes(self) -> Vec<u8> {
        let mut b = (self.names.len() as u16).to_le_bytes().to_vec();
        for n in &self.names {
            b.push(n.len() as u8);
            b.extend(n.as_bytes());
        }
        b.extend(self.body);
        b
    }
}

/// Values being read.
pub struct In<'a> {
    b: &'a [u8],
    names: Vec<&'a str>,
    depth: usize,
    path: Vec<&'static str>,
    /// Fields of the reader's that the bytes lack, and names of the bytes' that the reader does not know: each once.
    pub lacks: Vec<String>,
    pub unknown: Vec<String>,
}

impl<'a> In<'a> {
    pub fn new(b: &'a [u8]) -> Result<In<'a>, Why> {
        let mut i = In { b, names: Vec::new(), depth: 0, path: Vec::new(), lacks: Vec::new(), unknown: Vec::new() };
        let n = u16::from_le_bytes(i.take()?);
        for _ in 0..n {
            let [len] = i.take::<1>()?;
            let s = i.slice(usize::from(len))?;
            let s = core::str::from_utf8(s).ok().filter(|s| s.is_ascii()).ok_or(Why::Broken("a name"))?;
            i.names.push(s);
        }
        Ok(i)
    }

    /// All has been read.
    pub fn end(&self) -> Result<(), Why> {
        if self.b.is_empty() { Ok(()) } else { Err(Why::Broken("more than there should be")) }
    }

    fn slice(&mut self, n: usize) -> Result<&'a [u8], Why> {
        let (a, rest) = self.b.split_at_checked(n).ok_or(Why::Short)?;
        self.b = rest;
        Ok(a)
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Why> {
        let mut a = [0; N];
        a.copy_from_slice(self.slice(N)?);
        Ok(a)
    }

    fn name(&mut self) -> Result<&'a str, Why> {
        let k = usize::from(u16::from_le_bytes(self.take()?));
        self.names.get(k).copied().ok_or(Why::Broken("a name's number"))
    }

    /// The value here is not what its field takes.
    pub fn other_kind(&self) -> Why {
        Why::Kind(if self.path.is_empty() { "the value".into() } else { self.path.join(".") })
    }

    fn kind(&mut self, want: u8) -> Result<(), Why> {
        match self.take::<1>()? {
            [k] if k == want => Ok(()),
            _ => Err(self.other_kind()),
        }
    }

    fn deeper(&mut self) -> Result<(), Why> {
        self.depth += 1;
        if self.depth > DEEPEST { Err(Why::Broken("too deep")) } else { Ok(()) }
    }

    /// A struct's fields, `known` by their saved names: `read` is called with the place in `known` of each that
    /// is there.
    pub fn fields(
        &mut self,
        known: &[&'static str],
        read: &mut dyn FnMut(usize, &mut In<'a>) -> Result<(), Why>,
    ) -> Result<(), Why> {
        self.kind(b'{')?;
        self.deeper()?;
        let n = u16::from_le_bytes(self.take()?);
        let mut met = vec![false; known.len()];
        for _ in 0..n {
            let name = self.name()?;
            match known.iter().position(|k| *k == name) {
                Some(k) if met[k] => return Err(Why::Broken("a field twice")),
                Some(k) => {
                    met[k] = true;
                    self.path.push(known[k]);
                    read(k, self)?;
                    self.path.pop();
                }
                None => {
                    self.note(name, false);
                    self.skip()?;
                }
            }
        }
        for (k, _) in met.iter().enumerate().filter(|(_, m)| !**m) {
            self.note(known[k], true);
        }
        self.depth -= 1;
        Ok(())
    }

    fn note(&mut self, name: &str, lacks: bool) {
        let at = if self.path.is_empty() { name.to_string() } else { format!("{}.{name}", self.path.join(".")) };
        let l = if lacks { &mut self.lacks } else { &mut self.unknown };
        if !l.contains(&at) {
            l.push(at);
        }
    }

    /// An enum's variant: its name; its data follow as [`In::fields`].
    pub fn variant(&mut self) -> Result<&'a str, Why> {
        self.kind(b'E')?;
        self.name()
    }

    /// The count of a list.
    fn count(&mut self) -> Result<usize, Why> {
        self.kind(b'[')?;
        match u32::from_le_bytes(self.take()?) {
            n if n > LONGEST => Err(Why::Broken("a list too long")),
            n => Ok(n as usize),
        }
    }

    /// Steps over one value of any kind.
    fn skip(&mut self) -> Result<(), Why> {
        self.deeper()?;
        let [k] = self.take::<1>()?;
        match k {
            b'b' | b'1' | b'i' => self.slice(1).map(drop)?,
            b'2' | b'j' => self.slice(2).map(drop)?,
            b'4' | b'k' | b'f' => self.slice(4).map(drop)?,
            b'8' | b'l' | b'd' => self.slice(8).map(drop)?,
            b'[' => {
                let n = u32::from_le_bytes(self.take()?);
                if n > LONGEST {
                    return Err(Why::Broken("a list too long"));
                }
                for _ in 0..n {
                    self.skip()?;
                }
            }
            b'{' => {
                for _ in 0..u16::from_le_bytes(self.take()?) {
                    self.name()?;
                    self.skip()?;
                }
            }
            b'E' => {
                self.name()?;
                self.skip()?;
            }
            b'N' => {}
            b'S' => self.skip()?,
            _ => return Err(Why::Broken("a value's kind")),
        }
        self.depth -= 1;
        Ok(())
    }
}

/// A value that can be written down and read back over another of its type.
pub trait Keep {
    fn put(&self, o: &mut Out);
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why>;
    /// The type's fields and their kinds, a line each (`Type.field kind`), those of the types inside too.
    fn shape(s: &mut Shape) -> String
    where
        Self: Sized;
}

/// The kept types met and their lines ([`Keep::shape`]).
#[derive(Default)]
pub struct Shape {
    pub lines: std::collections::BTreeMap<String, Vec<String>>,
}

impl Shape {
    /// The lines of type `name`, made once.
    pub fn of(&mut self, name: &str, make: impl FnOnce(&mut Shape) -> Vec<String>) -> String {
        if !self.lines.contains_key(name) {
            self.lines.insert(name.into(), Vec::new());
            let l = make(self);
            self.lines.insert(name.into(), l);
        }
        name.into()
    }
}

macro_rules! keep_number {
    ($($t:ty = $k:literal),*) => {$(
        impl Keep for $t {
            fn put(&self, o: &mut Out) {
                o.raw($k, &self.to_le_bytes());
            }
            fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
                i.kind($k)?;
                *self = <$t>::from_le_bytes(i.take()?);
                Ok(())
            }
            fn shape(_: &mut Shape) -> String {
                stringify!($t).into()
            }
        }
    )*};
}
keep_number!(
    u8 = b'1', u16 = b'2', u32 = b'4', u64 = b'8', i8 = b'i', i16 = b'j', i32 = b'k', i64 = b'l', f32 = b'f',
    f64 = b'd'
);

impl Keep for bool {
    fn put(&self, o: &mut Out) {
        o.raw(b'b', &[u8::from(*self)]);
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        i.kind(b'b')?;
        *self = match i.take()? {
            [0] => false,
            [1] => true,
            _ => return Err(Why::Broken("a yes or no")),
        };
        Ok(())
    }
    fn shape(_: &mut Shape) -> String {
        "bool".into()
    }
}

impl Keep for usize {
    fn put(&self, o: &mut Out) {
        (*self as u64).put(o);
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        let mut v = 0u64;
        v.get(i)?;
        *self = usize::try_from(v).map_err(|_| Why::Broken("a number too large"))?;
        Ok(())
    }
    fn shape(_: &mut Shape) -> String {
        "u64".into()
    }
}

impl Keep for core::num::NonZeroU8 {
    fn put(&self, o: &mut Out) {
        self.get().put(o);
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        let mut v = 0u8;
        v.get(i)?;
        *self = core::num::NonZeroU8::new(v).ok_or(Why::Broken("a 0"))?;
        Ok(())
    }
    fn shape(_: &mut Shape) -> String {
        "u8".into()
    }
}

impl<T: Keep + Default> Keep for Option<T> {
    fn put(&self, o: &mut Out) {
        match self {
            None => o.body.push(b'N'),
            Some(v) => {
                o.body.push(b'S');
                v.put(o);
            }
        }
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        *self = match i.take()? {
            [b'N'] => None,
            [b'S'] => {
                let mut v = self.take().unwrap_or_default();
                v.get(i)?;
                Some(v)
            }
            _ => return Err(i.other_kind()),
        };
        Ok(())
    }
    fn shape(s: &mut Shape) -> String {
        format!("{}?", T::shape(s))
    }
}

impl<T: Keep + Default> Keep for Vec<T> {
    fn put(&self, o: &mut Out) {
        o.list(self.iter());
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        // (as many as are there: over those; else over new ones, made as they come so that a wrong count takes no
        // memory)
        let n = i.count()?;
        if n != self.len() {
            self.clear();
        }
        for k in 0..n {
            if k == self.len() {
                self.push(T::default());
            }
            self[k].get(i)?;
        }
        Ok(())
    }
    fn shape(s: &mut Shape) -> String {
        format!("[{}]", T::shape(s))
    }
}

/// Reads a list over the one there, which has to have as many: what there is one of for each car.
pub fn get_each<T: Keep>(l: &mut [T], i: &mut In<'_>) -> Result<(), Why> {
    if i.count()? != l.len() {
        return Err(i.other_kind());
    }
    l.iter_mut().try_for_each(|v| v.get(i))
}

impl<T: Keep, const N: usize> Keep for [T; N] {
    fn put(&self, o: &mut Out) {
        o.list(self.iter());
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        get_each(self, i)
    }
    fn shape(s: &mut Shape) -> String {
        format!("[{}; {N}]", T::shape(s))
    }
}

impl<T: Keep> Keep for Box<T> {
    fn put(&self, o: &mut Out) {
        (**self).put(o);
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        (**self).get(i)
    }
    fn shape(s: &mut Shape) -> String {
        T::shape(s)
    }
}

impl<A: Keep, B: Keep> Keep for (A, B) {
    fn put(&self, o: &mut Out) {
        o.raw(b'[', &2u32.to_le_bytes());
        self.0.put(o);
        self.1.put(o);
    }
    fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        if i.count()? != 2 {
            return Err(i.other_kind());
        }
        self.0.get(i)?;
        self.1.get(i)
    }
    fn shape(s: &mut Shape) -> String {
        format!("({}, {})", A::shape(s), B::shape(s))
    }
}

/// [`Keep`] for a struct: every field is named, those not kept after `skip`, so a new field that is in neither
/// list does not compile. `field = "name"`: written under another name (the one it had before).
///
/// `keep!(Laps { lap, sector = "split"; skip shown });`, and for one form of a generic type
/// `keep!(Body<Classic> as Body { position });`
#[macro_export]
macro_rules! keep {
    (@name $f:ident) => { stringify!($f) };
    (@name $f:ident $n:literal) => { $n };
    ($t:ty as $p:ident { $($f:ident $(= $n:literal)?),* $(,)? $(; skip $($s:ident),* $(,)?)? }) => {
        impl $crate::keep::Keep for $t {
            fn put(&self, o: &mut $crate::keep::Out) {
                let $p { $($f,)* $($($s: _,)*)? } = self;
                const N: usize = <[&str]>::len(&[$($crate::keep!(@name $f $($n)?)),*]);
                o.fields(N as u16);
                $(o.field($crate::keep!(@name $f $($n)?), $f);)*
            }
            fn get(&mut self, i: &mut $crate::keep::In<'_>) -> Result<(), $crate::keep::Why> {
                const NAMES: &[&str] = &[$($crate::keep!(@name $f $($n)?)),*];
                i.fields(NAMES, &mut |k, i| {
                    let mut at = 0usize;
                    $(
                        if k == at {
                            return $crate::keep::Keep::get(&mut self.$f, i);
                        }
                        at += 1;
                    )*
                    let _ = (at, i);
                    Ok(())
                })
            }
            fn shape(s: &mut $crate::keep::Shape) -> String {
                #[allow(unused_variables)]
                fn kind<T: $crate::keep::Keep>(_: fn(&$t) -> &T, s: &mut $crate::keep::Shape) -> String {
                    T::shape(s)
                }
                s.of(stringify!($p), |s| vec![$(format!(
                    "{}.{} {}", stringify!($p), $crate::keep!(@name $f $($n)?), kind(|v: &$t| &v.$f, s)
                )),*])
            }
        }
    };
    ($p:ident { $($rest:tt)* }) => { $crate::keep!($p as $p { $($rest)* }); };
}

/// [`Keep`] for a type with one thing inside, written as that thing.
#[macro_export]
macro_rules! keep_inside {
    ($($t:ty),* $(,)?) => {$(
        impl $crate::keep::Keep for $t {
            fn put(&self, o: &mut $crate::keep::Out) {
                $crate::keep::Keep::put(&self.0, o);
            }
            fn get(&mut self, i: &mut $crate::keep::In<'_>) -> Result<(), $crate::keep::Why> {
                $crate::keep::Keep::get(&mut self.0, i)
            }
            fn shape(s: &mut $crate::keep::Shape) -> String {
                fn inside<T: $crate::keep::Keep>(_: fn(&$t) -> &T, s: &mut $crate::keep::Shape) -> String {
                    T::shape(s)
                }
                inside(|v: &$t| &v.0, s)
            }
        }
    )*};
}

/// [`Keep`] for an enum, by its variants' names, with the data of a tuple variant named here:
/// `keep_words!(Doing { Driving, Sliding(time: f64) });`
#[macro_export]
macro_rules! keep_words {
    ($t:ident { $($v:ident $(($($d:ident: $dt:ty),+))?),* $(,)? }) => {
        impl $crate::keep::Keep for $t {
            fn put(&self, o: &mut $crate::keep::Out) {
                match self {
                    $($t::$v $(($($d),+))? => {
                        o.variant(stringify!($v), <[&str]>::len(&[$($(stringify!($d)),+)?]) as u16);
                        $($(o.field(stringify!($d), $d);)+)?
                    })*
                }
            }
            fn get(&mut self, i: &mut $crate::keep::In<'_>) -> Result<(), $crate::keep::Why> {
                let v = i.variant()?;
                $(if v == stringify!($v) {
                    $($(let mut $d = <$dt>::default();)+)?
                    i.fields(&[$($(stringify!($d)),+)?], &mut |_k, _i| {
                        $(
                            let mut at = 0usize;
                            $(
                                if _k == at {
                                    return $crate::keep::Keep::get(&mut $d, _i);
                                }
                                at += 1;
                            )+
                            let _ = at;
                        )?
                        Ok(())
                    })?;
                    *self = $t::$v $(($($d),+))?;
                    return Ok(());
                })*
                Err(i.other_kind())
            }
            fn shape(s: &mut $crate::keep::Shape) -> String {
                s.of(stringify!($t), |_s| vec![$(
                    [
                        stringify!($t).to_string(), ".".into(), stringify!($v).into(),
                        $($(" ".into(), <$dt as $crate::keep::Keep>::shape(_s)),+)?
                    ].concat()
                ),*])
            }
        }
    };
}

/// The bytes of one value.
pub fn written(v: &impl Keep) -> Vec<u8> {
    let mut o = Out::default();
    v.put(&mut o);
    o.bytes()
}

#[cfg(test)]
mod tests;
