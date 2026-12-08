//! 예제 프로그램과 명령어 도움말

pub struct Example {
    pub name: &'static str,
    pub code: &'static str,
}

pub const EXAMPLES: &[Example] = &[
    Example {
        name: "1. Hello, World — 문자열 출력",
        code: r#"; 1. Hello, World — 시스템 콜로 문자열 출력하기
; int 0x80 : eax = 시스템 콜 번호, ebx / ecx / edx = 인자

section .data
msg     db "Hello, 어셈블리!", 10   ; 10 = 줄바꿈 문자
len     equ $ - msg                 ; $ = 지금 주소 → 문자열 바이트 수

section .text
global _start
_start:
    mov eax, 4          ; 4 = write
    mov ebx, 1          ; 1 = 표준 출력(화면)
    mov ecx, msg        ; 출력할 메모리 주소
    mov edx, len        ; 바이트 수 (한글은 한 글자에 3바이트!)
    int 0x80

    mov eax, 1          ; 1 = exit
    mov ebx, 0          ; 종료 코드 0
    int 0x80
"#,
    },
    Example {
        name: "2. 반복문 — 1부터 10까지 합",
        code: r#"; 2. 반복문 — 1부터 10까지 더하기
; cmp 가 플래그를 바꾸고, jle 가 그 플래그를 보고 점프합니다.

section .text
_start:
    mov ecx, 1          ; i = 1
    xor eax, eax        ; sum = 0  (자기 자신과 xor 하면 0)
.loop:
    add eax, ecx        ; sum += i
    inc ecx             ; i++
    cmp ecx, 10         ; ecx - 10 을 계산해서 플래그만 바꿈
    jle .loop           ; i <= 10 이면 다시

    mov ebx, eax        ; 출력할 값
    mov eax, 100        ; 100 = 정수 출력 (학습용 확장)
    int 0x80

    mov eax, 1
    xor ebx, ebx
    int 0x80
"#,
    },
    Example {
        name: "3. 함수와 스택 — 재귀 팩토리얼",
        code: r#"; 3. 함수 호출과 스택 — 재귀로 5! 계산
; call 은 복귀 주소를 스택에 push 하고 점프, ret 은 그 주소를 pop 해서 돌아갑니다.
; 오른쪽 '스택' 패널에서 인자 [ebp+8] 과 복귀 주소를 찾아보세요.

section .text
_start:
    push 5              ; 인자 n = 5
    call fact           ; eax = fact(5)
    add esp, 4          ; 인자 4바이트 정리

    mov ebx, eax
    mov eax, 100        ; 정수 출력
    int 0x80
    mov eax, 1
    xor ebx, ebx
    int 0x80

; int fact(int n)
fact:
    push ebp            ; 호출한 쪽의 ebp 저장
    mov ebp, esp        ; 이 함수의 기준점
    mov eax, [ebp+8]    ; eax = n  ([ebp+4] 는 복귀 주소)
    cmp eax, 1
    jg .recurse
    mov eax, 1          ; n <= 1 이면 1 반환
    jmp .done
.recurse:
    dec eax
    push eax            ; fact(n - 1)
    call fact
    add esp, 4
    imul eax, [ebp+8]   ; eax = fact(n - 1) * n
.done:
    pop ebp
    ret
"#,
    },
    Example {
        name: "4. 배열 — 가장 큰 값 찾기",
        code: r#"; 4. 배열과 주소 지정 — 가장 큰 값 찾기
; [arr + ecx*4] : dword 는 4바이트라서 인덱스에 4를 곱합니다.

section .data
arr     dd 17, -4, 42, 8, 23, 15
count   equ ($ - arr) / 4       ; 원소 개수 = 바이트 수 / 4

section .text
_start:
    mov eax, [arr]              ; max = arr[0]
    mov ecx, 1                  ; i = 1
.next:
    cmp ecx, count
    jge .print
    mov edx, [arr + ecx*4]      ; edx = arr[i]
    cmp edx, eax
    jle .skip                   ; 부호 있는 비교라 음수도 올바름
    mov eax, edx                ; 더 크면 max 갱신
.skip:
    inc ecx
    jmp .next
.print:
    mov ebx, eax
    mov eax, 100
    int 0x80
    mov eax, 1
    xor ebx, ebx
    int 0x80
"#,
    },
    Example {
        name: "5. 바이트 — 소문자를 대문자로",
        code: r#"; 5. 바이트 다루기 — 소문자를 대문자로
; 'a'(0x61) ~ 'z'(0x7A) 에서 0x20 을 빼면 대문자가 됩니다.
; 메모리 패널(.data)에서 글자가 하나씩 바뀌는 걸 보세요.

section .data
text    db "hello, asm world!", 10
len     equ $ - text

section .text
_start:
    mov esi, text           ; esi = 문자열 시작 주소
    mov ecx, len            ; 남은 글자 수
.loop:
    movzx eax, byte [esi]   ; 1바이트 읽어서 eax 에 (나머지는 0)
    cmp al, 'a'
    jb .keep                ; 'a' 보다 작으면 그대로 (부호 없는 비교)
    cmp al, 'z'
    ja .keep
    sub al, 0x20            ; 대문자로
    mov [esi], al           ; 메모리에 다시 쓰기
.keep:
    inc esi
    loop .loop              ; ecx-- 하고, 0 이 아니면 반복

    mov eax, 4
    mov ebx, 1
    mov ecx, text
    mov edx, len
    int 0x80
    mov eax, 1
    xor ebx, ebx
    int 0x80
"#,
    },
    Example {
        name: "6. 플래그 실험 — CF·OF·ZF·SF",
        code: r#"; 6. 플래그 실험 — 한 단계(F11)씩 실행하며 플래그를 보세요

section .text
_start:
    mov al, 0xFF
    add al, 1        ; 255 + 1 = 256 → AL = 0. CF = 1 (부호 없는 넘침), ZF = 1
    mov al, 0x7F
    add al, 1        ; 127 + 1 → -128. OF = 1 (부호 있는 넘침), SF = 1
    mov eax, 3
    cmp eax, 5       ; 3 - 5 < 0 → SF = 1, CF = 1
    mov eax, -1      ; 0xFFFFFFFF
    cmp eax, 1
    setl bl          ; 부호 있게 보면 -1 < 1  → bl = 1
    setb cl          ; 부호 없이 보면 4294967295 > 1 → cl = 0
    mov edx, 7
    shl edx, 3       ; 7 × 8 = 56 (왼쪽 시프트 = 2의 거듭제곱 곱하기)
    sar eax, 1       ; -1 >> 1 = -1 (산술 시프트는 부호 유지)
    hlt
"#,
    },
    Example {
        name: "7. 입력 — 이름 읽어서 인사하기",
        code: r#"; 7. read 시스템 콜 — 아래 '표준 입력' 칸에 이름을 적고 실행하세요

section .data
hi      db "안녕하세요, "
hilen   equ $ - hi

section .bss
name    resb 32             ; 입력받을 공간 32바이트

section .text
_start:
    mov eax, 3              ; 3 = read
    mov ebx, 0              ; 0 = 표준 입력
    mov ecx, name
    mov edx, 32
    int 0x80                ; eax = 읽은 바이트 수
    mov esi, eax            ; 길이 보관

    mov eax, 4
    mov ebx, 1
    mov ecx, hi
    mov edx, hilen
    int 0x80

    mov eax, 4
    mov ebx, 1
    mov ecx, name
    mov edx, esi            ; 읽은 만큼만 출력
    int 0x80

    mov eax, 1
    xor ebx, ebx
    int 0x80
"#,
    },
];

