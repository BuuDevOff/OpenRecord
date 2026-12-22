//! `quality`: PSNR and SSIM of a decoded Y4M file against its reference.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use openrecord_tests::quality::{compare_i420, I420Frame, SequenceScores, Y4mReader};
use serde_json::{json, Value};

pub fn open(path: &Path) -> Result<Y4mReader<BufReader<File>>, String> {
    let name = path.display();
    let file = File::open(path).map_err(|error| format!("cannot open {name}: {error}"))?;
    Y4mReader::new(BufReader::new(file)).map_err(|error| format!("{name}: {error}"))
}

/// Compare the files and print the figures as JSON.
pub fn compare_files(reference: &str, distorted: &str) -> Result<(), String> {
    let mut figures = compare(reference.as_ref(), distorted.as_ref())?;
    figures["vmaf"] = Value::Null;
    figures["vmaf_note"] = json!(
        "not computed here: VMAF needs its models and library, a dependency this workspace \
         does not take; quality-matrix reads it from an ffmpeg that has libvmaf"
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&figures).map_err(|error| error.to_string())?
    );
    Ok(())
}

/// Compare every frame of `distorted` with the frame of `reference` at
/// the same position.
pub fn compare(reference: &Path, distorted: &Path) -> Result<Value, String> {
    let mut reference = open(reference)?;
    let mut distorted = open(distorted)?;
    let header = reference.header();
    let other = distorted.header();
    if (header.width, header.height) != (other.width, other.height) {
        return Err(format!(
            "the reference is {}x{}, the decoded file {}x{}",
            header.width, header.height, other.width, other.height
        ));
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut sequence = SequenceScores::new();
    let (mut reference_frames, mut distorted_frames) = (0_u32, 0_u32);
    loop {
        let more_reference = reference
            .read_frame(&mut a)
            .map_err(|error| error.to_string())?;
        let more_distorted = distorted
            .read_frame(&mut b)
            .map_err(|error| error.to_string())?;
        reference_frames += u32::from(more_reference);
        distorted_frames += u32::from(more_distorted);
        if !(more_reference && more_distorted) {
            // Count what is left of the longer file.
            while more_reference && reference.read_frame(&mut a).map_err(|e| e.to_string())? {
                reference_frames += 1;
            }
            while more_distorted && distorted.read_frame(&mut b).map_err(|e| e.to_string())? {
                distorted_frames += 1;
            }
            break;
        }
        let frame_a =
            I420Frame::packed(&a, header.width, header.height).map_err(|e| e.to_string())?;
        let frame_b =
            I420Frame::packed(&b, header.width, header.height).map_err(|e| e.to_string())?;
        let scores = compare_i420(&frame_a, &frame_b).map_err(|error| error.to_string())?;
        sequence.add(&frame_a, &scores);
    }
    let summary = sequence.summary().ok_or("no frame to compare")?;
    // JSON has no infinity: identical planes print null.
    let finite = |value: f64| value.is_finite().then_some(value);
    Ok(json!({
            "size": [header.width, header.height],
            "reference_frames": reference_frames,
            "distorted_frames": distorted_frames,
            "frames_compared": summary.frames,
            "psnr_db": {
                "y": finite(summary.psnr[0]),
                "u": finite(summary.psnr[1]),
                "v": finite(summary.psnr[2]),
                "all": finite(summary.psnr_all),
                "y_min_frame": finite(summary.psnr_y_min),
            },
            "ssim": {
                "y": summary.ssim[0],
                "u": summary.ssim[1],
                "v": summary.ssim[2],
                "all": summary.ssim_all,
                "y_min_frame": summary.ssim_y_min,
            },
            "method": "PSNR from the mean MSE per plane; SSIM of Wang et al. 2004, 11x11 Gaussian window (sigma 1.5), valid windows only; all = weighted by plane size",
    }))
}
