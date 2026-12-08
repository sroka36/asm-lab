//! 편집기에서 단어에 마우스를 올리거나 자동완성할 때 보여 주는 짧은 설명.

use crate::asm;
use crate::examples::HELP;

/// 설명 하나: 제목(문법), 뜻, 예
pub struct Desc {
    pub title: String,
    pub body: String,
    pub example: String,
}

const REG_ROLE: [&str; 8] = [
    "누산기 · 계산 결과와 함수의 반환값",
    "카운터 · loop 가 1씩 줄이며 사용",
    "데이터 · 곱셈/나눗셈 결과의 위쪽 절반, 나머지",
    "베이스 · 범용 (시스템 콜에서는 첫 번째 인자)",
    "스택 꼭대기 주소 · push/pop/call/ret 이 바꿈",
    "현재 함수의 스택 기준점 · [ebp+8] 이 첫 번째 인자",
    "원본 인덱스 · 범용",
    "대상 인덱스 · 범용",
];

const DIR_HELP: &[(&str, &str, &str)] = &[
    ("db", "1바이트씩 값을 넣습니다. 문자열은 UTF-8 바이트로 들어갑니다", "msg db \"Hi\", 10, 0"),
    ("dw", "2바이트(word)씩 값을 넣습니다", "w dw 1000"),
    ("dd", "4바이트(dword)씩 값을 넣습니다", "arr dd 1, 2, 3"),
    ("resb", ".bss 에 1바이트 단위로 공간만 예약합니다 (값은 0)", "buf resb 64"),
    ("resw", ".bss 에 2바이트 단위로 공간만 예약합니다", "tmp resw 4"),
    ("resd", ".bss 에 4바이트 단위로 공간만 예약합니다", "nums resd 10"),
    ("equ", "이름 붙은 상수. 메모리를 차지하지 않습니다", "len equ $ - msg"),
    ("times", "뒤의 내용을 여러 번 반복해서 넣습니다", "times 8 db 0"),
    ("section", "이어지는 내용을 넣을 영역 (.text 코드 · .data 데이터 · .bss 빈 공간)", "section .data"),
    ("segment", "section 과 같습니다", "segment .text"),
    ("global", "다른 파일에 이름을 알립니다 (여기서는 표시만)", "global _start"),
    ("extern", "다른 파일의 이름을 씁니다 (여기서는 무시)", "extern printf"),
    ("bits", "명령어 크기 모드 (여기서는 늘 32비트)", "bits 32"),
    ("align", "주소를 이 배수로 맞춥니다", "align 4"),
    ("byte", "메모리 크기 1바이트로 밝힙니다", "mov byte [x], 1"),
    ("word", "메모리 크기 2바이트로 밝힙니다", "mov word [x], 1"),
    ("dword", "메모리 크기 4바이트로 밝힙니다", "mov dword [x], 1"),
];

/// 조건 코드(0~15)의 뜻
pub fn cond_desc(cc: u8) -> &'static str {
    [
        "오버플로가 났으면 (OF = 1)",
        "오버플로가 안 났으면 (OF = 0)",
        "부호 없이 작으면 · 캐리가 있으면 (CF = 1)",
        "부호 없이 크거나 같으면 (CF = 0)",
        "같으면 · 결과가 0 이면 (ZF = 1)",
        "다르면 · 결과가 0 이 아니면 (ZF = 0)",
        "부호 없이 작거나 같으면 (CF = 1 또는 ZF = 1)",
        "부호 없이 크면 (CF = 0 그리고 ZF = 0)",
        "결과가 음수면 (SF = 1)",
        "결과가 음수가 아니면 (SF = 0)",
        "패리티가 짝수면 (PF = 1)",
        "패리티가 홀수면 (PF = 0)",
        "부호 있게 작으면 (SF ≠ OF)",
        "부호 있게 크거나 같으면 (SF = OF)",
        "부호 있게 작거나 같으면 (ZF = 1 또는 SF ≠ OF)",
        "부호 있게 크면 (ZF = 0 그리고 SF = OF)",
    ][cc as usize & 15]
}

fn d(title: impl Into<String>, body: impl Into<String>, example: impl Into<String>) -> Option<Desc> {
    Some(Desc { title: title.into(), body: body.into(), example: example.into() })
}

/// 단어 하나의 설명 (명령어, 레지스터, 지시어)
pub fn describe(word: &str) -> Option<Desc> {
    let w = word.to_ascii_lowercase();
    if let Some((n, s)) = asm::reg(&w) {
        let n = n as usize;
        return match s {
            4 => d(format!("{} · 32비트 레지스터", w.to_uppercase()), REG_ROLE[n], ""),
            2 => d(format!("{} · 16비트", w.to_uppercase()), format!("{} 의 아래 16비트", asm::R32[n].to_uppercase()), ""),
            _ if n < 4 => d(format!("{} · 8비트", w.to_uppercase()), format!("{} 의 맨 아래 8비트 (비트 0~7)", asm::R32[n].to_uppercase()), ""),
            _ => d(format!("{} · 8비트", w.to_uppercase()), format!("{} 의 비트 8~15 ({} 의 위쪽 바이트)", asm::R32[n - 4].to_uppercase(), asm::R16[n - 4].to_uppercase()), ""),
        };
    }
    if let Some(&(a, b, c)) = DIR_HELP.iter().find(|r| r.0 == w) {
        return d(a, b, c);
    }
    if !asm::is_mn(&w) {
        return None;
    }
    // 도움말 표의 첫 칸("add / sub", "jl jle jg jge")에 이 단어가 있으면 그 줄을 쓴다
    let row = HELP.iter().find(|r| r.0.split(|c: char| c == ' ' || c == '/' || c == ',').any(|t| t == w));
    if let Some(&(a, b, c)) = row {
        let mut body = b.to_string();
        if let Some(cc) = w.strip_prefix('j').and_then(asm::cc_of) {
            body = format!("{} 점프합니다 — {body}", cond_desc(cc));
        }
        return d(a, body, c);
    }
    if let Some(cc) = w.strip_prefix('j').and_then(asm::cc_of) {
        return d(format!("{w} 라벨"), format!("{} 라벨로 점프합니다. 보통 바로 앞의 cmp/test 결과로 판단합니다", cond_desc(cc)), format!("cmp eax, ebx / {w} .next"));
    }
    if let Some(cc) = w.strip_prefix("set").and_then(asm::cc_of) {
        return d(format!("{w} r8"), format!("{} 8비트 칸에 1, 아니면 0 을 넣습니다", cond_desc(cc)), format!("{w} al"));
    }
    match w.as_str() {
        "sal" => d("sal", "shl 과 같습니다 (왼쪽 시프트)", "sal eax, 1"),
        "loope" | "loopz" => d(format!("{w} 라벨"), "ECX 를 1 줄이고, ECX ≠ 0 이고 ZF = 1 이면 점프", ""),
        "loopne" | "loopnz" => d(format!("{w} 라벨"), "ECX 를 1 줄이고, ECX ≠ 0 이고 ZF = 0 이면 점프", ""),
        _ => d(w.clone(), "명령어", ""),
    }
}

/// 짧은 한 줄 설명 (자동완성 목록용)
pub fn short(word: &str) -> String {
    describe(word).map(|d| d.body.split(['.', '(', '—']).next().unwrap_or("").trim().to_string()).unwrap_or_default()
}
