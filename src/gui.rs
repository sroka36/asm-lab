//! 화면: 왼쪽은 소스 편집기·기계어 목록·도움말과 출력, 오른쪽은 레지스터·메모리·스택.

use crate::app_icon;
use crate::asm::{self, AsmError, Program, R8, R16, R32, STACK_LO, STACK_TOP, Sec};
use crate::hints;
use crate::cpu::{Cpu, State};
use crate::examples::{EXAMPLES, HELP};
use crate::icons::{self, Icon};
use crate::trace_export;
use crate::workspace;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Key, Margin, Modifiers, Rect, Response, RichText, Sense, Shape, Stroke, TextFormat, Theme,
    pos2,
    text::{CCursor, CCursorRange, LayoutJob},
    vec2,
};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const APP_NAME: &str = "ASM LAB";

const LIMIT: u64 = 20_000_000;
/// (이름, 명령어 사이 간격 초, 한 번에 실행할 개수 — 0 이면 시간이 허락하는 만큼)
const SPEEDS: [(&str, f64, u32); 4] = [("느리게", 0.6, 1), ("보통", 0.15, 1), ("빠르게", 0.0, 15), ("최대", 0.0, 0)];
const ROLE: [&str; 8] = [
    "누산기 · 계산 결과와 반환값",
    "카운터 · loop 가 사용",
    "데이터 · 곱셈/나눗셈의 상위 절반",
    "베이스 · 범용",
    "스택 꼭대기 주소",
    "현재 함수의 스택 기준점",
    "원본 인덱스 · 범용",
    "대상 인덱스 · 범용",
];

pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            .with_icon(icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "asm-lab",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            cc.egui_ctx.all_styles_mut(|s| {
                use egui::TextStyle::*;
                s.text_styles.insert(Body, FontId::proportional(14.0));
                s.text_styles.insert(Button, FontId::proportional(14.0));
                s.text_styles.insert(Small, FontId::proportional(12.0));
                s.text_styles.insert(Monospace, FontId::monospace(13.5));
                s.text_styles.insert(Heading, FontId::proportional(20.0));
                s.spacing.button_padding = vec2(7.0, 2.0);
                s.spacing.item_spacing = vec2(6.0, 4.0);
            });
            for theme in [Theme::Light, Theme::Dark] {
                cc.egui_ctx.style_mut_of(theme, |s| restyle(&mut s.visuals, pal_of(theme == Theme::Dark)));
            }
            #[cfg(debug_assertions)]
            match std::env::var("ASMLAB_THEME").as_deref() {
                Ok("dark") => cc.egui_ctx.set_theme(egui::ThemePreference::Dark),
                Ok("light") => cc.egui_ctx.set_theme(egui::ThemePreference::Light),
                _ => {}
            }
            Ok(Box::new(App::new()))
        }),
    )
    .map_err(|e| e.to_string())
}

/// 창 아이콘 (exe 파일 아이콘과 같은 그림)
fn icon() -> egui::IconData {
    egui::IconData { rgba: app_icon::rgba(64), width: 64, height: 64 }
}

static HAS_BOLD: OnceLock<bool> = OnceLock::new();

/// 굵은 글씨 (굵은 글꼴 파일이 없는 PC 에서는 보통 글꼴)
fn bold(size: f32) -> FontId {
    if HAS_BOLD.get().copied().unwrap_or(false) { FontId::new(size, FontFamily::Name("bold".into())) } else { FontId::proportional(size) }
}

/// egui 기본 글꼴에는 한글이 없어서 Windows 글꼴을 불러온다 (exe 에 넣지 않으니 크기가 늘지 않는다)
fn setup_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let add = |name: &str, bytes: Vec<u8>, fams: Vec<InsertFontFamily>| ctx.add_font(FontInsert::new(name, egui::FontData::from_owned(bytes), fams));
    let fonts = |list: &[&str]| list.iter().find_map(|p| std::fs::read(p).ok());
    if let Some(b) = fonts(&[r"C:\Windows\Fonts\malgun.ttf", "/usr/share/fonts/truetype/nanum/NanumGothic.ttf"]) {
        add(
            "korean",
            b,
            vec![
                InsertFontFamily { family: FontFamily::Proportional, priority: FontPriority::Highest },
                InsertFontFamily { family: FontFamily::Monospace, priority: FontPriority::Lowest },
            ],
        );
    }
    // 제목·강조용 굵은 글꼴 (없으면 보통 굵기로 그린다)
    if let Some(b) = fonts(&[r"C:\Windows\Fonts\malgunbd.ttf", "/usr/share/fonts/truetype/nanum/NanumGothicBold.ttf"]) {
        add("bold", b, vec![InsertFontFamily { family: FontFamily::Name("bold".into()), priority: FontPriority::Highest }]);
        let _ = HAS_BOLD.set(true);
    }
    // 한글까지 고정폭인 D2Coding 이 있으면 코드 글꼴로 쓴다
    if let Some(b) = fonts(&[r"C:\Windows\Fonts\D2Coding.ttf", r"C:\Windows\Fonts\D2Coding-Ver1.3.2-20180524.ttf"]) {
        add("d2coding", b, vec![InsertFontFamily { family: FontFamily::Monospace, priority: FontPriority::Highest }]);
    } else if let Some(b) = fonts(&[r"C:\Windows\Fonts\consola.ttf"]) {
        add("consolas", b, vec![InsertFontFamily { family: FontFamily::Monospace, priority: FontPriority::Highest }]);
    }
}

// ───────────────────────────── 색 ─────────────────────────────
// 실제 디버거들의 관례를 따른다: 평평한 회색 틀, 흰 내용 칸, 바뀐 값은 빨강,
// 현재 실행 줄은 노란 화살표, 중단점은 빨간 점.

#[derive(Clone, Copy)]
struct Pal {
    text: Color32,
    weak: Color32,
    /// 메뉴·도구 막대·상태 표시줄 바탕
    chrome: Color32,
    /// 창 내용 바탕
    pane: Color32,
    /// 창 제목 줄
    caption: Color32,
    border: Color32,
    /// 줄 번호 칸, 표 머리
    gutter: Color32,
    hover: Color32,
    /// 선택·다음 명령어 바이트
    sel: Color32,
    /// 현재 실행 줄 바탕과 화살표
    cur_bg: Color32,
    cur: Color32,
    bp: Color32,
    bp_bg: Color32,
    /// 방금 바뀐 값
    changed: Color32,
    /// 활성 탭 윗줄
    acc: Color32,
    ok: Color32,
    err: Color32,
    err_bg: Color32,
    esp_bg: Color32,
    /// 주소 찾기 반짝임
    flash: Color32,
    /// 감시점
    watch: Color32,
    kw: Color32,
    rg: Color32,
    nm: Color32,
    st: Color32,
    cm: Color32,
    dr: Color32,
    lbl: Color32,
}

fn h(s: u32) -> Color32 {
    Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8)
}

fn pal(ui: &egui::Ui) -> Pal {
    pal_of(ui.visuals().dark_mode)
}

fn pal_of(dark: bool) -> Pal {
    if dark {
        Pal {
            text: h(0xd4d4d4),
            weak: h(0x8c8c8c),
            chrome: h(0x2d2d30),
            pane: h(0x1e1e1e),
            caption: h(0x333337),
            border: h(0x434346),
            gutter: h(0x252526),
            hover: h(0x3e3e42),
            sel: h(0x264f78),
            cur_bg: h(0x3c3a1c),
            cur: h(0xffcc00),
            bp: h(0xe05252),
            bp_bg: h(0x4b1f1f),
            changed: h(0xff6b6b),
            acc: h(0x3794ff),
            ok: h(0x6cc070),
            err: h(0xf48771),
            err_bg: h(0x4b1f1f),
            esp_bg: h(0x1f3a5c),
            flash: h(0xe0a000),
            watch: h(0xc678dd),
            kw: h(0x569cd6),
            rg: h(0xc586c0),
            nm: h(0xb5cea8),
            st: h(0xce9178),
            cm: h(0x6a9955),
            dr: h(0x4ec9b0),
            lbl: h(0xdcdcaa),
        }
    } else {
        Pal {
            text: h(0x1e1e1e),
            weak: h(0x6e6e6e),
            chrome: h(0xf0f0f0),
            pane: h(0xffffff),
            caption: h(0xe3e5e8),
            border: h(0xc5c8cc),
            gutter: h(0xf3f3f3),
            hover: h(0xdde3ea),
            sel: h(0xcce4f7),
            cur_bg: h(0xfff4bf),
            cur: h(0xf0b400),
            bp: h(0xd32f2f),
            bp_bg: h(0xfae1e1),
            changed: h(0xd00000),
            acc: h(0x0063b1),
            ok: h(0x1e7d32),
            err: h(0xc62828),
            err_bg: h(0xfdecea),
            esp_bg: h(0xdbe9ff),
            flash: h(0xffb300),
            watch: h(0x9c27b0),
            kw: h(0x0033b3),
            rg: h(0x871094),
            nm: h(0x1750eb),
            st: h(0x067d17),
            cm: h(0x5f8a5f),
            dr: h(0x0b7285),
            lbl: h(0x7a4a00),
        }
    }
}

/// egui 기본 모양을 데스크톱 디버거처럼 평평하고 각지게 바꾼다
fn restyle(v: &mut egui::Visuals, p: Pal) {
    v.panel_fill = p.chrome;
    v.window_fill = p.pane;
    v.extreme_bg_color = p.pane;
    v.faint_bg_color = p.gutter;
    v.grid.stripe_fill = Some(p.gutter);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = 2.into();
    v.menu_corner_radius = 2.into();
    v.window_shadow = egui::epaint::Shadow { offset: [2, 3], blur: 8, spread: 0, color: Color32::from_black_alpha(60) };
    v.popup_shadow = egui::epaint::Shadow { offset: [1, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(50) };
    v.selection.bg_fill = p.sel;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.override_text_color = None;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke.color = p.text;
    w.inactive.fg_stroke.color = p.text;
    w.inactive.weak_bg_fill = p.chrome;
    w.inactive.bg_fill = p.pane;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_fill = p.pane;
    w.hovered.bg_stroke = Stroke::new(1.0, p.acc);
    w.hovered.fg_stroke.color = p.text;
    w.hovered.expansion = 0.0;
    w.active.weak_bg_fill = p.sel;
    w.active.bg_fill = p.sel;
    w.active.bg_stroke = Stroke::new(1.0, p.acc);
    w.active.fg_stroke.color = p.text;
    w.active.expansion = 0.0;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = 2.into();
    }
}

/// 한 줄을 색칠한다 (편집기·기계어 목록 공용)
fn highlight_line(job: &mut LayoutJob, line: &str, font: &FontId, p: Pal) {
    let fmt = |c: Color32| TextFormat { font_id: font.clone(), color: c, ..Default::default() };
    let (code, cm) = match asm::comment_at(line) {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    };
    let cs: Vec<(usize, char)> = code.char_indices().collect();
    let mut i = 0;
    while i < cs.len() {
        let (b0, c) = cs[i];
        let mut j = i + 1;
        let color;
        if c == '"' || c == '\'' || c == '`' {
            while j < cs.len() && cs[j].1 != c {
                j += 1;
            }
            j = (j + 1).min(cs.len());
            color = p.st;
        } else if c.is_ascii_alphabetic() || matches!(c, '_' | '.' | '?' | '@') {
            while j < cs.len() && (cs[j].1.is_ascii_alphanumeric() || matches!(cs[j].1, '_' | '.' | '?' | '@' | '$')) {
                j += 1;
            }
            let end = cs.get(j).map(|x| x.0).unwrap_or(code.len());
            let w = code[b0..end].to_ascii_lowercase();
            let is_label = code[end..].trim_start().starts_with(':');
            color = if is_label {
                p.lbl
            } else if asm::reg(&w).is_some() {
                p.rg
            } else if asm::is_mn(&w) {
                p.kw
            } else if asm::DIRS.contains(&w.as_str()) || asm::SIZE_WORDS.contains(&w.as_str()) {
                p.dr
            } else {
                p.text
            };
        } else if c.is_ascii_digit() {
            while j < cs.len() && (cs[j].1.is_ascii_alphanumeric() || cs[j].1 == '_') {
                j += 1;
            }
            color = p.nm;
        } else {
            color = p.text;
        }
        let end = cs.get(j).map(|x| x.0).unwrap_or(code.len());
        job.append(&code[b0..end], 0.0, fmt(color));
        i = j;
    }
    if !cm.is_empty() {
        job.append(cm, 0.0, fmt(p.cm));
    }
}

fn highlight(text: &str, font: &FontId, p: Pal) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            job.append("\n", 0.0, TextFormat { font_id: font.clone(), color: p.text, ..Default::default() });
        }
        highlight_line(&mut job, line, font, p);
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

// ───────────────────────────── 앱 상태 ─────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Src,
    Lst,
    Help,
}

/// 아래쪽 창의 탭
#[derive(Clone, Copy, PartialEq)]
enum Lower {
    Mem,
    Trace,
    Out,
    Conv,
}

/// 오른쪽 아래 창의 탭
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Stack,
    Calls,
}

/// 더블클릭해서 고치고 있는 값
#[derive(Clone, Copy, PartialEq)]
enum EditT {
    /// 레지스터 번호
    Reg(usize),
    /// 메모리 1바이트
    Mem(u32),
    /// 스택 4바이트
    Stk(u32),
}

/// 메모리 감시점: 이 영역의 값이 바뀌면 실행을 멈춘다
struct Watch {
    addr: u32,
    len: u32,
    name: String,
}

/// 자동완성 후보
struct Cand {
    word: String,
    kind: &'static str,
    desc: String,
}

/// 열려 있는 자동완성 목록: 글자 위치 start..end 를 고른 후보로 바꾼다
struct Ac {
    start: usize,
    end: usize,
    items: Vec<Cand>,
    sel: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ok,
    Err,
    Info,
}

struct Note {
    kind: Kind,
    line: Option<usize>,
    text: String,
}

enum Prep {
    /// 방금 새로 컴파일함 (시작 위치에서 멈춰 있음)
    Fresh,
    Ready,
    No,
}

pub struct App {
    code: String,
    file: Option<PathBuf>,
    saved_code: String,
    prog: Option<Program>,
    cpu: Cpu,
    dirty: bool,
    errors: Vec<AsmError>,
    notes: Vec<Note>,
    bp: BTreeSet<usize>,
    running: bool,
    /// 건너뛰기: (이 주소에 오고, ESP 가 이 값 이상이면) 멈춘다
    until: Option<(u32, u32)>,
    speed: usize,
    last_tick: f64,
    skip_bp_once: bool,
    tab: Tab,
    stdin: String,
    reported: bool,
    /// 편집기·목록에서 이 줄이 보이게 스크롤
    scroll_line: Option<usize>,
    last_cur_line: Option<usize>,
    select_line: Option<usize>,
    cursor_line: usize,
    mem_jump: Option<u32>,
    follow_esp: bool,
    last_esp: u32,
    mem_input: String,
    /// 주소 찾기 결과 오류 (입력 칸 옆에 표시)
    mem_err: Option<String>,
    /// 반짝일 메모리: (시작 주소, 바이트 수, 시작 시각). 시각이 음수면 다음 화면에서 정한다
    flash: Option<(u32, u32, f64)>,
    lower: Lower,
    side: Side,
    /// 값 고치기
    edit: Option<EditT>,
    edit_buf: String,
    edit_new: bool,
    edit_err: Option<String>,
    watches: Vec<Watch>,
    /// 마지막으로 멈춘 까닭 (상태 표시줄)
    pause_why: Option<String>,
    /// 숫자 변환기
    conv: String,
    conv_bytes: u8,
    /// 찾기 · 바꾸기
    find_open: bool,
    find_repl: bool,
    find: String,
    repl: String,
    find_case: bool,
    find_cur: usize,
    find_focus: bool,
    find_scroll: bool,
    /// 편집기에서 이 글자 범위를 선택하라는 요청
    select_chars: Option<(usize, usize)>,
    cursor_ci: usize,
    ac: Option<Ac>,
    /// 메모리 창에서 오른쪽 클릭한 바이트
    mem_ctx: u32,
    /// 출력 탭에서 마지막으로 본 출력 길이 (안 본 출력이 있으면 탭에 점 표시)
    seen_out: usize,
    undo_code: Option<String>,
    last_edit: Option<Instant>,
    /// 작업 폴더와 그 안의 파일 목록
    ws: PathBuf,
    ws_files: Vec<workspace::Entry>,
    ws_show: bool,
    ws_scanned: Option<Instant>,
    /// 이름을 바꾸고 있는 파일
    ws_rename: Option<PathBuf>,
    ws_buf: String,
    ws_first: bool,
    ws_err: Option<String>,
    /// 마지막으로 컴파일한 소스 (그 뒤에 편집해도 실행 기록의 명령어가 어긋나지 않게)
    built: String,
    /// 실행 기록을 파일로 저장한 결과 (성공 여부, 글)
    trace_msg: Option<(bool, String)>,
    title: String,
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    shot: Option<PathBuf>,
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    frames: u32,
}

fn last_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("asm-lab").join("last.asm"))
}

impl App {
    fn new() -> Self {
        let saved = last_path().and_then(|p| std::fs::read_to_string(p).ok()).filter(|s| !s.trim().is_empty());
        #[cfg(debug_assertions)]
        let saved = if std::env::var_os("ASMLAB_DEMO").is_some() { None } else { saved };
        // 마지막에 열어 둔 파일이 있으면 다시 연다 (고치던 내용은 last.asm 에 있다)
        let last_file = workspace::load_last_file();
        #[cfg(debug_assertions)]
        let last_file = if std::env::var_os("ASMLAB_DEMO").is_some() { None } else { last_file };
        let file_text = last_file.as_ref().and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"));
        let last_file = if file_text.is_some() { last_file } else { None };
        let saved = saved.or_else(|| file_text.clone());
        let demo = saved.is_none();
        let mut a = App {
            code: saved.unwrap_or_else(|| EXAMPLES[2].code.to_string()),
            file: last_file,
            saved_code: String::new(),
            prog: None,
            cpu: Cpu::new(),
            dirty: true,
            errors: Vec::new(),
            notes: Vec::new(),
            bp: BTreeSet::new(),
            running: false,
            until: None,
            speed: 1,
            last_tick: 0.0,
            skip_bp_once: false,
            tab: Tab::Src,
            stdin: String::new(),
            reported: false,
            scroll_line: None,
            last_cur_line: None,
            select_line: None,
            cursor_line: 0,
            mem_jump: None,
            follow_esp: true,
            last_esp: 0,
            mem_input: String::new(),
            mem_err: None,
            flash: None,
            lower: Lower::Mem,
            side: Side::Stack,
            edit: None,
            edit_buf: String::new(),
            edit_new: false,
            edit_err: None,
            watches: Vec::new(),
            pause_why: None,
            conv: String::new(),
            conv_bytes: 4,
            find_open: false,
            find_repl: false,
            find: String::new(),
            repl: String::new(),
            find_case: false,
            find_cur: 0,
            find_focus: false,
            find_scroll: false,
            select_chars: None,
            cursor_ci: 0,
            ac: None,
            mem_ctx: 0,
            seen_out: 0,
            undo_code: None,
            last_edit: None,
            ws: workspace::load_dir(),
            ws_files: Vec::new(),
            ws_show: true,
            ws_scanned: None,
            ws_rename: None,
            ws_buf: String::new(),
            ws_first: false,
            ws_err: None,
            built: String::new(),
            trace_msg: None,
            title: String::new(),
            #[cfg(debug_assertions)]
            shot: std::env::var_os("ASMLAB_SHOT").map(PathBuf::from),
            #[cfg(not(debug_assertions))]
            shot: None,
            frames: 0,
        };
        a.saved_code = file_text.unwrap_or_else(|| a.code.clone());
        a.ws_rescan();
        if a.compile() && demo {
            // 처음 켰을 때: 예제 3을 함수 안까지 실행해 두어 스택이 보이게
            for _ in 0..8 {
                a.cpu.step(a.prog.as_ref().unwrap());
            }
            a.notes.push(Note { kind: Kind::Info, line: None, text: "예제 3을 8단계까지 실행해 두었습니다. F11 로 한 단계씩 계속해 보세요.".into() });
        }
        // 디버그 빌드: ASMLAB_EXAMPLE=번호[:단계] 로 예제를 불러와 실행해 둔다 (화면 확인용)
        #[cfg(debug_assertions)]
        if let Ok(v) = std::env::var("ASMLAB_EXAMPLE") {
            let (i, n) = v.split_once(':').map(|(a, b)| (a.to_string(), b.parse().unwrap_or(u32::MAX))).unwrap_or((v.clone(), u32::MAX));
            if let Ok(i) = i.parse::<usize>() {
                a.stdin = "철수".into();
                a.load_code(EXAMPLES[i].code.to_string(), None, "예제");
                for _ in 0..n {
                    if !a.cpu.step(a.prog.as_ref().unwrap()) {
                        break;
                    }
                }
            }
        }
        // 디버그 빌드: ASMLAB_GOTO=식 이면 메모리 주소 찾기를 해 둔다 (반짝임 확인용)
        #[cfg(debug_assertions)]
        if let Ok(g) = std::env::var("ASMLAB_GOTO")
            && let Ok(v) = a.eval_addr(&g)
        {
            a.mem_input = g;
            let n = a.span_at(v);
            a.jump_to(v, n);
            a.follow_esp = false;
        }
        // 디버그 빌드: 화면 확인용 상태 (ASMLAB_VIEW=trace,calls,conv:-5,find:eax,watch:esp,ac:mo)
        #[cfg(debug_assertions)]
        if let Ok(v) = std::env::var("ASMLAB_VIEW") {
            for part in v.split(',') {
                let (k, arg) = part.split_once(':').unwrap_or((part, ""));
                match k {
                    "trace" => a.lower = Lower::Trace,
                    "out" => a.lower = Lower::Out,
                    "calls" => a.side = Side::Calls,
                    "conv" => {
                        a.lower = Lower::Conv;
                        a.conv = arg.into();
                    }
                    "find" => {
                        a.find = arg.into();
                        a.find_open = true;
                        a.find_repl = true;
                        a.find_go(0);
                    }
                    "watch" => {
                        if let Ok(x) = a.eval_addr(arg) {
                            let n = a.watch_span(x);
                            a.add_watch(x, n, arg.into());
                        }
                    }
                    "edit" => a.begin_edit(EditT::Reg(0)),
                    "open" => a.ws_open(a.ws.join(arg)),
                    "rename" => {
                        if let Some(f) = a.file.clone() {
                            a.start_rename(f);
                        }
                    }
                    "dirty" => a.code.push_str("; 고침"),
                    "new" => a.ws_new_file(None),
                    "help" => a.tab = Tab::Help,
                    "export" => a.write_trace(&a.ws.join(arg)),
                    "delete" => a.ws_delete(a.ws.join(arg)),
                    "renameto" => {
                        a.ws_buf = arg.into();
                        a.finish_rename();
                    }
                    "ac" => {
                        // 마지막 줄 끝에 글자를 넣고 자동완성 목록을 띄운다
                        a.code.push_str(&format!("\n    {arg}"));
                        let n = a.code.chars().count();
                        a.ac = a.ac_build(n);
                        a.select_chars = Some((n, n));
                    }
                    _ => {}
                }
            }
        }
        a
    }

