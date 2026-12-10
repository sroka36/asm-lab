//! 실행 기록을 텍스트·CSV 파일 내용으로 바꾸기

use crate::asm::R32;
use crate::cpu::Flags;

/// 실행한 명령어 하나
pub struct Row {
    pub step: u64,
    pub addr: u32,
    /// 소스 줄 번호 (1부터)
    pub line: Option<usize>,
    pub ins: String,
    /// "바뀐 것" 칸의 글자
    pub effect: String,
    /// 실행한 뒤의 레지스터와 플래그
    pub r: [u32; 8],
    pub f: Flags,
}

/// 화면 폭: 한글처럼 넓은 글자는 두 칸
fn width(s: &str) -> usize {
    s.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum()
}

fn pad(s: &str, w: usize) -> String {
    format!("{s}{}", " ".repeat(w.saturating_sub(width(s))))
}

/// 사람이 읽는 표
pub fn text(name: &str, rows: &[Row]) -> String {
    let mut o = format!("ASM LAB 실행 기록\r\n파일: {name}\r\n");
    if let (Some(a), Some(b)) = (rows.first(), rows.last()) {
        o += &format!("단계: {} ~ {} ({}개)\r\n", a.step, b.step, rows.len());
        if a.step > 1 {
            o += &format!("앞의 {}단계는 앱이 오래된 기록을 버려서 없습니다.\r\n", a.step - 1);
        }
    }
    let wi = rows.iter().map(|r| width(&r.ins)).max().unwrap_or(0).clamp(6, 40) + 2;
    let mut line = |a: &str, b: &str, c: &str, d: &str, e: &str| {
        o += format!("{}{}{}{}{e}", pad(a, 8), pad(b, 12), pad(c, 6), pad(d, wi)).trim_end();
        o += "\r\n";
    };
    line("", "", "", "", "");
    line("단계", "주소", "줄", "명령어", "바뀐 것");
    for r in rows {
        let ln = r.line.map(|l| l.to_string()).unwrap_or_default();
        line(&r.step.to_string(), &format!("0x{:08X}", r.addr), &ln, &r.ins, &r.effect);
    }
    o
}

/// 쉼표·따옴표·줄바꿈이 든 칸은 따옴표로 감싼다
fn cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// 엑셀에서 여는 표. 실행한 뒤의 레지스터와 플래그 값도 칸마다 넣는다.
pub fn csv(rows: &[Row]) -> String {
    // 맨 앞의 BOM 이 있어야 엑셀이 한글을 UTF-8 로 읽는다
    let mut o = String::from("\u{feff}단계,주소,줄,명령어,바뀐 것");
    for n in R32 {
        o += &format!(",{}", n.to_uppercase());
    }
    o += ",ZF,SF,CF,OF,PF\r\n";
    for r in rows {
        // 0x 를 붙여서 엑셀이 1E10 같은 주소를 숫자로 바꾸지 않게 한다
        o += &format!("{},0x{:08X},{},{},{}", r.step, r.addr, r.line.map(|l| l.to_string()).unwrap_or_default(), cell(&r.ins), cell(&r.effect));
        for v in r.r {
            o += &format!(",0x{v:08X}");
        }
        for b in [r.f.z, r.f.s, r.f.c, r.f.o, r.f.p] {
            o += if b { ",1" } else { ",0" };
        }
        o += "\r\n";
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(step: u64, ins: &str) -> Row {
        Row { step, addr: 0x1E10, line: Some(3), ins: ins.into(), effect: "EAX 0→5".into(), r: [5, 0, 0, 0, 0xFFFC, 0, 0, 0], f: Flags { z: true, ..Default::default() } }
    }

    #[test]
    fn csv_quotes_and_columns() {
        let s = csv(&[row(1, "mov eax, 5"), row(2, "db \"a\"")]);
        let l: Vec<&str> = s.split("\r\n").collect();
        assert!(l[0].starts_with("\u{feff}단계,주소"));
        assert_eq!(l[1], "1,0x00001E10,3,\"mov eax, 5\",EAX 0→5,0x00000005,0x00000000,0x00000000,0x00000000,0x0000FFFC,0x00000000,0x00000000,0x00000000,1,0,0,0,0");
        assert!(l[2].contains("\"db \"\"a\"\"\""));
        assert_eq!(l[0].split(',').count(), 18);
    }

    #[test]
    fn text_tells_dropped_steps() {
        assert!(!text("a.asm", &[row(1, "nop")]).contains("버려서"));
        let s = text("a.asm", &[row(1001, "nop"), row(1002, "nop")]);
        assert!(s.contains("단계: 1001 ~ 1002 (2개)"));
        assert!(s.contains("앞의 1000단계는"));
    }
}
