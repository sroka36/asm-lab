//! 작업 폴더: 내 .asm 파일을 모아 두는 폴더와 그 안의 파일 목록

use std::path::{Path, PathBuf};

/// 목록에 보여 줄 파일 확장자
pub const EXTS: &[&str] = &["asm", "s", "nasm", "inc", "txt"];

/// 새 파일을 만들 때 넣는 뼈대
pub const TEMPLATE: &str = "; 새 프로그램

section .data

section .text
global _start
_start:

    mov eax, 1          ; 1 = exit
    mov ebx, 0          ; 종료 코드 0
    int 0x80
";

/// 설정 파일을 두는 곳 (%APPDATA%\\asm-lab)
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("asm-lab"))
}

fn read_config(name: &str) -> Option<String> {
    let s = std::fs::read_to_string(config_dir()?.join(name)).ok()?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn write_config(name: &str, v: &str) {
    // 디버그 빌드의 화면 확인 실행은 진짜 설정을 건드리지 않는다
    #[cfg(debug_assertions)]
    if std::env::var_os("ASMLAB_WS").is_some() || std::env::var_os("ASMLAB_SHOT").is_some() {
        return;
    }
    if let Some(d) = config_dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(name), v);
    }
}

/// 처음 쓰는 작업 폴더: 프로그램(asm-lab.exe)이 있는 폴더의 workspace
pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("workspace"))) {
        return d;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let docs = home.join("Documents");
    if docs.is_dir() { docs.join("ASM LAB") } else { home.join("ASM LAB") }
}

/// 저장해 둔 작업 폴더 (없으면 기본 폴더). 폴더가 없으면 만든다.
pub fn load_dir() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(d) = std::env::var_os("ASMLAB_WS") {
        return PathBuf::from(d);
    }
    let d = read_config("workspace.txt").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(default_dir);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn store_dir(d: &Path) {
    write_config("workspace.txt", &d.to_string_lossy());
}

/// 마지막에 열어 둔 파일 (다음에 켤 때 다시 연다)
pub fn load_last_file() -> Option<PathBuf> {
    read_config("last_file.txt").map(PathBuf::from).filter(|p| p.is_file())
}

pub fn store_last_file(p: Option<&Path>) {
    write_config("last_file.txt", &p.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
}

/// 목록의 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// 들여쓰기 단계 (작업 폴더 바로 아래가 0)
    pub depth: usize,
    pub is_dir: bool,
}

pub fn is_source(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// 폴더 안의 하위 폴더와 소스 파일 (폴더 먼저, 이름 순, 3단계까지)
pub fn scan(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Entry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            dirs.push((name, path));
        } else if is_source(&path) {
            files.push((name, path));
        }
    }
    let key = |s: &String| s.to_lowercase();
    dirs.sort_by_key(|(n, _)| key(n));
    files.sort_by_key(|(n, _)| key(n));
    for (name, path) in dirs {
        out.push(Entry { path: path.clone(), name, depth, is_dir: true });
        if depth < 2 {
            walk(&path, depth + 1, out);
        }
    }
    for (name, path) in files {
        out.push(Entry { path, name, depth, is_dir: false });
    }
}

/// 폴더 안에서 겹치지 않는 새 파일 이름: "새 프로그램.asm", "새 프로그램 2.asm", …
pub fn unique_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{stem} {i}.{ext}"))).find(|p| !p.exists()).unwrap()
}

/// 이름 바꾸기 칸에 쓴 이름 검사. 확장자가 없으면 .asm 을 붙인다.
pub fn check_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("이름을 적어 주세요".into());
    }
    if let Some(c) = n.chars().find(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err(format!("이름에 '{c}' 는 쓸 수 없습니다"));
    }
    if n.ends_with('.') || n == "." || n == ".." {
        return Err("이름이 점으로 끝나면 안 됩니다".into());
    }
    Ok(if is_source(Path::new(n)) { n.to_string() } else { format!("{n}.asm") })
}

/// 파일이나 폴더를 휴지통으로 옮긴다 (Windows). 다른 운영체제에서는 바로 지운다.
pub fn trash(p: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::os::windows::ffi::OsStrExt;
        #[repr(C)]
        #[allow(non_snake_case)]
        struct ShFileOpW {
            hwnd: *mut c_void,
            wFunc: u32,
            pFrom: *const u16,
            pTo: *const u16,
            fFlags: u16,
            fAnyOperationsAborted: i32,
            hNameMappings: *mut c_void,
            lpszProgressTitle: *const u16,
        }
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHFileOperationW(op: *mut ShFileOpW) -> i32;
        }
        const FO_DELETE: u32 = 3;
        // 되돌리기 가능(휴지통) · 확인 창 없음(앱에서 이미 물음) · 진행 창 없음 · 오류 창 없음
        const FLAGS: u16 = 0x0040 | 0x0010 | 0x0004 | 0x0400;
        let abs = std::path::absolute(p).map_err(|e| e.to_string())?;
        // 경로는 끝에 0 이 두 개 있어야 한다 (여러 경로 목록 형식)
        let mut from: Vec<u16> = abs.as_os_str().encode_wide().collect();
        from.extend([0, 0]);
        let mut op = ShFileOpW {
            hwnd: std::ptr::null_mut(),
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: FLAGS,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        // SAFETY: op 와 from 은 호출이 끝날 때까지 살아 있고, from 은 0 두 개로 끝난다
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted != 0 {
            return Err(format!("휴지통으로 옮기지 못했습니다 (오류 코드 0x{r:X})"));
        }
        if p.exists() {
            return Err("휴지통으로 옮기지 못했습니다".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let r = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        r.map_err(|e| e.to_string())
    }
}

/// 탐색기에서 폴더를 열거나 (select 가 참이면) 파일을 골라 보여 준다
pub fn reveal(p: &Path, select: bool) {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("explorer");
        if select {
            let mut a = std::ffi::OsString::from("/select,");
            a.push(p);
            c.arg(a);
        } else {
            c.arg(p);
        }
        let _ = c.spawn();
    }
    #[cfg(not(windows))]
    {
        let target = if select { p.parent().unwrap_or(p) } else { p };
        let _ = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(target).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("asmlab-ws-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names() {
        assert_eq!(check_name(" hello ").unwrap(), "hello.asm");
        assert_eq!(check_name("a.s").unwrap(), "a.s");
        assert_eq!(check_name("v1.2").unwrap(), "v1.2.asm");
        assert!(check_name("").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a.").is_err());
    }

    #[test]
    fn scan_and_unique() {
        let d = tmp("scan");
        std::fs::write(d.join("b.asm"), "").unwrap();
        std::fs::write(d.join("A.asm"), "").unwrap();
        std::fs::write(d.join("note.md"), "").unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub").join("c.s"), "").unwrap();
        std::fs::create_dir(d.join(".git")).unwrap();
        let names: Vec<(String, usize, bool)> = scan(&d).into_iter().map(|e| (e.name, e.depth, e.is_dir)).collect();
        assert_eq!(names, vec![("sub".into(), 0, true), ("c.s".into(), 1, false), ("A.asm".into(), 0, false), ("b.asm".into(), 0, false)]);
        assert_eq!(unique_name(&d, "b", "asm"), d.join("b 2.asm"));
        assert_eq!(unique_name(&d, "new", "asm"), d.join("new.asm"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
