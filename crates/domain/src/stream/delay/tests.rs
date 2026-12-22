//! Tests of the delay value: the table of spec § 1.2, the limits of
//! § 14.1, every value of the limit in both units, every `MM:SS` pair of
//! two digits, and seeded random text and numbers.

use std::time::Duration;

use super::{DelayError, DelayPreset, DelayUnit, StreamDelay};

/// The table of spec § 1.2.
const TABLE: [(u32, &str); 14] = [
    (0, "00:00"),
    (1, "00:01"),
    (15, "00:15"),
    (30, "00:30"),
    (45, "00:45"),
    (60, "01:00"),
    (90, "01:30"),
    (120, "02:00"),
    (180, "03:00"),
    (300, "05:00"),
    (600, "10:00"),
    (900, "15:00"),
    (1199, "19:59"),
    (1200, "20:00"),
];

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("within the limit")
}

#[test]
fn the_specification_table_holds_both_ways() {
    for (seconds, mm_ss) in TABLE {
        let value = delay(seconds);
        assert_eq!(value.seconds(), seconds);
        assert_eq!(value.minutes_seconds_text(), mm_ss);
        assert_eq!(value.to_string(), mm_ss);
        assert_eq!(value.seconds_text(), seconds.to_string());
        assert_eq!(StreamDelay::parse(mm_ss), Ok(value), "{mm_ss}");
        assert_eq!(StreamDelay::parse(&seconds.to_string()), Ok(value));
        assert_eq!(StreamDelay::parse_minutes_seconds(mm_ss), Ok(value));
        assert_eq!(DelayUnit::MinutesSeconds.format(value), mm_ss);
        assert_eq!(DelayUnit::Seconds.format(value), seconds.to_string());
    }
}

#[test]
fn the_accepted_values_of_the_acceptance_list_are_accepted() {
    for seconds in [0, 1, 15, 60, 90, 300, 600, 900, 1199, 1200] {
        assert_eq!(delay(seconds).seconds(), seconds);
        assert_eq!(
            StreamDelay::try_from(i64::from(seconds)),
            Ok(delay(seconds))
        );
        assert_eq!(
            StreamDelay::try_from(f64::from(seconds)),
            Ok(delay(seconds))
        );
        assert_eq!(
            StreamDelay::try_from(Duration::from_secs(u64::from(seconds))),
            Ok(delay(seconds))
        );
    }
}

