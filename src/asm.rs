//! 어셈블러: NASM 문법의 x86 32비트 소스를 진짜 x86 기계어 바이트로 바꾼다.
//!
//! 흐름: 줄마다 라벨·지시어·명령어를 읽고 → 피연산자를 해석하고 → 기계어를 만든다.
//! 앞에서 아직 모르는 라벨(앞으로 점프)이 있으므로 주소가 더 바뀌지 않을 때까지 여러 번 훑는다.

use std::collections::HashMap;

pub const MEM_SIZE: usize = 0x10000;
pub const STACK_TOP: u32 = 0x10000;
pub const STACK_LO: u32 = 0xB000;

/// 섹션: 코드(.text) · 초기값 있는 데이터(.data) · 0으로 채운 공간(.bss)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sec {
    Text,
    Data,
    Bss,
}

impl Sec {
    pub fn base(self) -> u32 {
        match self {
            Sec::Text => 0x1000,
            Sec::Data => 0x2000,
            Sec::Bss => 0x3000,
        }
    }
    pub fn end(self) -> u32 {
        match self {
            Sec::Text => 0x2000,
            Sec::Data => 0x3000,
            Sec::Bss => 0xB000,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sec::Text => ".text",
            Sec::Data => ".data",
            Sec::Bss => ".bss",
        }
    }
    fn i(self) -> usize {
        self as usize
    }
}

pub const R32: [&str; 8] = ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi"];
pub const R16: [&str; 8] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];
pub const R8: [&str; 8] = ["al", "cl", "dl", "bl", "ah", "ch", "dh", "bh"];

/// 레지스터 이름 → (번호, 크기 바이트)
pub fn reg(name: &str) -> Option<(u8, u8)> {
    let l = name.to_ascii_lowercase();
    for (s, t) in [(4u8, &R32), (2, &R16), (1, &R8)] {
        if let Some(n) = t.iter().position(|r| *r == l) {
            return Some((n as u8, s));
        }
    }
    None
}

pub fn mask(s: u8) -> u64 {
    match s {
        1 => 0xFF,
        2 => 0xFFFF,
        _ => 0xFFFF_FFFF,
    }
}
pub fn sign(s: u8) -> u64 {
    1u64 << (s as u32 * 8 - 1)
}
/// 값을 s 바이트 크기로 자른다 (부호 없음)
pub fn msk(v: i64, s: u8) -> u32 {
    (v as u64 & mask(s)) as u32
}
/// s 바이트 값을 부호 있는 수로 읽는다
pub fn sx(v: i64, s: u8) -> i64 {
    let u = v as u64 & mask(s);
    if u >= sign(s) { u as i64 - (mask(s) as i64 + 1) } else { u as i64 }
}

/// 조건 이름 → 조건 코드 (je 의 e, jl 의 l …)
pub fn cc_of(s: &str) -> Option<u8> {
    Some(match s {
        "o" => 0,
        "no" => 1,
        "b" | "c" | "nae" => 2,
        "ae" | "nb" | "nc" => 3,
        "e" | "z" => 4,
        "ne" | "nz" => 5,
        "be" | "na" => 6,
        "a" | "nbe" => 7,
        "s" => 8,
        "ns" => 9,
        "p" | "pe" => 10,
        "np" | "po" => 11,
        "l" | "nge" => 12,
        "ge" | "nl" => 13,
        "le" | "ng" => 14,
        "g" | "nle" => 15,
        _ => return None,
    })
}

/// add/or/adc/sbb/and/sub/xor/cmp — 순서가 곧 ModRM 의 /n 값
const ALU: [&str; 8] = ["add", "or", "adc", "sbb", "and", "sub", "xor", "cmp"];
const OTHER: &[&str] = &[
    "mov", "movzx", "movsx", "lea", "test", "xchg", "inc", "dec", "not", "neg", "mul", "imul", "div", "idiv", "shl", "sal", "shr", "sar", "rol",
    "ror", "push", "pop", "jmp", "call", "ret", "int", "loop", "loope", "loopz", "loopne", "loopnz", "nop", "hlt", "cdq", "leave", "clc", "stc",
    "cmc",
];
pub const DIRS: &[&str] = &["db", "dw", "dd", "resb", "resw", "resd", "equ", "times", "section", "segment", "global", "extern", "bits", "align", "org", "default"];
pub const SIZE_WORDS: &[&str] = &["byte", "word", "dword", "ptr", "short", "near"];

/// 자동완성에 쓰는 명령어 이름 전체
pub fn mnemonics() -> Vec<String> {
    const CC: [&str; 20] = ["e", "ne", "z", "nz", "l", "le", "g", "ge", "b", "be", "a", "ae", "s", "ns", "o", "no", "c", "nc", "p", "np"];
    let mut v: Vec<String> = ALU.iter().chain(OTHER).map(|s| s.to_string()).collect();
    v.extend(CC.iter().map(|c| format!("j{c}")));
    v.extend(CC.iter().map(|c| format!("set{c}")));
    v
}

pub fn is_mn(w: &str) -> bool {
    ALU.contains(&w)
        || OTHER.contains(&w)
        || (w.starts_with('j') && w != "jmp" && cc_of(&w[1..]).is_some())
        || (w.starts_with("set") && cc_of(&w[3..]).is_some())
}

/// 데이터 지시어의 단위 크기와 '예약만 하는지'
fn unit(w: &str) -> Option<(u32, bool)> {
    Some(match w {
        "db" => (1, false),
        "dw" => (2, false),
        "dd" => (4, false),
        "resb" => (1, true),
        "resw" => (2, true),
        "resd" => (4, true),
        _ => return None,
    })
}

