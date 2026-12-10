//! 빌드할 때 exe 파일 안에 아이콘과 버전 정보를 넣는다 (탐색기·작업 표시줄에 보이는 그림).
//!
//! 그림은 src/app_icon.rs 가 그리므로 따로 둔 .ico 파일이 없다. 자원 컴파일러(GNU 는 windres,
//! MSVC 는 rc.exe)가 없으면 경고만 하고 아이콘 없이 빌드한다.

#[path = "src/app_icon.rs"]
mod app_icon;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/app_icon.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let path = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("asm-lab.ico");
    std::fs::write(&path, ico(&[16, 20, 24, 32, 40, 48, 64, 256])).expect("아이콘 파일을 쓰지 못했습니다");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(path.to_str().unwrap()).set("ProductName", "ASM LAB").set("FileDescription", "ASM LAB");
    if let Err(e) = res.compile() {
        println!("cargo:warning=exe 아이콘 없이 빌드합니다: {e}");
    }
}

/// 여러 크기를 담은 .ico 파일 (크기마다 32비트 BMP)
fn ico(sizes: &[usize]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&n| bmp(n)).collect();
    let mut out = Vec::new();
    for v in [0u16, 1, sizes.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let mut offset = 6 + 16 * sizes.len();
    for (&n, img) in sizes.iter().zip(&images) {
        // 256 은 0 으로 적는다
        out.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((img.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += img.len();
    }
    out.extend(images.concat());
    out
}

/// .ico 안의 그림 하나: 머리말 + BGRA (아래에서 위로) + 1비트 마스크
fn bmp(n: usize) -> Vec<u8> {
    let px = app_icon::rgba(n);
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes());
    out.extend((n as i32).to_le_bytes());
    // 높이는 그림과 마스크를 합친 값
    out.extend((n as i32 * 2).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]);
    for row in px.chunks(n * 4).rev() {
        for p in row.chunks(4) {
            out.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    let mut mask_row = vec![0u8; n.div_ceil(32) * 4];
    for row in px.chunks(n * 4).rev() {
        mask_row.fill(0);
        for (x, p) in row.chunks(4).enumerate() {
            if p[3] == 0 {
                mask_row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend(&mask_row);
    }
    out
}