    fn note(&mut self, kind: Kind, line: Option<usize>, text: impl Into<String>) {
        self.notes.push(Note { kind, line, text: text.into() });
    }

    fn save_last(&self) {
        if let Some(p) = last_path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, &self.code);
        }
    }

    fn compile(&mut self) -> bool {
        self.running = false;
        self.until = None;
        self.pause_why = None;
        self.edit = None;
        self.dirty = false;
        self.trace_msg = None;
        self.built = self.code.clone();
        self.save_last();
        match asm::assemble(&self.code) {
            Err(errs) => {
                self.prog = None;
                self.notes = errs.iter().take(30).map(|e| Note { kind: Kind::Err, line: Some(e.line), text: e.msg.clone() }).collect();
                self.errors = errs;
                self.lower = Lower::Out;
                false
            }
            Ok(p) => {
                self.errors.clear();
                self.cpu.load(&p, &self.stdin);
                let [t, d, b] = p.size;
                let mut msg = format!("컴파일 성공 — 코드 {t}바이트 · 데이터 {d}바이트");
                if b > 0 {
                    msg += &format!(" · bss {b}바이트");
                }
                msg += &format!(" · 시작 주소 0x{:08X}", p.entry);
                if let Some(n) = p.entry_name {
                    msg += &format!(" ({n})");
                }
                self.notes = vec![Note { kind: Kind::Ok, line: None, text: msg }];
                // ESP 따라가기가 켜져 있거나 데이터가 없으면 스택을, 아니면 .data 를 보여 준다
                self.mem_jump = Some(if self.follow_esp || d == 0 { self.cpu.r[4] } else { Sec::Data.base() });
                self.last_esp = self.cpu.r[4];
                self.prog = Some(p);
                self.reported = false;
                self.scroll_line = None;
                self.last_cur_line = None;
                true
            }
        }
    }

    fn prepare(&mut self) -> Prep {
        if self.dirty || self.prog.is_none() {
            return if self.compile() { Prep::Fresh } else { Prep::No };
        }
        if self.cpu.state == State::Ready { Prep::Ready } else { Prep::No }
    }

    fn step_once(&mut self) {
        if self.running {
            return;
        }
        if let Prep::Ready = self.prepare() {
            self.pause_why = None;
            self.cpu.step(self.prog.as_ref().unwrap());
            if let Some(h) = watch_hit(&self.cpu, &self.watches) {
                self.on_watch(h, false);
            }
        }
    }

    fn step_over(&mut self) {
        if self.running {
            return;
        }
        if let Prep::Ready = self.prepare() {
            let p = self.prog.as_ref().unwrap();
            match p.at.get(&self.cpu.eip) {
                Some(i) if i.m == asm::Mn::Call => {
                    let target = (self.cpu.eip + i.len, self.cpu.r[4]);
                    self.start_run(Some(target));
                }
                _ => {
                    self.pause_why = None;
                    self.cpu.step(p);
                    if let Some(h) = watch_hit(&self.cpu, &self.watches) {
                        self.on_watch(h, false);
                    }
                }
            }
        }
    }

    fn start_run(&mut self, until: Option<(u32, u32)>) {
        if self.running {
            return;
        }
        match self.prepare() {
            Prep::No => return,
            _ if self.cpu.state != State::Ready => return,
            _ => {}
        }
        self.running = true;
        self.pause_why = None;
        self.edit = None;
        self.until = until;
        self.skip_bp_once = true;
        self.last_tick = 0.0;
    }

    fn stop(&mut self) {
        self.running = false;
        self.until = None;
    }

    fn back(&mut self) {
        if !self.running && self.cpu.back() {
            self.reported = false;
            self.pause_why = None;
        }
    }

    fn reset(&mut self) {
        self.stop();
        self.pause_why = None;
        self.trace_msg = None;
        if self.dirty || self.prog.is_none() {
            self.compile();
        } else {
            self.cpu.load(self.prog.as_ref().unwrap(), &self.stdin);
            self.notes.truncate(1);
            self.reported = false;
            self.last_cur_line = None;
        }
    }

    fn run_tick(&mut self, now: f64) {
        let (_, interval, per) = SPEEDS[self.speed];
        if interval > 0.0 {
            if now - self.last_tick < interval {
                return;
            }
            self.last_tick = now;
        }
        let deadline = Instant::now() + Duration::from_millis(12);
        let Some(prog) = self.prog.as_ref() else {
            self.running = false;
            return;
        };
        let mut n = 0u32;
        let mut hit = None;
        loop {
            if !self.skip_bp_once
                && let Some(ins) = prog.at.get(&self.cpu.eip)
                && self.bp.contains(&ins.line)
            {
                self.notes.push(Note { kind: Kind::Info, line: Some(ins.line), text: "중단점에서 멈췄습니다".into() });
                self.pause_why = Some(format!("중단점 ({}번 줄)", ins.line + 1));
                self.running = false;
                break;
            }
            self.skip_bp_once = false;
            let more = self.cpu.step(prog);
            if !self.watches.is_empty()
                && let Some(h) = watch_hit(&self.cpu, &self.watches)
            {
                hit = Some(h);
                self.running = false;
                break;
            }
            if !more {
                self.running = false;
                break;
            }
            if let Some((a, sp)) = self.until
                && self.cpu.eip == a
                && self.cpu.r[4] >= sp
            {
                self.running = false;
                break;
            }
            if self.cpu.steps >= LIMIT {
                self.notes.push(Note { kind: Kind::Err, line: None, text: format!("명령어 {LIMIT}개를 실행해서 멈췄습니다 — 끝나지 않는 반복일 수 있습니다") });
                self.running = false;
                break;
            }
            n += 1;
            if per > 0 && n >= per {
                break;
            }
            if per == 0 && n % 2048 == 0 && Instant::now() > deadline {
                break;
            }
        }
        if !self.running {
            self.until = None;
        }
        if let Some(h) = hit {
            self.on_watch(h, true);
        }
    }

    /// 감시점의 값이 바뀌었을 때: 알리고, 메모리 창에서 그 자리를 반짝인다
    fn on_watch(&mut self, (k, old, new): (usize, u32, u32), stopped: bool) {
        let Some(w) = self.watches.get(k) else { return };
        let (addr, len, name) = (w.addr, w.len, w.name.clone());
        let line = self.cpu.last().and_then(|r| self.prog.as_ref()?.at.get(&r.eip)).map(|i| i.line);
        let digits = (len.min(4) * 2) as usize;
        let mut msg = format!("감시점 {name} (0x{addr:08X}) 값이 0x{old:0digits$X} → 0x{new:0digits$X} 로 바뀌었습니다");
        if stopped {
            msg += " — 실행을 멈췄습니다";
            self.pause_why = Some(format!("감시점 {name} 값이 바뀜"));
        }
        self.note(Kind::Info, line, msg);
        self.jump_to(addr, len);
        self.follow_esp = false;
    }

    /// 감시점 추가 (이미 있으면 무시)
    fn add_watch(&mut self, addr: u32, len: u32, name: String) {
        let len = len.clamp(1, 64).min(asm::MEM_SIZE as u32 - addr);
        if !self.watches.iter().any(|w| w.addr == addr && w.len == len) {
            self.watches.push(Watch { addr, len, name });
        }
        self.jump_to(addr, len);
        self.follow_esp = false;
    }

    /// 감시점 크기: 라벨이 붙은 데이터면 그 길이, 아니면 4바이트
    fn watch_span(&self, addr: u32) -> u32 {
        self.prog.as_ref().and_then(|p| p.items.iter().find(|it| it.addr == addr && it.n > 0 && it.ins.is_none())).map(|it| it.n).unwrap_or(4)
    }

    /// 더블클릭해서 고치기 시작
    fn begin_edit(&mut self, t: EditT) {
        if self.running || self.dirty || self.prog.is_none() {
            return;
        }
        let v = match t {
            EditT::Reg(n) => format!("0x{:08X}", self.cpu.r[n]),
            EditT::Mem(a) => format!("0x{:02X}", self.cpu.mem[a as usize]),
            EditT::Stk(a) => format!("0x{:08X}", self.cpu.peek32(a)),
        };
        self.edit = Some(t);
        self.ws_rename = None;
        self.edit_buf = v;
        self.edit_new = true;
        self.edit_err = None;
    }

    /// 고친 값을 넣는다. 잘못된 값이면 오류를 남기고 계속 고치게 한다
    fn commit_edit(&mut self) {
        let Some(t) = self.edit else { return };
        let res = self.eval_num(&self.edit_buf.clone()).and_then(|v| {
            let (lo, hi) = if matches!(t, EditT::Mem(_)) { (-0x80, 0xFF) } else { (-0x8000_0000, 0xFFFF_FFFF) };
            if !(lo..=hi).contains(&v) {
                return Err(format!("{} 에 들어가지 않는 값입니다", if matches!(t, EditT::Mem(_)) { "1바이트" } else { "4바이트" }));
            }
            Ok(v as u32)
        });
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                self.edit_err = Some(e);
                self.edit_new = true;
                return;
            }
        };
        let msg = match t {
            EditT::Reg(n) => {
                self.cpu.r[n] = v;
                format!("{} 값을 0x{v:08X} ({}) 로 바꿨습니다", R32[n].to_uppercase(), v as i32)
            }
            EditT::Mem(a) | EditT::Stk(a) => {
                let n = if matches!(t, EditT::Mem(_)) { 1 } else { 4 };
                if a < Sec::Text.end() || a as usize + n > asm::MEM_SIZE {
                    self.edit_err = Some("코드 영역과 0 근처는 고칠 수 없습니다 — 소스를 고쳐 다시 컴파일하세요".into());
                    self.edit_new = true;
                    return;
                }
                for i in 0..n {
                    self.cpu.mem[a as usize + i] = (v >> (8 * i)) as u8;
                }
                if n == 1 { format!("0x{a:08X} 의 바이트를 0x{:02X} 로 바꿨습니다", v & 0xFF) } else { format!("0x{a:08X} 의 4바이트를 0x{v:08X} 로 바꿨습니다") }
            }
        };
        self.note(Kind::Info, None, msg);
        self.edit = None;
        self.edit_err = None;
    }

    /// 찾는 글자가 나오는 곳들 (글자 단위 범위)
    fn find_matches(&self) -> Vec<(usize, usize)> {
        if self.find.is_empty() {
            return Vec::new();
        }
        let (hay, needle) = if self.find_case { (self.code.clone(), self.find.clone()) } else { (self.code.to_ascii_lowercase(), self.find.to_ascii_lowercase()) };
        let nlen = needle.chars().count();
        let mut out = Vec::new();
        let mut ci = 0;
        let mut last = 0;
        for (b, _) in hay.match_indices(&needle) {
            ci += hay[last..b].chars().count();
            last = b;
            out.push((ci, ci + nlen));
        }
        out
    }

    /// 찾기 결과 하나를 고르고 편집기에서 보이게 한다
    fn find_go(&mut self, dir: i32) {
        let m = self.find_matches();
        if m.is_empty() {
            return;
        }
        self.find_cur = if dir == 0 {
            m.iter().position(|r| r.0 >= self.cursor_ci).unwrap_or(0)
        } else {
            (self.find_cur as i64 + dir as i64).rem_euclid(m.len() as i64) as usize
        };
        self.find_scroll = true;
        self.tab = Tab::Src;
    }

    /// 찾기 막대를 열고 찾을 말 칸에 커서를 둔다
    fn open_find(&mut self, replace: bool) {
        self.tab = Tab::Src;
        self.find_open = true;
        self.find_focus = true;
        if replace {
            self.find_repl = true;
        }
    }

    fn replace_one(&mut self) {
        let m = self.find_matches();
        let Some(&(a, b)) = m.get(self.find_cur.min(m.len().saturating_sub(1))) else { return };
        let (ba, bb) = (byte_at(&self.code, a), byte_at(&self.code, b));
        self.code.replace_range(ba..bb, &self.repl.clone());
        self.cursor_ci = a + self.repl.chars().count();
        self.code_changed();
        let m = self.find_matches();
        self.find_cur = m.iter().position(|r| r.0 >= self.cursor_ci).unwrap_or(0);
        self.find_scroll = true;
    }

    fn replace_all(&mut self) {
        let m = self.find_matches();
        for &(a, b) in m.iter().rev() {
            let (ba, bb) = (byte_at(&self.code, a), byte_at(&self.code, b));
            self.code.replace_range(ba..bb, &self.repl.clone());
        }
        if !m.is_empty() {
            self.code_changed();
        }
        self.note(Kind::Info, None, format!("{}곳을 바꿨습니다", m.len()));
    }

    fn code_changed(&mut self) {
        self.dirty = true;
        self.running = false;
        self.last_edit = Some(Instant::now());
    }

    /// 자동완성 후보를 고른다
    fn ac_accept(&mut self, k: usize, ctx: &egui::Context, id: egui::Id) {
        let Some(ac) = self.ac.take() else { return };
        let Some(c) = ac.items.get(k) else { return };
        let next = self.code.chars().nth(ac.end);
        let mut word = c.word.clone();
        if c.kind == "명령어" && !matches!(next, Some(' ' | '\t')) {
            word.push(' ');
        }
        let (ba, bb) = (byte_at(&self.code, ac.start), byte_at(&self.code, ac.end));
        self.code.replace_range(ba..bb, &word);
        let ci = ac.start + word.chars().count();
        let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(ci))));
        st.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        self.cursor_ci = ci;
        self.code_changed();
    }

    /// 커서 앞의 글자로 자동완성 목록을 만든다
    fn ac_build(&self, ci: usize) -> Option<Ac> {
        let chars: Vec<char> = self.code.chars().collect();
        if chars.get(ci).is_some_and(|c| is_word(*c)) {
            return None;
        }
        let mut start = ci;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        let prefix: String = chars[start..ci].iter().collect();
        if prefix.chars().count() < 2 || prefix.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let mut ls = start;
        while ls > 0 && chars[ls - 1] != '\n' {
            ls -= 1;
        }
        let before: String = chars[ls..start].iter().collect();
        // 주석이나 문자열 안에서는 열지 않는다
        if asm::comment_at(&before).is_some() || before.chars().filter(|c| matches!(c, '"' | '\'')).count() % 2 == 1 {
            return None;
        }
        let bt = before.trim();
        let at_start = bt.is_empty() || asm::leading_label(bt).is_some_and(|(_, r)| r.is_empty());
        let upper = prefix.chars().all(|c| !c.is_ascii_lowercase());
        let lp = prefix.to_ascii_lowercase();
        let mut items: Vec<(u8, Cand)> = Vec::new();
        let mut add = |rank: u8, word: String, kind: &'static str, desc: String| {
            if word.to_ascii_lowercase().starts_with(&lp) && word.len() > prefix.len() && !items.iter().any(|x| x.1.word == word) {
                items.push((rank, Cand { word, kind, desc }));
            }
        };
        let case = |w: &str| if upper { w.to_ascii_uppercase() } else { w.to_string() };
        if bt.eq_ignore_ascii_case("section") || bt.eq_ignore_ascii_case("segment") {
            for s in [".text", ".data", ".bss"] {
                add(0, s.into(), "영역", String::new());
            }
        }
        if at_start {
            for m in asm::mnemonics() {
                add(1, case(&m), "명령어", hints::short(&m));
            }
            for d in asm::DIRS {
                add(3, case(d), "지시어", hints::short(d));
            }
        } else {
            for r in R32.iter().chain(R16.iter()).chain(R8.iter()) {
                add(1, case(r), "레지스터", hints::short(r));
            }
            for w in ["byte", "word", "dword"] {
                add(3, case(w), "크기", String::new());
            }
            for d in ["db", "dw", "dd", "resb", "resw", "resd", "equ", "times"] {
                add(4, case(d), "지시어", hints::short(d));
            }
        }
        for l in code_labels(&self.code) {
            add(2, l, "라벨", String::new());
        }
        if items.is_empty() {
            return None;
        }
        items.sort_by(|a, b| (a.0, a.1.word.len(), &a.1.word).cmp(&(b.0, b.1.word.len(), &b.1.word)));
        items.truncate(8);
        Some(Ac { start, end: ci, items: items.into_iter().map(|x| x.1).collect(), sel: 0 })
    }

    /// 실행이 끝나거나 오류가 나면 한 번 알린다
    fn report(&mut self) {
        if self.reported || self.prog.is_none() {
            return;
        }
        match self.cpu.state {
            State::Done => {
                let w = self.cpu.why.clone();
                self.note(Kind::Ok, None, w);
                self.reported = true;
                self.lower = Lower::Out;
            }
            State::Fault => {
                let line = self.prog.as_ref().unwrap().at.get(&self.cpu.eip).map(|i| i.line);
                let w = format!("실행 오류: {} (뒤로 가기로 되돌릴 수 있습니다)", self.cpu.why);
                self.note(Kind::Err, line, w);
                self.reported = true;
                self.lower = Lower::Out;
            }
            State::Ready => {}
        }
    }

    fn cur_line(&self) -> Option<usize> {
        if self.dirty || self.cpu.state == State::Done {
            return None;
        }
        self.prog.as_ref()?.at.get(&self.cpu.eip).map(|i| i.line)
    }

    /// 메모리 창을 이 주소로 옮기고, 그 자리를 잠깐 반짝이게 한다
    fn jump_to(&mut self, addr: u32, len: u32) {
        self.mem_jump = Some(addr);
        self.flash = Some((addr, len.clamp(1, 64), -1.0));
        self.lower = Lower::Mem;
    }

    /// 이 주소에서 시작하는 데이터·명령어의 길이 (없으면 1바이트)
    fn span_at(&self, addr: u32) -> u32 {
        self.prog
            .as_ref()
            .and_then(|p| p.items.iter().find(|it| it.addr == addr && it.n > 0))
            .map(|it| it.n)
            .unwrap_or(1)
    }

    fn load_code(&mut self, code: String, file: Option<PathBuf>, what: &str) {
        let old = std::mem::replace(&mut self.code, code);
        let was_example = EXAMPLES.iter().any(|e| e.code == old);
        self.file = file;
        workspace::store_last_file(self.file.as_deref());
        self.saved_code = self.code.clone();
        self.bp.clear();
        self.tab = Tab::Src;
        self.compile();
        if !old.trim().is_empty() && !was_example && old != self.code {
            self.undo_code = Some(old);
        } else {
            self.undo_code = None;
        }
        self.note(Kind::Info, None, what.to_string());
    }

    fn open_file(&mut self) {
        let dir = self.file.as_ref().and_then(|f| f.parent()).map(|d| d.to_path_buf()).unwrap_or_else(|| self.ws.clone());
        if let Some(p) = rfd::FileDialog::new().add_filter("어셈블리 소스", workspace::EXTS).set_directory(dir).pick_file() {
            if self.keep_current() {
                self.open_path(p);
            }
        }
    }

    fn open_path(&mut self, p: PathBuf) {
        match std::fs::read(&p) {
            Ok(b) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.load_code(String::from_utf8_lossy(&b).replace("\r\n", "\n"), Some(p), &format!("{name} 을(를) 열었습니다."));
            }
            Err(e) => self.note(Kind::Err, None, format!("파일을 열 수 없습니다: {e}")),
        }
    }

    fn save_file(&mut self, ask: bool) {
        let path = match (&self.file, ask) {
            (Some(p), false) => Some(p.clone()),
            _ => {
                let dir = self.file.as_ref().and_then(|f| f.parent()).map(|d| d.to_path_buf()).unwrap_or_else(|| self.ws.clone());
                let name = self.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "program.asm".into());
                rfd::FileDialog::new().add_filter("어셈블리 소스", &["asm"]).set_directory(dir).set_file_name(name).save_file()
            }
        };
        let Some(p) = path else { return };
        match std::fs::write(&p, &self.code) {
            Ok(()) => {
                self.saved_code = self.code.clone();
                self.note(Kind::Ok, None, format!("{} 에 저장했습니다.", p.display()));
                workspace::store_last_file(Some(&p));
                self.file = Some(p);
                self.ws_rescan();
            }
            Err(e) => self.note(Kind::Err, None, format!("저장하지 못했습니다: {e}")),
        }
    }

    // ── 작업 폴더 ──
    fn ws_rescan(&mut self) {
        self.ws_files = workspace::scan(&self.ws);
        self.ws_scanned = Some(Instant::now());
    }

    /// 다른 파일로 옮기기 전: 지금 파일을 고쳤으면 저장할지 묻는다. 취소하면 false
    fn keep_current(&mut self) -> bool {
        let Some(p) = self.file.clone() else { return true };
        if self.code == self.saved_code {
            return true;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ans = ask(
            rfd::MessageDialog::new()
                .set_title(APP_NAME)
                .set_level(rfd::MessageLevel::Warning)
                .set_description(format!("{name} 을(를) 고친 뒤 저장하지 않았습니다.\n\n예: 저장하고 넘어가기\n아니요: 저장하지 않고 넘어가기 (고친 내용은 출력 탭의 '이전 코드로 되돌리기' 버튼으로 다시 불러올 수 있습니다)\n취소: 그대로 있기"))
                .set_buttons(rfd::MessageButtons::YesNoCancel),
            rfd::MessageDialogResult::No,
        );
        match ans {
            rfd::MessageDialogResult::Yes => match std::fs::write(&p, &self.code) {
                Ok(()) => {
                    self.saved_code = self.code.clone();
                    self.note(Kind::Ok, None, format!("{name} 을(를) 저장했습니다."));
                    true
                }
                Err(e) => {
                    self.note(Kind::Err, None, format!("{name} 을(를) 저장하지 못해서 그대로 있습니다: {e}"));
                    false
                }
            },
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    /// 파일이나 폴더를 지울지 묻고 휴지통으로 옮긴다
    fn ws_delete(&mut self, p: PathBuf) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let what = if p.is_dir() { format!("{name} 폴더와 그 안의 파일을 모두") } else { format!("{name} 을(를)") };
        let ans = ask(
            rfd::MessageDialog::new()
                .set_title(APP_NAME)
                .set_level(rfd::MessageLevel::Warning)
                .set_description(format!("{what} 휴지통으로 옮길까요?\n\n휴지통에서 다시 꺼낼 수 있습니다."))
                .set_buttons(rfd::MessageButtons::YesNo),
            rfd::MessageDialogResult::Yes,
        );
        if ans != rfd::MessageDialogResult::Yes {
            return;
        }
        match workspace::trash(&p) {
            Ok(()) => {
                // 지금 열린 파일(또는 그 파일이 든 폴더)을 지웠으면 제목 없는 코드로 남겨 둔다
                if self.file.as_ref().is_some_and(|f| f.starts_with(&p)) {
                    self.file = None;
                    workspace::store_last_file(None);
                    self.note(Kind::Info, None, format!("{name} 을(를) 휴지통으로 옮겼습니다. 열려 있던 내용은 편집기에 '제목 없음'으로 남아 있습니다."));
                } else {
                    self.note(Kind::Info, None, format!("{name} 을(를) 휴지통으로 옮겼습니다."));
                }
                if self.ws_rename.as_ref().is_some_and(|f| f.starts_with(&p)) {
                    self.ws_rename = None;
                }
                self.ws_rescan();
            }
            Err(e) => self.note(Kind::Err, None, format!("{name} 을(를) 지우지 못했습니다: {e}")),
        }
    }

    fn ws_open(&mut self, p: PathBuf) {
        if self.file.as_ref() == Some(&p) {
            return;
        }
        if self.keep_current() {
            self.open_path(p);
        }
    }

    /// 새 파일을 만들어 열고, 바로 이름을 적게 한다
    fn ws_new_file(&mut self, dir: Option<PathBuf>) {
        let dir = dir.unwrap_or_else(|| self.ws.clone());
        let _ = std::fs::create_dir_all(&dir);
        if !self.keep_current() {
            return;
        }
        let p = workspace::unique_name(&dir, "새 프로그램", "asm");
        match std::fs::write(&p, workspace::TEMPLATE) {
            Ok(()) => {
                self.load_code(workspace::TEMPLATE.to_string(), Some(p.clone()), "새 파일을 만들었습니다. 이름을 적고 Enter 를 누르세요.");
                self.ws_show = true;
                self.ws_rescan();
                self.start_rename(p);
            }
            Err(e) => self.note(Kind::Err, None, format!("새 파일을 만들지 못했습니다: {e}")),
        }
    }

    fn start_rename(&mut self, p: PathBuf) {
        self.edit = None;
        self.ws_buf = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.ws_rename = Some(p);
        self.ws_first = true;
        self.ws_err = None;
        self.ws_show = true;
    }

    fn finish_rename(&mut self) {
        let Some(old) = self.ws_rename.clone() else { return };
        let fail = |a: &mut Self, e: String| {
            a.ws_err = Some(e);
            a.ws_first = true;
        };
        let name = match workspace::check_name(&self.ws_buf) {
            Ok(n) => n,
            Err(e) => return fail(self, e),
        };
        let new = old.with_file_name(&name);
        if new == old {
            self.ws_rename = None;
            return;
        }
        // 대소문자만 바꾸는 것은 같은 파일이므로 괜찮다
        if new.exists() && new.to_string_lossy().to_lowercase() != old.to_string_lossy().to_lowercase() {
            return fail(self, format!("{name} 이(가) 이미 있습니다"));
        }
        match std::fs::rename(&old, &new) {
            Ok(()) => {
                if self.file.as_ref() == Some(&old) {
                    workspace::store_last_file(Some(&new));
                    self.file = Some(new);
                }
                self.ws_rename = None;
                self.ws_err = None;
                self.ws_rescan();
                self.note(Kind::Ok, None, format!("이름을 {name} 로 바꿨습니다."));
            }
            Err(e) => fail(self, format!("이름을 바꾸지 못했습니다: {e}")),
        }
    }

    fn ws_choose(&mut self) {
        if let Some(d) = rfd::FileDialog::new().set_directory(&self.ws).pick_folder() {
            workspace::store_dir(&d);
            self.note(Kind::Info, None, format!("작업 폴더를 {} 로 바꿨습니다.", d.display()));
            self.ws = d;
            self.ws_show = true;
            self.ws_rescan();
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::CTRL, Key::Enter) || k(Modifiers::NONE, Key::F7) {
            self.compile();
        }
        if k(Modifiers::SHIFT, Key::F10) {
            self.back();
        } else if k(Modifiers::NONE, Key::F10) {
            self.step_over();
        }
        if k(Modifiers::NONE, Key::F11) {
            self.step_once();
        }
        if k(Modifiers::NONE, Key::F5) {
            if self.running { self.stop() } else { self.start_run(None) }
        }
        if k(Modifiers::NONE, Key::F9) {
            let l = self.cursor_line;
            if !self.bp.remove(&l) {
                self.bp.insert(l);
            }
        }
        if k(Modifiers::CTRL, Key::O) {
            self.open_file();
        }
        if k(Modifiers::CTRL, Key::N) {
            self.ws_new_file(None);
        }
        if k(Modifiers::CTRL, Key::B) {
            self.ws_show = !self.ws_show;
        }
        if k(Modifiers::NONE, Key::F2)
            && let Some(f) = self.file.clone()
        {
            self.start_rename(f);
        }
        if k(Modifiers::CTRL, Key::F) {
            self.open_find(false);
        }
        if k(Modifiers::CTRL, Key::H) {
            self.open_find(true);
        }
        if k(Modifiers::SHIFT, Key::F3) {
            self.find_go(-1);
        } else if k(Modifiers::NONE, Key::F3) {
            if self.find.is_empty() { self.open_find(false) } else { self.find_go(1) }
        }
        if k(Modifiers::CTRL | Modifiers::SHIFT, Key::S) {
            self.save_file(true);
        } else if k(Modifiers::CTRL, Key::S) {
            self.save_file(false);
        }
    }
}

// ───────────────────────────── 그리기 ─────────────────────────────

fn mono(t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).font(FontId::monospace(size))
}