/// 실행할 명령어 종류
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mn {
    Mov,
    Movzx,
    Movsx,
    Lea,
    Add,
    Or,
    Adc,
    Sbb,
    And,
    Sub,
    Xor,
    Cmp,
    Test,
    Xchg,
    Inc,
    Dec,
    Not,
    Neg,
    Mul,
    Imul1,
    Imul,
    Div,
    Idiv,
    Shl,
    Shr,
    Sar,
    Rol,
    Ror,
    Push,
    Pop,
    Jmp,
    Jcc,
    Setcc,
    Loop,
    Loope,
    Loopne,
    Call,
    Ret,
    Leave,
    Cdq,
    Nop,
    Hlt,
    Int,
    Clc,
    Stc,
    Cmc,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemOp {
    /// 기준 레지스터 번호 (없으면 -1)
    pub base: i8,
    /// 인덱스 레지스터 번호 (없으면 -1)
    pub idx: i8,
    pub sc: u8,
    pub disp: i64,
    /// 변위에 라벨이 들어 있으면 늘 4바이트로 만든다 (여러 번 훑을 때 길이가 흔들리지 않게)
    pub rel: bool,
    /// byte/word/dword 로 밝힌 크기 (모르면 0)
    pub s: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Reg { n: u8, s: u8 },
    Imm { v: i64, rel: bool },
    Mem(MemOp),
}

impl Op {
    fn size(&self) -> u8 {
        match self {
            Op::Reg { s, .. } => *s,
            Op::Mem(m) => m.s,
            Op::Imm { .. } => 0,
        }
    }
    fn is_imm(&self) -> bool {
        matches!(self, Op::Imm { .. })
    }
    fn is_mem(&self) -> bool {
        matches!(self, Op::Mem(_))
    }
}

/// 실행에 필요한 정보를 담은 명령어 하나
#[derive(Clone, Debug)]
pub struct Ins {
    pub m: Mn,
    pub ops: Vec<Op>,
    pub sz: u8,
    pub cc: u8,
    pub len: u32,
    pub addr: u32,
    pub line: usize,
}

/// 메모리에 놓이는 조각 하나 (명령어 하나, 또는 한 줄의 데이터)
#[derive(Clone, Debug)]
pub struct Item {
    pub addr: u32,
    /// .bss 예약은 None (메모리는 0)
    pub bytes: Option<Vec<u8>>,
    pub n: u32,
    pub line: usize,
    pub ins: Option<Ins>,
}

#[derive(Clone, Debug)]
pub struct AsmError {
    pub line: usize,
    pub msg: String,
}

#[derive(Debug)]
pub struct Program {
    pub items: Vec<Item>,
    pub at: HashMap<u32, Ins>,
    pub labels: HashMap<String, i64>,
    pub equs: HashMap<String, i64>,
    pub sym_by_addr: HashMap<u32, Vec<String>>,
    pub entry: u32,
    pub entry_name: Option<&'static str>,
    /// 섹션별 크기 (text, data, bss)
    pub size: [u32; 3],
}

type R<T> = Result<T, String>;

// ───────────────────────────── 글자 다루기 ─────────────────────────────

/// 주석(;)이 시작하는 바이트 위치. 따옴표 안의 ; 는 무시한다.
pub fn comment_at(s: &str) -> Option<usize> {
    let mut q: Option<char> = None;
    for (i, c) in s.char_indices() {
        match q {
            Some(qc) => {
                if c == qc {
                    q = None
                }
            }
            None => {
                if c == '"' || c == '\'' || c == '`' {
                    q = Some(c)
                } else if c == ';' {
                    return Some(i);
                }
            }
        }
    }
    None
}

pub fn strip_comment(s: &str) -> &str {
    match comment_at(s) {
        Some(i) => &s[..i],
        None => s,
    }
}

/// 따옴표·괄호 밖의 쉼표로 나눈다
fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut d) = (Vec::new(), String::new(), None::<char>, 0i32);
    for c in s.chars() {
        if let Some(qc) = q {
            cur.push(c);
            if c == qc {
                q = None
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => {
                q = Some(c);
                cur.push(c)
            }
            '[' | '(' => {
                d += 1;
                cur.push(c)
            }
            ']' | ')' => {
                d -= 1;
                cur.push(c)
            }
            ',' if d == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn first_word(s: &str) -> (&str, &str) {
    let s = s.trim();
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim_start()),
        None => (s, ""),
    }
}

fn is_id_start(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '_' | '.' | '?' | '@')
}
fn is_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '?' | '@' | '$')
}

/// 줄 맨 앞의 `이름:` 을 찾는다
pub fn leading_label(s: &str) -> Option<(&str, &str)> {
    let mut it = s.char_indices();
    let (_, c0) = it.next()?;
    if !is_id_start(c0) {
        return None;
    }
    let end = s.char_indices().find(|&(_, c)| !is_id_char(c)).map(|(i, _)| i).unwrap_or(s.len());
    let rest = s[end..].trim_start();
    rest.strip_prefix(':').map(|r| (&s[..end], r.trim_start()))
}

fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n') => o.push('\n'),
            Some('t') => o.push('\t'),
            Some('r') => o.push('\r'),
            Some('0') => o.push('\0'),
            Some(x) => o.push(x),
            None => o.push('\\'),
        }
    }
    o
}

// ───────────────────────────── 식 계산 ─────────────────────────────

#[derive(Clone, Debug)]
enum Tok {
    Num(i64),
    Str(String),
    Here,
    Base,
    Id(String),
    Op(&'static str),
}

fn parse_num(w: &str) -> R<i64> {
    let t: String = w.chars().filter(|c| *c != '_').collect::<String>().to_ascii_lowercase();
    let bin = |s: &str| !s.is_empty() && s.chars().all(|c| c == '0' || c == '1');
    let r = if let Some(h) = t.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()
    } else if t.len() > 1 && t.ends_with('h') && t[..t.len() - 1].chars().all(|c| c.is_ascii_hexdigit()) {
        i64::from_str_radix(&t[..t.len() - 1], 16).ok()
    } else if t.starts_with("0b") && bin(&t[2..]) {
        i64::from_str_radix(&t[2..], 2).ok()
    } else if t.len() > 1 && t.ends_with('b') && bin(&t[..t.len() - 1]) {
        i64::from_str_radix(&t[..t.len() - 1], 2).ok()
    } else {
        t.parse::<i64>().ok()
    };
    r.ok_or_else(|| format!("'{w}' 은(는) 올바른 숫자가 아닙니다"))
}

fn tokens(s: &str) -> R<Vec<Tok>> {
    let cs: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' || c == '`' {
            let j = (i + 1..cs.len()).find(|&j| cs[j] == c).ok_or("따옴표가 닫히지 않았습니다")?;
            let body: String = cs[i + 1..j].iter().collect();
            out.push(Tok::Str(if c == '`' { unesc(&body) } else { body }));
            i = j + 1;
            continue;
        }
        if c.is_ascii_digit() {
            let j = (i..cs.len()).find(|&j| !(cs[j].is_ascii_alphanumeric() || cs[j] == '_')).unwrap_or(cs.len());
            out.push(Tok::Num(parse_num(&cs[i..j].iter().collect::<String>())?));
            i = j;
            continue;
        }
        if c == '$' {
            if cs.get(i + 1) == Some(&'$') {
                out.push(Tok::Base);
                i += 2;
            } else {
                out.push(Tok::Here);
                i += 1;
            }
            continue;
        }
        if is_id_start(c) {
            let j = (i..cs.len()).find(|&j| !is_id_char(cs[j])).unwrap_or(cs.len());
            out.push(Tok::Id(cs[i..j].iter().collect()));
            i = j;
            continue;
        }
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        if two == "<<" || two == ">>" {
            out.push(Tok::Op(if two == "<<" { "<<" } else { ">>" }));
            i += 2;
            continue;
        }
        let op = match c {
            '+' => "+",
            '-' => "-",
            '*' => "*",
            '/' => "/",
            '%' => "%",
            '&' => "&",
            '|' => "|",
            '^' => "^",
            '~' => "~",
            '(' => "(",
            ')' => ")",
            _ => return Err(format!("알 수 없는 문자 '{c}'")),
        };
        out.push(Tok::Op(op));
        i += 1;
    }
    Ok(out)
}

const LEVELS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];

struct Ev<'a> {
    tk: Vec<Tok>,
    p: usize,
    rel: bool,
    here: i64,
    base: i64,
    sym: &'a dyn Fn(&str) -> R<(i64, bool)>,
    /// 레지스터 이름도 sym 으로 값을 묻는다 (디버거 주소 칸용)
    regs: bool,
}