#[test]
fn values_beyond_the_limit_are_refused_in_every_form() {
    assert_eq!(
        StreamDelay::from_seconds(1201),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::from_seconds(u32::MAX),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::try_from(1201_i64),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::try_from(i64::MAX),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(StreamDelay::try_from(1201.0), Err(DelayError::AboveMaximum));
    assert_eq!(
        StreamDelay::try_from(f64::INFINITY),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::try_from(Duration::from_secs(1201)),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::try_from(Duration::from_secs(u64::MAX)),
        Err(DelayError::AboveMaximum)
    );
    for text in ["1201", "20:01", "20:59", "21:00", "99:59", "4294967296"] {
        assert_eq!(
            StreamDelay::parse(text),
            Err(DelayError::AboveMaximum),
            "{text}"
        );
    }
    // Numeric overflow is refused, not wrapped and not a panic.
    let long = "9".repeat(200);
    assert_eq!(StreamDelay::parse(&long), Err(DelayError::AboveMaximum));
    assert_eq!(
        StreamDelay::parse("99999999999999999999:00"),
        Err(DelayError::Invalid),
        "more than two digits of minutes is not MM:SS"
    );
}

#[test]
fn negatives_are_refused() {
    assert_eq!(StreamDelay::try_from(-1_i64), Err(DelayError::Negative));
    assert_eq!(StreamDelay::try_from(i64::MIN), Err(DelayError::Negative));
    assert_eq!(StreamDelay::try_from(-1.0), Err(DelayError::Negative));
    assert_eq!(StreamDelay::try_from(-0.5), Err(DelayError::Negative));
    assert_eq!(
        StreamDelay::try_from(f64::NEG_INFINITY),
        Err(DelayError::Negative)
    );
    for text in ["-1", "-0", "-00:01", "\u{2212}5", "-1.5"] {
        assert_eq!(
            StreamDelay::parse(text),
            Err(DelayError::Negative),
            "{text}"
        );
    }
}

#[test]
fn fractions_and_milliseconds_are_refused() {
    assert_eq!(StreamDelay::try_from(1.5), Err(DelayError::Fraction));
    assert_eq!(StreamDelay::try_from(0.001), Err(DelayError::Fraction));
    assert_eq!(StreamDelay::try_from(f64::NAN), Err(DelayError::Invalid));
    assert_eq!(
        StreamDelay::try_from(Duration::from_millis(1500)),
        Err(DelayError::Fraction)
    );
    assert_eq!(
        StreamDelay::try_from(Duration::from_nanos(1)),
        Err(DelayError::Fraction)
    );
    for text in ["1.5", "1,5", "0.0", "90.", ".5", "01:30.5", "01:30,0"] {
        assert_eq!(
            StreamDelay::parse(text),
            Err(DelayError::Fraction),
            "{text}"
        );
    }
}

#[test]
fn layouts_other_than_the_two_units_are_refused() {
    for text in [
        "+15", " 15", "15 ", "1 5", "15s", "0x10", "1e3", "abc", "１５", "١٥", ":", "1:", ":30",
        "01:5", "001:30", "1:30:00", "01:300", "a1:30", "01:3a", "01::30", "01: 30",
    ] {
        assert_eq!(
            StreamDelay::parse(text),
            Err(DelayError::Invalid),
            "{text:?}"
        );
    }
    assert_eq!(StreamDelay::parse(""), Err(DelayError::Empty));
    assert_eq!(DelayUnit::Seconds.parse(""), Err(DelayError::Empty));
    assert_eq!(DelayUnit::MinutesSeconds.parse(""), Err(DelayError::Empty));
    // Each unit reads its own layout only.
    assert_eq!(DelayUnit::Seconds.parse("01:30"), Err(DelayError::Invalid));
    assert_eq!(
        DelayUnit::MinutesSeconds.parse("90"),
        Err(DelayError::Invalid)
    );
}

#[test]
fn the_seconds_of_mm_ss_stop_at_59() {
    assert_eq!(StreamDelay::parse("00:60"), Err(DelayError::SecondsField));
    assert_eq!(StreamDelay::parse("19:99"), Err(DelayError::SecondsField));
    assert_eq!(
        StreamDelay::from_minutes_seconds(1, 60),
        Err(DelayError::SecondsField)
    );
    assert_eq!(
        StreamDelay::from_minutes_seconds(20, 0),
        Ok(StreamDelay::MAX)
    );
    assert_eq!(
        StreamDelay::from_minutes_seconds(20, 1),
        Err(DelayError::AboveMaximum)
    );
    assert_eq!(
        StreamDelay::from_minutes_seconds(21, 0),
        Err(DelayError::AboveMaximum)
    );
}

#[test]
fn one_digit_of_minutes_is_read_and_formatted_with_two() {
    assert_eq!(StreamDelay::parse("1:30"), Ok(delay(90)));
    assert_eq!(StreamDelay::parse("0:00"), Ok(StreamDelay::OFF));
    assert_eq!(delay(90).minutes_seconds_text(), "01:30");
    // Leading zeros of the seconds form are read; formatting drops them.
    assert_eq!(StreamDelay::parse("0090"), Ok(delay(90)));
    assert_eq!(delay(90).seconds_text(), "90");
}

#[test]
fn every_value_of_the_limit_round_trips_in_both_units() {
    for seconds in 0..=StreamDelay::MAX_SECONDS {
        let value = delay(seconds);
        for unit in DelayUnit::ALL {
            let text = unit.format(value);
            assert_eq!(unit.parse(&text), Ok(value), "{unit:?} {text}");
            assert_eq!(StreamDelay::parse(&text), Ok(value), "{text}");
        }
        // Switching unit keeps the value: what one unit shows, the other
        // reads back as the same delay.
        let seconds_text = DelayUnit::Seconds.format(value);
        let mm_ss = DelayUnit::MinutesSeconds
            .format(DelayUnit::Seconds.parse(&seconds_text).expect("seconds"));
        assert_eq!(
            DelayUnit::MinutesSeconds
                .parse(&mm_ss)
                .map(StreamDelay::seconds),
            Ok(seconds)
        );
        assert_eq!(
            value.minutes_part() * 60 + value.seconds_part(),
            value.seconds()
        );
        assert!(value.seconds_part() < 60);
        assert_eq!(value.duration(), Duration::from_secs(u64::from(seconds)));
    }
    assert_eq!(
        StreamDelay::from_seconds(StreamDelay::MAX_SECONDS + 1).ok(),
        None
    );
}

#[test]
fn every_two_digit_mm_ss_pair_is_accepted_only_when_valid() {
    for minutes in 0..=99_u32 {
        for seconds in 0..=99_u32 {
            let text = format!("{minutes:02}:{seconds:02}");
            let parsed = StreamDelay::parse(&text);
            let total = minutes * 60 + seconds;
            if seconds > 59 {
                assert_eq!(parsed, Err(DelayError::SecondsField), "{text}");
            } else if total > StreamDelay::MAX_SECONDS {
                assert_eq!(parsed, Err(DelayError::AboveMaximum), "{text}");
            } else {
                assert_eq!(parsed.map(StreamDelay::seconds), Ok(total), "{text}");
                assert!(minutes <= 20);
            }
        }
    }
}

#[test]
fn every_seconds_entry_up_to_five_digits_is_accepted_only_within_the_limit() {
    for seconds in 0..100_000_u32 {
        let parsed = StreamDelay::parse(&seconds.to_string());
        if seconds <= StreamDelay::MAX_SECONDS {
            assert_eq!(parsed.map(StreamDelay::seconds), Ok(seconds));
        } else {
            assert_eq!(parsed, Err(DelayError::AboveMaximum), "{seconds}");
        }
    }
}

#[test]
fn steps_hold_within_the_limit() {
    assert_eq!(StreamDelay::OFF.stepped(-1), StreamDelay::OFF);
    assert_eq!(StreamDelay::OFF.stepped(1), delay(1));
    assert_eq!(StreamDelay::MAX.stepped(1), StreamDelay::MAX);
    assert_eq!(StreamDelay::MAX.stepped(-1), delay(1199));
    assert_eq!(delay(90).stepped(i64::MAX), StreamDelay::MAX);
    assert_eq!(delay(90).stepped(i64::MIN), StreamDelay::OFF);
    assert_eq!(delay(90).stepped(0), delay(90));
}

#[test]
fn the_built_in_presets_are_those_of_the_specification() {
    let seconds: Vec<u32> = DelayPreset::ALL
        .iter()
        .map(|preset| preset.delay().seconds())
        .collect();
    assert_eq!(
        seconds,
        [0, 15, 30, 45, 60, 90, 120, 180, 300, 600, 900, 1200]
    );
    for preset in DelayPreset::ALL {
        assert_eq!(DelayPreset::of(preset.delay()), Some(preset));
        assert!(preset.delay() <= StreamDelay::MAX);
    }
    assert_eq!(DelayPreset::Off.delay(), StreamDelay::OFF);
    assert!(DelayPreset::Off.delay().is_off());
    assert_eq!(DelayPreset::Minutes20.delay(), StreamDelay::MAX);
    assert_eq!(DelayPreset::of(delay(16)), None);
}

/// xorshift64* (Vigna, 2016): no property-testing crate is needed and a
/// failure names its seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[allow(clippy::cast_possible_truncation)] // the result is below `n`
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// What a strict reading of `text` gives, written independently of the
/// parser: `Some(seconds)` for a valid entry.
fn model(text: &str) -> Option<u32> {
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let value = |part: &str| part.parse::<u64>().ok();
    match text.split(':').collect::<Vec<_>>().as_slice() {
        [seconds] if all_digits(seconds) => value(seconds)
            .filter(|&s| s <= 1200)
            .and_then(|s| u32::try_from(s).ok()),
        [minutes, seconds]
            if all_digits(minutes)
                && all_digits(seconds)
                && (1..=2).contains(&minutes.len())
                && seconds.len() == 2 =>
        {
            let (m, s) = (value(minutes)?, value(seconds)?);
            u32::try_from(m * 60 + s)
                .ok()
                .filter(|&total| s < 60 && total <= 1200)
        }
        _ => None,
    }
}

#[test]
fn random_text_is_read_as_the_strict_model_reads_it() {
    const ALPHABET: [char; 18] = [
        '0', '1', '2', '5', '9', '0', '1', ':', ':', '-', '+', '.', ',', ' ', 'a', '\u{2212}',
        '\u{FF11}', '9',
    ];
    for seed in 0..20_000_u64 {
        let mut rng = Rng::new(seed);
        let length = rng.below(9);
        let text: String = (0..length)
            .map(|_| ALPHABET[rng.below(ALPHABET.len())])
            .collect();
        let parsed = StreamDelay::parse(&text);
        assert_eq!(
            parsed.ok().map(StreamDelay::seconds),
            model(&text),
            "seed {seed}: {text:?} gave {parsed:?}"
        );
        if let Ok(value) = parsed {
            assert!(value.seconds() <= StreamDelay::MAX_SECONDS);
        }
    }
}

#[test]
fn random_numbers_are_accepted_only_within_the_limit() {
    for seed in 0..20_000_u64 {
        let mut rng = Rng::new(seed);
        #[allow(clippy::cast_possible_wrap)] // any bit pattern will do
        let wide = rng.next() as i64 >> rng.below(64);
        let result = StreamDelay::try_from(wide);
        match wide {
            i64::MIN..=-1 => assert_eq!(result, Err(DelayError::Negative), "seed {seed}"),
            0..=1200 => assert_eq!(
                result.map(|d| i64::from(d.seconds())),
                Ok(wide),
                "seed {seed}"
            ),
            _ => assert_eq!(result, Err(DelayError::AboveMaximum), "seed {seed}"),
        }
        #[allow(clippy::cast_precision_loss)] // a spread of values is all it needs
        let real = (rng.next() % 2_000_000) as f64 / 1000.0 - 500.0;
        let result = StreamDelay::try_from(real);
        if real < 0.0 {
            assert_eq!(result, Err(DelayError::Negative), "seed {seed}: {real}");
        } else if real > 1200.0 {
            assert_eq!(result, Err(DelayError::AboveMaximum), "seed {seed}: {real}");
        } else if real.fract() != 0.0 {
            assert_eq!(result, Err(DelayError::Fraction), "seed {seed}: {real}");
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let whole = real as u32;
            assert_eq!(result.map(StreamDelay::seconds), Ok(whole), "seed {seed}");
        }
    }
}
