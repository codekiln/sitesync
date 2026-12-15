//! Text rules the merge needs, written without a regex crate:
//! - a field pattern: the subset of regular expressions a manifest may use,
//!   matched against the whole value in linear time;
//! - whitespace trimming that also removes the ASCII separator characters;
//! - the email mask, which finds what
//!   [A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,} finds, scanning left to right.

/// A field pattern, compiled to a small NFA and matched by simulating every
/// state at once, so the time is linear in the value's length whatever the
/// pattern or the input (no catastrophic backtracking).
/// Supported: literals, `\\` escapes of punctuation, `.`, `[...]` and `[^...]`
/// with ranges, groups `(...)`, `|`, and the quantifiers `?`, `*`, `+`,
/// `{n}`, `{m,}`, `{m,n}`. Anything else is refused when the manifest is read.
#[derive(Debug, Clone)]
pub struct Pattern {
    source: String,
    program: Vec<Instruction>,
}

/// One step of a compiled pattern. A pattern compiles to a list of these,
/// numbered from 0, and the matcher follows every possible path through the
/// list at once (Thompson's construction), so it never backtracks.
#[derive(Debug, Clone)]
enum Instruction {
    /// Read one character. It must fall inside one of `ranges`, or, when
    /// `negated`, outside all of them. `.` is a negated `Char` with no ranges.
    Char {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    /// Continue at both numbered instructions. Alternation and every
    /// quantifier are built from this choice.
    Split(usize, usize),
    /// Continue at the numbered instruction. Loops use it to go back.
    Jump(usize),
    /// The whole value has matched.
    Match,
}

/// A pattern parsed into a tree, before it is compiled to instructions:
/// a character class, a sequence, a choice, or a repeat with its bounds.
#[derive(Debug, Clone)]
enum Node {
    Class(Vec<(char, char)>, bool),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Rep(Box<Node>, usize, Option<usize>),
}

const MAX_INSTRUCTIONS: usize = 50_000;

struct Parser<'a> {
    src: &'a str,
    cs: Vec<char>,
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn err(&self, what: &str) -> String {
        format!("pattern {:?}: {what}", self.src)
    }
    fn alt(&mut self) -> Result<Node, String> {
        let mut alts = vec![self.cat()?];
        while self.cs.get(self.i) == Some(&'|') {
            self.i += 1;
            alts.push(self.cat()?);
        }
        Ok(if alts.len() == 1 {
            alts.pop().expect("one")
        } else {
            Node::Alt(alts)
        })
    }
    fn cat(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(&c) = self.cs.get(self.i) {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom()?;
            items.push(self.quant(atom)?);
        }
        Ok(Node::Cat(items))
    }
    fn atom(&mut self) -> Result<Node, String> {
        let c = self.cs[self.i];
        self.i += 1;
        match c {
            '(' => {
                self.depth += 1;
                if self.depth > 16 {
                    return Err(self.err("groups nested too deep"));
                }
                if self.cs.get(self.i) == Some(&'?') {
                    return Err(self.err("(? groups are outside the supported subset"));
                }
                let n = self.alt()?;
                if self.cs.get(self.i) != Some(&')') {
                    return Err(self.err("unclosed group"));
                }
                self.i += 1;
                self.depth -= 1;
                Ok(n)
            }
            '[' => self.class(),
            '.' => Ok(Node::Class(vec![('\n', '\n')], true)),
            '\\' => {
                let e = *self.cs.get(self.i).ok_or_else(|| self.err("trailing \\"))?;
                self.i += 1;
                if e.is_ascii_alphanumeric() {
                    return Err(self.err("escapes such as \\d are outside the supported subset"));
                }
                Ok(Node::Class(vec![(e, e)], false))
            }
            '*' | '+' | '?' | '{' | '}' | ']' | ')' | '^' | '$' => {
                Err(self.err(&format!("{c:?} is outside the supported subset here")))
            }
            _ => Ok(Node::Class(vec![(c, c)], false)),
        }
    }
    fn class(&mut self) -> Result<Node, String> {
        let negated = self.cs.get(self.i) == Some(&'^');
        if negated {
            self.i += 1;
        }
        let mut ranges = Vec::new();
        let mut first = true;
        loop {
            let mut a = *self
                .cs
                .get(self.i)
                .ok_or_else(|| self.err("unclosed class"))?;
            if a == ']' && !first {
                self.i += 1;
                break;
            }
            first = false;
            self.i += 1;
            if a == '\\' {
                a = *self
                    .cs
                    .get(self.i)
                    .ok_or_else(|| self.err("unclosed class"))?;
                if a.is_ascii_alphanumeric() {
                    return Err(self.err("escapes such as \\d are outside the supported subset"));
                }
                self.i += 1;
            } else if a == '[' {
                return Err(self.err("[ inside a class is outside the supported subset"));
            }
            if self.cs.get(self.i) == Some(&'-')
                && self.cs.get(self.i + 1).is_some_and(|&b| b != ']')
            {
                let b = self.cs[self.i + 1];
                if b < a || b == '\\' {
                    return Err(self.err("bad range"));
                }
                ranges.push((a, b));
                self.i += 2;
            } else {
                ranges.push((a, a));
            }
        }
        Ok(Node::Class(ranges, negated))
    }
    fn num(&mut self) -> Option<usize> {
        let start = self.i;
        while self.cs.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.cs[start..self.i]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    }
    fn quant(&mut self, atom: Node) -> Result<Node, String> {
        let (min, max) = match self.cs.get(self.i) {
            Some('?') => (0, Some(1)),
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('{') => {
                self.i += 1;
                let min = self.num().ok_or_else(|| self.err("bad {count}"))?;
                let max = if self.cs.get(self.i) == Some(&',') {
                    self.i += 1;
                    if self.cs.get(self.i) == Some(&'}') {
                        None
                    } else {
                        Some(self.num().ok_or_else(|| self.err("bad {count}"))?)
                    }
                } else {
                    Some(min)
                };
                if self.cs.get(self.i) != Some(&'}')
                    || max.is_some_and(|m| m < min)
                    || min > 1000
                    || max.is_some_and(|m| m > 1000)
                {
                    return Err(self.err("bad {count}"));
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        self.i += 1;
        if matches!(self.cs.get(self.i), Some('?' | '*' | '+' | '{')) {
            return Err(self.err("a quantifier after a quantifier is outside the supported subset"));
        }
        Ok(Node::Rep(Box::new(atom), min, max))
    }
}

fn emit(n: &Node, p: &mut Vec<Instruction>) -> Result<(), String> {
    if p.len() > MAX_INSTRUCTIONS {
        return Err("pattern is too large".into());
    }
    match n {
        Node::Class(r, neg) => p.push(Instruction::Char {
            ranges: r.clone(),
            negated: *neg,
        }),
        Node::Cat(items) => {
            for x in items {
                emit(x, p)?;
            }
        }
        Node::Alt(alts) => {
            let mut jumps = Vec::new();
            for (k, x) in alts.iter().enumerate() {
                if k + 1 < alts.len() {
                    let split = p.len();
                    p.push(Instruction::Split(split + 1, 0));
                    emit(x, p)?;
                    jumps.push(p.len());
                    p.push(Instruction::Jump(0));
                    let next = p.len();
                    p[split] = Instruction::Split(split + 1, next);
                } else {
                    emit(x, p)?;
                }
            }
            let end = p.len();
            for j in jumps {
                p[j] = Instruction::Jump(end);
            }
        }
        Node::Rep(x, min, max) => {
            for _ in 0..*min {
                emit(x, p)?;
            }
            match max {
                None => {
                    let top = p.len();
                    p.push(Instruction::Split(top + 1, 0));
                    emit(x, p)?;
                    p.push(Instruction::Jump(top));
                    let end = p.len();
                    p[top] = Instruction::Split(top + 1, end);
                }
                Some(max) => {
                    let mut splits = Vec::new();
                    for _ in *min..*max {
                        splits.push(p.len());
                        p.push(Instruction::Split(0, 0));
                        emit(x, p)?;
                    }
                    let end = p.len();
                    for s in splits {
                        p[s] = Instruction::Split(s + 1, end);
                    }
                }
            }
        }
    }
    Ok(())
}

impl Pattern {
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn parse(src: &str) -> Result<Pattern, String> {
        let mut ps = Parser {
            src,
            cs: src.chars().collect(),
            i: 0,
            depth: 0,
        };
        let node = ps.alt()?;
        if ps.i != ps.cs.len() {
            return Err(ps.err("unbalanced )"));
        }
        let mut program = Vec::new();
        emit(&node, &mut program).map_err(|e| ps.err(&e))?;
        program.push(Instruction::Match);
        Ok(Pattern {
            source: src.to_string(),
            program,
        })
    }

    fn add(&self, on: &mut [bool], list: &mut Vec<usize>, pc: usize) {
        let mut stack = vec![pc];
        while let Some(pc) = stack.pop() {
            if on[pc] {
                continue;
            }
            on[pc] = true;
            match self.program[pc] {
                Instruction::Split(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                Instruction::Jump(a) => stack.push(a),
                _ => list.push(pc),
            }
        }
    }

    /// Whether the whole value matches the pattern, start to end.
    pub fn full_match(&self, s: &str) -> bool {
        let n = self.program.len();
        let mut list = Vec::new();
        self.add(&mut vec![false; n], &mut list, 0);
        for c in s.chars() {
            let mut next_on = vec![false; n];
            let mut next = Vec::new();
            for &pc in &list {
                if let Instruction::Char { ranges, negated } = &self.program[pc]
                    && ranges.iter().any(|&(lo, hi)| lo <= c && c <= hi) != *negated
                {
                    self.add(&mut next_on, &mut next, pc + 1);
                }
            }
            if next.is_empty() {
                return false;
            }
            list = next;
        }
        list.iter()
            .any(|&pc| matches!(self.program[pc], Instruction::Match))
    }
}

/// Whitespace: Unicode White_Space plus the separators U+001C..U+001F.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// The value without leading or trailing whitespace, as `is_space` defines it.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// A control character that has no place in a row: C0 except tab, newline
/// and carriage return, DEL, and C1 (which includes the 8-bit CSI).
pub fn bad_control(c: char) -> bool {
    (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || ('\u{7f}'..='\u{9f}').contains(&c)
}

fn local(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
}

fn domain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-')
}

/// The end of an email that starts at `i`, as the regex would find it.
fn email_at(cs: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    while j < cs.len() && local(cs[j]) {
        j += 1;
    }
    if j == i || j >= cs.len() || cs[j] != '@' {
        return None;
    }
    let d0 = j + 1;
    let mut d1 = d0;
    while d1 < cs.len() && domain(cs[d1]) {
        d1 += 1;
    }
    // Greedy domain then backtrack: the last '.' with a non-empty domain
    // before it and at least two letters after it.
    let mut p = d1;
    while p > d0 + 1 {
        p -= 1;
        if cs[p] == '.' && p + 2 < cs.len() + 1 {
            let letters = cs[p + 1..]
                .iter()
                .take_while(|c| c.is_ascii_alphabetic())
                .count();
            if letters >= 2 {
                return Some(p + 1 + letters);
            }
        }
    }
    None
}

pub fn has_email(s: &str) -> bool {
    let cs: Vec<char> = s.chars().collect();
    (0..cs.len()).any(|i| email_at(&cs, i).is_some())
}

pub fn mask_email(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if let Some(end) = email_at(&cs, i) {
            out.push_str("[email removed]");
            i = end;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// A host timestamp: YYYY-MM-DDTHH:MM:SS, an optional fraction, then Z.
pub fn timestamp_shape(s: &str) -> bool {
    let b = s.as_bytes();
    let d = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
    if b.len() < 20 || !(0..4).all(d) {
        return false;
    }
    let fixed = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if !fixed.iter().all(|&(i, c)| b[i] == c)
        || ![5, 6, 8, 9, 11, 12, 14, 15, 17, 18].iter().all(|&i| d(i))
    {
        return false;
    }
    let rest = &b[19..];
    match rest {
        [b'Z'] => true,
        [b'.', frac @ .., b'Z'] => {
            !frac.is_empty() && frac.len() <= 9 && frac.iter().all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

/// A bidirectional formatting character, which can make printed text read
/// in a different order from its bytes.
pub fn bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// The most characters (Unicode code points) an author name may hold.
pub const MAX_AUTHOR_NAME: usize = 100;

/// A reader's display name as it may be stored: trimmed, at most
/// `MAX_AUTHOR_NAME` characters, on one visible line, and holding no email
/// address. Anything else gives no name. A name is text a reader or a host
/// chose, never an identity.
pub fn author_name(s: &str) -> Option<&str> {
    let t = strip(s);
    // The length goes first, so a long hostile name costs little.
    if t.is_empty() || t.chars().count() > MAX_AUTHOR_NAME {
        return None;
    }
    let hidden = |c: char| {
        c.is_control()
            || bidi_control(c)
            || matches!(
                c,
                '\u{2028}' | '\u{2029}' | '\u{200b}' | '\u{2060}' | '\u{feff}'
            )
    };
    if t.chars().any(hidden) || has_email(t) {
        return None;
    }
    Some(t)
}

/// Text an adapter supplied, made safe to print on a terminal: escape
/// sequences (ESC and what follows it), C0 controls other than tab and
/// newline, DEL, C1 controls and bidirectional formatting characters are
/// removed. Every piece of adapter text the core prints goes through here.
pub fn printable(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\u{1b}' {
            i += 1;
            match cs.get(i) {
                // CSI: parameters and intermediates, then one final byte.
                Some('[') => {
                    i += 1;
                    while i < cs.len() && ('\u{20}'..='\u{3f}').contains(&cs[i]) {
                        i += 1;
                    }
                    if i < cs.len() && ('\u{40}'..='\u{7e}').contains(&cs[i]) {
                        i += 1;
                    }
                }
                // OSC, DCS, SOS, PM, APC: a string ended by BEL or ESC \.
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    i += 1;
                    while i < cs.len() {
                        if cs[i] == '\u{7}' {
                            i += 1;
                            break;
                        }
                        if cs[i] == '\u{1b}' && cs.get(i + 1) == Some(&'\\') {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                // Any other escape: ESC and one more character.
                Some(_) => i += 1,
                None => {}
            }
            continue;
        }
        let drop = (c < ' ' && c != '\t' && c != '\n')
            || ('\u{7f}'..='\u{9f}').contains(&c)
            || bidi_control(c);
        if !drop {
            out.push(c);
        }
        i += 1;
    }
    out
}