impl Ev<'_> {
    fn unary(&mut self) -> R<i64> {
        let t = self.tk.get(self.p).cloned().ok_or("식이 중간에 끝났습니다")?;
        self.p += 1;
        match t {
            Tok::Op("(") => {
                let v = self.bin(0)?;
                if !matches!(self.tk.get(self.p), Some(Tok::Op(")"))) {
                    return Err("')' 가 빠졌습니다".into());
                }
                self.p += 1;
                Ok(v)
            }
            Tok::Op("-") => Ok(self.unary()?.wrapping_neg()),
            Tok::Op("+") => self.unary(),
            Tok::Op("~") => Ok(!self.unary()?),
            Tok::Num(v) => Ok(v),
            Tok::Str(s) => {
                let b = s.as_bytes();
                if b.len() > 4 {
                    return Err("문자 상수는 4바이트까지만 됩니다".into());
                }
                Ok(b.iter().enumerate().map(|(i, x)| (*x as i64) << (8 * i)).sum())
            }
            Tok::Here => {
                self.rel = true;
                Ok(self.here)
            }
            Tok::Base => {
                self.rel = true;
                Ok(self.base)
            }
            Tok::Id(n) => {
                if !self.regs && reg(&n).is_some() {
                    return Err(format!("레지스터 {n} 는 [ ] 안에서만 주소 계산에 쓸 수 있습니다"));
                }
                let (v, r) = (self.sym)(&n)?;
                self.rel |= r;
                Ok(v)
            }
            Tok::Op(o) => Err(format!("'{o}' 를 여기에 쓸 수 없습니다")),
        }
    }
    fn bin(&mut self, k: usize) -> R<i64> {
        if k == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.bin(k + 1)?;
        while let Some(Tok::Op(op)) = self.tk.get(self.p).cloned() {
            if !LEVELS[k].contains(&op) {
                break;
            }
            self.p += 1;
            let b = self.bin(k + 1)?;
            a = match op {
                "+" => a.wrapping_add(b),
                "-" => a.wrapping_sub(b),
                "*" => a.wrapping_mul(b),
                "/" | "%" if b == 0 => return Err("식 안에서 0으로 나누었습니다".into()),
                "/" => a / b,
                "%" => a % b,
                "<<" => a.wrapping_shl(b as u32),
                ">>" => a.wrapping_shr(b as u32),
                "&" => a & b,
                "|" => a | b,
                _ => a ^ b,
            };
        }
        Ok(a)
    }
}

/// 식을 계산한다. 돌려주는 bool 은 '라벨 주소가 섞였는지'
pub fn eval_expr(s: &str, here: i64, base: i64, sym: &dyn Fn(&str) -> R<(i64, bool)>) -> R<(i64, bool)> {
    eval_with(s, here, base, sym, false)
}

/// 레지스터 이름도 쓸 수 있는 식 (화면의 주소·값 칸용)
pub fn eval_regs(s: &str, sym: &dyn Fn(&str) -> R<(i64, bool)>) -> R<i64> {
    eval_with(s, 0, 0, sym, true).map(|x| x.0)
}

fn eval_with(s: &str, here: i64, base: i64, sym: &dyn Fn(&str) -> R<(i64, bool)>, regs: bool) -> R<(i64, bool)> {
    let tk = tokens(s)?;
    if tk.is_empty() {
        return Err("값이 비어 있습니다".into());
    }
    let mut e = Ev { tk, p: 0, rel: false, here, base, sym, regs };
    let v = e.bin(0)?;
    if let Some(t) = e.tk.get(e.p) {
        return Err(format!("해석할 수 없는 부분: {t:?}"));
    }
    Ok((v, e.rel))
}

// ───────────────────────────── 피연산자 ─────────────────────────────

#[derive(Clone, Debug)]
enum Raw {
    Reg(u8, u8),
    Imm(String),
    Mem { base: i8, idx: i8, sc: u8, de: String, s: u8 },
}

fn parse_op(src: &str) -> R<Raw> {
    let mut s = src.trim();
    if s.is_empty() {
        return Err("피연산자가 비어 있습니다 (쉼표를 확인하세요)".into());
    }
    let low = s.to_ascii_lowercase();
    for kw in ["short ", "near "] {
        if low.starts_with(kw) {
            s = s[kw.len()..].trim_start();
        }
    }
    let mut size = 0u8;
    let (w, rest) = first_word(s);
    let wl = w.to_ascii_lowercase();
    let sz = match wl.as_str() {
        "byte" => 1,
        "word" => 2,
        "dword" => 4,
        _ => 0,
    };
    if sz > 0 && !rest.is_empty() {
        size = sz;
        s = rest;
        let (w2, r2) = first_word(s);
        if w2.eq_ignore_ascii_case("ptr") {
            s = r2;
        }
    } else if sz > 0 && w.len() < s.len() {
        // byte[esi] 처럼 붙여 쓴 경우
        size = sz;
        s = s[w.len()..].trim_start();
    } else if let Some(i) = s.find('[') {
        let head = s[..i].trim().to_ascii_lowercase();
        let h = head.trim_end_matches("ptr").trim();
        if let Some(z) = match h {
            "byte" => Some(1),
            "word" => Some(2),
            "dword" => Some(4),
            _ => None,
        } {
            size = z;
            s = s[i..].trim();
        }
    }
    if s.starts_with('[') {
        if !s.ends_with(']') {
            return Err("']' 가 빠졌습니다".into());
        }
        let (base, idx, sc, de) = parse_mem(&s[1..s.len() - 1])?;
        return Ok(Raw::Mem { base, idx, sc, de, s: size });
    }
    if let Some((n, rs)) = reg(s) {
        if size != 0 && size != rs {
            return Err(format!("{s} 는 {}비트 레지스터입니다", rs * 8));
        }
        return Ok(Raw::Reg(n, rs));
    }
    Ok(Raw::Imm(s.to_string()))
}

