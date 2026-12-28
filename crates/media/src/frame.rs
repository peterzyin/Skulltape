use crate::{
    inspect,
    run::{ffmpeg, Temp},
    seconds, Tools,
};
use anyhow::Result;
use std::path::Path;

/// One picture as a JPEG, `width` pixels wide.
pub fn frame(tools: &Tools, from: &Path, at_ms: u64, width: u32, to: &Path) -> Result<()> {
    let info = inspect(tools, from)?;
    // Past the last frame FFmpeg writes nothing.
    let at = seconds(at_ms).min((info.duration - 0.1).max(0.0));
    let out = Temp::beside(to);
    ffmpeg(tools, None, &mut |_| {}, |c| {
        c.args(["-ss", &format!("{:.6}", info.seek(at)), "-i"])
            .arg(from);
        // JPEG is read as full-range BT.601.
        c.args(["-frames:v", "1", "-vf"]).arg(format!(
            "scale={width}:-2:out_color_matrix=bt601:out_range=pc,format=yuvj420p"
        ));
        c.args(["-q:v", "4", "-update", "1"]).arg(&out.path);
    })?;
    out.keep(to)
}
