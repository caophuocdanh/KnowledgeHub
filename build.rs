use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{Datelike, Local, Timelike};

fn render_icon_bgra_topdown(size: u32) -> Vec<u8> {
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    let scale = 32.0 / (size.max(1) as f32);

    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let nx = (x as f32 + 0.5) * scale;
            let ny = (y as f32 + 0.5) * scale;

            let dx = if nx < 6.0 {
                6.0 - nx
            } else if nx > 26.0 {
                nx - 26.0
            } else {
                0.0
            };
            let dy = if ny < 6.0 {
                6.0 - ny
            } else if ny > 26.0 {
                ny - 26.0
            } else {
                0.0
            };

            if dx * dx + dy * dy > 36.0 {
                bgra[idx + 3] = 0;
                continue;
            }

            let is_k_stem = (9.0..=12.8).contains(&nx) && (7.0..=25.0).contains(&ny);
            let is_k_upper = nx >= 12.5
                && nx <= 23.0
                && ny >= 7.0
                && ny <= 16.5
                && (nx + ny >= 27.0 && nx + ny <= 31.5);
            let is_k_lower = nx >= 12.5
                && nx <= 23.0
                && ny >= 15.0
                && ny <= 25.0
                && ((nx - ny).abs() <= 2.3);

            if is_k_stem || is_k_upper || is_k_lower {
                bgra[idx] = 255;
                bgra[idx + 1] = 255;
                bgra[idx + 2] = 255;
                bgra[idx + 3] = 255;
            } else {
                // BGRA for #2563EB (R=37, G=99, B=235)
                bgra[idx] = 235;
                bgra[idx + 1] = 99;
                bgra[idx + 2] = 37;
                bgra[idx + 3] = 255;
            }
        }
    }
    bgra
}

fn build_ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &size in sizes {
        let topdown = render_icon_bgra_topdown(size);
        let mask_row_bytes = ((size + 31) / 32 * 4) as usize;
        let mask_size = mask_row_bytes * size as usize;
        let pixel_bytes = (size * size * 4) as u32;

        let mut img = Vec::with_capacity(40 + pixel_bytes as usize + mask_size);
        // BITMAPINFOHEADER (40 bytes)
        img.extend_from_slice(&40u32.to_le_bytes());
        img.extend_from_slice(&(size as i32).to_le_bytes());
        img.extend_from_slice(&((size * 2) as i32).to_le_bytes());
        img.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        img.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
        img.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
        img.extend_from_slice(&pixel_bytes.to_le_bytes());
        img.extend_from_slice(&0i32.to_le_bytes());
        img.extend_from_slice(&0i32.to_le_bytes());
        img.extend_from_slice(&0u32.to_le_bytes());
        img.extend_from_slice(&0u32.to_le_bytes());

        // Bottom-up BGRA scanlines
        for y in (0..size).rev() {
            let row_start = (y * size * 4) as usize;
            let row_end = row_start + (size * 4) as usize;
            img.extend_from_slice(&topdown[row_start..row_end]);
        }
        // 1bpp AND mask (all 0s; 32bpp alpha channel defines transparency)
        img.resize(img.len() + mask_size, 0);
        images.push((size, img));
    }

    let count = images.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes()); // type 1 = icon
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (images.len() as u32) * 16;
    for (size, data) in &images {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        ico.push(dim);
        ico.push(dim);
        ico.push(0);
        ico.push(0);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in images {
        ico.extend_from_slice(&data);
    }

    ico
}

fn find_windows_sdk_rc() -> Option<PathBuf> {
    if let Ok(status) = Command::new("rc.exe").arg("/?").output() {
        if status.status.success() || !status.stdout.is_empty() || !status.stderr.is_empty() {
            return Some(PathBuf::from("rc.exe"));
        }
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return Some(latest);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build_timestamp_trigger");

    let now = Local::now();
    let yy = (now.year() % 100).max(0) as u32;
    let mmdd = now.month() * 100 + now.day();
    let hhmm = now.hour() * 100 + now.minute();

    let version_str = format!("{:02}.{:04}.{:04}", yy, mmdd, hhmm);
    println!("cargo:rustc-env=APP_BUILD_VERSION={}", version_str);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let ico_path = out_dir.join("app.ico");
        let rc_path = out_dir.join("app.rc");

        let ico_bytes = build_ico_bytes(&[16, 32, 48]);
        fs::write(&ico_path, ico_bytes).expect("Failed to write app.ico");

        let ico_escaped = ico_path.display().to_string().replace('\\', "\\\\");
        let rc_content = format!(
            r#"1 ICON "{ico}"

1 VERSIONINFO
FILEVERSION {yy},{mmdd},{hhmm},0
PRODUCTVERSION {yy},{mmdd},{hhmm},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x00040004L
FILETYPE 0x00000001L
FILESUBTYPE 0x00000000L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "KnowledgeHub\0"
            VALUE "FileDescription", "KnowledgeHub - Internal Office Knowledge Base\0"
            VALUE "FileVersion", "{ver}\0"
            VALUE "InternalName", "KnowledgeHub\0"
            VALUE "LegalCopyright", "Copyright (c) 2026 caophuocdanh\0"
            VALUE "OriginalFilename", "KnowledgeHub.exe\0"
            VALUE "ProductName", "KnowledgeHub\0"
            VALUE "ProductVersion", "{ver}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#,
            ico = ico_escaped,
            yy = yy,
            mmdd = mmdd,
            hhmm = hhmm,
            ver = version_str
        );

        fs::write(&rc_path, rc_content).expect("Failed to write app.rc");

        let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
        if target_env == "msvc" {
            let res_path = out_dir.join("app.res");
            if let Some(rc_exe) = find_windows_sdk_rc() {
                let status = Command::new(&rc_exe)
                    .args([
                        "/nologo",
                        "/fo",
                        res_path.to_str().unwrap(),
                        rc_path.to_str().unwrap(),
                    ])
                    .status();
                if matches!(status, Ok(s) if s.success()) {
                    println!("cargo:rustc-link-arg-bins={}", res_path.display());
                } else {
                    println!("cargo:warning=rc.exe exited with non-zero status");
                }
            } else {
                println!("cargo:warning=rc.exe not found, skipping Windows icon & version resource");
            }
        } else {
            let res_path = out_dir.join("app_res.o");
            let status = Command::new("windres")
                .args([
                    "-i",
                    rc_path.to_str().unwrap(),
                    "-o",
                    res_path.to_str().unwrap(),
                    "-O",
                    "coff",
                ])
                .status();

            if matches!(status, Ok(s) if s.success()) {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            } else {
                println!("cargo:warning=windres not found or failed, skipping Windows resource");
            }
        }
    }
}