fn parse_mem(t: &str) -> R<(i8, i8, u8, String)> {
    let mut terms: Vec<(bool, String)> = Vec::new();
    let (mut cur, mut neg, mut d, mut q) = (String::new(), false, 0i32, None::<char>);
    for c in t.chars() {
        if let Some(qc) = q {
            cur.push(c);
            if c == qc {
                q = None
            }
            continue;
        }
        if c == '"' || c == '\'' || c == '`' {
            q = Some(c);
            cur.push(c);
            continue;
        }
        if c == '(' {
            d += 1
        }
        if c == ')' {
            d -= 1
        }
        if d == 0 && (c == '+' || c == '-') {
            if !cur.trim().is_empty() {
                terms.push((neg, std::mem::take(&mut cur)));
                neg = c == '-';
            } else if c == '-' {
                neg = !neg;
            }
            continue;
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        terms.push((neg, cur));
    }
    if terms.is_empty() {
        return Err("[ ] 안이 비어 있습니다".into());
    }
    let (mut base, mut idx, mut sc) = (-1i8, -1i8, 1u8);
    let mut disp = String::new();
    for (ng, raw) in terms {
        let x = raw.trim();
        let mut found: Option<((u8, u8), u32)> = reg(x).map(|r| (r, 1));
        if found.is_none()
            && let Some((l, r)) = x.split_once('*')
        {
            let (l, r) = (l.trim(), r.trim());
            if let (Some(rg), Ok(k)) = (reg(l), r.parse::<u32>()) {
                found = Some((rg, k));
            } else if let (Ok(k), Some(rg)) = (l.parse::<u32>(), reg(r)) {
                found = Some((rg, k));
            }
        }
        let Some(((n, s), k)) = found else {
            disp.push_str(if ng { "-(" } else { "+(" });
            disp.push_str(x);
            disp.push(')');
            continue;
        };
        if s != 4 {
            return Err("주소 계산에는 32비트 레지스터(eax, ebx, esi …)만 쓸 수 있습니다".into());
        }
        if ng {
            return Err("[ ] 안에서 레지스터를 뺄 수는 없습니다".into());
        }
        if ![1, 2, 4, 8].contains(&k) {
            return Err("배율은 1, 2, 4, 8 중 하나여야 합니다".into());
        }
        if k == 1 && base < 0 {
            base = n as i8;
        } else if idx < 0 {
            idx = n as i8;
            sc = k as u8;
        } else {
            return Err("[ ] 안에는 레지스터를 두 개까지만 쓸 수 있습니다".into());
        }
    }
    if idx == 4 && sc == 1 {
        std::mem::swap(&mut base, &mut idx);
    }
    if idx == 4 {
        return Err("ESP 는 배율이 붙는 인덱스 자리에 쓸 수 없습니다".into());
    }
    if disp.is_empty() {
        disp.push('0');
    }
    Ok((base, idx, sc, disp))
}

// ───────────────────────────── 기계어 만들기 ─────────────────────────────

fn imm(v: i64, n: usize) -> Vec<u8> {
    (0..n).map(|i| ((v as u64) >> (8 * i)) as u8).collect()
}
fn fit_s8(v: i64, s: u8) -> bool {
    (-128..=127).contains(&sx(v, s))
}
fn chk_imm(v: i64, s: u8) -> R<()> {
    if v > mask(s) as i64 || v < -(sign(s) as i64) {
        return Err(format!("값 {v} 은(는) {}비트에 들어가지 않습니다", s as u32 * 8));
    }
    Ok(())
}

fn modrm(reg: u8, o: &Op) -> R<Vec<u8>> {
    match o {
        Op::Reg { n, .. } => Ok(vec![0xC0 | reg << 3 | n]),
        Op::Imm { .. } => Err("이 자리에는 레지스터나 메모리가 와야 합니다".into()),
        Op::Mem(m) => {
            let d32 = imm(m.disp, 4);
            let ss: u8 = match m.sc {
                1 => 0,
                2 => 1,
                4 => 2,
                _ => 3,
            };
            if m.base < 0 && m.idx < 0 {
                return Ok([vec![0x05 | reg << 3], d32].concat());
            }
            if m.base < 0 {
                return Ok([vec![0x04 | reg << 3, ss << 6 | (m.idx as u8) << 3 | 5], d32].concat());
            }
            let base = m.base as u8;
            let (md, db) = if !m.rel && sx(m.disp, 4) == 0 && base != 5 {
                (0u8, vec![])
            } else if !m.rel && fit_s8(m.disp, 4) {
                (1, vec![m.disp as u8])
            } else {
                (2, d32)
            };
            let sib = m.idx >= 0 || base == 4;
            let mut v = vec![md << 6 | reg << 3 | if sib { 4 } else { base }];
            if sib {
                v.push(ss << 6 | (if m.idx < 0 { 4 } else { m.idx as u8 }) << 3 | base);
            }
            v.extend(db);
            Ok(v)
        }
    }
}

fn size_of(list: &[&Op], def: Option<u8>) -> R<u8> {
    let mut s = 0u8;
    for x in list {
        let xs = x.size();
        if xs != 0 {
            if s != 0 && s != xs {
                return Err(format!("피연산자 크기가 맞지 않습니다 ({}비트와 {}비트)", s as u32 * 8, xs as u32 * 8));
            }
            s = xs;
        }
    }
    if s == 0 {
        return def.ok_or_else(|| "크기를 알 수 없습니다 — byte / word / dword 를 붙여 주세요 (예: mov dword [x], 1)".to_string());
    }
    Ok(s)
}

struct Enc {
    m: Mn,
    b: Vec<u8>,
    sz: u8,
    cc: u8,
    ops: Option<Vec<Op>>,
}

fn enc(m: Mn, b: Vec<u8>, sz: u8) -> R<Enc> {
    Ok(Enc { m, b, sz, cc: 0, ops: None })
}
fn pfx(sz: u8, mut b: Vec<u8>) -> Vec<u8> {
    if sz == 2 {
        b.insert(0, 0x66);
    }
    b
}

fn encode(m: &str, o: &[Op], at: u32, final_: bool) -> R<Enc> {
    let n = o.len();
    let need = |k: &[usize]| -> R<()> {
        if k.contains(&n) {
            Ok(())
        } else {
            let ks: Vec<String> = k.iter().map(|x| x.to_string()).collect();
            Err(format!("{m} 에는 피연산자가 {}개 필요합니다 (지금 {n}개)", ks.join(" 또는 ")))
        }
    };
    let no_imm_dst = |a: &Op| -> R<()> {
        if a.is_imm() { Err("첫 번째 피연산자(결과를 받는 곳)에 상수를 쓸 수 없습니다".into()) } else { Ok(()) }
    };
    let no_mm = |a: &Op, b: &Op| -> R<()> {
        if a.is_mem() && b.is_mem() {
            Err("x86 은 메모리에서 메모리로 바로 옮기거나 연산할 수 없습니다 — 레지스터를 거쳐 주세요".into())
        } else {
            Ok(())
        }
    };
    let rm_only = |x: &Op| -> R<()> { if x.is_imm() { Err(format!("{m} 의 피연산자로 상수를 쓸 수 없습니다")) } else { Ok(()) } };
    let target = |x: &Op| -> R<i64> {
        match x {
            Op::Imm { v, .. } => Ok(*v),
            _ => Err(format!("{m} 의 목적지는 라벨이어야 합니다")),
        }
    };

    if m.starts_with('j') && m != "jmp" {
        if let Some(cc) = cc_of(&m[1..]) {
            need(&[1])?;
            let t = target(&o[0])?;
            let mut b = vec![0x0F, 0x80 + cc];
            b.extend(imm(t - (at as i64 + 6), 4));
            return Ok(Enc { m: Mn::Jcc, b, sz: 4, cc, ops: None });
        }
    }
    if let Some(cc) = m.strip_prefix("set").and_then(cc_of) {
        need(&[1])?;
        rm_only(&o[0])?;
        if size_of(&[&o[0]], Some(1))? != 1 {
            return Err(format!("{m} 은(는) 8비트 레지스터(al, bl …)나 byte 메모리에만 씁니다"));
        }
        let b = [vec![0x0F, 0x90 + cc], modrm(0, &o[0])?].concat();
        return Ok(Enc { m: Mn::Setcc, b, sz: 1, cc, ops: None });
    }
    if let Some(k) = ALU.iter().position(|x| *x == m) {
        need(&[2])?;
        let (a, b) = (&o[0], &o[1]);
        no_imm_dst(a)?;
        no_mm(a, b)?;
        let sz = size_of(&[a, b], None)?;
        let k = k as u8;
        let by = match b {
            Op::Imm { v, rel } => {
                chk_imm(*v, sz)?;
                if sz == 1 {
                    [vec![0x80], modrm(k, a)?, vec![*v as u8]].concat()
                } else if !rel && fit_s8(*v, sz) {
                    [vec![0x83], modrm(k, a)?, vec![*v as u8]].concat()
                } else {
                    [vec![0x81], modrm(k, a)?, imm(*v, sz as usize)].concat()
                }
            }
            Op::Reg { n: bn, .. } => [vec![k * 8 + if sz == 1 { 0 } else { 1 }], modrm(*bn, a)?].concat(),
            Op::Mem(_) => {
                let Op::Reg { n: an, .. } = a else { unreachable!() };
                [vec![k * 8 + if sz == 1 { 2 } else { 3 }], modrm(*an, b)?].concat()
            }
        };
        let mn = [Mn::Add, Mn::Or, Mn::Adc, Mn::Sbb, Mn::And, Mn::Sub, Mn::Xor, Mn::Cmp][k as usize];
        return enc(mn, pfx(sz, by), sz);
    }
    let grp3 = match m {
        "not" => Some((2, Mn::Not)),
        "neg" => Some((3, Mn::Neg)),
        "mul" => Some((4, Mn::Mul)),
        "div" => Some((6, Mn::Div)),
        "idiv" => Some((7, Mn::Idiv)),
        _ => None,
    };
    if let Some((k, mn)) = grp3 {
        need(&[1])?;
        rm_only(&o[0])?;
        let sz = size_of(&[&o[0]], None)?;
        return enc(mn, pfx(sz, [vec![if sz == 1 { 0xF6 } else { 0xF7 }], modrm(k, &o[0])?].concat()), sz);
    }
    let sh = match m {
        "rol" => Some((0, Mn::Rol)),
        "ror" => Some((1, Mn::Ror)),
        "shl" | "sal" => Some((4, Mn::Shl)),
        "shr" => Some((5, Mn::Shr)),
        "sar" => Some((7, Mn::Sar)),
        _ => None,
    };
    if let Some((k, mn)) = sh {
        need(&[2])?;
        let (a, b) = (&o[0], &o[1]);
        no_imm_dst(a)?;
        let sz = size_of(&[a], None)?;
        let w = sz != 1;
        let by = match b {
            Op::Reg { n: 1, s: 1 } => [vec![if w { 0xD3 } else { 0xD2 }], modrm(k, a)?].concat(),
            Op::Reg { .. } => return Err("시프트 횟수에는 상수나 CL 만 쓸 수 있습니다".into()),
            Op::Imm { v: 1, rel: false } => [vec![if w { 0xD1 } else { 0xD0 }], modrm(k, a)?].concat(),
            Op::Imm { v, .. } => [vec![if w { 0xC1 } else { 0xC0 }], modrm(k, a)?, vec![*v as u8]].concat(),
            Op::Mem(_) => return Err("시프트 횟수에 메모리는 쓸 수 없습니다".into()),
        };
        return enc(mn, pfx(sz, by), sz);
    }
    let lp = match m {
        "loop" => Some((0xE2u8, Mn::Loop)),
        "loope" | "loopz" => Some((0xE1, Mn::Loope)),
        "loopne" | "loopnz" => Some((0xE0, Mn::Loopne)),
        _ => None,
    };
    if let Some((op, mn)) = lp {
        need(&[1])?;
        let t = target(&o[0])?;
        let r = t - (at as i64 + 2);
        if final_ && !(-128..=127).contains(&r) {
            return Err(format!("{m} 은(는) -128~127 바이트 안으로만 점프할 수 있습니다 (지금 {r})"));
        }
        return enc(mn, vec![op, r as u8], 4);
    }
    let simple = match m {
        "nop" => Some((0x90u8, Mn::Nop)),
        "hlt" => Some((0xF4, Mn::Hlt)),
        "cdq" => Some((0x99, Mn::Cdq)),
        "leave" => Some((0xC9, Mn::Leave)),
        "clc" => Some((0xF8, Mn::Clc)),
        "stc" => Some((0xF9, Mn::Stc)),
        "cmc" => Some((0xF5, Mn::Cmc)),
        _ => None,
    };
    if let Some((op, mn)) = simple {
        need(&[0])?;
        return enc(mn, vec![op], 0);
    }
    match m {
        "mov" => {
            need(&[2])?;
            let (a, b) = (&o[0], &o[1]);
            no_imm_dst(a)?;
            no_mm(a, b)?;
            let sz = size_of(&[a, b], None)?;
            let by = match (a, b) {
                (Op::Reg { n: an, .. }, Op::Imm { v, .. }) => {
                    chk_imm(*v, sz)?;
                    if sz == 1 { vec![0xB0 + an, *v as u8] } else { [vec![0xB8 + an], imm(*v, sz as usize)].concat() }
                }
                (_, Op::Imm { v, .. }) => {
                    chk_imm(*v, sz)?;
                    [vec![if sz == 1 { 0xC6 } else { 0xC7 }], modrm(0, a)?, imm(*v, sz as usize)].concat()
                }
                (_, Op::Reg { n: bn, .. }) => [vec![if sz == 1 { 0x88 } else { 0x89 }], modrm(*bn, a)?].concat(),
                (Op::Reg { n: an, .. }, _) => [vec![if sz == 1 { 0x8A } else { 0x8B }], modrm(*an, b)?].concat(),
                _ => unreachable!(),
            };
            enc(Mn::Mov, pfx(sz, by), sz)
        }
        "movzx" | "movsx" => {
            need(&[2])?;
            let (a, b) = (&o[0], &o[1]);
            let Op::Reg { n: an, s: asz } = a else { return Err(format!("{m} 의 결과는 16/32비트 레지스터여야 합니다")) };
            if *asz == 1 {
                return Err(format!("{m} 의 결과는 16/32비트 레지스터여야 합니다"));
            }
            rm_only(b)?;
            let bs = b.size();
            if bs == 0 {
                return Err(format!("원본 크기를 알려 주세요 — {m} {}, byte [..]", R32[*an as usize]));
            }
            if bs >= *asz {
                return Err(format!("{m} 은(는) 더 작은 값을 늘리는 명령어입니다"));
            }
            let op = if m == "movzx" { 0xB6 } else { 0xBE } + if bs == 2 { 1 } else { 0 };
            enc(if m == "movzx" { Mn::Movzx } else { Mn::Movsx }, pfx(*asz, [vec![0x0F, op], modrm(*an, b)?].concat()), *asz)
        }
        "lea" => {
            need(&[2])?;
            let Op::Reg { n: an, s: asz } = &o[0] else { return Err("lea 의 결과는 16/32비트 레지스터여야 합니다".into()) };
            if *asz == 1 {
                return Err("lea 의 결과는 16/32비트 레지스터여야 합니다".into());
            }
            if !o[1].is_mem() {
                return Err("lea 의 두 번째 피연산자는 [주소] 여야 합니다".into());
            }
            enc(Mn::Lea, pfx(*asz, [vec![0x8D], modrm(*an, &o[1])?].concat()), *asz)
        }
        "test" | "xchg" => {
            need(&[2])?;
            let (a, b) = (&o[0], &o[1]);
            no_mm(a, b)?;
            if a.is_imm() {
                return Err("첫 번째 피연산자에 상수를 쓸 수 없습니다".into());
            }
            let sz = size_of(&[a, b], None)?;
            let by = if let Op::Imm { v, .. } = b {
                if m == "xchg" {
                    return Err("xchg 에는 상수를 쓸 수 없습니다".into());
                }
                chk_imm(*v, sz)?;
                [vec![if sz == 1 { 0xF6 } else { 0xF7 }], modrm(0, a)?, imm(*v, sz as usize)].concat()
            } else {
                let (r, x) = if let Op::Reg { n, .. } = b { (*n, a) } else if let Op::Reg { n, .. } = a { (*n, b) } else { unreachable!() };
                [vec![if m == "test" { 0x84 } else { 0x86 } + if sz == 1 { 0 } else { 1 }], modrm(r, x)?].concat()
            };
            enc(if m == "test" { Mn::Test } else { Mn::Xchg }, pfx(sz, by), sz)
        }
        "inc" | "dec" => {
            need(&[1])?;
            rm_only(&o[0])?;
            let sz = size_of(&[&o[0]], None)?;
            let kk = if m == "inc" { 0 } else { 1 };
            let by = match &o[0] {
                Op::Reg { n, .. } if sz != 1 => vec![0x40 + kk * 8 + n],
                a => [vec![if sz == 1 { 0xFE } else { 0xFF }], modrm(kk, a)?].concat(),
            };
            enc(if m == "inc" { Mn::Inc } else { Mn::Dec }, pfx(sz, by), sz)
        }
        "imul" => {
            need(&[1, 2, 3])?;
            if n == 1 {
                rm_only(&o[0])?;
                let sz = size_of(&[&o[0]], None)?;
                return enc(Mn::Imul1, pfx(sz, [vec![if sz == 1 { 0xF6 } else { 0xF7 }], modrm(5, &o[0])?].concat()), sz);
            }
            let Op::Reg { n: an, s: asz } = &o[0] else { return Err("imul 의 결과는 16/32비트 레지스터여야 합니다".into()) };
            if *asz == 1 {
                return Err("imul 의 결과는 16/32비트 레지스터여야 합니다".into());
            }
            let (src, im) = if n == 2 && o[1].is_imm() { (&o[0], Some(&o[1])) } else { (&o[1], o.get(2)) };
            if src.is_imm() {
                return Err("imul 의 원본으로 상수를 두 번 쓸 수 없습니다".into());
            }
            let sz = size_of(&[&o[0], src], None)?;
            match im {
                None => Ok(Enc { m: Mn::Imul, b: pfx(sz, [vec![0x0F, 0xAF], modrm(*an, src)?].concat()), sz, cc: 0, ops: Some(vec![o[0].clone(), src.clone()]) }),
                Some(Op::Imm { v, rel }) => {
                    chk_imm(*v, sz)?;
                    let b = if !rel && fit_s8(*v, sz) {
                        [vec![0x6B], modrm(*an, src)?, vec![*v as u8]].concat()
                    } else {
                        [vec![0x69], modrm(*an, src)?, imm(*v, sz as usize)].concat()
                    };
                    Ok(Enc { m: Mn::Imul, b: pfx(sz, b), sz, cc: 0, ops: Some(vec![o[0].clone(), src.clone(), im.unwrap().clone()]) })
                }
                Some(_) => Err("imul 의 세 번째 피연산자는 상수여야 합니다".into()),
            }
        }
        "push" => {
            need(&[1])?;
            match &o[0] {
                Op::Reg { n, s } => {
                    if *s != 4 {
                        return Err("이 실습실에서는 32비트 레지스터만 push 할 수 있습니다".into());
                    }
                    enc(Mn::Push, vec![0x50 + n], 4)
                }
                Op::Imm { v, rel } => {
                    if !rel && fit_s8(*v, 4) {
                        enc(Mn::Push, vec![0x6A, *v as u8], 4)
                    } else {
                        enc(Mn::Push, [vec![0x68], imm(*v, 4)].concat(), 4)
                    }
                }
                a => {
                    if a.size() != 0 && a.size() != 4 {
                        return Err("push 는 dword(4바이트)만 됩니다".into());
                    }
                    enc(Mn::Push, [vec![0xFF], modrm(6, a)?].concat(), 4)
                }
            }
        }
        "pop" => {
            need(&[1])?;
            rm_only(&o[0])?;
            match &o[0] {
                Op::Reg { n, s } => {
                    if *s != 4 {
                        return Err("이 실습실에서는 32비트 레지스터만 pop 할 수 있습니다".into());
                    }
                    enc(Mn::Pop, vec![0x58 + n], 4)
                }
                a => {
                    if a.size() != 0 && a.size() != 4 {
                        return Err("pop 은 dword(4바이트)만 됩니다".into());
                    }
                    enc(Mn::Pop, [vec![0x8F], modrm(0, a)?].concat(), 4)
                }
            }
        }
        "jmp" | "call" => {
            need(&[1])?;
            let mn = if m == "jmp" { Mn::Jmp } else { Mn::Call };
            match &o[0] {
                Op::Imm { v, .. } => enc(mn, [vec![if m == "jmp" { 0xE9 } else { 0xE8 }], imm(v - (at as i64 + 5), 4)].concat(), 4),
                Op::Reg { s, .. } if *s != 4 => Err("32비트 레지스터가 필요합니다".into()),
                a => enc(mn, [vec![0xFF], modrm(if m == "jmp" { 4 } else { 2 }, a)?].concat(), 4),
            }
        }
        "ret" => {
            need(&[0, 1])?;
            if n == 0 {
                return enc(Mn::Ret, vec![0xC3], 0);
            }
            let v = target(&o[0])?;
            enc(Mn::Ret, [vec![0xC2], imm(v, 2)].concat(), 0)
        }
        "int" => {
            need(&[1])?;
            let Op::Imm { v, .. } = &o[0] else { return Err("int 뒤에는 번호가 와야 합니다 (int 0x80)".into()) };
            enc(Mn::Int, vec![0xCD, *v as u8], 0)
        }
        _ => Err(format!("'{m}' 은(는) 지원하지 않는 명령어입니다")),
    }
}

// ───────────────────────────── 어셈블러 본체 ─────────────────────────────

#[derive(Default, Clone, PartialEq)]
struct Syms {
    lab: HashMap<String, i64>,
    equ: HashMap<String, i64>,
}

struct Pass<'a> {
    prev: &'a Syms,
    syms: Syms,
    items: Vec<Item>,
    errors: Vec<AsmError>,
    lc: [u32; 3],
    sec: Sec,
    glob: String,
    li: usize,
    final_: bool,
}

