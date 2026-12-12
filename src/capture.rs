use chrono::Local;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn from_points(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        let left = x1.min(x2).round() as i32;
        let top = y1.min(y2).round() as i32;
        let right = x1.max(x2).round() as i32;
        let bottom = y1.max(y2).round() as i32;
        Self {
            x: left,
            y: top,
            width: (right - left).max(0),
            height: (bottom - top).max(0),
        }
    }
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn screenshots_dir() -> PathBuf {
    let base = env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("Pictures"));
    let dir = base.join("Screenshots");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn recordings_dir() -> PathBuf {
    let base = env::var_os("XDG_VIDEOS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("Videos"));
    let dir = base.join("Recordings");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn notify(title: &str, body: &str, icon: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "niri-shift-s", "-i", icon, title, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn copy_image_to_clipboard(path: &Path) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&bytes);
    }
    let _ = child.wait();
}

pub fn copy_file_to_clipboard(path: &Path) {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let uri = format!("file://{}\r\n", abs.to_string_lossy());
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", "text/uri-list"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(uri.as_bytes());
    }
    let _ = child.wait();
}

pub fn save_screenshot(
    source_image: &Path,
    region: Option<Rect>,
    logical_width: i32,
    logical_height: i32,
) -> Result<PathBuf, String> {
    let timestamp = Local::now().format("%Y-%m-%d_%H-%M-%S");
    let out_path = screenshots_dir().join(format!("Screenshot_{timestamp}.png"));

    let img = image::open(source_image)
        .map_err(|e| format!("Failed to open captured image: {e}"))?;

    if let Some(r) = region {
        let sx = img.width() as f64 / logical_width.max(1) as f64;
        let sy = img.height() as f64 / logical_height.max(1) as f64;

        let left = ((r.x as f64 * sx).round() as i64).clamp(0, img.width() as i64 - 1) as u32;
        let top = ((r.y as f64 * sy).round() as i64).clamp(0, img.height() as i64 - 1) as u32;
        let right = (((r.x + r.width) as f64 * sx).round() as i64)
            .clamp(left as i64 + 1, img.width() as i64) as u32;
        let bottom = (((r.y + r.height) as f64 * sy).round() as i64)
            .clamp(top as i64 + 1, img.height() as i64) as u32;

        let cropped = img.crop_imm(left, top, right - left, bottom - top);
        cropped
            .save(&out_path)
            .map_err(|e| format!("Failed to save cropped screenshot: {e}"))?;
    } else {
        img.save(&out_path)
            .map_err(|e| format!("Failed to save screenshot: {e}"))?;
    }

    copy_image_to_clipboard(&out_path);
    let name = out_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    notify(
        "Screenshot saved",
        &format!("Copied to clipboard & saved to\n{name}"),
        "camera-photo",
    );
    Ok(out_path)
}

pub struct ScreenRecorder {
    child: Option<Child>,
    output_path: Option<PathBuf>,
}

impl ScreenRecorder {
    pub fn new() -> Self {
        Self {
            child: None,
            output_path: None,
        }
    }

    pub fn start(
        &mut self,
        output_name: &str,
        output_x: i32,
        output_y: i32,
        region: Option<Rect>,
        scale: f64,
        fps: u32,
        include_audio: bool,
    ) -> Result<PathBuf, String> {
        let timestamp = Local::now().format("%Y-%m-%d_%H-%M-%S");
        let out_path = recordings_dir().join(format!("Recording_{timestamp}.mp4"));

        let mut cmd = Command::new("gpu-screen-recorder");
        if let Some(r) = region {
            // Even dimensions for hardware video encoders; use global coordinates
            let w = (((r.width as f64 * scale).round() as i32) & !1).max(2);
            let h = (((r.height as f64 * scale).round() as i32) & !1).max(2);
            let x = output_x + ((r.x as f64 * scale).round() as i32).max(0);
            let y = output_y + ((r.y as f64 * scale).round() as i32).max(0);
            cmd.args(["-w", "region", "-region", &format!("{w}x{h}+{x}+{y}")]);
        } else {
            cmd.args(["-w", output_name]);
        }

        cmd.args(["-f", &fps.to_string(), "-o", &out_path.to_string_lossy()]);
        if include_audio {
            cmd.args(["-a", "default_output"]);
        }

        let child = cmd
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| {
                format!(
                    "Failed to start gpu-screen-recorder ({e}). Enable programs.gpu-screen-recorder.enable = true in NixOS."
                )
            })?;

        self.child = Some(child);
        self.output_path = Some(out_path.clone());
        Ok(out_path)
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(child) = self.child.as_mut() {
            matches!(child.try_wait(), Ok(None))
        } else {
            false
        }
    }

    pub fn stop(&mut self) -> Option<PathBuf> {
        let mut child = self.child.take()?;
        let out_path = self.output_path.take();

        if matches!(child.try_wait(), Ok(None)) {
            let pid = child.id().to_string();
            let _ = Command::new("kill")
                .args(["-INT", &pid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();

            for _ in 0..80 {
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        if let Some(path) = out_path {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() > 0 {
                    copy_file_to_clipboard(&path);
                    let name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    notify(
                        "Recording saved",
                        &format!("Copied to clipboard & saved to\n{name}"),
                        "media-record",
                    );
                    return Some(path);
                }
            }
        }

        notify(
            "Recording failed",
            "gpu-screen-recorder exited without saving a recording.",
            "dialog-error",
        );
        None
    }
}
