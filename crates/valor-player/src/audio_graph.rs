/// Shared ten-band graphic EQ for video playback and the audio transport.
pub fn equalizer_filters(bands_db: [f32; 10]) -> Vec<String> {
    [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]
        .into_iter()
        .zip(bands_db)
        .filter(|(_, gain)| gain.abs() > 0.1)
        .map(|(hz, gain)| format!("equalizer=f={hz}:t=q:w=1.4:g={:.1}", gain.clamp(-12., 12.)))
        .collect()
}

pub fn boost_chain(tier: u8) -> Option<(f64, String)> {
    match tier {
        100 => None,
        150 => Some((
            3.0,
            "lavfi=[volume=3.0],lavfi=[alimiter=limit=0.891:attack=5:release=50:level=disabled]"
                .to_owned(),
        )),
        200 => Some((
            4.0,
            "lavfi=[volume=4.0],lavfi=[alimiter=limit=0.891:attack=5:release=50:level=disabled]"
                .to_owned(),
        )),
        _ => None,
    }
}