impl Pass<'_> {
    fn full(&self, nm: &str) -> String {
        if nm.starts_with('.') { format!("{}{nm}", self.glob) } else { nm.to_string() }
    }
    fn lookup(&self, nm: &str) -> R<(i64, bool)> {
        let f = self.full(nm);
        for t in [&self.syms, self.prev] {
            if let Some(v) = t.equ.get(&f) {
                return Ok((*v, false));
            }
            if let Some(v) = t.lab.get(&f) {
                return Ok((*v, true));
            }
        }
        if self.final_ {
            return Err(format!("'{nm}' 이(가) 정의되지 않았습니다"));
        }
        Ok((0, true))
    }
    fn here(&self) -> u32 {
        self.lc[self.sec.i()]
    }
    fn eval(&self, s: &str) -> R<(i64, bool)> {
        eval_expr(s, self.here() as i64, self.sec.base() as i64, &|n| self.lookup(n))
    }
    fn define(&mut self, nm: &str, equ: Option<i64>) -> R<()> {
        let low = nm.to_ascii_lowercase();
        if reg(&low).is_some() || is_mn(&low) || DIRS.contains(&low.as_str()) {
            return Err(format!("'{nm}' 은(는) 예약어라 이름으로 쓸 수 없습니다"));
        }
        if equ.is_none() && !nm.starts_with('.') {
            self.glob = nm.to_string();
        }
        let f = self.full(nm);
        if self.syms.lab.contains_key(&f) || self.syms.equ.contains_key(&f) {
            return Err(format!("'{nm}' 이(가) 두 번 정의되었습니다"));
        }
        match equ {
            Some(v) => self.syms.equ.insert(f, v),
            None => self.syms.lab.insert(f, self.here() as i64),
        };
        Ok(())
    }
    fn emit(&mut self, bytes: Option<Vec<u8>>, ins: Option<Ins>, n: u32) -> R<()> {
        let a = self.here();
        if a + n > self.sec.end() {
            return Err(format!("{} 영역이 가득 찼습니다 (최대 {}바이트)", self.sec.name(), self.sec.end() - self.sec.base()));
        }
        let li = self.li;
        if ins.is_none()
            && let Some(last) = self.items.last_mut()
            && last.ins.is_none()
            && last.line == li
            && last.addr + last.n == a
            && last.bytes.is_some() == bytes.is_some()
        {
            if let (Some(lb), Some(b)) = (last.bytes.as_mut(), bytes) {
                lb.extend(b);
            }
            last.n += n;
        } else {
            let ins = ins.map(|mut i| {
                i.addr = a;
                i
            });
            self.items.push(Item { addr: a, bytes, n, line: li, ins });
        }
        self.lc[self.sec.i()] += n;
        Ok(())
    }
    fn stmt(&mut self, w: &str, rest: &str) -> R<()> {
        match w {
            "section" | "segment" => {
                let nm = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                self.sec = match nm.as_str() {
                    ".text" => Sec::Text,
                    ".data" | ".rodata" => Sec::Data,
                    ".bss" => Sec::Bss,
                    _ => return Err(format!("알 수 없는 섹션 '{nm}' (.text / .data / .bss 중 하나)")),
                };
                return Ok(());
            }
            "global" | "extern" | "bits" | "default" | "org" => return Ok(()),
            "align" => {
                let n = self.eval(rest)?.0;
                if n <= 0 || n & (n - 1) != 0 {
                    return Err("align 값은 2의 거듭제곱이어야 합니다".into());
                }
                let pad = ((n - self.here() as i64 % n) % n) as u32;
                if pad > 0 {
                    let b = match self.sec {
                        Sec::Bss => None,
                        Sec::Text => Some(vec![0x90; pad as usize]),
                        Sec::Data => Some(vec![0; pad as usize]),
                    };
                    self.emit(b, None, pad)?;
                }
                return Ok(());
            }
            "times" => {
                // 횟수 식과 반복할 내용을 가른다: 처음 나오는 지시어/명령어 단어부터가 내용
                let bytes = rest.as_bytes();
                let mut split = None;
                let mut i = 0;
                while i < bytes.len() {
                    let c = bytes[i] as char;
                    let prev_ok = i == 0 || !(bytes[i - 1] as char).is_ascii_alphanumeric() && bytes[i - 1] != b'_';
                    if (c.is_ascii_alphabetic() || c == '_') && prev_ok {
                        let j = (i..bytes.len()).find(|&j| !((bytes[j] as char).is_ascii_alphanumeric() || bytes[j] == b'_')).unwrap_or(bytes.len());
                        let ww = rest[i..j].to_ascii_lowercase();
                        if unit(&ww).is_some() || is_mn(&ww) {
                            split = Some(i);
                            break;
                        }
                        i = j;
                    } else {
                        i += 1;
                    }
                }
                let Some(sp) = split else { return Err("times 뒤에 반복할 내용이 없습니다 (예: times 8 db 0)".into()) };
                let cnt = self.eval(&rest[..sp])?.0;
                if !(0..=0x8000).contains(&cnt) {
                    return Err("times 횟수가 너무 큽니다".into());
                }
                let (w2, r2) = first_word(&rest[sp..]);
                let w2 = w2.to_ascii_lowercase();
                for _ in 0..cnt {
                    self.stmt(&w2, r2)?;
                }
                return Ok(());
            }
            "equ" => return Err("equ 앞에는 이름이 필요합니다 (예: len equ 10)".into()),
            _ => {}
        }
        if let Some((u, reserve)) = unit(w) {
            if reserve {
                let n = self.eval(rest)?.0;
                if n < 0 {
                    return Err("예약할 크기가 음수입니다".into());
                }
                let total = (n as u32).saturating_mul(u);
                let b = if self.sec == Sec::Bss { None } else { Some(vec![0; total as usize]) };
                return self.emit(b, None, total);
            }
            if self.sec == Sec::Bss {
                return Err(".bss 에는 값을 넣을 수 없습니다 — resb / resd 로 공간만 예약하세요".into());
            }
            if rest.trim().is_empty() {
                return Err(format!("{w} 뒤에 값이 없습니다"));
            }
            let mut out = Vec::new();
            for it in split_top(rest) {
                let s = it.trim();
                if s.is_empty() {
                    return Err("빈 값이 있습니다 (쉼표를 확인하세요)".into());
                }
                let q = s.chars().next().unwrap();
                let quoted = (q == '"' || q == '\'' || q == '`') && s.len() >= 2 && s.ends_with(q) && !s[1..s.len() - 1].contains(q);
                if quoted && (u == 1 || s.chars().count() > 3) {
                    let body = &s[1..s.len() - 1];
                    let mut bs = if q == '`' { unesc(body).into_bytes() } else { body.as_bytes().to_vec() };
                    while bs.len() % u as usize != 0 {
                        bs.push(0);
                    }
                    out.extend(bs);
                    continue;
                }
                let v = self.eval(s)?.0;
                chk_imm(v, u as u8)?;
                out.extend(imm(v, u as usize));
            }
            let n = out.len() as u32;
            return self.emit(Some(out), None, n);
        }
        if is_mn(w) {
            if self.sec == Sec::Bss {
                return Err(".bss 에는 명령어를 둘 수 없습니다".into());
            }
            let raws: Vec<Raw> = if rest.trim().is_empty() { vec![] } else { split_top(rest).iter().map(|s| parse_op(s)).collect::<R<_>>()? };
            let mut ops = Vec::new();
            for r in raws {
                ops.push(match r {
                    Raw::Reg(n, s) => Op::Reg { n, s },
                    Raw::Imm(e) => {
                        let (v, rel) = self.eval(&e)?;
                        Op::Imm { v, rel }
                    }
                    Raw::Mem { base, idx, sc, de, s } => {
                        let (disp, rel) = self.eval(&de)?;
                        if disp > 0xFFFF_FFFF || disp < -0x8000_0000 {
                            return Err("주소 값이 32비트를 넘습니다".into());
                        }
                        Op::Mem(MemOp { base, idx, sc, disp, rel, s })
                    }
                });
            }
            let e = encode(w, &ops, self.here(), self.final_)?;
            let n = e.b.len() as u32;
            let ins = Ins { m: e.m, ops: e.ops.unwrap_or(ops), sz: e.sz, cc: e.cc, len: n, addr: 0, line: self.li };
            return self.emit(Some(e.b), Some(ins), n);
        }
        Err(format!("알 수 없는 명령어 '{w}'"))
    }
    fn line(&mut self, raw: &str) -> R<()> {
        let mut s = strip_comment(raw).trim();
        if s.is_empty() {
            return Ok(());
        }
        let mut pend: Option<String> = None;
        if let Some((nm, rest)) = leading_label(s) {
            pend = Some(nm.to_string());
            s = rest;
        }
        let (mut w, mut rest) = first_word(s);
        let mut wl = w.to_ascii_lowercase();
        if !s.is_empty() && !is_mn(&wl) && !DIRS.contains(&wl.as_str()) {
            let (w2, r2) = first_word(rest);
            let l2 = w2.to_ascii_lowercase();
            if pend.is_none() && (unit(&l2).is_some() || l2 == "equ" || l2 == "times") {
                pend = Some(w.to_string());
                (w, rest, wl) = (w2, r2, l2);
            } else if rest.is_empty() && w.chars().all(is_id_char) {
                return Err(format!("알 수 없는 명령어 '{w}' — 라벨이라면 뒤에 콜론(:)을 붙이세요"));
            } else {
                return Err(format!("알 수 없는 명령어 '{w}'"));
            }
        }
        let _ = w;
        if wl == "equ" {
            let Some(p) = pend else { return Err("equ 앞에는 이름이 필요합니다".into()) };
            let v = self.eval(rest)?.0;
            return self.define(&p, Some(v));
        }
        if let Some(p) = pend {
            self.define(&p, None)?;
        }
        if !s.is_empty() {
            self.stmt(&wl, rest)?;
        }
        Ok(())
    }
}