/// (명령어, 설명, 예)
pub const HELP: &[(&str, &str, &str)] = &[
    ("mov a, b", "b 의 값을 a 에 복사", "mov eax, [x]"),
    ("add / sub", "더하기 / 빼기 (플래그 바뀜)", "add eax, ebx"),
    ("adc / sbb", "캐리까지 더하기 / 빼기", "adc edx, 0"),
    ("inc / dec", "1 늘리기 / 줄이기 (CF 는 그대로)", "inc ecx"),
    ("neg / not", "부호 바꾸기(2의 보수) / 비트 뒤집기", "neg eax"),
    ("mul / imul", "부호 없는 / 있는 곱셈. 피연산자 1개면 EDX:EAX = EAX × 값", "imul eax, ebx, 10"),
    ("div / idiv", "EDX:EAX ÷ 값 → 몫 EAX, 나머지 EDX", "xor edx, edx / div ecx"),
    ("cdq", "EAX 의 부호를 EDX 전체로 복사 (idiv 준비)", "cdq"),
    ("and / or / xor", "비트 연산 (CF = OF = 0)", "and al, 0x0F"),
    ("shl / shr / sar", "왼쪽 / 논리 오른쪽 / 산술 오른쪽 시프트", "shl eax, 2"),
    ("rol / ror", "비트 회전", "rol al, 4"),
    ("cmp a, b", "a − b 를 계산하고 결과는 버림 (플래그만)", "cmp eax, 10"),
    ("test a, b", "a AND b 를 계산하고 결과는 버림", "test eax, eax"),
    ("jmp 라벨", "무조건 점프", "jmp .loop"),
    ("je / jne", "같으면 / 다르면 (= jz / jnz, ZF)", "je done"),
    ("jl jle jg jge", "부호 있는 비교 결과로 점프 (less / greater)", "jl minus"),
    ("jb jbe ja jae", "부호 없는 비교 결과로 점프 (below / above)", "jb small"),
    ("js jc jo …", "부호·캐리·오버플로 플래그 하나로 점프", "jo overflow"),
    ("loop 라벨", "ECX 를 1 줄이고, 0 이 아니면 점프", "loop .again"),
    ("setcc r8", "조건이 참이면 1, 거짓이면 0 (sete, setl …)", "setg al"),
    ("push / pop", "스택에 4바이트 넣기 / 꺼내기 (ESP −4 / +4)", "push ebp"),
    ("call / ret", "복귀 주소 push 후 점프 / pop 해서 돌아가기", "call func"),
    ("leave", "mov esp, ebp 와 pop ebp 를 한 번에", "leave"),
    ("lea r, [식]", "주소 계산 결과만 넣기 (메모리는 안 읽음)", "lea eax, [ebx+ecx*4]"),
    ("movzx / movsx", "작은 값을 0 / 부호로 늘려서 복사", "movzx eax, byte [esi]"),
    ("xchg a, b", "두 값 바꾸기", "xchg eax, ebx"),
    ("nop / hlt", "아무것도 안 함 / 실행 멈춤", "hlt"),
    ("clc / stc / cmc", "CF 를 0 / 1 / 반대로", "stc"),
    ("int 0x80", "시스템 콜 (위 표)", "int 0x80"),
];