fn hex8(v: u32) -> String {
    format!("{v:08X}")
}

/// 짧은 16진수: 10 보다 작으면 그대로 (10진수와 같으니까)
fn hx(v: u32) -> String {
    if v < 10 { v.to_string() } else { format!("0x{v:X}") }
}

/// 소스 한 줄에서 주석과 앞 라벨을 뺀 명령어 부분
fn ins_text<'a>(lines: &[&'a str], l: usize) -> &'a str {
    let src = asm::strip_comment(lines.get(l).copied().unwrap_or("")).trim();
    asm::leading_label(src).map(|(_, r)| r).unwrap_or(src).trim()
}

/// 글자 위치 → 바이트 위치
fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|x| x.0).unwrap_or(s.len())
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '?' | '@' | '$')
}

/// 글자 위치에 있는 단어 (주석 안이면 없음)
fn word_at(code: &str, ci: usize) -> Option<String> {
    let chars: Vec<char> = code.chars().collect();
    let ci = ci.min(chars.len());
    let mut ls = ci;
    while ls > 0 && chars[ls - 1] != '\n' {
        ls -= 1;
    }
    let line: String = chars[ls..].iter().take_while(|c| **c != '\n').collect();
    if let Some(cm) = asm::comment_at(&line)
        && line[..cm].chars().count() <= ci - ls
    {
        return None;
    }
    let (mut a, mut b) = (ci, ci);
    while a > ls && is_word(chars[a - 1]) {
        a -= 1;
    }
    while b < chars.len() && is_word(chars[b]) {
        b += 1;
    }
    (b > a).then(|| chars[a..b].iter().collect())
}

/// 명령어·레지스터 설명 말풍선
fn desc_ui(ui: &mut egui::Ui, d: &hints::Desc) {
    let p = pal(ui);
    ui.set_max_width(360.0);
    ui.label(RichText::new(&d.title).font(FontId::monospace(13.5)).color(p.kw));
    ui.add(egui::Label::new(&d.body).wrap());
    if !d.example.is_empty() {
        ui.label(RichText::new(format!("예: {}", d.example)).font(FontId::monospace(12.5)).color(p.weak));
    }
}

/// 소스에 나오는 라벨·상수 이름
fn code_labels(code: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for line in code.lines() {
        let t = asm::strip_comment(line).trim();
        let name = if let Some((l, _)) = asm::leading_label(t) {
            Some(l)
        } else {
            let mut it = t.split_whitespace();
            match (it.next(), it.next()) {
                (Some(a), Some(b)) if asm::DIRS.contains(&b.to_ascii_lowercase().as_str()) && !asm::DIRS.contains(&a.to_ascii_lowercase().as_str()) => Some(a),
                _ => None,
            }
        };
        if let Some(n) = name
            && !v.iter().any(|x| x == n)
        {
            v.push(n.to_string());
        }
    }
    v
}

/// 방금 실행한 명령어가 감시 영역의 값을 바꿨으면 (감시점 번호, 원래 값, 새 값)
fn watch_hit(cpu: &Cpu, watches: &[Watch]) -> Option<(usize, u32, u32)> {
    let rec = cpu.last()?;
    if rec.mem.is_empty() {
        return None;
    }
    for (k, w) in watches.iter().enumerate() {
        let range = w.addr..w.addr + w.len;
        if !rec.mem.iter().any(|(a, _)| range.contains(a)) {
            continue;
        }
        let now = &cpu.mem[range.start as usize..range.end as usize];
        let mut old = now.to_vec();
        for (a, o) in rec.mem.iter().rev() {
            if range.contains(a) {
                old[(a - w.addr) as usize] = *o;
            }
        }
        if old != now {
            let le = |b: &[u8]| b.iter().take(4).enumerate().map(|(i, x)| (*x as u32) << (8 * i)).sum::<u32>();
            return Some((k, le(&old), le(now)));
        }
    }
    None
}

/// 도구 막대 아이콘 색 (밝은·어두운 화면 모두에서 보이는 중간 톤)
const IC_FILE: Color32 = Color32::from_rgb(0xd0, 0x95, 0x1a);
const IC_SAVE: Color32 = Color32::from_rgb(0x3b, 0x82, 0xd6);
const IC_BOOK: Color32 = Color32::from_rgb(0x2a, 0x9d, 0x8f);
const IC_BUILD: Color32 = Color32::from_rgb(0xa0, 0x80, 0x70);
const IC_RUN: Color32 = Color32::from_rgb(0x2e, 0xa0, 0x43);
const IC_STOP: Color32 = Color32::from_rgb(0xd9, 0x48, 0x48);
const IC_STEP: Color32 = Color32::from_rgb(0x3b, 0x82, 0xd6);

/// 창 제목 줄 높이
const CAP_H: f32 = 25.0;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        // 파일을 창에 끌어다 놓으면 연다
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty())) {
            self.open_path(p);
        }
        if self.running {
            let now = ctx.input(|i| i.time);
            self.run_tick(now);
            let interval = SPEEDS[self.speed].1;
            if interval > 0.0 { ctx.request_repaint_after(Duration::from_secs_f64(interval / 2.0)) } else { ctx.request_repaint() }
        }
        self.report();
        // 실행 위치가 바뀌면 그 줄이 보이게
        let cur = self.cur_line();
        if cur != self.last_cur_line {
            self.last_cur_line = cur;
            self.scroll_line = cur;
        }
        if self.follow_esp && self.cpu.r[4] != self.last_esp && self.prog.is_some() {
            self.last_esp = self.cpu.r[4];
            self.mem_jump = Some(self.cpu.r[4]);
        }
        // 편집 뒤 잠시 쉬면 코드를 저장해 둔다 (다음에 켤 때 이어서)
        if let Some(t) = self.last_edit
            && t.elapsed() > Duration::from_secs(2)
        {
            self.last_edit = None;
            self.save_last();
        }
        let title = format!(
            "{}{} — {APP_NAME}",
            if self.code != self.saved_code && self.file.is_some() { "● " } else { "" },
            self.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "제목 없음".into())
        );
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        // 탐색기에서 바꾼 파일도 보이게 가끔 목록을 다시 읽는다
        if self.ws_show && self.ws_scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.ws_rescan();
        }

        let p = pal(ui);
        let chrome = Frame::new().fill(p.chrome);
        egui::Panel::top("menu").frame(chrome.inner_margin(Margin::symmetric(4, 1))).show_separator_line(false).show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("tool").frame(chrome.inner_margin(Margin::symmetric(6, 3))).show(ui, |ui| self.toolbar(ui, p));
        egui::Panel::bottom("status").frame(chrome.inner_margin(Margin::symmetric(8, 3))).show(ui, |ui| self.status_bar(ui, p));
        // 도킹된 창: 왼쪽 위 코드, 오른쪽 위 레지스터, 오른쪽 아래 스택, 왼쪽 아래 메모리·출력
        let pane = Frame::new().fill(p.pane).stroke(Stroke::new(1.0, p.border)).outer_margin(Margin::same(2));
        egui::Panel::right("side")
            .resizable(true)
            .default_size(430.0)
            .min_size(330.0)
            .show_separator_line(false)
            .frame(chrome.inner_margin(Margin { left: 0, right: 2, top: 2, bottom: 2 }))
            .show(ui, |ui| {
                egui::Panel::top("regs").show_separator_line(false).frame(pane).show(ui, |ui| self.registers(ui, p));
                egui::CentralPanel::default().frame(pane).show(ui, |ui| self.side_pane(ui, p));
            });
        if self.ws_show {
            egui::Panel::left("files")
                .resizable(true)
                .default_size(210.0)
                .min_size(140.0)
                .show_separator_line(false)
                .frame(chrome.inner_margin(Margin { left: 2, right: 0, top: 2, bottom: 2 }))
                .show(ui, |ui| {
                    egui::CentralPanel::default().frame(pane).show(ui, |ui| self.files_pane(ui, p));
                });
        }
        let h = ui.available_height();
        egui::Panel::bottom("lower")
            .resizable(true)
            .default_size(h * 0.42)
            .min_size(150.0)
            .show_separator_line(false)
            .frame(chrome.inner_margin(Margin { left: 2, right: 0, top: 0, bottom: 2 }))
            .show(ui, |ui| {
                egui::CentralPanel::default().frame(pane).show(ui, |ui| self.lower_pane(ui, p));
            });
        egui::CentralPanel::default().frame(chrome.inner_margin(Margin { left: 2, right: 0, top: 2, bottom: 0 })).show(ui, |ui| {
            egui::CentralPanel::default().frame(pane).show(ui, |ui| self.code_pane(ui, p));
        });

        #[cfg(debug_assertions)]
        self.take_shot(&ctx);
    }
}

// ───────────────────────────── 작은 부품 ─────────────────────────────

/// 도구 막대의 납작한 아이콘 버튼
fn tool_button(ui: &mut egui::Ui, icon: Icon, col: Color32, enabled: bool, p: Pal) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if enabled && resp.is_pointer_button_down_on() {
            painter.rect_filled(rect, 2.0, p.sel);
            painter.rect_stroke(rect, 2.0, Stroke::new(1.0, p.acc), egui::StrokeKind::Inside);
        } else if enabled && resp.hovered() {
            painter.rect_filled(rect, 2.0, p.hover);
            painter.rect_stroke(rect, 2.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        }
        let c = if enabled { col } else { p.weak.gamma_multiply(0.45) };
        icons::paint(painter, Rect::from_center_size(rect.center(), vec2(17.0, 17.0)), icon, c);
    }
    resp
}

/// 물어보는 창. 디버그 빌드의 화면 확인 실행(ASMLAB_SHOT)에서는 창을 띄우지 않고 `auto` 로 답한다.
fn ask(d: rfd::MessageDialog, auto: rfd::MessageDialogResult) -> rfd::MessageDialogResult {
    #[cfg(debug_assertions)]
    if std::env::var_os("ASMLAB_SHOT").is_some() {
        return auto;
    }
    let _ = auto;
    d.show()
}

/// 작은 아이콘 버튼 (정해진 자리에)
fn small_button(ui: &mut egui::Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon, col: Color32, p: Pal) -> Response {
    let resp = ui.interact(rect, ui.make_persistent_id(id), Sense::click());
    let painter = ui.painter();
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, 2.0, p.sel);
    } else if resp.hovered() {
        painter.rect_filled(rect, 2.0, p.hover);
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    }
    icons::paint(painter, Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), icon, col);
    resp
}

/// 작업 폴더 창에서 고른 동작
enum WsAct {
    Open(PathBuf),
    New(Option<PathBuf>),
    Rename(PathBuf),
    Delete(PathBuf),
    Reveal(PathBuf, bool),
    Rescan,
    Choose,
    Commit,
    Cancel,
}

/// 도구 막대 구분선
fn tool_sep(ui: &mut egui::Ui, p: Pal) {
    let (r, _) = ui.allocate_exact_size(vec2(11.0, 20.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, p.border));
}

