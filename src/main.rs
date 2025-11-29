use std::{
    process::{Command, Stdio},
    io::{self, Read, Write},
    thread,
    time,
};

use image::RgbImage;
use clap::Parser;

const PALETTE_SIMPLE: &[u8] = b"@%#*+=-:. ";
const PALETTE_DETAILED: &[u8] = b"$@B%8&WM#*oahkbdpqwmZO0QLCJUYXzcvunxrjft/\\|()1{}[]?-_+~<>i!lI;:,\"^`'. ";
const PALETTE_INVERTED: &[u8] = b" .:-=+*#%@";

fn pixel_to_ascii_rgb(r: u8, g: u8, b: u8, ascii_chars: &[u8]) -> char {
    let gamma = 2.2f32;
    let rf = (r as f32 / 255.0).powf(gamma);
    let gf = (g as f32 / 255.0).powf(gamma);
    let bf = (b as f32 / 255.0).powf(gamma);
    let lum_lin = 0.299 * rf + 0.587 * gf + 0.114 * bf;
    let lum = (lum_lin.powf(1.0 / gamma) * 255.0).clamp(0.0, 255.0);
    let scale = ascii_chars.len() as f32 / 256.0;
    let mut idx = (lum * scale).floor() as usize;
    if idx >= ascii_chars.len() {
        idx = ascii_chars.len() - 1;
    }
    ascii_chars[idx] as char
}

fn frame_to_ascii(img: &RgbImage, ascii_chars: &[u8]) -> String {
    let (w, h) = img.dimensions();
    let mut out = String::with_capacity(((w + 1) * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let pixel = img.get_pixel(x, y);
            out.push(pixel_to_ascii_rgb(pixel[0], pixel[1], pixel[2], ascii_chars));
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
    #[clap(long = "no-color")]
    no_color: bool,
    #[clap(long = "palette")]
    palette: Option<u8>,
}

fn main() {
    let args = Args::parse();
    let path = &args.video_path;
    let width = args.width;
    
    let ascii_chars: &[u8] = match args.palette {
        Some(1) => PALETTE_SIMPLE,
        Some(3) => PALETTE_INVERTED,
        Some(2) | None => PALETTE_DETAILED,
        _ => PALETTE_DETAILED,
    };

    let color_enabled = !args.no_color;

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

        if color_enabled {
            // colored rendering: set 24-bit foreground per character
            print!("\x1B[H");
            // simpler: render per-pixel with color
            for y in 0..new_height {
                for x in 0..width {
                    let p = rgb.get_pixel(x, y);
                    let ch = pixel_to_ascii_rgb(p[0], p[1], p[2], ascii_chars);
                    print!("\x1B[38;2;{};{};{}m{}\x1B[0m", p[0], p[1], p[2], ch);
                }
                println!();
            }
            let _ = io::stdout().flush();
        } else {
            let ascii_frame = frame_to_ascii(&rgb, ascii_chars);
            print!("\x1B[H{}", ascii_frame);
            let _ = io::stdout().flush();
        }

        thread::sleep(time::Duration::from_secs_f64(1.0 / fps));
    }
}
