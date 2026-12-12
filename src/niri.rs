use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct OutputInfo {
    pub name: String,
    pub logical_x: i32,
    pub logical_y: i32,
    pub logical_width: i32,
    pub logical_height: i32,
    pub scale: f64,
}

#[derive(Deserialize)]
struct RawLogical {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
}

#[derive(Deserialize)]
struct RawOutput {
    name: String,
    logical: Option<RawLogical>,
}

pub fn get_focused_output() -> Result<OutputInfo, String> {
    let output = Command::new("niri")
        .args(["msg", "-j", "focused-output"])
        .output()
        .map_err(|e| format!("Failed to run niri msg: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("niri msg focused-output failed: {stderr}"));
    }

    let raw: RawOutput = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Failed to parse focused-output JSON: {e}"))?;

    let logical = raw.logical.unwrap_or(RawLogical {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
    });

    Ok(OutputInfo {
        name: raw.name,
        logical_x: logical.x,
        logical_y: logical.y,
        logical_width: logical.width,
        logical_height: logical.height,
        scale: logical.scale,
    })
}

pub fn capture_focused_screen(dest: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create capture directory: {e}"))?;
    }

    let abs_path = if dest.is_absolute() {
        dest.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("Failed to get cwd: {e}"))?
            .join(dest)
    };

    let output = Command::new("niri")
        .args([
            "msg",
            "action",
            "screenshot-screen",
            "--path",
            &abs_path.to_string_lossy(),
            "--show-pointer",
            "false",
            "--write-to-disk",
            "true",
        ])
        .output()
        .map_err(|e| format!("Failed to run niri screenshot-screen: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("niri screenshot-screen failed: {stderr}"));
    }

    Ok(abs_path)
}