/// 말풍선: 굵은 이름, 단축키, 설명
fn tip(resp: Response, title: &str, key: &str, desc: &str) -> Response {
    resp.on_hover_ui(|ui| {
        let p = pal(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(bold(13.0)));
            if !key.is_empty() {
                ui.label(RichText::new(format!("({key})")).color(p.weak));
            }
        });
        if !desc.is_empty() {
            ui.label(RichText::new(desc).color(p.weak));
        }
    })
}

/// 도킹 창 맨 위의 탭 줄. 고른 탭은 내용 칸 색에 윗줄이 강조되어 내용과 이어진다.
/// `dot` 이 참인 탭에는 "새 내용 있음" 점을 찍는다.
fn tab_caption<T: PartialEq + Copy>(ui: &mut egui::Ui, p: Pal, cur: &mut T, tabs: &[(T, &str, bool)]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CAP_H), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, p.caption);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    let mut x = rect.left();
    for &(t, name, dot) in tabs {
        let sel = *cur == t;
        let galley = painter.layout_no_wrap(name.to_string(), if sel { bold(12.5) } else { FontId::proportional(12.5) }, if sel { p.text } else { p.weak });
        let w = galley.size().x + 26.0 + if dot { 10.0 } else { 0.0 };
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, CAP_H));
        let resp = ui.interact(r, ui.make_persistent_id(("tab", name)), Sense::click());
        if sel {
            painter.rect_filled(r, 0.0, p.pane);
            painter.rect_filled(Rect::from_min_size(r.min, vec2(w, 2.0)), 0.0, p.acc);
            painter.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, p.border));
            if x > rect.left() + 0.5 {
                painter.vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, p.border));
            }
        } else if resp.hovered() {
            painter.rect_filled(r.shrink2(vec2(0.0, 1.0)), 0.0, p.hover);
        }
        painter.galley(pos2(r.left() + 13.0, r.center().y - galley.size().y / 2.0 + 0.5), galley, p.text);
        if dot {
            painter.circle_filled(pos2(r.right() - 13.0, r.center().y), 3.0, p.acc);
        }
        if resp.clicked() {
            *cur = t;
        }
        x += w;
    }
}

/// 그리는 도중에 고른 동작 (그린 뒤에 한꺼번에 실행)
enum Act {
    Edit(EditT),
    Commit,
    Cancel,
    Flag(usize),
    Goto(u32, u32),
    Watch(u32, u32),
    Line(usize),
}

/// 값 고치기 칸. Enter 면 Some(true), Esc 나 다른 곳을 누르면 Some(false)
fn inline_edit(ui: &mut egui::Ui, rect: Rect, buf: &mut String, first: &mut bool, err: &Option<String>, p: Pal) -> Option<bool> {
    let id = ui.make_persistent_id("inline_edit");
    let r = ui.put(rect, egui::TextEdit::singleline(buf).id(id).font(FontId::monospace(13.0)).margin(Margin::symmetric(3, 0)).desired_width(rect.width()));
    if let Some(e) = err {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
        let g = painter.layout_no_wrap(e.clone(), FontId::proportional(12.0), p.err);
        let br = Rect::from_min_size(pos2(rect.left(), rect.bottom() + 1.0), g.size() + vec2(8.0, 4.0));
        painter.rect_filled(br, 2.0, p.err_bg);
        painter.rect_stroke(br, 2.0, Stroke::new(1.0, p.err), egui::StrokeKind::Inside);
        painter.galley(br.min + vec2(4.0, 2.0), g, p.err);
    }
    if *first {
        *first = false;
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(buf.chars().count()))));
        st.store(ui.ctx(), id);
        r.request_focus();
        return None;
    }
    // 다른 프로그램으로 창을 옮겨도 고치던 것은 그대로 둔다
    let window_focused = ui.input(|i| i.focused);
    if r.lost_focus() || !r.has_focus() {
        if !window_focused {
            *first = true;
            return None;
        }
        return Some(r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
    }
    None
}

/// 표 머리 줄 (회색 바탕, 아래 테두리)
fn table_head(ui: &mut egui::Ui, p: Pal, cols: &[(f32, &str)]) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, p.gutter);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    for &(x, t) in cols {
        painter.text(pos2(rect.left() + x, rect.center().y), Align2::LEFT_CENTER, t, FontId::proportional(12.0), p.weak);
    }
    rect
}

/// 현재 실행 줄을 가리키는 노란 화살표 (꼬리 + 머리)
fn cur_arrow(painter: &egui::Painter, left: f32, cy: f32, p: Pal) {
    let edge = Stroke::new(1.0, p.cur.lerp_to_gamma(Color32::BLACK, 0.35));
    painter.add(Shape::convex_polygon(vec![pos2(left, cy - 2.5), pos2(left + 5.5, cy - 2.5), pos2(left + 5.5, cy + 2.5), pos2(left, cy + 2.5)], p.cur, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![pos2(left + 5.0, cy - 6.0), pos2(left + 11.5, cy), pos2(left + 5.0, cy + 6.0)], p.cur, edge));
}

