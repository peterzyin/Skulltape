//! Picks an H.264 encoder that this PC has, and the settings that encoder understands.
use anyhow::{bail, Result};

/// (short name, OBS id), best first. NVENC is ahead of AMF because many Ryzen CPUs have a small
/// AMD GPU built in, which must not win over a real NVIDIA card.
const KNOWN: [(&str, &str); 4] = [
    ("nvenc", "obs_nvenc_h264_tex"),
    ("amf", "h264_texture_amf"),
    ("qsv", "obs_qsv11_v2"),
    ("x264", "obs_x264"),
];

/// `wanted` is "auto", a short name or an OBS id. OBS registers a hardware encoder only after its
/// own probe of the GPU passed, so "registered" means the hardware is there.
pub fn pick(wanted: &str, registered: impl Fn(&str) -> bool) -> Result<String> {
    if wanted != "auto" {
        let id = KNOWN
            .iter()
            .find(|(name, _)| *name == wanted)
            .map_or(wanted, |(_, id)| *id);
        if !registered(id) {
            bail!("This PC does not have the video encoder \"{wanted}\".");
        }
        return Ok(id.into());
    }
    match KNOWN.iter().find(|(_, id)| registered(id)) {
        Some((_, id)) => Ok((*id).into()),
        None => bail!("No H.264 video encoder was found on this PC."),
    }
}

/// Short names of the encoders this PC has, best first.
pub fn available(registered: impl Fn(&str) -> bool) -> Vec<&'static str> {
    KNOWN
        .iter()
        .filter(|(_, id)| registered(id))
        .map(|(name, _)| *name)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Text(&'static str),
    Int(i64),
    Bool(bool),
}

/// Variable bitrate, one keyframe a second, no B-frames (with them, a split loses 2 frames instead
/// of 1). OBS ignores keys an encoder does not know, so a wrong name here fails silently: check
/// obs.log and the file, not the exit code.
pub fn settings(id: &str, kbps: u32, max_kbps: u32) -> Vec<(&'static str, Value)> {
    use Value::{Bool, Int, Text};
    let (kbps, max_kbps) = (Int(kbps.into()), Int(max_kbps.into()));
    let mut all = vec![
        ("rate_control", Text("VBR")),
        ("profile", Text("high")),
        ("bitrate", kbps),
        ("keyint_sec", Int(1)),
    ];
    if id.contains("nvenc") {
        all.extend([
            ("max_bitrate", max_kbps),
            ("preset", Text("p5")),
            ("tune", Text("hq")),
            ("multipass", Text("qres")),
            ("bf", Int(0)),
        ]);
    } else if id.contains("qsv") {
        all.extend([
            ("max_bitrate", max_kbps),
            ("target_usage", Text("TU4")),
            ("bframes", Int(0)),
        ]);
    } else if id == "obs_x264" {
        // No separate peak here: x264 treats the bitrate as the ceiling.
        // scenecut=0: extra keyframes would break the recorder's idea of when a file starts.
        all.extend([
            ("preset", Text("veryfast")),
            ("x264opts", Text("scenecut=0")),
            ("bf", Int(0)),
            ("use_bufsize", Bool(true)),
            ("buffer_size", max_kbps),
        ]);
    } else {
        all.extend([
            ("max_bitrate", max_kbps),
            ("preset", Text("quality")),
            ("bf", Int(0)),
            ("use_bufsize", Bool(true)),
            ("bufsize", max_kbps),
        ]);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(have: &[&str]) -> String {
        pick("auto", |id| have.contains(&id)).unwrap()
    }

    #[test]
    fn auto_prefers_the_real_gpu() {
        assert_eq!(auto(&["obs_x264", "h264_texture_amf"]), "h264_texture_amf");
        assert_eq!(
            auto(&["h264_texture_amf", "obs_nvenc_h264_tex"]),
            "obs_nvenc_h264_tex"
        );
        assert_eq!(auto(&["obs_x264", "obs_qsv11_v2"]), "obs_qsv11_v2");
        assert_eq!(auto(&["obs_x264"]), "obs_x264");
        assert!(pick("auto", |_| false).is_err());
    }

    #[test]
    fn available_lists_short_names_best_first() {
        let have = ["obs_x264", "ffmpeg_aac", "obs_nvenc_h264_tex"];
        assert_eq!(available(|id| have.contains(&id)), ["nvenc", "x264"]);
    }

    #[test]
    fn a_named_encoder_is_used_or_refused_never_swapped() {
        let have = |id: &str| id == "obs_x264" || id == "h264_texture_amf";
        assert_eq!(pick("x264", have).unwrap(), "obs_x264");
        assert_eq!(pick("h264_texture_amf", have).unwrap(), "h264_texture_amf");
        assert!(pick("nvenc", have).is_err());
    }

    #[test]
    fn every_encoder_gets_one_keyframe_a_second_and_no_b_frames() {
        for (_, id) in KNOWN {
            let all = settings(id, 30_000, 50_000);
            assert!(all.contains(&("bitrate", Value::Int(30_000))), "{id}");
            assert!(all.contains(&("keyint_sec", Value::Int(1))), "{id}");
            let b_frames = if id == "obs_qsv11_v2" {
                "bframes"
            } else {
                "bf"
            };
            assert!(all.contains(&(b_frames, Value::Int(0))), "{id}");
            assert!(all.iter().any(|(_, v)| *v == Value::Int(50_000)), "{id}");
        }
    }
}
