use std::{
    process::{Command, Stdio},
    io::Read,
    thread,
    time,
};

use image::{DynamicImage, RgbImage};
use clap::Parser;

const ASCII_CHARS: &[u8] = b"@%#*+=-:. ";

fn pixel_to_ascii(brightness: u8) -> char {
    let scale = ASCII_CHARS.len() as f32 / 256.0;
    let index = (brightness as f32 * scale).floor() as usize;
    ASCII_CHARS[index] as char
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

    // probe video frame rate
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

    loop {
        if stdout.read_exact(&mut frame_buf).is_err() {
            break; // EOF
        }

        let rgb = RgbImage::from_raw(width, new_height, frame_buf.clone())
            .expect("Frame buffer has wrong size");
        let dyn_img = DynamicImage::ImageRgb8(rgb);

        let gray = dyn_img.to_luma8();

        print!("\x1B[2J\x1B[1;1H");

        for y in 0..new_height {
            for x in 0..width {
                let brightness = gray.get_pixel(x, y)[0];
                print!("{}", pixel_to_ascii(brightness));
            }
            println!();
        }

        // frame delay based on video fps
        thread::sleep(time::Duration::from_secs_f64(1.0 / fps));
    }
}