impl App {
    // ── 메뉴 ──
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let can = self.prog.is_some() && !self.dirty && self.cpu.state == State::Ready;
        let may = can || self.dirty;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("파일", |ui| {
                if ui.add(egui::Button::new("새 파일").shortcut_text("Ctrl+N")).clicked() {
                    self.ws_new_file(None);
                }
                if ui.add(egui::Button::new("열기…").shortcut_text("Ctrl+O")).clicked() {
                    self.open_file();
                }
                if ui.add(egui::Button::new("저장").shortcut_text("Ctrl+S")).clicked() {
                    self.save_file(false);
                }
                if ui.add(egui::Button::new("다른 이름으로 저장…").shortcut_text("Ctrl+Shift+S")).clicked() {
                    self.save_file(true);
                }
                if ui.add_enabled(self.file.is_some(), egui::Button::new("이름 바꾸기").shortcut_text("F2")).clicked()
                    && let Some(f) = self.file.clone()
                {
                    self.start_rename(f);
                }
                ui.separator();
                if ui.button("작업 폴더 바꾸기…").clicked() {
                    self.ws_choose();
                }
                if ui.button("작업 폴더를 탐색기에서 열기").clicked() {
                    workspace::reveal(&self.ws, false);
                }
                ui.separator();
                ui.menu_button("예제 열기", |ui| {
                    for e in EXAMPLES.iter() {
                        if ui.button(e.name).clicked() {
                            self.load_code(e.code.to_string(), None, &format!("예제 \"{}\" 을(를) 불러왔습니다.", e.name));
                        }
                    }
                });
                ui.separator();
                if ui.button("끝내기").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("편집", |ui| {
                if ui.add(egui::Button::new("찾기…").shortcut_text("Ctrl+F")).clicked() {
                    self.open_find(false);
                }
                if ui.add(egui::Button::new("바꾸기…").shortcut_text("Ctrl+H")).clicked() {
                    self.open_find(true);
                }
                if ui.add_enabled(!self.find.is_empty(), egui::Button::new("다음 찾기").shortcut_text("F3")).clicked() {
                    self.find_go(1);
                }
                if ui.add_enabled(!self.find.is_empty(), egui::Button::new("이전 찾기").shortcut_text("Shift+F3")).clicked() {
                    self.find_go(-1);
                }
            });
            ui.menu_button("디버그", |ui| {
                if ui.add(egui::Button::new("컴파일").shortcut_text("F7")).clicked() {
                    self.compile();
                }
                ui.separator();
                if self.running {
                    if ui.add(egui::Button::new("멈춤").shortcut_text("F5")).clicked() {
                        self.stop();
                    }
                } else if ui.add_enabled(may, egui::Button::new("실행").shortcut_text("F5")).clicked() {
                    self.start_run(None);
                }
                if ui.add_enabled(!self.running && may, egui::Button::new("한 단계 (안으로)").shortcut_text("F11")).clicked() {
                    self.step_once();
                }
                if ui.add_enabled(!self.running && may, egui::Button::new("건너뛰기").shortcut_text("F10")).clicked() {
                    self.step_over();
                }
                if ui.add_enabled(!self.running && !self.cpu.hist.is_empty(), egui::Button::new("뒤로 한 단계").shortcut_text("Shift+F10")).clicked() {
                    self.back();
                }
                if ui.button("처음으로").clicked() {
                    self.reset();
                }
                ui.separator();
                if ui.add(egui::Button::new("중단점 켜기/끄기").shortcut_text("F9")).clicked() {
                    let l = self.cursor_line;
                    if !self.bp.remove(&l) {
                        self.bp.insert(l);
                    }
                }
                if ui.add_enabled(!self.bp.is_empty(), egui::Button::new("모든 중단점 지우기")).clicked() {
                    self.bp.clear();
                }
                if ui.add_enabled(!self.watches.is_empty(), egui::Button::new("모든 감시점 지우기")).clicked() {
                    self.watches.clear();
                }
                ui.separator();
                ui.menu_button("실행 속도", |ui| {
                    for (i, s) in SPEEDS.iter().enumerate() {
                        ui.radio_value(&mut self.speed, i, s.0);
                    }
                });
            });
            ui.menu_button("보기", |ui| {
                let mut show = self.ws_show;
                if ui.add(egui::Button::selectable(show, "작업 폴더 창").shortcut_text("Ctrl+B")).clicked() {
                    show = !show;
                }
                self.ws_show = show;
                ui.separator();
                ui.radio_value(&mut self.tab, Tab::Src, "소스 코드");
                ui.radio_value(&mut self.tab, Tab::Lst, "기계어 목록");
                ui.radio_value(&mut self.tab, Tab::Help, "명령어 도움말");
                ui.separator();
                ui.radio_value(&mut self.lower, Lower::Mem, "메모리");
                ui.radio_value(&mut self.lower, Lower::Trace, "실행 기록");
                ui.radio_value(&mut self.lower, Lower::Out, "출력");
                ui.radio_value(&mut self.lower, Lower::Conv, "숫자 변환");
                ui.separator();
                ui.radio_value(&mut self.side, Side::Stack, "스택");
                ui.radio_value(&mut self.side, Side::Calls, "호출 스택");
                ui.separator();
                let mut pref = ui.ctx().options(|o| o.theme_preference);
                let before = pref;
                ui.radio_value(&mut pref, egui::ThemePreference::System, "시스템 테마 따르기");
                ui.radio_value(&mut pref, egui::ThemePreference::Light, "밝은 테마");
                ui.radio_value(&mut pref, egui::ThemePreference::Dark, "어두운 테마");
                if pref != before {
                    ui.ctx().set_theme(pref);
                }
            });
            ui.menu_button("도움말", |ui| {
                if ui.button("명령어 도움말").clicked() {
                    self.tab = Tab::Help;
                }
            });
        });
    }

    // ── 도구 막대 ──
    fn toolbar(&mut self, ui: &mut egui::Ui, p: Pal) {
        let can = self.prog.is_some() && !self.dirty && self.cpu.state == State::Ready;
        let may = can || self.dirty;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            if tip(tool_button(ui, Icon::NewFile, IC_SAVE, true, p), "새 파일", "Ctrl+N", "작업 폴더에 새 .asm 파일 만들기").clicked() {
                self.ws_new_file(None);
            }
            if tip(tool_button(ui, Icon::Open, IC_FILE, true, p), "열기", "Ctrl+O", ".asm 파일 열기 (창에 끌어다 놓아도 됩니다)").clicked() {
                self.open_file();
            }
            if tip(tool_button(ui, Icon::Save, IC_SAVE, true, p), "저장", "Ctrl+S", "").clicked() {
                self.save_file(false);
            }
            let r = tip(tool_button(ui, Icon::Book, IC_BOOK, true, p), "예제 열기", "", "");
            egui::Popup::menu(&r).show(|ui| {
                for e in EXAMPLES.iter() {
                    if ui.button(e.name).clicked() {
                        self.load_code(e.code.to_string(), None, &format!("예제 \"{}\" 을(를) 불러왔습니다.", e.name));
                    }
                }
            });
            tool_sep(ui, p);
            if tip(tool_button(ui, Icon::Hammer, IC_BUILD, true, p), "컴파일", "F7", "소스를 기계어로 바꾸고 시작 상태로 준비").clicked() {
                self.compile();
            }
            tool_sep(ui, p);
            let r = if self.running {
                tip(tool_button(ui, Icon::Stop, IC_STOP, true, p), "멈춤", "F5", "")
            } else {
                tip(tool_button(ui, Icon::Play, IC_RUN, may, p), "실행", "F5", "끝나거나 중단점을 만날 때까지")
            };
            if r.clicked() {
                if self.running { self.stop() } else { self.start_run(None) }
            }
            if tip(tool_button(ui, Icon::StepInto, IC_STEP, !self.running && may, p), "한 단계 (안으로)", "F11", "명령어 하나 실행. call 이면 함수 안으로").clicked() {
                self.step_once();
            }
            if tip(tool_button(ui, Icon::StepOver, IC_STEP, !self.running && may, p), "건너뛰기", "F10", "call 이면 함수가 돌아올 때까지 실행").clicked() {
                self.step_over();
            }
            if tip(tool_button(ui, Icon::StepBack, IC_STEP, !self.running && !self.cpu.hist.is_empty(), p), "뒤로 한 단계", "Shift+F10", "방금 실행한 명령어 되돌리기").clicked() {
                self.back();
            }
            if tip(tool_button(ui, Icon::Restart, IC_RUN, true, p), "처음으로", "", "메모리와 레지스터를 시작 상태로").clicked() {
                self.reset();
            }
            tool_sep(ui, p);
            ui.add_space(4.0);
            ui.label(RichText::new("속도").color(p.weak));
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("speed").selected_text(SPEEDS[self.speed].0).width(78.0).show_ui(ui, |ui| {
                for (i, s) in SPEEDS.iter().enumerate() {
                    ui.selectable_value(&mut self.speed, i, s.0);
                }
            });
        });
    }

    // ── 상태 표시줄 ──
    fn status_bar(&self, ui: &mut egui::Ui, p: Pal) {
        let (txt, col) = if self.prog.is_none() {
            if self.errors.is_empty() { ("컴파일 전".to_string(), p.weak) } else { (format!("컴파일 오류 {}개", self.errors.len()), p.err) }
        } else if self.running {
            ("실행 중".into(), p.cur)
        } else if self.dirty {
            ("코드가 바뀌었습니다 — F7 로 다시 컴파일".into(), p.cur)
        } else {
            match self.cpu.state {
                State::Done => (format!("종료됨 (종료 코드 {})", self.cpu.exit), p.ok),
                State::Fault => ("실행 오류".into(), p.err),
                State::Ready => (
                    match (&self.pause_why, self.cpu.steps) {
                        (Some(w), _) => format!("일시 정지 — {w}"),
                        (None, 0) => "준비".into(),
                        _ => "일시 정지".into(),
                    },
                    p.acc,
                ),
            }
        };
        let small = |t: String| RichText::new(t).size(12.5);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, 1.0, col);
            ui.label(small(txt));
            let sep = |ui: &mut egui::Ui| {
                let (r, _) = ui.allocate_exact_size(vec2(9.0, 14.0), Sense::hover());
                ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, p.border));
            };
            if self.prog.is_some() && !self.dirty {
                sep(ui);
                ui.label(small(format!("EIP {}", hex8(self.cpu.eip))).font(FontId::monospace(12.5)));
                if let Some(l) = self.cur_line() {
                    sep(ui);
                    ui.label(small(format!("{}번 줄", l + 1)));
                }
                sep(ui);
                ui.label(small(format!("{}단계 실행", self.cpu.steps)));
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(small("x86-32 · NASM".into()).color(p.weak));
                sep(ui);
                let name = self.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "제목 없음".into());
                let modified = self.code != self.saved_code && self.file.is_some();
                ui.label(small(format!("{name}{}", if modified { " (수정됨)" } else { "" })));
            });
        });
    }

    // ── 작업 폴더 창 ──
    fn files_pane(&mut self, ui: &mut egui::Ui, p: Pal) {
        let mut one = 0;
        tab_caption(ui, p, &mut one, &[(0, "작업 폴더", false)]);
        let mut act: Option<WsAct> = None;

        // 머리 줄: 폴더 이름 + 새 파일 · 새로 고침 · 탐색기
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.border));
        let buttons = [
            (Icon::NewFile, IC_SAVE, "새 파일", "Ctrl+N", WsAct::New(None)),
            (Icon::Refresh, IC_STEP, "새로 고침", "", WsAct::Rescan),
            (Icon::Open, IC_FILE, "탐색기에서 열기", "", WsAct::Reveal(self.ws.clone(), false)),
        ];
        let mut bx = head.right() - 3.0 - 22.0 * buttons.len() as f32;
        let name_rect = Rect::from_min_max(pos2(head.left() + 8.0, head.top()), pos2(bx - 4.0, head.bottom()));
        for (icon, col, title, key, a) in buttons {
            let r = Rect::from_min_size(pos2(bx, head.center().y - 11.0), vec2(22.0, 22.0));
            if tip(small_button(ui, r, ("ws_btn", title), icon, col, p), title, key, "").clicked() {
                act = Some(a);
            }
            bx += 22.0;
        }
        let folder = self.ws.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.ws.display().to_string());
        let g = painter.layout_no_wrap(folder, bold(12.5), p.text);
        painter.with_clip_rect(name_rect).galley(pos2(name_rect.left(), name_rect.center().y - g.size().y / 2.0), g, p.text);
        let full = self.ws.display().to_string();
        let hr = ui.interact(name_rect, ui.make_persistent_id("ws_head"), Sense::click());
        hr.on_hover_text(format!("{full}\n오른쪽 클릭: 작업 폴더 바꾸기")).context_menu(|ui| {
            if ui.button("작업 폴더 바꾸기…").clicked() {
                act = Some(WsAct::Choose);
            }
            if ui.button("탐색기에서 열기").clicked() {
                act = Some(WsAct::Reveal(self.ws.clone(), false));
            }
        });

        // 파일 목록
        let files = self.ws_files.clone();
        let modified = self.code != self.saved_code;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let painter = ui.painter().clone();
            for e in &files {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
                let resp = ui.interact(rect, ui.make_persistent_id(("ws_row", &e.path)), Sense::click());
                let cur = !e.is_dir && self.file.as_ref() == Some(&e.path);
                if cur {
                    painter.rect_filled(rect, 0.0, p.sel);
                    painter.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, p.acc);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.hover);
                }
                let x = rect.left() + 8.0 + 14.0 * e.depth as f32;
                let ir = Rect::from_min_size(pos2(x, rect.center().y - 7.5), vec2(15.0, 15.0));
                if e.is_dir {
                    icons::paint(&painter, ir, Icon::Open, IC_FILE);
                } else {
                    icons::paint(&painter, ir, Icon::File, if cur { p.acc } else { p.weak });
                }
                let tx = x + 20.0;
                if self.ws_rename.as_ref() == Some(&e.path) {
                    let er = Rect::from_min_max(pos2(tx - 3.0, rect.top() + 1.0), pos2(rect.right() - 4.0, rect.bottom() - 1.0));
                    match inline_edit(ui, er, &mut self.ws_buf, &mut self.ws_first, &self.ws_err, p) {
                        Some(true) => act = Some(WsAct::Commit),
                        Some(false) => act = Some(WsAct::Cancel),
                        None => {}
                    }
                    continue;
                }
                let right = rect.right() - if cur && modified { 18.0 } else { 6.0 };
                let font = if cur { bold(12.5) } else { FontId::proportional(12.5) };
                let g = painter.layout_no_wrap(e.name.clone(), font, p.text);
                let clipped = g.size().x > right - tx;
                painter.with_clip_rect(Rect::from_x_y_ranges(tx..=right, rect.y_range())).galley(pos2(tx, rect.center().y - g.size().y / 2.0), g, p.text);
                if cur && modified {
                    painter.circle_filled(pos2(rect.right() - 10.0, rect.center().y), 3.5, p.text);
                }
                let resp = if clipped { resp.on_hover_text(&e.name) } else { resp };
                if e.is_dir {
                    resp.context_menu(|ui| {
                        if ui.button("이 폴더에 새 파일").clicked() {
                            act = Some(WsAct::New(Some(e.path.clone())));
                        }
                        if ui.button("탐색기에서 열기").clicked() {
                            act = Some(WsAct::Reveal(e.path.clone(), false));
                        }
                        ui.separator();
                        if ui.button("삭제 (휴지통으로)").clicked() {
                            act = Some(WsAct::Delete(e.path.clone()));
                        }
                    });
                } else {
                    if resp.clicked() {
                        act = Some(WsAct::Open(e.path.clone()));
                    }
                    resp.context_menu(|ui| {
                        if ui.button("열기").clicked() {
                            act = Some(WsAct::Open(e.path.clone()));
                        }
                        if ui.add(egui::Button::new("이름 바꾸기").shortcut_text("F2")).clicked() {
                            act = Some(WsAct::Rename(e.path.clone()));
                        }
                        if ui.button("탐색기에서 보기").clicked() {
                            act = Some(WsAct::Reveal(e.path.clone(), true));
                        }
                        ui.separator();
                        if ui.button("삭제 (휴지통으로)").clicked() {
                            act = Some(WsAct::Delete(e.path.clone()));
                        }
                    });
                }
            }
            if files.iter().all(|e| e.is_dir) {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("아직 파일이 없습니다. 새 파일(Ctrl+N)을 만들거나, 저장(Ctrl+S)할 때 이 폴더를 고르면 여기에 보입니다.").size(12.0).color(p.weak));
                });
            }
            // 빈 곳 오른쪽 클릭
            let rest = ui.available_rect_before_wrap();
            if rest.height() > 4.0 {
                ui.interact(rest, ui.make_persistent_id("ws_rest"), Sense::click()).context_menu(|ui| {
                    if ui.button("새 파일").clicked() {
                        act = Some(WsAct::New(None));
                    }
                    if ui.button("새로 고침").clicked() {
                        act = Some(WsAct::Rescan);
                    }
                    if ui.button("작업 폴더 바꾸기…").clicked() {
                        act = Some(WsAct::Choose);
                    }
                    if ui.button("탐색기에서 열기").clicked() {
                        act = Some(WsAct::Reveal(self.ws.clone(), false));
                    }
                });
            }
        });

        match act {
            None => {}
            Some(WsAct::Open(f)) => self.ws_open(f),
            Some(WsAct::New(d)) => self.ws_new_file(d),
            Some(WsAct::Rename(f)) => self.start_rename(f),
            Some(WsAct::Delete(f)) => self.ws_delete(f),
            Some(WsAct::Reveal(f, sel)) => workspace::reveal(&f, sel),
            Some(WsAct::Rescan) => self.ws_rescan(),
            Some(WsAct::Choose) => self.ws_choose(),
            Some(WsAct::Commit) => self.finish_rename(),
            Some(WsAct::Cancel) => {
                self.ws_rename = None;
                self.ws_err = None;
            }
        }
    }

    // ── 코드 창 ──
    fn code_pane(&mut self, ui: &mut egui::Ui, p: Pal) {
        let mut tab = self.tab;
        tab_caption(ui, p, &mut tab, &[(Tab::Src, "소스 코드", false), (Tab::Lst, "기계어 목록", false), (Tab::Help, "명령어 도움말", false)]);
        self.tab = tab;
        match self.tab {
            Tab::Src => {
                if self.find_open {
                    self.find_bar(ui, p);
                }
                self.editor(ui, p)
            }
            Tab::Lst => self.listing(ui, p),
            Tab::Help => {
                Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| help(ui, p));
            }
        }
    }

    /// 찾기 · 바꾸기 막대 (Ctrl+F / Ctrl+H)
    fn find_bar(&mut self, ui: &mut egui::Ui, p: Pal) {
        let m = self.find_matches();
        let mut close = false;
        Frame::new().fill(p.gutter).inner_margin(Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let fid = ui.make_persistent_id("findbox");
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 20.0), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "찾기", FontId::proportional(13.0), p.text);
                let resp = ui.add(egui::TextEdit::singleline(&mut self.find).id(fid).desired_width(180.0).font(FontId::monospace(13.0)));
                if std::mem::take(&mut self.find_focus) {
                    resp.request_focus();
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), fid).unwrap_or_default();
                    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(self.find.chars().count()))));
                    st.store(ui.ctx(), fid);
                }
                if resp.changed() {
                    self.find_go(0);
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let back = ui.input(|i| i.modifiers.shift);
                    self.find_go(if back { -1 } else { 1 });
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
                let count = if self.find.is_empty() {
                    String::new()
                } else if m.is_empty() {
                    "없음".into()
                } else {
                    format!("{}/{}", self.find_cur.min(m.len() - 1) + 1, m.len())
                };
                ui.label(RichText::new(count).color(if m.is_empty() && !self.find.is_empty() { p.err } else { p.weak }).size(12.5));
                if ui.add_enabled(!m.is_empty(), egui::Button::new("▲")).on_hover_text("이전 (Shift+F3)").clicked() {
                    self.find_go(-1);
                }
                if ui.add_enabled(!m.is_empty(), egui::Button::new("▼")).on_hover_text("다음 (F3, Enter)").clicked() {
                    self.find_go(1);
                }
                ui.toggle_value(&mut self.find_case, "Aa").on_hover_text("대소문자 구분");
                ui.toggle_value(&mut self.find_repl, "바꾸기").on_hover_text("바꾸기 칸 열기 (Ctrl+H)");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("×").size(16.0)).frame(false)).on_hover_text("닫기 (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            if self.find_repl {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 20.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "바꾸기", FontId::proportional(13.0), p.text);
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.repl).id_salt("replbox").desired_width(180.0).font(FontId::monospace(13.0)));
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.replace_one();
                        resp.request_focus();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                    if ui.add_enabled(!m.is_empty(), egui::Button::new("바꾸기")).on_hover_text("지금 고른 한 곳만").clicked() {
                        self.replace_one();
                    }
                    if ui.add_enabled(!m.is_empty(), egui::Button::new("모두 바꾸기")).clicked() {
                        self.replace_all();
                    }
                });
            }
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
        if close {
            self.find_open = false;
            if let Some(&(a, b)) = m.get(self.find_cur) {
                self.select_chars = Some((a, b));
            }
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui, p: Pal) {
        let font = FontId::monospace(14.0);
        let id = ui.make_persistent_id("src");
        // 오류 줄 클릭 등으로 줄을 고르라는 요청이 있으면 그 줄 전체를 고른다
        if let Some(l) = self.select_line.take() {
            let mut a = 0;
            let mut b = 0;
            for (i, line) in self.code.split('\n').enumerate() {
                let n = line.chars().count();
                if i == l {
                    b = a + n;
                    break;
                }
                a += n + 1;
            }
            self.select_chars = Some((a, b));
            self.scroll_line = Some(l);
        }
        if let Some((a, b)) = self.select_chars.take() {
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            st.store(ui.ctx(), id);
            ui.ctx().memory_mut(|m| m.request_focus(id));
            if self.scroll_line.is_none() {
                self.scroll_line = Some(self.code.chars().take(a).filter(|c| *c == '\n').count());
            }
        }
        // 자동완성 목록이 열려 있으면 ↑↓ Tab Enter Esc 를 편집기보다 먼저 가로챈다
        let focused = ui.ctx().memory(|m| m.has_focus(id));
        if !focused {
            self.ac = None;
        }
        let mut accept = None;
        if let Some(ac) = &mut self.ac {
            let n = ac.items.len();
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    ac.sel = (ac.sel + 1) % n;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    ac.sel = (ac.sel + n - 1) % n;
                }
                if i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter) {
                    accept = Some(ac.sel);
                }
            });
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.ac = None;
            }
        }
        if let Some(k) = accept {
            self.ac_accept(k, ui.ctx(), id);
        }
        let cur = self.cur_line();
        let errs: HashSet<usize> = self.errors.iter().map(|e| e.line).collect();
        let fault_line = if self.cpu.state == State::Fault && !self.dirty { self.prog.as_ref().and_then(|pr| pr.at.get(&self.cpu.eip)).map(|i| i.line) } else { None };
        let found = if self.find_open { self.find_matches() } else { Vec::new() };
        let mut toggle = None;
        let mut ac_click = None;
        egui::ScrollArea::both().id_salt("ed").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let lines = self.code.split('\n').count();
                let row_h = ui.fonts_mut(|f| f.row_height(&font));
                let h = (lines as f32 * row_h + 24.0).max(ui.available_height());
                let (grect, gresp) = ui.allocate_exact_size(vec2(60.0, h), Sense::click());
                ui.add_space(8.0);
                let bg = ui.painter().add(Shape::Noop);
                let f2 = font.clone();
                let mut layouter = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _w: f32| {
                    let job = highlight(buf.as_str(), &f2, p);
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let out = egui::TextEdit::multiline(&mut self.code)
                    .id(id)
                    .font(font.clone())
                    .code_editor()
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .min_size(vec2(0.0, h))
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);
                let (g, gp) = (out.galley.clone(), out.galley_pos);
                let right = ui.clip_rect().right().max(gp.x + g.rect.width() + 20.0);
                let mut shapes = vec![Shape::rect_filled(grect, 0.0, p.gutter), Shape::vline(grect.right() - 0.5, grect.y_range(), Stroke::new(1.0, p.border))];
                let painter = ui.painter().clone();
                for (i, row) in g.rows.iter().enumerate() {
                    let (y0, y1) = (gp.y + row.min_y(), gp.y + row.max_y());
                    let full = Rect::from_min_max(pos2(grect.right(), y0), pos2(right, y1));
                    if Some(i) == cur {
                        shapes.push(Shape::rect_filled(full, 0.0, p.cur_bg));
                    } else if errs.contains(&i) || Some(i) == fault_line {
                        shapes.push(Shape::rect_filled(full, 0.0, p.err_bg));
                    } else if self.bp.contains(&i) {
                        shapes.push(Shape::rect_filled(full, 0.0, p.bp_bg));
                    }
                    let cy = (y0 + y1) / 2.0;
                    painter.text(pos2(grect.right() - 8.0, cy), Align2::RIGHT_CENTER, (i + 1).to_string(), FontId::monospace(12.0), if Some(i) == cur { p.text } else { p.weak });
                    if self.bp.contains(&i) {
                        painter.circle_filled(pos2(grect.left() + 10.0, cy), 5.5, p.bp);
                    }
                    if Some(i) == cur {
                        cur_arrow(&painter, grect.left() + 4.0, cy, p);
                    }
                }
                // 찾은 곳 칠하기: 지금 고른 곳은 진하게 + 테두리
                let span = |a: usize, b: usize| {
                    let ra = g.pos_from_cursor(CCursor::new(a));
                    let rb = g.pos_from_cursor(CCursor::new(b));
                    Rect::from_min_max(gp + ra.min.to_vec2(), gp + vec2(rb.min.x, ra.max.y))
                };
                for (k, &(a, b)) in found.iter().enumerate() {
                    let r = span(a, b);
                    if k == self.find_cur {
                        shapes.push(Shape::rect_filled(r.expand(1.0), 1.0, p.flash.gamma_multiply(0.65)));
                        shapes.push(Shape::rect_stroke(r.expand(1.0), 1.0, Stroke::new(1.0, p.flash), egui::StrokeKind::Outside));
                        if std::mem::take(&mut self.find_scroll) {
                            ui.scroll_to_rect(r.expand2(vec2(40.0, row_h * 3.0)), None);
                        }
                    } else {
                        shapes.push(Shape::rect_filled(r, 1.0, p.flash.gamma_multiply(0.28)));
                    }
                }
                ui.painter().set(bg, Shape::Vec(shapes));
                if gresp.clicked()
                    && let Some(pos) = gresp.interact_pointer_pos()
                {
                    toggle = g.rows.iter().position(|r| (gp.y + r.min_y()..gp.y + r.max_y()).contains(&pos.y));
                }
                gresp.on_hover_text("누르면 중단점 (F9)");
                let ci = out.cursor_range.map(|r| (usize::from(r.primary.index), r.is_empty()));
                if let Some((c, _)) = ci {
                    self.cursor_ci = c;
                    self.cursor_line = self.code.chars().take(c).filter(|ch| *ch == '\n').count();
                }
                if out.response.changed() {
                    self.code_changed();
                    // 글자를 치면 자동완성 목록을 새로 만든다
                    self.ac = match ci {
                        Some((c, true)) => self.ac_build(c).map(|mut n| {
                            if let Some(old) = &self.ac
                                && let Some(w) = old.items.get(old.sel)
                            {
                                n.sel = n.items.iter().position(|x| x.word == w.word).unwrap_or(0);
                            }
                            n
                        }),
                        _ => None,
                    };
                } else if let Some(ac) = &self.ac
                    && ci.map(|x| x.0) != Some(ac.end)
                {
                    self.ac = None;
                }
                // 자동완성 목록
                if let Some(ac) = &self.ac {
                    let cr = g.pos_from_cursor(CCursor::new(ac.end));
                    let pos = gp + cr.left_bottom().to_vec2() + vec2(-4.0, 3.0);
                    egui::Area::new(id.with("ac")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
                        Frame::popup(ui.style()).inner_margin(2).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let mono = FontId::monospace(13.0);
                            for (k, c) in ac.items.iter().enumerate() {
                                let (r, resp) = ui.allocate_exact_size(vec2(330.0, 21.0), Sense::click());
                                let painter = ui.painter();
                                if k == ac.sel {
                                    painter.rect_filled(r, 1.0, p.sel);
                                } else if resp.hovered() {
                                    painter.rect_filled(r, 1.0, p.hover);
                                }
                                painter.text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, &c.word, mono.clone(), p.text);
                                painter.text(pos2(r.left() + 96.0, r.center().y), Align2::LEFT_CENTER, c.kind, FontId::proportional(11.5), p.weak);
                                let d: String = c.desc.chars().take(22).collect();
                                painter.text(pos2(r.left() + 152.0, r.center().y), Align2::LEFT_CENTER, d, FontId::proportional(12.0), p.weak);
                                if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                                    ac_click = Some(k);
                                }
                            }
                            let (r, _) = ui.allocate_exact_size(vec2(330.0, 18.0), Sense::hover());
                            ui.painter().text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, "Tab / Enter 넣기 · ↑↓ 고르기 · Esc 닫기", FontId::proportional(11.0), p.weak);
                        });
                    });
                }
                // 단어에 마우스를 올리면 설명 (치는 중에는 보이지 않게)
                let typing = self.last_edit.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
                if self.ac.is_none()
                    && !typing
                    && let Some(hp) = out.response.hover_pos()
                    && let Some(word) = word_at(&self.code, g.cursor_from_pos(hp - gp).index.into())
                    && let Some(d) = hints::describe(&word)
                {
                    Response::clone(&out.response).on_hover_ui_at_pointer(|ui| desc_ui(ui, &d));
                }
                if let Some(l) = self.scroll_line.take()
                    && let Some(row) = g.rows.get(l)
                {
                    let r = Rect::from_min_max(pos2(gp.x, gp.y + row.min_y() - row_h * 2.0), pos2(gp.x + 1.0, gp.y + row.max_y() + row_h * 2.0));
                    ui.scroll_to_rect(r, None);
                }
            });
        });
        if let Some(k) = ac_click {
            self.ac_accept(k, ui.ctx(), id);
        }
        if let Some(l) = toggle
            && !self.bp.remove(&l)
        {
            self.bp.insert(l);
        }
    }

    /// 역어셈블 창처럼: 주소 | 기계어 바이트 | 명령어
    fn listing(&mut self, ui: &mut egui::Ui, p: Pal) {
        let Some(prog) = self.prog.as_ref() else {
            Frame::new().inner_margin(10).show(ui, |ui| ui.label(RichText::new("컴파일하면 명령어마다 주소와 기계어 바이트가 여기에 나옵니다.").color(p.weak)));
            return;
        };
        let lines: Vec<&str> = self.code.split('\n').collect();
        let cur_addr = if self.cpu.state != State::Done && !self.dirty { Some(self.cpu.eip) } else { None };
        let font = FontId::monospace(13.0);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 3.0;
        let (x_addr, x_bytes) = (22.0, 22.0 + 10.0 * cw);
        let x_ins = x_bytes + 31.0 * cw;
        table_head(ui, p, &[(x_addr, "주소"), (x_bytes, "기계어 바이트"), (x_ins, "명령어")]);
        let mut toggle = None;
        let scroll_to = self.scroll_line.take();
        egui::ScrollArea::both().id_salt("lst").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for it in &prog.items {
                let is_cur = it.ins.is_some() && Some(it.addr) == cur_addr;
                let is_bp = it.ins.is_some() && self.bp.contains(&it.line);
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(x_ins + 40.0 * cw), rh), Sense::click());
                if is_cur && scroll_to.is_some() {
                    ui.scroll_to_rect(rect, Some(Align::Center));
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let painter = ui.painter();
                if is_cur {
                    painter.rect_filled(rect, 0.0, p.cur_bg);
                } else if is_bp {
                    painter.rect_filled(rect, 0.0, p.bp_bg);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.gutter);
                }
                let cy = rect.center().y;
                if is_bp {
                    painter.circle_filled(pos2(rect.left() + 10.0, cy), 5.0, p.bp);
                }
                if is_cur {
                    cur_arrow(painter, rect.left() + 4.0, cy, p);
                }
                let at = |x: f32| pos2(rect.left() + x, cy);
                painter.text(at(x_addr), Align2::LEFT_CENTER, hex8(it.addr), font.clone(), if is_cur { p.text } else { p.weak });
                let bytes = match &it.bytes {
                    Some(b) => {
                        let mut s: String = b.iter().take(10).map(|x| format!("{x:02X} ")).collect();
                        if b.len() > 10 {
                            s += "…";
                        }
                        s
                    }
                    None => format!("({}바이트 예약)", it.n),
                };
                painter.text(at(x_bytes), Align2::LEFT_CENTER, bytes, font.clone(), p.weak);
                let mut job = LayoutJob::default();
                highlight_line(&mut job, asm::strip_comment(lines.get(it.line).copied().unwrap_or("")).trim(), &font, p);
                let galley = painter.layout_job(job);
                painter.galley(pos2(rect.left() + x_ins, cy - galley.size().y / 2.0), galley, p.text);
                if resp.clicked() && it.ins.is_some() {
                    toggle = Some(it.line);
                }
                // 명령어 줄에 마우스를 올리면 그 명령어 설명
                if it.ins.is_some() {
                    let src = asm::strip_comment(lines.get(it.line).copied().unwrap_or("")).trim();
                    let src = asm::leading_label(src).map(|(_, r)| r).unwrap_or(src);
                    if let Some(d) = src.split_whitespace().next().and_then(hints::describe) {
                        resp.on_hover_ui(|ui| {
                            desc_ui(ui, &d);
                            ui.label(RichText::new("누르면 중단점").color(pal(ui).weak).size(12.0));
                        });
                    }
                }
            }
        });
        if let Some(l) = toggle
            && !self.bp.remove(&l)
        {
            self.bp.insert(l);
        }
    }

    // ── 레지스터 창 ──
    fn registers(&mut self, ui: &mut egui::Ui, p: Pal) {
        let mut one = 0;
        tab_caption(ui, p, &mut one, &[(0, "레지스터", false)]);
        let editing = self.edit;
        let mut act: Option<Act> = None;
        let c = &self.cpu;
        let last = c.last();
        let pr = last.map(|l| l.r).unwrap_or(c.r);
        let pf = last.map(|l| l.f).unwrap_or(c.f);
        let font = FontId::monospace(13.5);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 3.0;
        // 열: 이름 | 16진수 | 10진수 | 하위 레지스터
        let (x_name, x_hex, x_dec, x_sub) = (6.0, 6.0 + 5.0 * cw, 6.0 + 15.0 * cw, 6.0 + 27.0 * cw);
        Frame::new().inner_margin(Margin { left: 4, right: 4, top: 0, bottom: 6 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for n in 0..8 {
                let v = c.r[n];
                let ch = v != pr[n];
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::hover());
                let resp = ui.interact(rect, ui.make_persistent_id(("reg", n)), Sense::click());
                let painter = ui.painter().clone();
                if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.gutter);
                }
                let at = |x: f32| pos2(rect.left() + x, rect.center().y);
                painter.text(at(x_name), Align2::LEFT_CENTER, R32[n].to_uppercase(), font.clone(), p.text);
                if editing == Some(EditT::Reg(n)) {
                    let r = Rect::from_min_size(pos2(rect.left() + x_hex - 4.0, rect.top()), vec2(11.5 * cw, rh));
                    if let Some(ok) = inline_edit(ui, r, &mut self.edit_buf, &mut self.edit_new, &self.edit_err, p) {
                        act = Some(if ok { Act::Commit } else { Act::Cancel });
                    }
                } else {
                    painter.text(at(x_hex), Align2::LEFT_CENTER, hex8(v), font.clone(), if ch { p.changed } else { p.text });
                    painter.text(at(x_dec), Align2::LEFT_CENTER, (v as i32).to_string(), font.clone(), p.weak);
                }
                let sub = if n < 4 {
                    format!("{} {:02X}  {} {:02X}", R8[n + 4].to_uppercase(), (v >> 8) & 0xFF, R8[n].to_uppercase(), v & 0xFF)
                } else {
                    format!("{} {:04X}", R16[n].to_uppercase(), v & 0xFFFF)
                };
                if rect.width() > x_sub + 12.0 * cw {
                    painter.text(at(x_sub), Align2::LEFT_CENTER, sub, FontId::monospace(12.0), p.weak);
                }
                if resp.double_clicked() {
                    act = Some(Act::Edit(EditT::Reg(n)));
                }
                resp.context_menu(|ui| {
                    if ui.button("값 고치기").clicked() {
                        act = Some(Act::Edit(EditT::Reg(n)));
                    }
                    if ui.add_enabled((v as usize) < asm::MEM_SIZE, egui::Button::new(format!("메모리에서 0x{v:X} 보기"))).clicked() {
                        act = Some(Act::Goto(v, 4));
                    }
                });
                let bin: String = format!("{v:032b}").as_bytes().chunks(8).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ");
                if editing != Some(EditT::Reg(n)) {
                    resp.on_hover_text(format!("{} — {}\n2진수: {bin}\n부호 없음: {v}\n부호 있음: {}\n\n더블클릭하면 값을 고칠 수 있습니다", R32[n].to_uppercase(), ROLE[n], v as i32));
                }
            }
            // EIP 와 다음 명령어
            ui.add_space(3.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::hover());
            let painter = ui.painter();
            let at = |x: f32| pos2(rect.left() + x, rect.center().y);
            let eip_ch = last.is_some_and(|l| l.eip != c.eip);
            painter.text(at(x_name), Align2::LEFT_CENTER, "EIP", font.clone(), p.text);
            painter.text(at(x_hex), Align2::LEFT_CENTER, hex8(c.eip), font.clone(), if eip_ch { p.changed } else { p.text });
            let ins = self.prog.as_ref().and_then(|pr| pr.at.get(&c.eip));
            match (ins, c.state) {
                (_, State::Done) => {
                    painter.text(at(x_dec), Align2::LEFT_CENTER, "실행 끝", FontId::proportional(13.0), p.weak);
                }
                (Some(i), _) if !self.dirty => {
                    let src = self.code.split('\n').nth(i.line).unwrap_or("");
                    let src = asm::strip_comment(src).trim();
                    let src = asm::leading_label(src).map(|(_, r)| r).unwrap_or(src);
                    let mut job = LayoutJob::default();
                    highlight_line(&mut job, src, &font, p);
                    let g = painter.layout_job(job);
                    painter.galley(pos2(rect.left() + x_dec, rect.center().y - g.size().y / 2.0), g, p.text);
                }
                _ => {}
            }
            // 플래그 (누르면 0 ↔ 1)
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let fl = [
                    ("ZF", c.f.z, pf.z, "제로: 결과가 0 이면 1"),
                    ("SF", c.f.s, pf.s, "부호: 결과의 맨 위 비트 (음수면 1)"),
                    ("CF", c.f.c, pf.c, "캐리: 부호 없는 계산이 넘치거나 빌려 오면 1"),
                    ("OF", c.f.o, pf.o, "오버플로: 부호 있는 계산이 범위를 넘으면 1"),
                    ("PF", c.f.p, pf.p, "패리티: 결과 하위 8비트의 1 개수가 짝수면 1"),
                ];
                for (k, (name, v, pv, tipt)) in fl.into_iter().enumerate() {
                    let ch = last.is_some() && v != pv;
                    let (rect, resp) = ui.allocate_exact_size(vec2(7.0 * cw, rh), Sense::click());
                    let painter = ui.painter();
                    if resp.hovered() {
                        painter.rect_filled(rect, 0.0, p.gutter);
                    }
                    painter.text(pos2(rect.left() + x_name, rect.center().y), Align2::LEFT_CENTER, name, font.clone(), p.weak);
                    painter.text(
                        pos2(rect.left() + x_name + 3.0 * cw, rect.center().y),
                        Align2::LEFT_CENTER,
                        (v as u8).to_string(),
                        font.clone(),
                        if ch { p.changed } else { p.text },
                    );
                    if resp.on_hover_text(format!("{tipt}\n누르면 0 ↔ 1 로 바꿉니다")).clicked() {
                        act = Some(Act::Flag(k));
                    }
                }
            });
        });
        self.apply(act);
    }

    /// 창에서 고른 동작을 실행한다 (그리는 동안에는 self 를 바꿀 수 없어서 모아 두었다가)
    fn apply(&mut self, act: Option<Act>) {
        match act {
            None => {}
            Some(Act::Edit(t)) => self.begin_edit(t),
            Some(Act::Commit) => self.commit_edit(),
            Some(Act::Cancel) => {
                self.edit = None;
                self.edit_err = None;
            }
            Some(Act::Flag(k)) => {
                if self.running || self.prog.is_none() || self.dirty {
                    return;
                }
                let f = &mut self.cpu.f;
                let (name, b) = match k {
                    0 => ("ZF", &mut f.z),
                    1 => ("SF", &mut f.s),
                    2 => ("CF", &mut f.c),
                    3 => ("OF", &mut f.o),
                    _ => ("PF", &mut f.p),
                };
                *b = !*b;
                let v = *b as u8;
                self.note(Kind::Info, None, format!("{name} 를 {v} 로 바꿨습니다"));
            }
            Some(Act::Goto(a, n)) => {
                self.jump_to(a, n);
                self.follow_esp = false;
            }
            Some(Act::Watch(a, n)) => self.add_watch(a, n, format!("0x{a:X}")),
            Some(Act::Line(l)) => {
                self.tab = Tab::Src;
                self.select_line = Some(l);
            }
        }
    }

    // ── 오른쪽 아래 창: 스택 / 호출 스택 ──
    fn side_pane(&mut self, ui: &mut egui::Ui, p: Pal) {
        let depth = self.cpu.frames.len();
        let mut s = self.side;
        let calls = if depth > 0 { format!("호출 스택 ({depth})") } else { "호출 스택".into() };
        tab_caption(ui, p, &mut s, &[(Side::Stack, "스택", false), (Side::Calls, &calls, false)]);
        self.side = s;
        match self.side {
            Side::Stack => self.stack(ui, p),
            Side::Calls => self.calls(ui, p),
        }
    }

    fn stack(&mut self, ui: &mut egui::Ui, p: Pal) {
        let Some(prog) = self.prog.as_ref() else {
            Frame::new().inner_margin(8).show(ui, |ui| ui.label(RichText::new("컴파일하면 스택이 보입니다").color(p.weak)));
            return;
        };
        let c = &self.cpu;
        let (sp, bpv) = (c.r[4], c.r[5]);
        if !(STACK_LO..STACK_TOP).contains(&sp) {
            Frame::new().inner_margin(8).show(ui, |ui| {
                ui.label(RichText::new(format!("ESP = 0x{sp:08X} — 스택 영역(0x{STACK_LO:08X}~0x{STACK_TOP:08X}) 밖입니다")).color(p.err))
            });
            return;
        }
        let editing = self.edit;
        let mut act: Option<Act> = None;
        let font = FontId::monospace(13.0);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 3.0;
        let (x_tag, x_addr) = (6.0, 6.0 + 6.0 * cw);
        let (x_val, x_pos) = (x_addr + 10.0 * cw, x_addr + 20.0 * cw);
        let x_memo = x_pos + 8.0 * cw;
        table_head(ui, p, &[(x_addr, "주소"), (x_val, "값"), (x_pos, "위치"), (x_memo, "설명")]);
        let written: HashSet<u32> = c.last().map(|l| l.mem.iter().map(|x| x.0 & !3).collect()).unwrap_or_default();
        let calls: HashSet<u32> = prog.at.values().filter(|i| i.m == asm::Mn::Call).map(|i| i.addr + i.len).collect();
        let watched = |a: u32| self.watches.iter().any(|w| w.addr < a + 4 && w.addr + w.len > a);
        egui::ScrollArea::vertical().id_salt("stk").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut a = sp;
            while a + 4 <= STACK_TOP && a < sp.saturating_add(4 * 64) {
                let v = c.peek32(a);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::hover());
                let resp = ui.interact(rect, ui.make_persistent_id(("stk", a)), Sense::click());
                let painter = ui.painter().clone();
                if a == sp {
                    painter.rect_filled(rect, 0.0, p.sel);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.gutter);
                }
                let at = |x: f32| pos2(rect.left() + x, rect.center().y);
                let tag = match (a == sp, a == bpv) {
                    (true, true) => "S=B",
                    (true, false) => "ESP",
                    (false, true) => "EBP",
                    _ => "",
                };
                painter.text(at(x_tag), Align2::LEFT_CENTER, tag, FontId::monospace(12.0), if a == sp { p.acc } else { p.dr });
                painter.text(at(x_addr), Align2::LEFT_CENTER, hex8(a), font.clone(), if a == sp { p.text } else { p.weak });
                if editing == Some(EditT::Stk(a)) {
                    let r = Rect::from_min_size(pos2(rect.left() + x_val - 4.0, rect.top()), vec2(11.5 * cw, rh));
                    if let Some(ok) = inline_edit(ui, r, &mut self.edit_buf, &mut self.edit_new, &self.edit_err, p) {
                        act = Some(if ok { Act::Commit } else { Act::Cancel });
                    }
                } else {
                    painter.text(at(x_val), Align2::LEFT_CENTER, hex8(v), font.clone(), if written.contains(&a) { p.changed } else { p.text });
                }
                if watched(a) {
                    painter.hline(rect.left() + x_val..=rect.left() + x_val + 8.0 * cw, rect.bottom() - 2.0, Stroke::new(2.0, p.watch));
                }
                let pos = if (sp..STACK_TOP).contains(&bpv) {
                    let d = a as i64 - bpv as i64;
                    format!("ebp{}{d}", if d >= 0 { "+" } else { "" })
                } else {
                    format!("esp+{}", a - sp)
                };
                painter.text(at(x_pos), Align2::LEFT_CENTER, &pos, font.clone(), p.weak);
                let (memo, mc) = if let Some(i) = prog.at.get(&v) {
                    if calls.contains(&v) { (format!("복귀 주소 → {}번 줄", i.line + 1), p.lbl) } else { (format!("코드 주소 ({}번 줄)", i.line + 1), p.lbl) }
                } else if a == STACK_TOP - 4 && v == 0 {
                    ("끝 표시 (main 이 ret 하면 종료)".into(), p.weak)
                } else if let Some(n) = prog.sym_by_addr.get(&v) {
                    (format!("→ {}", n.join(", ")), p.lbl)
                } else {
                    ((v as i32).to_string(), p.weak)
                };
                painter.text(at(x_memo), Align2::LEFT_CENTER, memo, FontId::proportional(13.0), mc);
                if resp.double_clicked() {
                    act = Some(Act::Edit(EditT::Stk(a)));
                }
                resp.context_menu(|ui| {
                    if ui.button("값 고치기").clicked() {
                        act = Some(Act::Edit(EditT::Stk(a)));
                    }
                    if ui.button(format!("감시점 추가 ({pos}, 4바이트)")).clicked() {
                        act = Some(Act::Watch(a, 4));
                    }
                    if ui.button("메모리에서 보기").clicked() {
                        act = Some(Act::Goto(a, 4));
                    }
                });
                if editing != Some(EditT::Stk(a)) {
                    let tagx = if tag == "S=B" { "ESP 와 EBP 가 모두 여기를 가리킵니다\n" } else { "" };
                    resp.on_hover_text(format!("{tagx}0x{a:08X}: 0x{v:08X}\n10진수: {} (부호 없음 {v})\n\n더블클릭: 값 고치기 · 오른쪽 클릭: 감시점", v as i32));
                }
                a += 4;
            }
        });
        self.apply(act);
    }

    /// 호출 스택: 지금 어느 함수 안에 있고, 누가 불렀는지
    fn calls(&mut self, ui: &mut egui::Ui, p: Pal) {
        let Some(prog) = self.prog.as_ref() else {
            Frame::new().inner_margin(8).show(ui, |ui| ui.label(RichText::new("컴파일하면 호출 스택이 보입니다").color(p.weak)));
            return;
        };
        let c = &self.cpu;
        let font = FontId::monospace(13.0);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 5.0;
        let (x_d, x_fn, x_at) = (22.0, 22.0 + 4.0 * cw, 22.0 + 20.0 * cw);
        let x_ret = x_at + 14.0 * cw;
        table_head(ui, p, &[(x_d - 16.0, "깊이"), (x_fn, "함수"), (x_at, "위치"), (x_ret, "돌아갈 곳")]);
        let name_of = |a: u32| -> String {
            prog.sym_by_addr.get(&a).and_then(|v| v.iter().find(|n| !n.starts_with('.')).or(v.first())).cloned().unwrap_or_else(|| format!("0x{a:X}"))
        };
        let line_of = |a: u32| prog.at.get(&a).map(|i| i.line);
        let fr = &c.frames;
        let done = c.state == State::Done || self.dirty;
        let mut act = None;
        egui::ScrollArea::vertical().id_salt("calls").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if done {
                Frame::new().inner_margin(8).show(ui, |ui| ui.label(RichText::new(if self.dirty { "코드가 바뀌었습니다 — 다시 컴파일하세요" } else { "프로그램이 끝났습니다" }).color(p.weak)));
                return;
            }
            // 안쪽(지금 실행 중인 함수)부터 바깥으로
            for k in (0..=fr.len()).rev() {
                let func = if k == 0 { name_of(prog.entry) } else { name_of(fr[k - 1].target) };
                let at_addr = if k == fr.len() { c.eip } else { fr[k].site };
                let line = line_of(at_addr);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::hover());
                let resp = ui.interact(rect, ui.make_persistent_id(("call", k)), Sense::click());
                let painter = ui.painter();
                let top = k == fr.len();
                if top {
                    painter.rect_filled(rect, 0.0, p.cur_bg);
                    cur_arrow(painter, rect.left() + 4.0, rect.center().y, p);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.gutter);
                }
                let at = |x: f32| pos2(rect.left() + x, rect.center().y);
                painter.text(at(x_d), Align2::LEFT_CENTER, k.to_string(), font.clone(), p.weak);
                painter.text(at(x_fn), Align2::LEFT_CENTER, &func, font.clone(), p.lbl);
                let where_ = match line {
                    Some(l) if top => format!("{}번 줄", l + 1),
                    Some(l) => format!("{}번 줄 call", l + 1),
                    None => format!("0x{at_addr:X}"),
                };
                painter.text(at(x_at), Align2::LEFT_CENTER, where_, FontId::proportional(13.0), p.text);
                let ret = if k > 0 {
                    let f = fr[k - 1];
                    let s = match line_of(f.ret) {
                        Some(l) => format!("{}번 줄 (0x{:X})", l + 1, f.ret),
                        None => format!("0x{:X}", f.ret),
                    };
                    painter.text(at(x_ret), Align2::LEFT_CENTER, s, FontId::proportional(13.0), p.weak);
                    format!("\n복귀 주소 0x{:08X} 는 스택 0x{:08X} 에 저장되어 있습니다", f.ret, f.slot)
                } else {
                    painter.text(at(x_ret), Align2::LEFT_CENTER, "(프로그램 시작)", FontId::proportional(13.0), p.weak);
                    String::new()
                };
                let what = if top { "지금 실행 중인 곳" } else { "여기서 call 해서 위 함수로 들어갔습니다" };
                if resp.on_hover_text(format!("{func} — {what}{ret}\n누르면 그 줄로 갑니다")).clicked()
                    && let Some(l) = line
                {
                    act = Some(Act::Line(l));
                }
            }
            ui.add_space(8.0);
            Frame::new().inner_margin(Margin::symmetric(8, 0)).show(ui, |ui| {
                ui.label(RichText::new("call 하면 맨 위에 한 줄 늘고, ret 하면 줄어듭니다. 재귀 함수는 같은 이름이 여러 번 쌓입니다.").color(p.weak).size(12.5));
            });
        });
        self.apply(act);
    }

    // ── 아래쪽 창: 메모리 / 실행 기록 / 출력 / 숫자 변환 ──
    fn lower_pane(&mut self, ui: &mut egui::Ui, p: Pal) {
        if self.lower == Lower::Out || self.cpu.out.len() < self.seen_out {
            self.seen_out = self.cpu.out.len();
        }
        let unseen = self.cpu.out.len() > self.seen_out;
        let mut l = self.lower;
        tab_caption(ui, p, &mut l, &[(Lower::Mem, "메모리", false), (Lower::Trace, "실행 기록", false), (Lower::Out, "출력", unseen), (Lower::Conv, "숫자 변환", false)]);
        self.lower = l;
        match self.lower {
            Lower::Mem => self.memory(ui, p),
            Lower::Trace => self.trace(ui, p),
            Lower::Out => self.console(ui, p),
            Lower::Conv => self.converter(ui, p),
        }
    }

    /// 실행 기록 한 줄의 "바뀐 것" 설명
    fn trace_effects(&self, i: usize, font: &FontId, p: Pal) -> LayoutJob {
        let c = &self.cpu;
        let h = &c.hist;
        let rec = &h[i];
        let (ar, af, aeip, aout) = match h.get(i + 1) {
            Some(n) => (n.r, n.f, n.eip, n.out),
            None => (c.r, c.f, c.eip, c.out.len()),
        };
        let mut job = LayoutJob::default();
        let fmt = |col: Color32| TextFormat { font_id: font.clone(), color: col, ..Default::default() };
        let mut first = true;
        let mut sep = |job: &mut LayoutJob| {
            if !first {
                job.append("   ", 0.0, fmt(p.weak));
            }
            first = false;
        };
        let last = i + 1 == h.len();
        if last && c.state == State::Fault {
            sep(&mut job);
            job.append(&format!("오류: {}", c.why), 0.0, fmt(p.err));
            return job;
        }
        let prog = self.prog.as_ref();
        let ins = prog.and_then(|pr| pr.at.get(&rec.eip));
        // 흐름: 점프·호출·복귀
        if let (Some(ins), Some(pr)) = (ins, prog) {
            let jumped = aeip != rec.eip.wrapping_add(ins.len);
            let where_ = |a: u32| match (pr.sym_by_addr.get(&a), pr.at.get(&a)) {
                (Some(n), _) => n[0].clone(),
                (None, Some(i)) => format!("{}번 줄", i.line + 1),
                _ => format!("0x{a:X}"),
            };
            use asm::Mn::*;
            let flow = match ins.m {
                Call => Some(format!("{} 호출", where_(aeip))),
                Ret if aeip == 0 => Some("프로그램 끝".into()),
                Ret => Some(format!("{} 로 돌아감", where_(aeip))),
                Jmp => Some(format!("{} 로 점프", where_(aeip))),
                Jcc | Loop | Loope | Loopne if jumped => Some(format!("조건 맞음 → {} 로 점프", where_(aeip))),
                Jcc | Loop | Loope | Loopne => Some("조건 안 맞음 → 다음 줄".into()),
                _ => None,
            };
            if let Some(f) = flow {
                sep(&mut job);
                job.append(&f, 0.0, fmt(p.kw));
            }
        }
        for n in 0..8 {
            if rec.r[n] != ar[n] {
                sep(&mut job);
                job.append(&R32[n].to_uppercase(), 0.0, fmt(p.rg));
                job.append(&format!(" {}→", hx(rec.r[n])), 0.0, fmt(p.weak));
                job.append(&hx(ar[n]), 0.0, fmt(p.changed));
            }
        }
        // 메모리: 이어진 바이트끼리 묶어 리틀 엔디언 값으로
        let newb = |a: u32| -> u8 {
            for r in h.range(i + 1..) {
                if let Some(&(_, old)) = r.mem.iter().find(|x| x.0 == a) {
                    return old;
                }
            }
            c.mem[a as usize]
        };
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for &(a, _) in &rec.mem {
            match runs.last_mut() {
                Some((s, n)) if *s + *n == a => *n += 1,
                _ => runs.push((a, 1)),
            }
        }
        for (a, n) in runs {
            sep(&mut job);
            job.append(&format!("[0x{a:X}]"), 0.0, fmt(p.dr));
            if n <= 4 {
                let v: u32 = (0..n).map(|k| (newb(a + k) as u32) << (8 * k)).sum();
                job.append(" ← ", 0.0, fmt(p.weak));
                job.append(&hx(v), 0.0, fmt(p.changed));
                if n == 1 && (32..127).contains(&v) {
                    job.append(&format!(" '{}'", v as u8 as char), 0.0, fmt(p.weak));
                }
            } else {
                job.append(&format!(" ← {n}바이트"), 0.0, fmt(p.changed));
            }
        }
        let fl = [("ZF", rec.f.z, af.z), ("SF", rec.f.s, af.s), ("CF", rec.f.c, af.c), ("OF", rec.f.o, af.o), ("PF", rec.f.p, af.p)];
        for (name, a, b) in fl {
            if a != b {
                sep(&mut job);
                job.append(&format!("{name} {}→", a as u8), 0.0, fmt(p.weak));
                job.append(&(b as u8).to_string(), 0.0, fmt(p.changed));
            }
        }
        if aout > rec.out {
            sep(&mut job);
            job.append(&format!("출력 {}바이트", aout - rec.out), 0.0, fmt(p.ok));
        }
        if first {
            job.append("(바뀐 값 없음)", 0.0, fmt(p.weak));
        }
        job
    }

    /// 실행 기록 첫 줄의 단계 번호 - 1 (오래되어 버린 단계 수)
    fn trace_base(&self) -> u64 {
        let c = &self.cpu;
        (c.steps + (c.state == State::Fault) as u64).saturating_sub(c.hist.len() as u64)
    }

    fn trace_rows(&self) -> Vec<trace_export::Row> {
        let c = &self.cpu;
        let base = self.trace_base();
        let lines: Vec<&str> = self.built.split('\n').collect();
        let font = FontId::monospace(13.0);
        (0..c.hist.len())
            .map(|i| {
                let rec = &c.hist[i];
                let (r, f) = c.hist.get(i + 1).map(|n| (n.r, n.f)).unwrap_or((c.r, c.f));
                let line = self.prog.as_ref().and_then(|pr| pr.at.get(&rec.eip)).map(|x| x.line);
                trace_export::Row {
                    step: base + i as u64 + 1,
                    addr: rec.eip,
                    line: line.map(|l| l + 1),
                    ins: line.map(|l| ins_text(&lines, l).to_string()).unwrap_or_default(),
                    effect: self.trace_effects(i, &font, pal_of(false)).text.to_string(),
                    r,
                    f,
                }
            })
            .collect()
    }

    /// 실행 기록을 파일로 저장할 곳을 묻고 저장한다
    fn export_trace(&mut self, csv: bool) {
        let dir = self.file.as_ref().and_then(|f| f.parent()).map(|d| d.to_path_buf()).unwrap_or_else(|| self.ws.clone());
        let stem = self.file.as_ref().and_then(|f| f.file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "program".into());
        let (kind, ext) = if csv { ("CSV (엑셀)", "csv") } else { ("텍스트", "txt") };
        if let Some(p) = rfd::FileDialog::new().add_filter(kind, &[ext]).set_directory(dir).set_file_name(format!("{stem} 실행 기록.{ext}")).save_file() {
            self.write_trace(&p);
        }
    }

    /// 확장자가 csv 면 CSV, 아니면 텍스트로 쓴다
    fn write_trace(&mut self, p: &std::path::Path) {
        let rows = self.trace_rows();
        let body = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            trace_export::csv(&rows)
        } else {
            let name = self.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "제목 없음".into());
            trace_export::text(&name, &rows)
        };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.trace_msg = Some(match std::fs::write(p, body) {
            Ok(()) => (true, format!("{name} 에 {}단계를 저장했습니다", rows.len())),
            Err(e) => (false, format!("{name} 을(를) 저장하지 못했습니다: {e}")),
        });
        self.ws_rescan();
    }

    /// 실행 기록: 한 단계마다 무엇이 어떻게 바뀌었는지
    fn trace(&mut self, ui: &mut egui::Ui, p: Pal) {
        let n = self.cpu.hist.len();
        if self.prog.is_none() || n == 0 {
            Frame::new().inner_margin(10).show(ui, |ui| {
                ui.label(RichText::new("한 단계(F11)나 실행(F5)을 하면, 명령어마다 바뀐 레지스터·메모리·플래그가 여기에 한 줄씩 쌓입니다.").color(p.weak));
            });
            return;
        }
        // 파일로 저장하기
        let mut export = None;
        Frame::new().inner_margin(Margin { left: 8, right: 8, top: 5, bottom: 4 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_enabled_ui(!self.running, |ui| {
                    if ui.button("텍스트로 저장…").on_hover_text("화면과 같은 표를 .txt 파일로 저장합니다").clicked() {
                        export = Some(false);
                    }
                    if ui.button("CSV로 저장…").on_hover_text("엑셀에서 열 수 있는 .csv 파일로 저장합니다\n단계마다 레지스터와 플래그 값도 모두 들어갑니다").clicked() {
                        export = Some(true);
                    }
                });
                tool_sep(ui, p);
                match &self.trace_msg {
                    Some((ok, t)) => ui.add(egui::Label::new(RichText::new(t).color(if *ok { p.ok } else { p.err })).truncate()),
                    None => ui.label(RichText::new(format!("{n}단계")).color(p.weak)),
                };
            });
        });
        if let Some(csv) = export {
            self.export_trace(csv);
        }
        let c = &self.cpu;
        let font = FontId::monospace(13.0);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 3.0;
        let (x_no, x_addr) = (8.0, 8.0 + 8.0 * cw);
        let x_ins = x_addr + 10.0 * cw;
        let x_eff = x_ins + 26.0 * cw;
        table_head(ui, p, &[(x_no, "단계"), (x_addr, "주소"), (x_ins, "명령어"), (x_eff, "바뀐 것")]);
        let base = self.trace_base();
        let lines: Vec<&str> = self.built.split('\n').collect();
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::both().id_salt("trace").auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, rh, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let rec = &c.hist[i];
                let eff = self.trace_effects(i, &font, p);
                let galley = ui.painter().layout_job(eff);
                let w = (x_eff + galley.size().x + 20.0).max(ui.available_width());
                let (rect, resp) = ui.allocate_exact_size(vec2(w, rh), Sense::click());
                let painter = ui.painter();
                let latest = i + 1 == n;
                if latest {
                    painter.rect_filled(rect, 0.0, p.sel);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, p.gutter);
                }
                let cy = rect.center().y;
                let at = |x: f32| pos2(rect.left() + x, cy);
                painter.text(at(x_no), Align2::LEFT_CENTER, (base + i as u64 + 1).to_string(), font.clone(), p.weak);
                painter.text(at(x_addr), Align2::LEFT_CENTER, hex8(rec.eip), font.clone(), p.weak);
                let line = self.prog.as_ref().and_then(|pr| pr.at.get(&rec.eip)).map(|i| i.line);
                if let Some(l) = line {
                    let mut job = LayoutJob::default();
                    highlight_line(&mut job, ins_text(&lines, l), &font, p);
                    let g = painter.layout_job(job);
                    let clip = Rect::from_min_max(pos2(rect.left() + x_ins, rect.top()), pos2(rect.left() + x_eff - 2.0 * cw, rect.bottom()));
                    painter.with_clip_rect(clip.intersect(painter.clip_rect())).galley(pos2(clip.left(), cy - g.size().y / 2.0), g, p.text);
                }
                painter.galley(pos2(rect.left() + x_eff, cy - galley.size().y / 2.0), galley, p.text);
                if resp.on_hover_text("누르면 그 줄로 갑니다").clicked()
                    && let Some(l) = line
                {
                    act = Some(Act::Line(l));
                }
            }
        });
        self.apply(act);
    }

    /// 숫자 변환기: 10진수 · 16진수 · 2진수 · 2의 보수 · 메모리 바이트 순서
    fn converter(&mut self, ui: &mut egui::Ui, p: Pal) {
        let mut set: Option<u32> = None;
        Frame::new().inner_margin(Margin { left: 8, right: 8, top: 5, bottom: 4 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label("값");
                ui.add(egui::TextEdit::singleline(&mut self.conv).id_salt("conv").hint_text("42, -5, 0xFF, 0b1010, 'A', eax").desired_width(220.0).font(FontId::monospace(13.0)));
                tool_sep(ui, p);
                ui.label("크기");
                for (b, t) in [(1u8, "8비트"), (2, "16비트"), (4, "32비트")] {
                    ui.selectable_value(&mut self.conv_bytes, b, t);
                }
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
        let sz = self.conv_bytes;
        let bits = sz as u32 * 8;
        let m = asm::mask(sz);
        let val = if self.conv.trim().is_empty() { None } else { Some(self.eval_num(&self.conv)) };
        egui::ScrollArea::vertical().id_salt("convs").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                let v = match val {
                    None => {
                        ui.label(RichText::new("숫자를 넣으면 16진수·10진수·2진수와 음수 표현(2의 보수), 메모리에 놓이는 바이트 순서를 보여 줍니다.").color(p.weak));
                        ui.label(RichText::new("레지스터 이름(eax)이나 라벨(msg), 식(0x10 + 3)도 됩니다. 2진수 칸의 비트를 누르면 그 비트가 바뀝니다.").color(p.weak));
                        return;
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(p.err));
                        return;
                    }
                    Some(Ok(v)) => v,
                };
                let u = (v as u64 & m) as u32;
                let s = asm::sx(u as i64, sz);
                let fits = v >= -((m as i64 + 1) / 2) && v <= m as i64;
                let font = FontId::monospace(14.0);
                let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
                let digits = sz as usize * 2;
                let row = |ui: &mut egui::Ui, name: &str, val: String, note: String| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(150.0, 22.0), Sense::hover());
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), p.weak);
                        ui.label(RichText::new(val).font(font.clone()).color(p.text));
                        if !note.is_empty() {
                            ui.add_space(8.0);
                            ui.label(RichText::new(note).color(p.weak).size(12.5));
                        }
                    });
                };
                if !fits {
                    ui.label(RichText::new(format!("{bits}비트에 다 들어가지 않아 아래 {bits}비트만 남깁니다")).color(p.err));
                }
                row(ui, "16진수", format!("0x{u:0digits$X}"), String::new());
                row(ui, "10진수 (부호 없음)", u.to_string(), format!("0 ~ {m}"));
                let neg_note = if s < 0 { "맨 위 비트가 1 이라 음수로 읽습니다".to_string() } else { format!("{} ~ {}", -((m as i64 + 1) / 2), m / 2) };
                row(ui, "10진수 (부호 있음)", s.to_string(), neg_note);
                // 2진수: 비트를 누르면 바뀐다
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(150.0, 40.0), Sense::hover());
                    ui.painter().text(pos2(r.left(), r.top() + 26.0), Align2::LEFT_CENTER, "2진수", FontId::proportional(13.0), p.weak);
                    let bw = cw * 1.6;
                    let gap = cw * 0.8;
                    let total = bits as f32 * bw + (bits / 4 - 1) as f32 * gap;
                    let (area, _) = ui.allocate_exact_size(vec2(total, 40.0), Sense::hover());
                    for k in 0..bits {
                        let bit = bits - 1 - k;
                        let x = area.left() + k as f32 * bw + (k / 4) as f32 * gap;
                        let cell = Rect::from_min_size(pos2(x, area.top() + 16.0), vec2(bw - 2.0, 20.0));
                        let resp = ui.interact(cell, ui.make_persistent_id(("bit", bit)), Sense::click());
                        let on = u >> bit & 1 == 1;
                        let painter = ui.painter();
                        painter.rect_filled(cell, 2.0, if resp.hovered() { p.hover } else if on { p.sel } else { p.gutter });
                        painter.rect_stroke(cell, 2.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                        painter.text(cell.center(), Align2::CENTER_CENTER, if on { "1" } else { "0" }, font.clone(), if bit == bits - 1 { p.rg } else { p.text });
                        if bit % 4 == 3 || bit == bits - 1 {
                            painter.text(pos2(cell.left(), area.top() + 6.0), Align2::LEFT_CENTER, bit.to_string(), FontId::monospace(10.5), p.weak);
                        }
                        let tipt = if bit == bits - 1 { format!("비트 {bit} — 부호 비트 (1 이면 음수)\n누르면 바뀝니다") } else { format!("비트 {bit} = {}\n누르면 바뀝니다", 1u64 << bit) };
                        if resp.on_hover_text(tipt).clicked() {
                            set = Some(u ^ (1 << bit));
                        }
                    }
                });
                let le: Vec<String> = (0..sz).map(|i| format!("{:02X}", (u >> (8 * i as u32)) & 0xFF)).collect();
                row(ui, "메모리 바이트 순서", le.join(" "), "리틀 엔디언: 낮은 바이트가 낮은 주소에 먼저 놓입니다".into());
                let chars: String = (0..sz).map(|i| ((u >> (8 * i as u32)) & 0xFF) as u8).map(|b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
                row(ui, "문자 (ASCII)", chars, "메모리 순서대로".into());
                if s < 0 {
                    let mag = (s.unsigned_abs() as u64 & m) as u32;
                    let inv = !mag & m as u32;
                    ui.add_space(4.0);
                    row(
                        ui,
                        "2의 보수",
                        format!("{s} = NOT {mag} + 1"),
                        format!("{mag} = 0x{mag:0digits$X} → 비트 뒤집기 0x{inv:0digits$X} → +1 = 0x{u:0digits$X}"),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("계산해 보기").color(p.weak));
                    let ops: [(&str, &str, u32); 7] = [
                        ("NOT", "모든 비트 뒤집기", !u),
                        ("NEG", "부호 바꾸기 (NOT + 1)", u.wrapping_neg()),
                        ("+1", "1 더하기", u.wrapping_add(1)),
                        ("−1", "1 빼기", u.wrapping_sub(1)),
                        ("SHL 1", "왼쪽으로 1비트 (×2)", u << 1),
                        ("SHR 1", "오른쪽으로 1비트, 빈 자리는 0 (부호 없는 ÷2)", u >> 1),
                        ("SAR 1", "오른쪽으로 1비트, 빈 자리는 부호 비트 (부호 있는 ÷2)", (s >> 1) as u32),
                    ];
                    for (t, d, r) in ops {
                        if ui.button(RichText::new(t).font(FontId::monospace(12.5))).on_hover_text(d).clicked() {
                            set = Some(r);
                        }
                    }
                });
            });
        });
        if let Some(v) = set {
            let digits = sz as usize * 2;
            self.conv = format!("0x{:0digits$X}", (v as u64 & m) as u32);
        }
    }

    /// 주소 찾기 칸의 식을 계산한다: 숫자, 라벨, 레지스터 (예: 0x2000, text+4, [ebp+8], esp)
    fn eval_addr(&self, s: &str) -> Result<u32, String> {
        let v = self.eval_num(s)?;
        if !(0..asm::MEM_SIZE as i64).contains(&v) {
            return Err(format!("0x{v:X} 는 메모리 범위(0 ~ 0x{:X}) 밖입니다", asm::MEM_SIZE - 1));
        }
        Ok(v as u32)
    }

    /// 식의 값: 숫자(10진, 0x, 0b, 'A'), 레지스터, 라벨, 사칙연산
    fn eval_num(&self, s: &str) -> Result<i64, String> {
        let s = s.trim().trim_start_matches('[').trim_end_matches(']').trim();
        if s.is_empty() {
            return Err("값을 입력하세요".into());
        }
        let cpu = &self.cpu;
        let prog = self.prog.as_ref();
        let v = asm::eval_regs(s, &|n| {
            let l = n.to_ascii_lowercase();
            if l == "eip" {
                return Ok((cpu.eip as i64, false));
            }
            if let Some((r, sz)) = asm::reg(&l) {
                return Ok((cpu.get_r(r, sz) as i64, false));
            }
            prog.and_then(|p| p.labels.get(n).or_else(|| p.equs.get(n))).map(|v| (*v, false)).ok_or_else(|| format!("'{n}' 라벨이 없습니다"))
        })?;
        Ok(v)
    }

    fn memory(&mut self, ui: &mut egui::Ui, p: Pal) {
        // 도구 줄: 주소 찾기, 바로 가기
        Frame::new().inner_margin(Margin { left: 6, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label("주소");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.mem_input)
                        .id_salt("memgo")
                        .hint_text("0x2000, text, esp+8")
                        .desired_width(150.0)
                        .font(FontId::monospace(13.0)),
                );
                if r.changed() {
                    self.mem_err = None;
                }
                let go = ui.button("이동").on_hover_text("입력한 주소로 가서 그 자리를 반짝여 보여 줍니다 (Enter)").clicked()
                    || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                if go && !self.mem_input.trim().is_empty() {
                    match self.eval_addr(&self.mem_input.clone()) {
                        Ok(v) => {
                            let n = self.span_at(v);
                            self.jump_to(v, n);
                            self.follow_esp = false;
                            self.mem_err = None;
                        }
                        Err(e) => self.mem_err = Some(e),
                    }
                }
                let w = ui.button("감시").on_hover_text("이 주소의 값이 바뀌면 실행을 멈춥니다 (감시점)\n라벨이면 그 데이터 전체, 아니면 4바이트를 감시합니다");
                if w.clicked() && !self.mem_input.trim().is_empty() {
                    let name = self.mem_input.trim().to_string();
                    match self.eval_addr(&name) {
                        Ok(v) => {
                            let n = self.watch_span(v);
                            self.add_watch(v, n, name);
                            self.mem_err = None;
                        }
                        Err(e) => self.mem_err = Some(e),
                    }
                }
                tool_sep(ui, p);
                for s in [Sec::Text, Sec::Data, Sec::Bss] {
                    if ui.button(s.name()).on_hover_text(format!("{} 영역 시작 (0x{:08X})", s.name(), s.base())).clicked() {
                        let n = self.span_at(s.base());
                        self.jump_to(s.base(), n);
                        self.follow_esp = false;
                    }
                }
                if ui.button("ESP").on_hover_text("스택 꼭대기").clicked() {
                    self.jump_to(self.cpu.r[4], 4);
                }
                if ui.button("EIP").on_hover_text("다음에 실행할 명령어").clicked() {
                    let n = self.span_at(self.cpu.eip);
                    self.jump_to(self.cpu.eip, n);
                    self.follow_esp = false;
                }
                tool_sep(ui, p);
                let r = ui.checkbox(&mut self.follow_esp, "ESP 따라가기").on_hover_text("켜 두면 실행하면서 ESP 가 바뀔 때마다 메모리 창이 스택 꼭대기로 따라갑니다");
                if r.changed() && self.follow_esp {
                    // 켜는 순간 바로 지금 ESP 로 옮긴다
                    self.last_esp = self.cpu.r[4];
                    self.mem_jump = Some(self.cpu.r[4]);
                }
                let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                icons::paint(ui.painter(), r.shrink(2.0), Icon::Help, p.weak);
                resp.on_hover_ui(|ui| {
                    ui.label(RichText::new("색 설명").font(bold(13.0)));
                    ui.label("파란 바탕: 다음에 실행할 명령어의 바이트");
                    ui.label("옅은 파랑: ESP 가 가리키는 4바이트");
                    ui.label("빨간 글자: 방금 실행한 명령어가 쓴 바이트");
                    ui.label("주황 테두리: 마지막으로 찾은 주소");
                    ui.label("보라 밑줄: 감시점 (값이 바뀌면 실행이 멈춤)");
                    ui.label("왼쪽 막대: 코드 · 데이터 · bss · 스택 영역");
                    ui.add_space(4.0);
                    ui.label(RichText::new("바이트를 더블클릭하면 값을 고칠 수 있고, 오른쪽 클릭하면 감시점을 걸 수 있습니다.").color(pal(ui).weak));
                });
            });
            if let Some(e) = &self.mem_err {
                ui.label(RichText::new(e).color(p.err));
            }
            // 감시점 목록
            if !self.watches.is_empty() {
                let mut remove = None;
                let mut goto = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("감시점").color(p.watch));
                    for (k, w) in self.watches.iter().enumerate() {
                        let bytes = &self.cpu.mem[w.addr as usize..(w.addr + w.len) as usize];
                        let v: u32 = bytes.iter().take(4).enumerate().map(|(i, b)| (*b as u32) << (8 * i)).sum();
                        let digits = (w.len.min(4) * 2) as usize;
                        let more = if w.len > 4 { "…" } else { "" };
                        Frame::new().stroke(Stroke::new(1.0, p.watch)).corner_radius(2).inner_margin(Margin::symmetric(4, 0)).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let t = format!("{} = 0x{v:0digits$X}{more}", w.name);
                            if ui
                                .add(egui::Label::new(RichText::new(t).font(FontId::monospace(12.5))).sense(Sense::click()))
                                .on_hover_text(format!("0x{:08X} 부터 {}바이트 · 누르면 그 자리로 갑니다", w.addr, w.len))
                                .clicked()
                            {
                                goto = Some((w.addr, w.len));
                            }
                            if ui.add(egui::Button::new(RichText::new("×").size(14.0)).frame(false)).on_hover_text("감시점 지우기").clicked() {
                                remove = Some(k);
                            }
                        });
                    }
                });
                if let Some(k) = remove {
                    self.watches.remove(k);
                }
                if let Some((a, n)) = goto {
                    self.jump_to(a, n);
                    self.follow_esp = false;
                }
            }
        });

        let font = FontId::monospace(13.0);
        let cw = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let rh = ui.fonts_mut(|f| f.row_height(&font)) + 2.0;
        // 넓으면 한 줄에 16바이트, 좁으면 8바이트
        let bpr: u32 = if ui.available_width() >= cw * 80.0 + 40.0 { 16 } else { 8 };
        let x_addr = 10.0;
        let x_hex = x_addr + 10.0 * cw;
        let bx = |j: u32| x_hex + (3 * j + u32::from(j >= bpr / 2)) as f32 * cw;
        let x_asc = x_hex + (3 * bpr + 2) as f32 * cw;
        let x_lbl = x_asc + (bpr + 2) as f32 * cw;
        // 열 머리: 주소 | 00 01 … 0F | ASCII
        let head = table_head(ui, p, &[(x_addr, "주소"), (x_asc, "ASCII")]);
        for j in 0..bpr {
            ui.painter().text(pos2(head.left() + bx(j), head.center().y), Align2::LEFT_CENTER, format!("{j:02X}"), FontId::monospace(12.0), p.weak);
        }

        // 반짝임: 처음 2초 동안 깜박이며 옅어지고, 그 뒤에는 테두리만 남는다
        let now = ui.input(|i| i.time);
        if let Some((_, _, t0)) = &mut self.flash
            && *t0 < 0.0
        {
            *t0 = now;
        }
        let flash = self.flash.map(|(a, n, t0)| {
            let t = (now - t0) as f32;
            let fade = (1.0 - t / 2.0).clamp(0.0, 1.0);
            let pulse = 0.5 + 0.5 * (t * std::f32::consts::TAU * 2.0).cos();
            (a, a + n, fade * (0.35 + 0.65 * pulse))
        });
        if flash.is_some_and(|f| f.2 > 0.0) {
            ui.ctx().request_repaint();
        }

        let total = asm::MEM_SIZE / bpr as usize;
        // show_rows 는 줄 높이에 줄 간격을 더해 위치를 계산하므로 간격을 0 으로 맞춘다
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut sa = egui::ScrollArea::vertical().id_salt(("mem", bpr)).auto_shrink([false, false]);
        if let Some(a) = self.mem_jump.take() {
            let row = (a as usize / bpr as usize).saturating_sub(3).min(total);
            sa = sa.vertical_scroll_offset(row as f32 * rh);
        }
        let c = &self.cpu;
        let prog = self.prog.as_ref();
        let written: HashSet<u32> = c.last().map(|l| l.mem.iter().map(|x| x.0).collect()).unwrap_or_default();
        let (p0, p1) = match prog.and_then(|pr| pr.at.get(&c.eip)) {
            Some(i) if c.state != State::Done && !self.dirty => (c.eip, c.eip + i.len),
            _ => (1, 0),
        };
        let sp = c.r[4];
        let size = prog.map(|pr| pr.size).unwrap_or([0; 3]);
        let editing = self.edit;
        let ctx_byte = self.mem_ctx;
        let watches = &self.watches;
        let mut act: Option<Act> = None;
        let mut new_ctx = None;
        // 줄 안의 x 위치 → 몇 번째 바이트인지 (16진수 칸 또는 ASCII 칸)
        let byte_of = |rel: f32| {
            (0..bpr)
                .find(|&j| (bx(j) - cw * 0.5..bx(j) + cw * 2.5).contains(&rel))
                .or_else(|| (0..bpr).find(|&j| (x_asc + j as f32 * cw..x_asc + (j + 1) as f32 * cw).contains(&rel)))
        };
        sa.show_rows(ui, rh, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in range {
                let a = r as u32 * bpr;
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rh), Sense::hover());
                let resp = ui.interact(rect, ui.make_persistent_id(("mrow", a)), Sense::click());
                let painter = ui.painter().clone();
                let zone = if (Sec::Text.base()..Sec::Text.base() + size[0]).contains(&a) {
                    Some(p.kw)
                } else if (Sec::Data.base()..Sec::Data.base() + size[1]).contains(&a) {
                    Some(p.ok)
                } else if (Sec::Bss.base()..Sec::Bss.base() + size[2]).contains(&a) {
                    Some(p.lbl)
                } else if a + bpr > sp.min(STACK_TOP - 4) && a < STACK_TOP {
                    Some(p.rg)
                } else {
                    None
                };
                if let Some(col) = zone {
                    painter.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, col);
                }
                let cy = rect.center().y;
                let cell = |x: f32, w: f32| Rect::from_min_max(pos2(rect.left() + x - cw * 0.5, rect.top()), pos2(rect.left() + x + w + cw * 0.5, rect.bottom()));
                let row_flash = flash.filter(|f| f.0 < a + bpr && f.1 > a);
                if let Some(f) = row_flash
                    && f.2 > 0.0
                {
                    painter.rect_filled(cell(x_addr, 8.0 * cw), 0.0, p.flash.gamma_multiply(f.2 * 0.8));
                }
                painter.text(pos2(rect.left() + x_addr, cy), Align2::LEFT_CENTER, hex8(a), font.clone(), if row_flash.is_some() { p.text } else { p.weak });
                let mut labels: Vec<String> = Vec::new();
                for j in 0..bpr {
                    let x = a + j;
                    let v = c.mem[x as usize];
                    let hx = cell(bx(j), 2.0 * cw);
                    let ax = cell(x_asc + j as f32 * cw, cw).shrink2(vec2(cw * 0.5, 0.0));
                    if (p0..p1).contains(&x) {
                        painter.rect_filled(hx, 0.0, p.sel);
                    } else if x >= sp && x < sp.wrapping_add(4) {
                        painter.rect_filled(hx, 0.0, p.esp_bg);
                    }
                    if let Some(f) = row_flash
                        && (f.0..f.1).contains(&x)
                        && f.2 > 0.0
                    {
                        painter.rect_filled(hx, 0.0, p.flash.gamma_multiply(f.2));
                        painter.rect_filled(ax, 0.0, p.flash.gamma_multiply(f.2));
                    }
                    if watches.iter().any(|w| (w.addr..w.addr + w.len).contains(&x)) {
                        painter.hline(hx.x_range(), hx.bottom() - 1.5, Stroke::new(2.0, p.watch));
                    }
                    let fg = if written.contains(&x) {
                        p.changed
                    } else if v == 0 && !(p0..p1).contains(&x) {
                        p.weak.gamma_multiply(0.75)
                    } else {
                        p.text
                    };
                    painter.text(pos2(rect.left() + bx(j), cy), Align2::LEFT_CENTER, format!("{v:02X}"), font.clone(), fg);
                    let ch = if (32..127).contains(&v) { v as char } else { '.' };
                    painter.text(
                        pos2(rect.left() + x_asc + j as f32 * cw, cy),
                        Align2::LEFT_CENTER,
                        ch.to_string(),
                        font.clone(),
                        if written.contains(&x) { p.changed } else { p.weak },
                    );
                    if let Some(n) = prog.and_then(|pr| pr.sym_by_addr.get(&x)) {
                        labels.extend(n.iter().map(|s| match s.find('.') {
                            Some(i) if i > 0 => s[i..].to_string(),
                            _ => s.clone(),
                        }));
                    }
                }
                // 찾은 자리 테두리 (반짝임이 끝나도 남는다)
                if let Some(f) = row_flash {
                    let j0 = f.0.max(a) - a;
                    let j1 = f.1.min(a + bpr) - a - 1;
                    let r = Rect::from_min_max(cell(bx(j0), 0.0).min, cell(bx(j1), 2.0 * cw).max).shrink2(vec2(0.0, 0.5));
                    painter.rect_stroke(r, 1.0, Stroke::new(1.5, p.flash), egui::StrokeKind::Inside);
                }
                if !labels.is_empty() {
                    painter.text(pos2(rect.left() + x_lbl, cy), Align2::LEFT_CENTER, labels.join(" "), FontId::proportional(12.5), p.lbl);
                }
                // 고치는 중인 바이트
                if let Some(EditT::Mem(x)) = editing
                    && (a..a + bpr).contains(&x)
                {
                    let j = x - a;
                    let r = Rect::from_min_size(pos2(rect.left() + bx(j) - cw * 0.6, rect.top()), vec2(5.5 * cw, rh));
                    if let Some(ok) = inline_edit(ui, r, &mut self.edit_buf, &mut self.edit_new, &self.edit_err, p) {
                        act = Some(if ok { Act::Commit } else { Act::Cancel });
                    }
                }
                let hovered_byte = resp.hover_pos().and_then(|pos| byte_of(pos.x - rect.left())).map(|j| a + j);
                if resp.double_clicked()
                    && let Some(x) = hovered_byte
                {
                    act = Some(Act::Edit(EditT::Mem(x)));
                }
                if resp.secondary_clicked() {
                    new_ctx = Some(hovered_byte.unwrap_or(a));
                }
                let cb = if resp.secondary_clicked() { hovered_byte.unwrap_or(a) } else { ctx_byte };
                resp.context_menu(|ui| {
                    ui.label(RichText::new(format!("0x{cb:08X}")).font(FontId::monospace(12.5)).color(p.weak));
                    if ui.button("값 고치기").clicked() {
                        act = Some(Act::Edit(EditT::Mem(cb)));
                    }
                    if ui.button("감시점 추가 (1바이트)").clicked() {
                        act = Some(Act::Watch(cb, 1));
                    }
                    if ui.button("감시점 추가 (4바이트)").clicked() {
                        act = Some(Act::Watch(cb, 4));
                    }
                });
                // 바이트에 마우스를 올리면 그 주소와 값
                if let Some(x) = hovered_byte
                    && editing != Some(EditT::Mem(x))
                {
                    let v = c.mem[x as usize];
                    let ch = if (32..127).contains(&v) { format!(" '{}'", v as char) } else { String::new() };
                    resp.on_hover_text(format!("0x{x:08X}\n값 0x{v:02X} = {v}{ch}\n\n더블클릭: 고치기 · 오른쪽 클릭: 감시점"));
                }
            }
        });
        if let Some(x) = new_ctx {
            self.mem_ctx = x;
        }
        self.apply(act);
    }

    // ── 출력 창 ──
    fn console(&mut self, ui: &mut egui::Ui, p: Pal) {
        Frame::new().inner_margin(Margin { left: 6, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label("표준 입력");
                let r = ui.add(egui::TextEdit::singleline(&mut self.stdin).hint_text("read 시스템 콜이 읽는 글자").desired_width(ui.available_width() - 60.0));
                if r.changed() {
                    self.cpu.set_stdin(&self.stdin);
                }
                if ui.button("지우기").clicked() {
                    self.cpu.out.clear();
                    self.notes.clear();
                }
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
        let mut goto = None;
        let mut undo = false;
        Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("con").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for n in &self.notes {
                    let (tag, c) = match n.kind {
                        Kind::Err => ("오류", p.err),
                        Kind::Ok => ("완료", p.ok),
                        Kind::Info => ("알림", p.weak),
                    };
                    let mut job = LayoutJob::default();
                    job.append(&format!("[{tag}] "), 0.0, TextFormat { font_id: bold(13.0), color: c, ..Default::default() });
                    if let Some(l) = n.line {
                        job.append(&format!("{}번 줄: ", l + 1), 0.0, TextFormat { font_id: FontId::proportional(13.0), color: p.acc, ..Default::default() });
                    }
                    job.append(&n.text, 0.0, TextFormat { font_id: FontId::proportional(13.0), color: if n.kind == Kind::Err { p.err } else { p.text }, ..Default::default() });
                    let resp = ui.add(egui::Label::new(job).sense(if n.line.is_some() { Sense::click() } else { Sense::hover() }).wrap());
                    if n.line.is_some() {
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("눌러서 그 줄로 이동");
                        if resp.clicked() {
                            goto = n.line;
                        }
                    }
                }
                if self.undo_code.is_some() && ui.button("이전 코드로 되돌리기").clicked() {
                    undo = true;
                }
                ui.add_space(6.0);
                ui.label(RichText::new("프로그램 출력").color(p.weak).small());
                let text = String::from_utf8_lossy(&self.cpu.out).into_owned();
                Frame::new().fill(p.gutter).stroke(Stroke::new(1.0, p.border)).inner_margin(6).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if text.is_empty() {
                        ui.label(RichText::new("(아직 출력 없음)").color(p.weak));
                    } else {
                        ui.add(egui::Label::new(mono(text, 13.5)).wrap());
                    }
                });
            });
        });
        if let Some(l) = goto {
            self.tab = Tab::Src;
            self.select_line = Some(l);
        }
        if undo && let Some(c) = self.undo_code.take() {
            self.code = c;
            self.saved_code = self.code.clone();
            self.file = None;
            workspace::store_last_file(None);
            self.compile();
        }
    }

    /// 디버그 빌드: ASMLAB_SHOT=그림.png 이면 화면을 찍어 저장하고 닫는다 (모양 확인용)
    #[cfg(debug_assertions)]
    fn take_shot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        if self.frames == 10 {
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.resolution();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    let _ = buf.save(&path);
                }
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ctx.request_repaint();
    }
}

