//! `cargo run -p title-disc --example disc_ls -- <image> [--all]`: a disc image's layout, volume ID and files
//! (read only).

use title_disc::image::Image;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: disc_ls <image.cue|.bin|.iso> [--all]");
        return std::process::ExitCode::FAILURE;
    };
    let img = match Image::open(std::path::Path::new(path)) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("disc_ls: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let total: u64 = img.files.values().map(|f| f.size).sum();
    let form2 = img.files.values().filter(|f| f.form2).count();
    println!(
        "{:?} volume {:?}: {} files, {} bytes, {} Form 2",
        img.layout,
        img.volume_id,
        img.files.len(),
        total,
        form2
    );
    let all = args.iter().any(|a| a == "--all");
    for (i, (p, f)) in img.files.iter().enumerate() {
        if all || i < 25 {
            println!(
                "  {p}\t{}\tlba {}{}",
                f.size,
                f.lba,
                if f.form2 { "\tform2" } else { "" }
            );
        }
    }
    std::process::ExitCode::SUCCESS
}
