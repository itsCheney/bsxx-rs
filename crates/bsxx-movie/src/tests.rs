use super::*;

#[test]
fn garbage_is_refused() {
    assert_eq!(Movie::open(vec![0u8; 4096]).unwrap_err(), Error::NotMpeg);
    assert!(Movie::open(Vec::new()).is_err());
}

/// Runs against a real file when `BSXX_MOVIE` names one.
#[test]
fn decodes_a_game_movie_when_given_one() {
    let Some(path) = std::env::var_os("BSXX_MOVIE") else {
        return;
    };
    let m = Movie::open(std::fs::read(path).unwrap()).unwrap();
    eprintln!("{m:?}");
    assert!(m.width() > 0 && m.height() > 0);
    assert!(m.duration() > 0.0);
    let mut v = m.video();
    assert!(!v.has_frame());
    assert!(v.advance_to_ms(1500));
    assert!(v.rgba().chunks_exact(4).any(|p| p[0] | p[1] | p[2] != 0));
    assert!(v.rgba().chunks_exact(4).all(|p| p[3] == 255));
    if let Some(rate) = m.audio_rate() {
        let mut a = m.audio(48_000).unwrap();
        let mut frames = 0usize;
        for _ in 0..40 {
            let b = a.next_block().unwrap();
            assert_eq!(b.len() % 2, 0);
            frames += b.len() / 2;
        }
        let want = 40.0 * 1152.0 * 48_000.0 / f64::from(rate);
        assert!((frames as f64 - want).abs() < 4.0, "{frames} vs {want}");
    }
}