fn help(ui: &mut egui::Ui, p: Pal) {
    egui::ScrollArea::vertical().id_salt("help").auto_shrink([false, false]).show(ui, |ui| {
        let head = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(10.0);
            ui.label(RichText::new(t).strong().size(15.0));
            ui.add_space(2.0);
        };
        // 3칸 표. egui Grid 는 줄바꿈 칸의 폭을 이전 화면에서 가져와 처음에 아주 좁게 굳어 버리므로,
        // 칸 폭을 글자 길이로 직접 정한다: 왼쪽·오른쪽은 가장 긴 글자만큼, 가운데는 남은 폭 전부.
        let table = |ui: &mut egui::Ui, _id: &str, rows: &[(&str, &str, &str)]| {
            let gap = 14.0;
            let width = |t: &str, size: f32| ui.painter().layout_no_wrap(t.to_string(), FontId::monospace(size), p.text).size().x;
            let w1 = rows.iter().map(|r| width(r.0, 13.0)).fold(0.0, f32::max).min(220.0);
            let has3 = rows.iter().any(|r| !r.2.is_empty());
            let w3 = if has3 { rows.iter().map(|r| width(r.2, 12.5)).fold(0.0, f32::max).min(260.0) } else { 0.0 };
            let total = ui.available_width() - 8.0;
            let w2 = (total - w1 - w3 - gap * if has3 { 2.0 } else { 1.0 }).max(160.0);
            let saved = ui.spacing().item_spacing;
            for (i, (a, b, c)) in rows.iter().enumerate() {
                let bg = ui.painter().add(Shape::Noop);
                let row = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.add_space(4.0);
                        let col = |ui: &mut egui::Ui, w: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
                            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                                ui.set_width(w);
                                add(ui);
                            });
                        };
                        col(ui, w1, &mut |ui| {
                            ui.add_space(4.5);
                            ui.add(egui::Label::new(mono(*a, 13.0).color(p.kw)).wrap());
                        });
                        col(ui, w2, &mut |ui| {
                            ui.add(egui::Label::new(*b).wrap());
                        });
                        if has3 {
                            col(ui, w3, &mut |ui| {
                                ui.add_space(4.5);
                                ui.add(egui::Label::new(mono(*c, 12.5).color(p.weak)).wrap());
                            });
                        }
                    })
                    .response
                    .rect;
                if i % 2 == 1 {
                    ui.painter().set(bg, Shape::rect_filled(row.expand2(vec2(0.0, 2.0)), 0.0, p.gutter));
                }
                ui.add_space(4.0);
            }
            ui.spacing_mut().item_spacing = saved;
        };
        head(ui, "메모리 지도");
        table(
            ui,
            "map",
            &[
                ("0x00000000", "널 영역 — 접근하면 오류 (널 포인터 실수 잡기)", ""),
                ("0x00001000", ".text 코드. 읽기 전용", "최대 4KB"),
                ("0x00002000", ".data 초기값이 있는 데이터 (db, dw, dd)", "최대 4KB"),
                ("0x00003000", ".bss 0으로 채워진 공간 (resb, resd)", "최대 32KB"),
                ("0x0000FFFC", "스택 시작. push 할수록 주소가 작아집니다", "ESP"),
            ],
        );
        ui.label("프로그램은 _start 또는 main 라벨에서 시작합니다. 스택 맨 위에 주소 0 이 들어 있어서 main 에서 ret 하면 프로그램이 끝납니다.");
        head(ui, "시스템 콜 — int 0x80");
        table(
            ui,
            "sys",
            &[
                ("eax = 1", "exit — 종료 코드는 ebx", "mov eax, 1"),
                ("eax = 3", "read — ebx = 0, ecx = 버퍼 주소, edx = 최대 길이 → eax = 읽은 바이트 수. 출력 칸 위 '표준 입력' 글자를 읽습니다", "mov eax, 3"),
                ("eax = 4", "write — ebx = 1, ecx = 주소, edx = 바이트 수", "mov eax, 4"),
                ("eax = 100", "ebx 를 부호 있는 10진수로 출력 + 줄바꿈 (학습용 확장, 실제 리눅스에는 없음)", "mov eax, 100"),
                ("eax = 101", "ebx 를 16진수로 출력 + 줄바꿈 (학습용 확장)", "mov eax, 101"),
            ],
        );
        head(ui, "명령어");
        table(ui, "ins", HELP);
        head(ui, "주소 지정과 지시어");
        table(
            ui,
            "dir",
            &[
                ("[ebx]", "ebx 가 가리키는 메모리", "mov eax, [ebx]"),
                ("[ebp+8]", "레지스터 + 상수", "mov eax, [ebp+8]"),
                ("[arr+ecx*4]", "기준 + 인덱스×배율(1,2,4,8) + 상수", "mov eax, [esi+ecx*4+4]"),
                ("byte / word / dword", "메모리 크기 1 / 2 / 4바이트. 레지스터가 없어 크기를 모를 때 필요", "mov dword [x], 7"),
                ("db / dw / dd", "1 / 2 / 4바이트 값 넣기. 문자열은 UTF-8 바이트", "msg db \"Hi\", 10, 0"),
                ("resb / resd", ".bss 에 공간만 예약", "buf resb 64"),
                ("equ", "이름 붙은 상수 (메모리 차지 안 함)", "len equ $ - msg"),
                ("times", "반복해서 넣기", "times 8 db 0"),
                ("$ / $$", "현재 주소 / 현재 섹션 시작 주소", ""),
                ("숫자", "10진, 0x1F, 1Fh, 0b101, 'A'", ""),
            ],
        );
        head(ui, "단축키");
        table(
            ui,
            "keys",
            &[
                ("F7, Ctrl+Enter", "컴파일", ""),
                ("F5", "실행 / 멈춤", ""),
                ("F11", "한 단계 (call 이면 함수 안으로)", ""),
                ("F10", "건너뛰기 (call 이면 함수가 돌아올 때까지)", ""),
                ("Shift+F10", "뒤로 한 단계", ""),
                ("F9", "커서가 있는 줄에 중단점 켜기/끄기 (줄 번호 클릭도 됨)", ""),
                ("Ctrl+F / Ctrl+H", "찾기 / 바꾸기. F3 다음, Shift+F3 이전", ""),
                ("Tab / Enter", "자동완성 목록이 떠 있으면 고른 단어 넣기 (↑↓ 로 고르기, Esc 닫기)", ""),
                ("더블클릭", "레지스터·스택·메모리 값 고치기 (플래그는 한 번 누르면 바뀜)", ""),
                ("오른쪽 클릭", "메모리·스택 칸에 감시점 걸기 — 값이 바뀌면 실행이 멈춤", ""),
                ("Ctrl+O / Ctrl+S", "파일 열기 / 저장 (.asm 파일을 창에 끌어다 놓아도 열립니다)", ""),
                ("Ctrl+N", "작업 폴더에 새 파일 만들기", ""),
                ("Ctrl+B", "작업 폴더 창 보이기/숨기기", ""),
                ("F2", "지금 파일 이름 바꾸기", ""),
            ],
        );
        ui.add_space(12.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_hit_detects_change() {
        let p = asm::assemble("section .data
x dd 0
section .text
_start:
 mov eax, 5
 mov [x], eax
 mov [x], eax
 hlt
").unwrap();
        let mut c = Cpu::new();
        c.load(&p, "");
        let w = vec![Watch { addr: p.labels["x"] as u32, len: 4, name: "x".into() }];
        c.step(&p);
        assert_eq!(watch_hit(&c, &w), None);
        c.step(&p);
        assert_eq!(watch_hit(&c, &w), Some((0, 0, 5)));
        // 같은 값을 다시 쓰면 바뀐 게 아니다
        c.step(&p);
        assert_eq!(watch_hit(&c, &w), None);
    }

    #[test]
    fn words_and_labels() {
        let line = "  mov eax, 1 ; mov";
        assert_eq!(word_at(line, 3).as_deref(), Some("mov"));
        assert_eq!(word_at(line, 7).as_deref(), Some("eax"));
        assert_eq!(word_at(line, 16), None);
        assert_eq!(code_labels("msg db 1
f:
.l: ret
len equ 3
 mov eax, 1"), ["msg", "f", ".l", "len"]);
        assert!(hints::describe("jge").unwrap().body.contains("SF = OF"));
        assert!(hints::describe("AL").is_some());
        assert!(hints::describe("db").is_some());
        assert!(hints::describe("msg").is_none());
    }
}
