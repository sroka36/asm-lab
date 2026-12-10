//! 앱 아이콘 그림: 파란 칩. 창 아이콘(gui.rs)과 exe 파일 아이콘(build.rs)이 함께 쓴다.

/// 64×64 좌표계의 한 점의 색. 빈 곳은 None
fn color(x: f32, y: f32) -> Option<[u8; 3]> {
    let inside = |v: f32| (12.0..52.0).contains(&v);
    // 다리: 변마다 5개, 4칸 너비에 8칸 간격
    let tooth = |v: f32| (14.0..50.0).contains(&v) && (v - 14.0) % 8.0 < 4.0;
    let edge = |v: f32| (4.0..60.0).contains(&v);
    if inside(x) && inside(y) {
        let dot = (x - 24.0).powi(2) + (y - 24.0).powi(2) < 25.0;
        Some(if dot { [224, 17, 95] } else { [21, 70, 196] })
    } else if (edge(x) && tooth(y)) || (edge(y) && tooth(x)) {
        Some([140, 150, 175])
    } else {
        None
    }
}

/// n×n 크기의 RGBA 그림 (위에서 아래로). 점마다 8×8 로 나눠 평균을 내서 작은 크기도 매끈하게
pub fn rgba(n: usize) -> Vec<u8> {
    const S: usize = 8;
    let step = 64.0 / (n * S) as f32;
    let mut out = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (mut sum, mut hit) = ([0u32; 3], 0u32);
            for k in 0..S * S {
                let (sx, sy) = (x * S + k % S, y * S + k / S);
                if let Some(c) = color((sx as f32 + 0.5) * step, (sy as f32 + 0.5) * step) {
                    hit += 1;
                    for i in 0..3 {
                        sum[i] += c[i] as u32;
                    }
                }
            }
            let d = hit.max(1);
            out.extend([(sum[0] / d) as u8, (sum[1] / d) as u8, (sum[2] / d) as u8, (hit * 255 / (S * S) as u32) as u8]);
        }
    }
    out
}
