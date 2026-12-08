//! CPU 에뮬레이터: 어셈블된 명령어를 하나씩 실행하며 레지스터·플래그·메모리를 바꾼다.
//! 명령어마다 '실행 전 상태'를 기록해 두어서 한 단계 뒤로 되돌릴 수 있다.

use crate::asm::{MEM_SIZE, MemOp, Mn, Op, Program, STACK_LO, STACK_TOP, Sec, mask, msk, sign, sx};
use std::collections::VecDeque;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Flags {
    pub c: bool,
    pub z: bool,
    pub s: bool,
    pub o: bool,
    pub p: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// 다음 명령어를 실행할 수 있음
    Ready,
    /// 프로그램이 끝남 (exit, hlt, main 의 ret)
    Done,
    /// 실행 오류 (뒤로 가면 되살릴 수 있음)
    Fault,
}

/// 명령어 하나를 실행하기 전의 상태
pub struct Rec {
    pub r: [u32; 8],
    pub f: Flags,
    pub eip: u32,
    /// 이 명령어가 바꾼 메모리: (주소, 원래 값)
    pub mem: Vec<(u32, u8)>,
    /// 이 명령어 전까지 나온 출력 길이
    pub out: usize,
    inp: usize,
    /// call 로 호출 기록이 하나 늘었는지
    fr_push: bool,
    /// 이 명령어로 끝난(돌아간) 호출 기록들
    fr_pop: Vec<Frame>,
}

/// 호출 스택의 한 칸: call 한 번
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// call 명령어의 주소
    pub site: u32,
    /// 불린 함수의 주소
    pub target: u32,
    /// 복귀 주소 (call 다음 명령어)
    pub ret: u32,
    /// 복귀 주소가 저장된 스택 주소
    pub slot: u32,
}

pub struct Cpu {
    pub r: [u32; 8],
    pub eip: u32,
    pub f: Flags,
    pub mem: Vec<u8>,
    pub state: State,
    pub exit: i32,
    pub why: String,
    pub steps: u64,
    pub out: Vec<u8>,
    stdin: Vec<u8>,
    stdin_pos: usize,
    pub hist: VecDeque<Rec>,
    /// 지금 들어가 있는 함수 호출들 (바깥 → 안쪽)
    pub frames: Vec<Frame>,
}

type F<T> = Result<T, String>;

