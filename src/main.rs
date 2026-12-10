// 릴리스 빌드에서는 검은 콘솔 창 없이 GUI 창만 뜨게 한다
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod asm;
mod cpu;
mod examples;
mod gui;
mod hints;
mod icons;
mod trace_export;
mod workspace;

fn main() {
    if let Err(e) = gui::run() {
        eprintln!("ASM LAB 을 시작하지 못했습니다: {e}");
        std::process::exit(1);
    }
}
