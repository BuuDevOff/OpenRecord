use super::*;
use crate::testing::signal::sine;

/// `left` and `right` interleaved.
fn both(left: &[f32], right: &[f32]) -> Vec<f32> {
    left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect()
}

fn tone(freq: f64, amplitude: f64) -> Vec<f32> {
    sine(freq, amplitude, 48_000, 2 * WINDOW)
}

fn bands_of(ear: &Ear, count: u16) -> (Vec<u16>, Vec<u16>) {
    let mut spectrum = Spectrum::default();
    Transform::new().run(ear, &mut spectrum);
    let mut left = Bands::new(count).read(&spectrum);
    let right = left.split_off(usize::from(count));
    (left, right)
}

fn heard(left: &[f32], right: &[f32]) -> Ear {
    let mut ear = Ear::new(2);
    ear.hear(&both(left, right));
    ear
}

fn loudest(bands: &[u16]) -> usize {
    let most = bands.iter().max().unwrap();
    bands.iter().position(|band| band == most).unwrap()
}

/// The decibels a band says.
fn decibels(band: u16) -> f64 {
    f64::from(band) / 65_535.0 * 90.0 - 90.0
}

#[test]
fn a_tone_lands_in_its_band_at_its_level() {
    for count in [8, 32, 64, 128] {
        for freq in [300.0, 440.0, 1_000.0, 3_333.0, 12_000.0, 19_000.0] {
            let sound = tone(freq, 0.5);
            let (left, _) = bands_of(&heard(&sound, &sound), count);
            let band = u16::try_from(loudest(&left)).unwrap();
            let (low, high) = (band_edge(band, count), band_edge(band + 1, count));
            assert!(
                (low..high).contains(&freq),
                "{freq} Hz in {low}..{high} of {count}"
            );
            // Half of full scale is -6.02 dB; between two bins a Hann
            // window reads up to 1.42 dB less.
            let level = decibels(left[usize::from(band)]);
            assert!((-7.6..=-5.9).contains(&level), "{freq} Hz at {level} dB");
        }
    }
}

#[test]
fn low_tones_land_in_their_band_or_the_one_beside() {
    // A bin is 11.7 Hz wide, more than these bands.
    for freq in [30.0, 50.0, 100.0, 200.0] {
        let sound = tone(freq, 1.0);
        let (left, _) = bands_of(&heard(&sound, &sound), 32);
        let band = loudest(&left);
        let own = (0..32).find(|&at| band_edge(at + 1, 32) > freq).unwrap();
        assert!(band.abs_diff(usize::from(own)) <= 1, "{freq} Hz: {band}");
    }
}

#[test]
fn decibels_are_even_between_the_floor_and_full_scale() {
    assert_eq!(of_decibels(0.0), 0);
    assert_eq!(of_decibels(1e-5), 0);
    assert_eq!(of_decibels(1.0), 65_535);
    assert_eq!(of_decibels(4.0), 65_535);
    // -45 dB is halfway.
    let half = of_decibels(10.0_f64.powf(-45.0 / 20.0));
    assert!(half.abs_diff(32_768) <= 1, "{half}");
}

#[test]
fn the_sides_stay_apart() {
    let (low, high) = (tone(500.0, 1.0), tone(8_000.0, 0.25));
    let ear = heard(&low, &high);
    let (left, right) = bands_of(&ear, 10);
    // 500 Hz is in band 4 of 10 and 8,000 Hz in band 8.
    assert_eq!((loudest(&left), loudest(&right)), (4, 8));
    assert_eq!((left[8], right[4]), (0, 0));
    let [l, r] = ear.levels();
    assert!(l.abs_diff(of_full_scale(0.5_f64.sqrt())) < 200, "{l}");
    assert!(
        r.abs_diff(of_full_scale(0.25 * 0.5_f64.sqrt())) < 200,
        "{r}"
    );
}

#[test]
fn one_channel_is_heard_on_both_sides_and_six_are_folded() {
    let sound = tone(1_000.0, 0.5);
    let mut mono = Ear::new(1);
    let peaks = mono.hear(&sound);
    assert!((peaks[0] - 0.5).abs() < 1e-3 && (peaks[1] - peaks[0]).abs() < 1e-9);
    let (left, right) = bands_of(&mono, 16);
    assert_eq!(left, right);

    // Front left alone, in 5.1.
    let six: Vec<f32> = sound
        .iter()
        .flat_map(|&s| [s, 0.0, 0.0, 0.0, 0.0, 0.0])
        .collect();
    let peaks = Ear::new(6).hear(&six);
    assert!((peaks[0] - 0.5).abs() < 1e-3 && peaks[1] == 0.0);
}

#[test]
fn it_is_silent_once_the_whole_window_is() {
    let mut ear = Ear::new(2);
    assert!(ear.is_silent());
    ear.hear(&[0.5, 0.0]);
    assert!(!ear.is_silent());
    // Below -90 dBFS is silence too.
    ear.hear(&vec![2e-5; 2 * (WINDOW - 1)]);
    assert!(!ear.is_silent());
    ear.hear(&[0.0, 0.0]);
    assert!(ear.is_silent());
    ear.hear(&[0.0, 4e-5]);
    assert!(!ear.is_silent());
}

#[test]
fn what_is_not_a_number_is_silence() {
    let mut ear = Ear::new(2);
    let peaks = ear.hear(&[f32::NAN, f32::INFINITY]);
    assert_eq!(peaks, [0.0, 0.0]);
    assert!(ear.is_silent());
}

#[test]
fn the_wave_is_the_end_of_the_sound_around_its_middle() {
    let mut ear = Ear::new(2);
    assert_eq!(ear.wave(0), Vec::<u16>::new());
    assert_eq!(ear.wave(3), [32_768; 3]);
    // Loud, then the last half of the wave at -1 on both sides.
    ear.hear(&vec![1.0; 2 * WINDOW]);
    ear.hear(&vec![-1.0; WAVE_SAMPLES]);
    assert_eq!(ear.wave(4), [65_535, 65_535, 1, 1]);
    // Sides against each other cancel.
    let opposed: Vec<f32> = (0..WINDOW).flat_map(|_| [0.5, -0.5]).collect();
    ear.hear(&opposed);
    assert_eq!(ear.wave(512), [32_768; 512]);
}

#[test]
fn every_count_of_bands_reads_within_the_spectrum() {
    let ear = heard(&tone(20_000.0, 1.0), &tone(20.0, 1.0));
    for count in 1..=128 {
        let (left, right) = bands_of(&ear, count);
        assert_eq!((left.len(), right.len()), (count.into(), count.into()));
        // 20 Hz is in the second bin of the spectrum, which ends at 29 Hz.
        let band = u16::try_from(loudest(&right)).unwrap();
        assert!(band_edge(band, count) < 30.0, "{band} of {count}");
    }
}