const EAX: usize = 0;
const ECX: usize = 1;
const EDX: usize = 2;
const EBX: usize = 3;
const ESP: usize = 4;
const EBP: usize = 5;

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        Cpu {
            r: [0; 8],
            eip: 0,
            f: Flags::default(),
            mem: vec![0; MEM_SIZE],
            state: State::Done,
            exit: 0,
            why: String::new(),
            steps: 0,
            out: Vec::new(),
            stdin: Vec::new(),
            stdin_pos: 0,
            hist: VecDeque::new(),
            frames: Vec::new(),
        }
    }

    /// 프로그램을 메모리에 올리고 레지스터를 처음 상태로 만든다
    pub fn load(&mut self, p: &Program, stdin: &str) {
        self.mem.fill(0);
        for it in &p.items {
            if let Some(b) = &it.bytes {
                self.mem[it.addr as usize..it.addr as usize + b.len()].copy_from_slice(b);
            }
        }
        self.r = [0; 8];
        // 스택 맨 위에 '주소 0' 을 넣어 둔다: main 에서 ret 하면 여기로 돌아가 끝난다
        self.r[ESP] = STACK_TOP - 4;
        self.eip = p.entry;
        self.f = Flags::default();
        self.state = State::Ready;
        self.exit = 0;
        self.why.clear();
        self.steps = 0;
        self.out.clear();
        self.hist.clear();
        self.frames.clear();
        self.stdin_pos = 0;
        self.set_stdin(stdin);
    }

    pub fn set_stdin(&mut self, s: &str) {
        let mut t = s.to_string();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        self.stdin = t.into_bytes();
        self.stdin_pos = self.stdin_pos.min(self.stdin.len());
    }

    pub fn last(&self) -> Option<&Rec> {
        self.hist.back()
    }

    // ── 레지스터 ──
    pub fn get_r(&self, n: u8, s: u8) -> u32 {
        let n = n as usize;
        match s {
            4 => self.r[n],
            2 => self.r[n] & 0xFFFF,
            _ if n < 4 => self.r[n] & 0xFF,
            _ => (self.r[n - 4] >> 8) & 0xFF,
        }
    }
    fn set_r(&mut self, n: u8, s: u8, v: u32) {
        let n = n as usize;
        match s {
            4 => self.r[n] = v,
            2 => self.r[n] = (self.r[n] & 0xFFFF_0000) | (v & 0xFFFF),
            _ if n < 4 => self.r[n] = (self.r[n] & 0xFFFF_FF00) | (v & 0xFF),
            _ => self.r[n - 4] = (self.r[n - 4] & 0xFFFF_00FF) | ((v & 0xFF) << 8),
        }
    }

    // ── 메모리 ──
    fn chk(&self, a: u32, s: u8, w: bool) -> F<()> {
        let t = if w { "쓰기" } else { "읽기" };
        if a < 0x1000 {
            return Err(format!("0x{a:08X} 번지 {t} — 0 근처(널 포인터) 주소입니다. 주소 대신 값을 넣지 않았나요?"));
        }
        if a as u64 + s as u64 > MEM_SIZE as u64 {
            return Err(format!("0x{a:08X} 번지 {t} — 메모리(64KB) 밖입니다"));
        }
        if w && a < Sec::Text.end() {
            return Err(format!("0x{a:08X} 번지는 코드 영역(.text)이라 쓸 수 없습니다"));
        }
        Ok(())
    }
    /// 오류 없이 읽기 (화면 표시용)
    pub fn peek32(&self, a: u32) -> u32 {
        (0..4).map(|i| self.mem.get((a + i) as usize).copied().unwrap_or(0) as u32) .enumerate().map(|(i, b)| b << (8 * i)).sum()
    }
    fn rd(&self, a: u32, s: u8) -> F<u32> {
        self.chk(a, s, false)?;
        Ok((0..s as u32).map(|i| (self.mem[(a + i) as usize] as u32) << (8 * i)).sum())
    }
    fn wr(&mut self, a: u32, s: u8, v: u32) -> F<()> {
        self.chk(a, s, true)?;
        for i in 0..s as u32 {
            let x = (a + i) as usize;
            if let Some(rec) = self.hist.back_mut() {
                rec.mem.push((a + i, self.mem[x]));
            }
            self.mem[x] = (v >> (8 * i)) as u8;
        }
        Ok(())
    }
    pub fn ea(&self, m: &MemOp) -> u32 {
        let b = if m.base >= 0 { self.r[m.base as usize] } else { 0 };
        let i = if m.idx >= 0 { self.r[m.idx as usize].wrapping_mul(m.sc as u32) } else { 0 };
        b.wrapping_add(i).wrapping_add(m.disp as u32)
    }
    fn rd_op(&self, o: &Op, s: u8) -> F<u32> {
        match o {
            Op::Reg { n, .. } => Ok(self.get_r(*n, s)),
            Op::Imm { v, .. } => Ok(msk(*v, s)),
            Op::Mem(m) => self.rd(self.ea(m), s),
        }
    }
    fn wr_op(&mut self, o: &Op, s: u8, v: u32) -> F<()> {
        match o {
            Op::Reg { n, .. } => {
                self.set_r(*n, s, v);
                Ok(())
            }
            Op::Mem(m) => self.wr(self.ea(m), s, v),
            Op::Imm { .. } => Err("상수에는 쓸 수 없습니다".into()),
        }
    }

    // ── 플래그 계산 ──
    fn szp(&mut self, r: u32, s: u8) {
        self.f.z = r == 0;
        self.f.s = r as u64 & sign(s) != 0;
        self.f.p = (r as u8).count_ones() % 2 == 0;
    }
    fn add(&mut self, a: u32, b: u32, s: u8, c: bool) -> u32 {
        let t = a as u64 + b as u64 + c as u64;
        let r = (t & mask(s)) as u32;
        self.f.c = t > mask(s);
        self.f.o = ((a ^ r) & (b ^ r)) as u64 & sign(s) != 0;
        self.szp(r, s);
        r
    }
    fn sub(&mut self, a: u32, b: u32, s: u8, c: bool) -> u32 {
        let t = a as i64 - b as i64 - c as i64;
        let r = msk(t, s);
        self.f.c = (a as u64) < b as u64 + c as u64;
        self.f.o = ((a ^ b) & (a ^ r)) as u64 & sign(s) != 0;
        self.szp(r, s);
        r
    }
    fn logic(&mut self, r: u32, s: u8) -> u32 {
        let r = r & mask(s) as u32;
        self.f.c = false;
        self.f.o = false;
        self.szp(r, s);
        r
    }
    pub fn cond(&self, cc: u8) -> bool {
        let f = &self.f;
        let r = match cc >> 1 {
            0 => f.o,
            1 => f.c,
            2 => f.z,
            3 => f.c || f.z,
            4 => f.s,
            5 => f.p,
            6 => f.s != f.o,
            _ => f.z || f.s != f.o,
        };
        if cc & 1 == 1 { !r } else { r }
    }

    // ── 스택 ──
    fn push(&mut self, v: u32) -> F<()> {
        let sp = self.r[ESP].wrapping_sub(4);
        if sp < STACK_LO {
            return Err("스택 오버플로 — 재귀가 끝나지 않거나 push 를 너무 많이 했습니다".into());
        }
        self.wr(sp, 4, v)?;
        self.r[ESP] = sp;
        Ok(())
    }
    fn pop(&mut self) -> F<u32> {
        let v = self.rd(self.r[ESP], 4)?;
        self.r[ESP] = self.r[ESP].wrapping_add(4);
        Ok(v)
    }

    // ── 곱셈 · 나눗셈 · 시프트 ──
    fn mul(&mut self, v: u32, s: u8, signed: bool) {
        let hi = match s {
            4 => {
                let p: i128 = if signed { sx(self.r[EAX] as i64, 4) as i128 * sx(v as i64, 4) as i128 } else { self.r[EAX] as i128 * v as i128 };
                self.r[EAX] = p as u32;
                self.r[EDX] = (p >> 32) as u32;
                if signed { p != (p as i32) as i128 } else { self.r[EDX] != 0 }
            }
            2 => {
                let x = self.r[EAX] & 0xFFFF;
                let p: i64 = if signed { sx(x as i64, 2) * sx(v as i64, 2) } else { x as i64 * v as i64 };
                self.set_r(0, 2, p as u32);
                self.set_r(2, 2, (p >> 16) as u32);
                if signed { sx(p, 2) != p } else { (p >> 16) != 0 }
            }
            _ => {
                let x = self.r[EAX] & 0xFF;
                let p: i64 = if signed { sx(x as i64, 1) * sx(v as i64, 1) } else { x as i64 * v as i64 };
                self.set_r(0, 2, p as u32);
                if signed { sx(p, 1) != p } else { (p >> 8) & 0xFF != 0 }
            }
        };
        self.f.c = hi;
        self.f.o = hi;
    }
    fn div(&mut self, v: u32, s: u8, signed: bool) -> F<()> {
        if v == 0 {
            return Err("0으로 나누었습니다 (#DE 나눗셈 오류)".into());
        }
        let hint = match (s, signed) {
            (4, true) => " — idiv 전에 cdq 로 EDX 를 부호 확장했나요?",
            (4, false) => " — div 전에 EDX 를 0 으로 만들었나요? (xor edx, edx)",
            _ => "",
        };
        let (dv, d): (i128, i128) = match s {
            4 => {
                let u = ((self.r[EDX] as u64) << 32) | self.r[EAX] as u64;
                if signed { (u as i64 as i128, sx(v as i64, 4) as i128) } else { (u as i128, v as i128) }
            }
            2 => {
                let u = ((self.r[EDX] & 0xFFFF) << 16) | (self.r[EAX] & 0xFFFF);
                if signed { (sx(u as i64, 4) as i128, sx(v as i64, 2) as i128) } else { (u as i128, v as i128) }
            }
            _ => {
                let u = self.r[EAX] & 0xFFFF;
                if signed { (sx(u as i64, 2) as i128, sx(v as i64, 1) as i128) } else { (u as i128, v as i128) }
            }
        };
        let (q, r) = (dv / d, dv % d);
        let (lo, hi) = if signed { (-(sign(s) as i128), sign(s) as i128 - 1) } else { (0, mask(s) as i128) };
        if q < lo || q > hi {
            return Err(format!("몫이 너무 커서 결과 레지스터에 들어가지 않습니다 (#DE){hint}"));
        }
        match s {
            4 => {
                self.r[EAX] = q as u32;
                self.r[EDX] = r as u32;
            }
            2 => {
                self.set_r(0, 2, q as u32);
                self.set_r(2, 2, r as u32);
            }
            _ => {
                self.set_r(0, 1, q as u32);
                self.set_r(4, 1, r as u32); // AH
            }
        }
        Ok(())
    }
    fn shift(&mut self, m: Mn, a: &Op, b: &Op, s: u8) -> F<()> {
        let bits = s as u32 * 8;
        let n = self.rd_op(b, 1)? & 31;
        if n == 0 {
            return Ok(());
        }
        let v = self.rd_op(a, s)?;
        let top = |r: u32| r as u64 & sign(s) != 0;
        let r = match m {
            Mn::Shl => {
                let r = msk(((v as u64) << n) as i64, s);
                self.f.c = n <= bits && (v >> (bits - n)) & 1 == 1;
                self.szp(r, s);
                if n == 1 {
                    self.f.o = top(r) != self.f.c;
                }
                r
            }
            Mn::Shr => {
                let r = v >> n;
                self.f.c = (v >> (n - 1)) & 1 == 1;
                self.szp(r, s);
                if n == 1 {
                    self.f.o = top(v);
                }
                r
            }
            Mn::Sar => {
                let t = sx(v as i64, s);
                let r = msk(t >> n, s);
                self.f.c = (t >> (n - 1)) & 1 == 1;
                self.szp(r, s);
                if n == 1 {
                    self.f.o = false;
                }
                r
            }
            _ => {
                let k = n % bits;
                let v64 = v as u64;
                if m == Mn::Rol {
                    let r = if k == 0 { v } else { msk(((v64 << k) | (v64 >> (bits - k))) as i64, s) };
                    self.f.c = r & 1 == 1;
                    r
                } else {
                    let r = if k == 0 { v } else { msk(((v64 >> k) | (v64 << (bits - k))) as i64, s) };
                    self.f.c = top(r);
                    r
                }
            }
        };
        self.wr_op(a, s, r)
    }

    /// int 0x80 시스템 콜
    fn sys(&mut self, k: u8) -> F<()> {
        if k != 0x80 {
            return Err(format!("int 0x{k:02X} 은(는) 지원하지 않습니다 — 시스템 콜은 int 0x80"));
        }
        let r = self.r;
        match r[EAX] {
            1 => {
                self.state = State::Done;
                self.exit = r[EBX] as i32;
                self.why = format!("exit 시스템 콜로 끝났습니다 (종료 코드 {})", self.exit);
            }
            3 => {
                if r[EBX] != 0 {
                    return Err("read 는 표준 입력(ebx = 0)만 지원합니다".into());
                }
                let n = (r[EDX] as usize).min(self.stdin.len() - self.stdin_pos);
                for i in 0..n {
                    let b = self.stdin[self.stdin_pos];
                    self.wr(r[ECX].wrapping_add(i as u32), 1, b as u32)?;
                    self.stdin_pos += 1;
                }
                self.r[EAX] = n as u32;
            }
            4 => {
                if r[EBX] != 1 && r[EBX] != 2 {
                    return Err(format!("write 의 ebx 는 1(표준 출력)이나 2(표준 오류)여야 합니다 (지금 {})", r[EBX]));
                }
                if r[EDX] > 4096 {
                    return Err(format!("한 번에 너무 많이 출력합니다 (edx = {}) — edx 에 길이를 넣었나요?", r[EDX]));
                }
                for i in 0..r[EDX] {
                    let b = self.rd(r[ECX].wrapping_add(i), 1)?;
                    self.out.push(b as u8);
                }
                self.r[EAX] = r[EDX];
            }
            100 => self.out.extend(format!("{}\n", r[EBX] as i32).bytes()),
            101 => self.out.extend(format!("0x{:08X}\n", r[EBX]).bytes()),
            n => {
                return Err(format!("지원하지 않는 시스템 콜 eax = {n} (1 exit · 3 read · 4 write · 100 정수 출력 · 101 16진수 출력)"));
            }
        }
        Ok(())
    }

    fn exec(&mut self, ins: &crate::asm::Ins) -> F<()> {
        let o = &ins.ops;
        let s = ins.sz;
        let mut nip = self.eip.wrapping_add(ins.len);
        let a = o.first();
        let b = o.get(1);
        let av = |c: &Cpu| c.rd_op(a.unwrap(), s);
        let bv = |c: &Cpu| c.rd_op(b.unwrap(), s);
        match ins.m {
            Mn::Mov => {
                let v = bv(self)?;
                self.wr_op(a.unwrap(), s, v)?
            }
            Mn::Movzx | Mn::Movsx => {
                let (a, b) = (a.unwrap(), b.unwrap());
                let bs = match b {
                    Op::Reg { s, .. } => *s,
                    Op::Mem(m) => m.s,
                    _ => 1,
                };
                let v = self.rd_op(b, bs)?;
                let v = if ins.m == Mn::Movsx { msk(sx(v as i64, bs), s) } else { v };
                self.wr_op(a, s, v)?
            }
            Mn::Lea => {
                let Some(Op::Mem(m)) = b else { unreachable!() };
                let v = self.ea(m);
                self.wr_op(a.unwrap(), s, v)?
            }
            Mn::Add | Mn::Adc | Mn::Sub | Mn::Sbb | Mn::Cmp => {
                let (x, y) = (av(self)?, bv(self)?);
                let c = self.f.c && matches!(ins.m, Mn::Adc | Mn::Sbb);
                let r = if matches!(ins.m, Mn::Add | Mn::Adc) { self.add(x, y, s, c) } else { self.sub(x, y, s, c) };
                if ins.m != Mn::Cmp {
                    self.wr_op(a.unwrap(), s, r)?
                }
            }
            Mn::And | Mn::Or | Mn::Xor | Mn::Test => {
                let (x, y) = (av(self)?, bv(self)?);
                let r = match ins.m {
                    Mn::Or => x | y,
                    Mn::Xor => x ^ y,
                    _ => x & y,
                };
                let r = self.logic(r, s);
                if ins.m != Mn::Test {
                    self.wr_op(a.unwrap(), s, r)?
                }
            }
            Mn::Xchg => {
                let (x, y) = (av(self)?, bv(self)?);
                self.wr_op(a.unwrap(), s, y)?;
                self.wr_op(b.unwrap(), s, x)?
            }
            Mn::Inc | Mn::Dec => {
                let (x, c) = (av(self)?, self.f.c);
                let r = if ins.m == Mn::Inc { self.add(x, 1, s, false) } else { self.sub(x, 1, s, false) };
                self.f.c = c; // inc/dec 는 CF 를 건드리지 않는다
                self.wr_op(a.unwrap(), s, r)?
            }
            Mn::Neg => {
                let x = av(self)?;
                let r = self.sub(0, x, s, false);
                self.f.c = x != 0;
                self.wr_op(a.unwrap(), s, r)?
            }
            Mn::Not => {
                let x = av(self)?;
                self.wr_op(a.unwrap(), s, !x & mask(s) as u32)?
            }
            Mn::Mul | Mn::Imul1 => {
                let x = av(self)?;
                self.mul(x, s, ins.m == Mn::Imul1)
            }
            Mn::Imul => {
                let x = sx(self.rd_op(&o[1], s)? as i64, s) as i128;
                let y = match o.get(2) {
                    Some(Op::Imm { v, .. }) => sx(*v, s) as i128,
                    _ => sx(av(self)? as i64, s) as i128,
                };
                let p = x * y;
                let lo = msk(p as i64, s);
                let ov = sx(lo as i64, s) as i128 != p;
                self.wr_op(a.unwrap(), s, lo)?;
                self.f.c = ov;
                self.f.o = ov;
            }
            Mn::Div | Mn::Idiv => {
                let x = av(self)?;
                self.div(x, s, ins.m == Mn::Idiv)?
            }
            Mn::Shl | Mn::Shr | Mn::Sar | Mn::Rol | Mn::Ror => self.shift(ins.m, a.unwrap(), b.unwrap(), s)?,
            Mn::Push => {
                let v = self.rd_op(a.unwrap(), 4)?;
                self.push(v)?
            }
            Mn::Pop => {
                let v = self.pop()?;
                self.wr_op(a.unwrap(), 4, v)?
            }
            Mn::Jmp => nip = self.rd_op(a.unwrap(), 4)?,
            Mn::Jcc => {
                if self.cond(ins.cc) {
                    nip = self.rd_op(a.unwrap(), 4)?
                }
            }
            Mn::Setcc => {
                let v = self.cond(ins.cc) as u32;
                self.wr_op(a.unwrap(), 1, v)?
            }
            Mn::Loop | Mn::Loope | Mn::Loopne => {
                self.r[ECX] = self.r[ECX].wrapping_sub(1);
                let extra = match ins.m {
                    Mn::Loope => self.f.z,
                    Mn::Loopne => !self.f.z,
                    _ => true,
                };
                if self.r[ECX] != 0 && extra {
                    nip = self.rd_op(a.unwrap(), 4)?
                }
            }
            Mn::Call => {
                let t = self.rd_op(a.unwrap(), 4)?;
                self.push(nip)?;
                self.frames.push(Frame { site: self.eip, target: t, ret: nip, slot: self.r[ESP] });
                if let Some(rec) = self.hist.back_mut() {
                    rec.fr_push = true;
                }
                nip = t;
            }
            Mn::Ret => {
                nip = self.pop()?;
                if let Some(Op::Imm { v, .. }) = a {
                    self.r[ESP] = self.r[ESP].wrapping_add(msk(*v, 2));
                }
            }
            Mn::Leave => {
                self.r[ESP] = self.r[EBP];
                self.r[EBP] = self.pop()?;
            }
            Mn::Cdq => self.r[EDX] = if self.r[EAX] & 0x8000_0000 != 0 { 0xFFFF_FFFF } else { 0 },
            Mn::Nop => {}
            Mn::Clc => self.f.c = false,
            Mn::Stc => self.f.c = true,
            Mn::Cmc => self.f.c = !self.f.c,
            Mn::Hlt => {
                self.state = State::Done;
                self.exit = 0;
                self.why = "hlt 명령으로 멈췄습니다".into();
            }
            Mn::Int => {
                let Some(Op::Imm { v, .. }) = a else { unreachable!() };
                self.sys(*v as u8)?
            }
        }
        self.eip = nip;
        self.steps += 1;
        if ins.m == Mn::Ret && nip == 0 && self.state == State::Ready {
            self.state = State::Done;
            self.exit = self.r[EAX] as i32;
            self.why = format!("ret 으로 프로그램이 끝났습니다 (반환값 EAX = {})", self.exit);
        }
        Ok(())
    }

    /// 명령어 하나 실행. 계속 실행할 수 있으면 true
    pub fn step(&mut self, p: &Program) -> bool {
        if self.state != State::Ready {
            return false;
        }
        let Some(ins) = p.at.get(&self.eip) else {
            self.state = State::Fault;
            self.why = format!("EIP = 0x{:08X} 에는 명령어가 없습니다 — 데이터나 명령어 중간으로 점프했나요?", self.eip);
            return false;
        };
        self.hist.push_back(Rec {
            r: self.r,
            f: self.f,
            eip: self.eip,
            mem: Vec::new(),
            out: self.out.len(),
            inp: self.stdin_pos,
            fr_push: false,
            fr_pop: Vec::new(),
        });
        if self.hist.len() > 6000 {
            self.hist.drain(..1000);
        }
        if let Err(e) = self.exec(ins) {
            self.state = State::Fault;
            self.why = e;
        }
        // 스택이 복귀 주소 칸 위로 줄어들었으면 그 호출은 끝난 것
        let sp = self.r[ESP];
        while let Some(&f) = self.frames.last()
            && f.slot < sp
        {
            self.frames.pop();
            if let Some(rec) = self.hist.back_mut() {
                rec.fr_pop.push(f);
            }
        }
        self.state == State::Ready
    }

    /// 방금 실행한 명령어를 되돌린다
    pub fn back(&mut self) -> bool {
        let Some(r) = self.hist.pop_back() else { return false };
        self.r = r.r;
        self.f = r.f;
        self.eip = r.eip;
        for (a, v) in r.mem.iter().rev() {
            self.mem[*a as usize] = *v;
        }
        self.out.truncate(r.out);
        self.stdin_pos = r.inp;
        for f in r.fr_pop.iter().rev() {
            self.frames.push(*f);
        }
        if r.fr_push {
            self.frames.pop();
        }
        self.state = State::Ready;
        self.exit = 0;
        self.why.clear();
        self.steps = self.steps.saturating_sub(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::assemble;
    use crate::examples::EXAMPLES;

    fn run(src: &str, stdin: &str) -> (Cpu, String) {
        let p = assemble(src).unwrap_or_else(|e| panic!("{e:?}"));
        let mut c = Cpu::new();
        c.load(&p, stdin);
        for _ in 0..100_000 {
            if !c.step(&p) {
                break;
            }
        }
        let out = String::from_utf8_lossy(&c.out).into_owned();
        (c, out)
    }

    #[test]
    fn examples_run() {
        let want = ["Hello, 어셈블리!\n", "55\n", "120\n", "42\n", "HELLO, ASM WORLD!\n", "", "안녕하세요, 철수\n"];
        for (i, ex) in EXAMPLES.iter().enumerate() {
            let (c, out) = run(ex.code, "철수");
            assert_eq!(c.state, State::Done, "예제 {i}: {}", c.why);
            assert_eq!(out, want[i], "예제 {i}");
        }
    }

    #[test]
    fn flags_example() {
        let (c, _) = run(EXAMPLES[5].code, "");
        assert_eq!(c.r[EBX] & 0xFF, 1); // setl
        assert_eq!(c.r[ECX] & 0xFF, 0); // setb
        assert_eq!(c.r[EDX], 56);
        assert_eq!(c.r[EAX], 0xFFFF_FFFF);
    }

    #[test]
    fn faults_and_back() {
        let p = assemble("section .text\n_start:\n mov ebx, 0\n mov eax, [ebx]\n hlt\n").unwrap();
        let mut c = Cpu::new();
        c.load(&p, "");
        assert!(c.step(&p));
        assert!(!c.step(&p));
        assert_eq!(c.state, State::Fault);
        assert!(c.why.contains("널 포인터"));
        assert!(c.back());
        assert_eq!(c.state, State::Ready);
        let (c, _) = run("section .text\n_start:\n mov eax, 10\n mov edx, 5\n mov ecx, 2\n div ecx\n", "");
        assert!(c.why.contains("EDX"), "{}", c.why);
    }

    #[test]
    fn mul_div_signed() {
        let (c, out) = run(
            "section .text\n_start:\n mov eax, -7\n cdq\n mov ecx, 2\n idiv ecx\n mov ebx, eax\n mov eax, 100\n int 0x80\n mov ebx, edx\n mov eax, 100\n int 0x80\n mov eax, 0x10000\n mov ecx, 0x10000\n mul ecx\n mov ebx, edx\n mov eax, 100\n int 0x80\n hlt\n",
            "",
        );
        assert_eq!(c.state, State::Done);
        assert_eq!(out, "-3\n-1\n1\n");
    }

    #[test]
    fn call_frames() {
        let p = assemble("section .text
_start:
 call f
 hlt
f:
 call g
 ret
g:
 ret
").unwrap();
        let mut c = Cpu::new();
        c.load(&p, "");
        let depth: Vec<usize> = (0..6)
            .map(|_| {
                c.step(&p);
                c.frames.len()
            })
            .collect();
        assert_eq!(depth, [1, 2, 1, 0, 0, 0]);
        for want in [0, 1, 2, 1] {
            c.back();
            assert_eq!(c.frames.len(), want);
        }
        assert_eq!(c.frames[0].ret, p.entry + 5);
    }

    #[test]
    fn main_ret_ends() {
        let (c, _) = run("section .text\nmain:\n mov eax, 7\n ret\n", "");
        assert_eq!(c.state, State::Done);
        assert_eq!(c.exit, 7);
    }
}
