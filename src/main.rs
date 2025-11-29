use std::{
    process::{Command, Stdio},
    io::{self, Read, Write},
    thread,
    time,
};

use image::RgbImage;
use clap::Parser;

const ASCII_CHARS: &[u8] = b"@%#*+=-:. ";

fn pixel_to_ascii_rgb(r: u8, g: u8, b: u8) -> char {
    let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32).round();
    let scale = ASCII_CHARS.len() as f32 / 256.0;
    let mut idx = (lum * scale).floor() as usize;
    if idx >= ASCII_CHARS.len() {
        idx = ASCII_CHARS.len() - 1;
    }
    ASCII_CHARS[idx] as char
}

fn frame_to_ascii(img: &RgbImage) -> String {
    let (w, h) = img.dimensions();
    let mut out = String::with_capacity(((w + 1) * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let pixel = img.get_pixel(x, y);
            out.push(pixel_to_ascii_rgb(pixel[0], pixel[1], pixel[2]));
        }
        out.push('\n');
    }
    out
}

struct CursorGuard;

impl CursorGuard {
    fn new() -> Self {
        print!("\x1B[?25l\x1B[2J\x1B[H");
        let _ = io::stdout().flush();
        Self
    }
}

impl Drop for CursorGuard {
    fn drop(&mut self) {
        print!("\x1B[?25h\x1B[H");
        let _ = io::stdout().flush();
    }
}

#[derive(Parser)]
#[clap(version, author, about = "Convert video to ASCII art", arg_required_else_help = true)]
struct Args {
    video_path: String,
    width: u32,
}

fn main() {
    let args = Args::parse();
    let path = &args.video_path;
    let width = args.width;

    let probe = Command::new("ffprobe")
        .args(&[
            "-v", "error",
            "-select_streams", "v:0",
            "-show_entries", "stream=width,height",
            "-of", "csv=p=0",
            path,
        ])
        .output()
        .expect("Failed to run ffprobe");
    let dims = String::from_utf8_lossy(&probe.stdout);
    let mut parts = dims.trim().split(',');
    let orig_w: u32 = parts.next().unwrap().parse().unwrap();
    let orig_h: u32 = parts.next().unwrap().parse().unwrap();

    let aspect_ratio = orig_h as f32 / orig_w as f32;
    let new_height = (aspect_ratio * width as f32 * 0.55) as u32;

    let fps_probe = Command::new("ffprobe")
        .args(&[
            "-v", "error",
            "-select_streams", "v:0",
            "-show_entries", "stream=r_frame_rate",
            "-of", "default=noprint_wrappers=1:nokey=1",
            path,
        ])
        .output()
        .expect("Failed to run ffprobe for fps");
    let fps_str = String::from_utf8_lossy(&fps_probe.stdout).trim().to_string();
    let fps: f64 = if let Some((num, den)) = fps_str.split_once('/') {
        let num: f64 = num.parse().unwrap_or(30.0);
        let den: f64 = den.parse().unwrap_or(1.0);
        num / den
    } else {
        fps_str.parse().unwrap_or(30.0)
    };

    let mut child = Command::new("ffmpeg")
        .args(&[
            "-i", path,
            "-vf", &format!("scale={}x{}", width, new_height),
            "-f", "image2pipe",
            "-vcodec", "rawvideo",
            "-pix_fmt", "rgb24",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn ffmpeg");

    let mut stdout = child.stdout.take().expect("Failed to capture ffmpeg stdout");
    let frame_size = (width * new_height * 3) as usize;
    let mut frame_buf = vec![0u8; frame_size];

    let _cursor = CursorGuard::new();

    loop {
        if stdout.read_exact(&mut frame_buf).is_err() {
            break; // EOF
        }

        let rgb = RgbImage::from_raw(width, new_height, frame_buf.clone())
            .expect("Frame buffer has wrong size");

        let ascii_frame = frame_to_ascii(&rgb);
        print!("\x1B[H{}", ascii_frame);
        let _ = io::stdout().flush();

        thread::sleep(time::Duration::from_secs_f64(1.0 / fps));
    }
}
