use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

const ICON_SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_NEUTRAL: u16 = 0;
const DIB_HEADER_LEN: u32 = 40;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let res_path = out_dir.join("logilite.res");
    std::fs::write(&res_path, build_resource_file()).expect("write icon resource");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
        return;
    }
    match convert_to_coff(&res_path, &out_dir.join("logilite-icon.o")) {
        Ok(object) => println!("cargo:rustc-link-arg-bins={}", object.display()),
        Err(e) => println!("cargo:warning=exe icon skipped, windres failed: {e}"),
    }
}

fn convert_to_coff(res_path: &Path, object: &Path) -> Result<PathBuf, String> {
    let output = Command::new("windres")
        .args(["-J", "res", "-O", "coff", "-i"])
        .arg(res_path)
        .arg("-o")
        .arg(object)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(object.to_path_buf())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn build_resource_file() -> Vec<u8> {
    let mut file = Vec::new();
    push_resource(&mut file, 0, 0, &[]);

    let mut group = Vec::new();
    push_u16s(&mut group, &[0, 1, ICON_SIZES.len() as u16]);
    for (index, &size) in ICON_SIZES.iter().enumerate() {
        let id = index as u16 + 1;
        let dib = icon_dib(size);
        let dimension = if size >= 256 { 0 } else { size as u8 };
        group.extend_from_slice(&[dimension, dimension, 0, 0]);
        push_u16s(&mut group, &[1, 32]);
        group.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        push_u16s(&mut group, &[id]);
        push_resource(&mut file, RT_ICON, id, &dib);
    }
    push_resource(&mut file, RT_GROUP_ICON, 1, &group);
    file
}

fn icon_dib(size: usize) -> Vec<u8> {
    let rgba = icon::render_app_icon(size);
    let mask_len = size.div_ceil(32) * 4 * size;
    let mut dib = Vec::with_capacity(DIB_HEADER_LEN as usize + rgba.len() + mask_len);
    dib.extend_from_slice(&DIB_HEADER_LEN.to_le_bytes());
    dib.extend_from_slice(&(size as u32).to_le_bytes());
    dib.extend_from_slice(&(size as u32 * 2).to_le_bytes());
    push_u16s(&mut dib, &[1, 32]);
    dib.extend_from_slice(&[0; 24]);
    for row in rgba.chunks_exact(size * 4).rev() {
        for px in row.as_chunks::<4>().0.iter() {
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    dib.resize(dib.len() + mask_len, 0);
    dib
}

fn push_resource(file: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(&32u32.to_le_bytes());
    push_u16s(file, &[0xFFFF, kind, 0xFFFF, name]);
    file.extend_from_slice(&0u32.to_le_bytes());
    push_u16s(file, &[0x1010, LANG_NEUTRAL]);
    file.extend_from_slice(&[0; 8]);
    file.extend_from_slice(data);
    file.resize(file.len().next_multiple_of(4), 0);
}

fn push_u16s(out: &mut Vec<u8>, values: &[u16]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}
