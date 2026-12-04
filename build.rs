use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use chrono::{Datelike, Local, Timelike};

fn main() {
    // Force build.rs to re-run on each build so yy.mmdd.hhMM reflects real build time.
    println!("cargo:rerun-if-changed=build_timestamp_trigger");

    let now = Local::now();
    let yy = (now.year() % 100).max(0) as u32;
    let mmdd = now.month() * 100 + now.day();
    let hhmm = now.hour() * 100 + now.minute();

    let version_str = format!("{:02}.{:04}.{:04}", yy, mmdd, hhmm);
    println!("cargo:rustc-env=APP_BUILD_VERSION={}", version_str);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let rc_path = out_dir.join("app.rc");
        let res_path = out_dir.join("app_res.o");

        let rc_content = format!(
            r#"#include <winver.h>

VS_VERSION_INFO VERSIONINFO
FILEVERSION {yy},{mmdd},{hhmm},0
PRODUCTVERSION {yy},{mmdd},{hhmm},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
FILESUBTYPE VFT2_UNKNOWN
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
            yy = yy,
            mmdd = mmdd,
            hhmm = hhmm,
            ver = version_str
        );

        fs::write(&rc_path, rc_content).expect("Failed to write app.rc");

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

        if let Ok(s) = status {
            if s.success() {
                println!("cargo:rustc-link-arg={}", res_path.display());
            } else {
                println!("cargo:warning=windres exited with non-zero status");
            }
        } else {
            println!("cargo:warning=windres not found, skipping Windows version resource");
        }
    }
}