struct PassOut {
    syms: Syms,
    items: Vec<Item>,
    errors: Vec<AsmError>,
    lc: [u32; 3],
}

fn run_pass(lines: &[&str], prev: &Syms, final_: bool) -> PassOut {
    let mut p = Pass {
        prev,
        syms: Syms::default(),
        items: Vec::new(),
        errors: Vec::new(),
        lc: [Sec::Text.base(), Sec::Data.base(), Sec::Bss.base()],
        sec: Sec::Text,
        glob: String::new(),
        li: 0,
        final_,
    };
    for (i, l) in lines.iter().enumerate() {
        p.li = i;
        if let Err(e) = p.line(l) {
            p.errors.push(AsmError { line: i, msg: e });
        }
    }
    PassOut { syms: p.syms, items: p.items, errors: p.errors, lc: p.lc }
}

/// 소스 전체를 어셈블한다
pub fn assemble(text: &str) -> Result<Program, Vec<AsmError>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut syms = Syms::default();
    for k in 0..12 {
        let p = run_pass(&lines, &syms, false);
        let same = k > 0 && p.syms == syms;
        syms = p.syms;
        if same {
            break;
        }
    }
    let p = run_pass(&lines, &syms, true);
    let mut errors = p.errors;
    if errors.is_empty() && !p.items.iter().any(|i| i.ins.is_some()) {
        errors.push(AsmError { line: 0, msg: "실행할 명령어가 없습니다 — section .text 아래에 명령어를 써 주세요".into() });
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut at = HashMap::new();
    for it in &p.items {
        if let Some(i) = &it.ins {
            at.insert(it.addr, i.clone());
        }
    }
    let mut sym_by_addr: HashMap<u32, Vec<String>> = HashMap::new();
    for (n, v) in &p.syms.lab {
        sym_by_addr.entry(*v as u32).or_default().push(n.clone());
    }
    for v in sym_by_addr.values_mut() {
        v.sort();
    }
    let (entry, entry_name) = if let Some(v) = p.syms.lab.get("_start") {
        (*v as u32, Some("_start"))
    } else if let Some(v) = p.syms.lab.get("main") {
        (*v as u32, Some("main"))
    } else {
        (Sec::Text.base(), None)
    };
    let size = [p.lc[0] - Sec::Text.base(), p.lc[1] - Sec::Data.base(), p.lc[2] - Sec::Bss.base()];
    Ok(Program { items: p.items, at, labels: p.syms.lab, equs: p.syms.equ, sym_by_addr, entry, entry_name, size })
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 이 바이트들은 objdump(GNU binutils)로 역어셈블해 원래 소스와 같은지 확인한 값이다
    #[test]
    fn encoding_matches_real_x86() {
        let src = r#"section .data
x dd 5
b1 db 7
section .text
_start:
 mov eax, 5
 mov al, 3
 mov ax, 0x1234
 mov [x], eax
 mov eax, [x]
 mov dword [x], 9
 mov byte [esi], 1
 mov eax, [ebp+8]
 mov eax, [ebp-4]
 mov eax, [esp+4]
 mov eax, [esp]
 mov eax, [ebp]
 mov eax, [ebx+ecx*4]
 mov eax, [ecx*4+x]
 mov edx, [x+ecx*4]
 mov eax, [ebx+esi*2+0x200]
 add eax, ebx
 add eax, 5
 add eax, 1000
 sub byte [b1], 1
 cmp al, 'a'
 xor eax, eax
 and ecx, [x]
 or [x], edx
 adc edx, 0
 sbb eax, ecx
 test eax, eax
 test al, 1
 test [x], ecx
 xchg eax, ebx
 inc ecx
 dec byte [b1]
 inc dword [x]
 neg eax
 not ebx
 mul ecx
 imul ebx
 div dword [x]
 idiv cl
 imul eax, ebx
 imul eax, [x]
 imul eax, ebx, 10
 imul eax, 1000
 shl eax, 1
 shl eax, 3
 shr ebx, cl
 sar al, 2
 rol edx, 4
 ror byte [b1], 1
 push eax
 push 5
 push 1000
 push x
 push dword [x]
 pop ebx
 pop dword [x]
 lea eax, [ebx+ecx*8+3]
 movzx eax, byte [esi]
 movzx ecx, bx
 movsx eax, al
 movsx edx, word [x]
 sete al
 setl bl
 jmp _start
 je _start
 jg fwd
 call fwd
 jmp eax
 call [x]
 loop fwd
fwd:
 ret
 ret 8
 leave
 cdq
 nop
 hlt
 int 0x80
 clc
 stc
 cmc
 mov eax, ebx
 mov cl, ah
 mov [ebx+4], al
"#;
        let want = "B8 05 00 00 00 B0 03 66 B8 34 12 89 05 00 20 00 00 8B 05 00 20 00 00 C7 05 00 20 00 00 09 00 00 00 C6 06 01 8B 45 08 8B 45 FC 8B 44 24 04 8B 04 24 8B 45 00 8B 04 8B 8B 04 8D 00 20 00 00 8B 14 8D 00 20 00 00 8B 84 73 00 02 00 00 01 D8 83 C0 05 81 C0 E8 03 00 00 80 2D 04 20 00 00 01 80 F8 61 31 C0 23 0D 00 20 00 00 09 15 00 20 00 00 83 D2 00 19 C8 85 C0 F6 C0 01 85 0D 00 20 00 00 87 D8 41 FE 0D 04 20 00 00 FF 05 00 20 00 00 F7 D8 F7 D3 F7 E1 F7 EB F7 35 00 20 00 00 F6 F9 0F AF C3 0F AF 05 00 20 00 00 6B C3 0A 69 C0 E8 03 00 00 D1 E0 C1 E0 03 D3 EB C0 F8 02 C1 C2 04 D0 0D 04 20 00 00 50 6A 05 68 E8 03 00 00 68 00 20 00 00 FF 35 00 20 00 00 5B 8F 05 00 20 00 00 8D 44 CB 03 0F B6 06 0F B7 CB 0F BE C0 0F BF 15 00 20 00 00 0F 94 C0 0F 9C C3 E9 03 FF FF FF 0F 84 FD FE FF FF 0F 8F 0F 00 00 00 E8 0A 00 00 00 FF E0 FF 15 00 20 00 00 E2 00 C3 C2 08 00 C9 99 90 F4 CD 80 F8 F9 F5 89 D8 88 E1 88 43 04";
        let p = assemble(src).unwrap_or_else(|e| panic!("{e:?}"));
        let got: Vec<String> = p.items.iter().filter(|i| i.ins.is_some()).flat_map(|i| i.bytes.clone().unwrap()).map(|b| format!("{b:02X}")).collect();
        assert_eq!(got.join(" "), want);
    }

    #[test]
    fn errors_are_reported_per_line() {
        let e = assemble("section .text
_start:
 mov eax, bl
 mov [x], 5
 add 5, eax
 foo eax
 mov [eax], [ebx]
 jmp nowhere
").unwrap_err();
        let lines: Vec<usize> = e.iter().map(|x| x.line).collect();
        assert_eq!(lines, vec![2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn loop_range_checked() {
        let mut src = String::from("section .text
_start:
");
        src += &" nop
".repeat(200);
        src += " loop _start
";
        assert!(assemble(&src).unwrap_err()[0].msg.contains("-128"));
    }

    #[test]
    fn data_and_equ() {
        let p = assemble("section .data
msg db \"Hi\", 10, 0
len equ $ - msg
w dw 0x1234
arr times 3 dd -1
section .text
_start:
 mov ecx, len
 hlt
").unwrap();
        assert_eq!(p.equs["len"], 4);
        let data: Vec<u8> = p.items.iter().filter(|i| i.ins.is_none()).flat_map(|i| i.bytes.clone().unwrap()).collect();
        assert_eq!(data, vec![b'H', b'i', 10, 0, 0x34, 0x12, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]);
    }
}
