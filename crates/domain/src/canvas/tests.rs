use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;
use crate::ids::CanvasId;

fn size(width: u32, height: u32) -> Size {
    Size::new(width, height)
}

const fn rate(num: u32, den: u32) -> FrameRate {
    FrameRate { num, den }
}

#[test]
fn every_preset_size_is_valid_and_has_the_preset_shape() {
    for preset in AspectPreset::ALL {
        assert!(preset.sizes().contains(&preset.default_size()), "{preset}");
        for &size in preset.sizes() {
            check_size(size).unwrap_or_else(|error| panic!("{preset} {size:?}: {error}"));
            check_shape(preset.mode(), size).unwrap();
            assert_eq!(AspectPreset::of(size), Some(preset), "{size:?}");
        }
    }
}

#[test]
fn presets_are_recognised_from_any_size_of_their_ratio() {
    assert_eq!(
        AspectPreset::of(size(1280, 720)),
        Some(AspectPreset::Widescreen)
    );
    assert_eq!(
        AspectPreset::of(size(1080, 1920)),
        Some(AspectPreset::Vertical)
    );
    assert_eq!(AspectPreset::of(size(512, 512)), Some(AspectPreset::Square));
    assert_eq!(
        AspectPreset::of(size(1080, 1350)),
        Some(AspectPreset::Portrait)
    );
    assert_eq!(
        AspectPreset::of(size(2560, 1080)),
        Some(AspectPreset::Ultrawide)
    );
    assert_eq!(
        AspectPreset::of(size(3440, 1440)),
        Some(AspectPreset::Ultrawide)
    );
    assert_eq!(AspectPreset::of(size(1600, 1200)), None, "4:3 is custom");
    assert_eq!(AspectPreset::of(size(5120, 1440)), None, "32:9 is custom");
    assert_eq!(AspectPreset::of(size(0, 1080)), None);
}

#[test]
fn aspect_ratio_is_in_lowest_terms() {
    let ratio = AspectRatio::of(size(3440, 1440)).unwrap();
    assert_eq!((ratio.width(), ratio.height()), (43, 18));
    assert_eq!(ratio.to_string(), "43:18");
    assert_eq!(AspectRatio::of(size(1920, 0)), None);
}

#[test]
fn preset_modes_follow_the_orientation() {
    assert_eq!(AspectPreset::Widescreen.mode(), CanvasMode::Pc);
    assert_eq!(AspectPreset::Ultrawide.mode(), CanvasMode::Pc);
    assert_eq!(AspectPreset::Vertical.mode(), CanvasMode::Mobile);
    assert_eq!(AspectPreset::Portrait.mode(), CanvasMode::Mobile);
    assert_eq!(AspectPreset::Square.mode(), CanvasMode::Square);
}

#[test]
fn sizes_are_checked_at_their_limits() {
    let min = MIN_CANVAS_SIDE;
    let max = MAX_CANVAS_SIDE;
    assert_eq!(check_size(size(min, min)), Ok(()));
    assert_eq!(
        check_size(size(min - 2, 720)),
        Err(CanvasSizeError::TooSmall {
            width: min - 2,
            height: 720
        })
    );
    assert!(matches!(
        check_size(size(0, 0)),
        Err(CanvasSizeError::TooSmall { .. })
    ));
    assert_eq!(check_size(size(max, 2048)), Ok(()));
    assert!(matches!(
        check_size(size(max + 2, 1080)),
        Err(CanvasSizeError::TooLarge { .. })
    ));
    assert_eq!(
        check_size(size(7680, 4320)),
        Ok(()),
        "8K UHD is the largest area"
    );
    assert!(matches!(
        check_size(size(8192, 4320)),
        Err(CanvasSizeError::TooManyPixels { .. })
    ));
    assert!(matches!(
        check_size(size(1921, 1080)),
        Err(CanvasSizeError::OddSide { .. })
    ));
    assert!(matches!(
        check_size(size(1920, 1081)),
        Err(CanvasSizeError::OddSide { .. })
    ));
    assert_eq!(check_size(size(5120, 1440)), Ok(()), "custom 32:9");
    assert_eq!(check_size(size(1000, 1000)), Ok(()));
}

#[test]
fn frame_rates_are_checked_exactly() {
    for ok in [
        rate(1, 1),
        rate(24_000, 1_001),
        rate(25, 1),
        rate(30_000, 1_001),
        rate(30, 1),
        rate(50, 1),
        rate(60_000, 1_001),
        rate(60, 1),
        rate(120, 1),
        rate(144, 1),
        rate(240, 1),
        rate(2, 2),
    ] {
        assert_eq!(check_frame_rate(ok), Ok(()), "{ok:?}");
    }
    assert_eq!(
        check_frame_rate(rate(0, 1)),
        Err(CanvasRateError::Invalid { num: 0, den: 1 })
    );
    assert!(matches!(
        check_frame_rate(rate(30, 0)),
        Err(CanvasRateError::Invalid { .. })
    ));
    assert!(matches!(
        check_frame_rate(rate(241, 1)),
        Err(CanvasRateError::OutOfRange { .. })
    ));
    assert!(matches!(
        check_frame_rate(rate(240_001, 1_000)),
        Err(CanvasRateError::OutOfRange { .. })
    ));
    assert!(matches!(
        check_frame_rate(rate(999, 1_000)),
        Err(CanvasRateError::OutOfRange { .. })
    ));
    assert!(matches!(
        check_frame_rate(rate(60_000, 1_002)),
        Err(CanvasRateError::Denominator { .. })
    ));
}

#[test]
fn canvas_colors_must_be_ycbcr() {
    assert_eq!(check_color(ColorSpace::BT709_SDR), Ok(()));
    assert_eq!(check_color(ColorSpace::BT2020_HDR10), Ok(()));
    assert_eq!(check_color(ColorSpace::SRGB), Err(CanvasColorError::Rgb));
}

#[test]
fn shapes_must_fit_the_mode() {
    assert!(check_shape(CanvasMode::Pc, size(1920, 1080)).is_ok());
    assert!(check_shape(CanvasMode::Pc, size(1080, 1920)).is_err());
    assert!(check_shape(CanvasMode::Pc, size(1080, 1080)).is_err());
    assert!(check_shape(CanvasMode::Mobile, size(1080, 1920)).is_ok());
    assert!(check_shape(CanvasMode::Mobile, size(1920, 1080)).is_err());
    assert!(check_shape(CanvasMode::Square, size(1080, 1080)).is_ok());
    assert!(check_shape(CanvasMode::Square, size(1080, 1082)).is_err());
    for any in [size(1920, 1080), size(1080, 1920), size(1080, 1080)] {
        assert!(check_shape(CanvasMode::Custom, any).is_ok());
    }
}

#[test]
fn the_standard_set_is_dual_at_standard_settings() {
    let set = CanvasSet::standard();
    assert_eq!(set.setup(), CanvasSetup::Dual);
    assert_eq!(set.canvases().len(), 2);
    let pc = &set.canvases()[0];
    let mobile = &set.canvases()[1];
    assert_eq!(pc.settings().size, size(1920, 1080));
    assert_eq!(pc.settings().mode, CanvasMode::Pc);
    assert_eq!(mobile.settings().size, size(1080, 1920));
    assert_eq!(mobile.settings().mode, CanvasMode::Mobile);
    assert!(pc.enabled() && mobile.enabled());
    assert_eq!(
        CanvasSet::from_canvases(set.canvases().to_vec()),
        Ok(set.clone())
    );
    assert_eq!(CanvasSet::default(), set);
}

#[test]
fn setups_enable_the_named_canvases_and_keep_the_others_settings() {
    let mut set = CanvasSet::standard();
    let pc = set.canvases()[0].id();
    let mobile = set.canvases()[1].id();
    set.set_frame_rate(mobile, FrameRate::FPS_30).unwrap();

    assert_eq!(set.apply_setup(CanvasSetup::PcOnly), Ok(vec![]));
    assert_eq!(set.setup(), CanvasSetup::PcOnly);
    assert!(set.is_enabled(pc) && !set.is_enabled(mobile));
    assert_eq!(
        set.get(mobile).unwrap().settings().frame_rate,
        FrameRate::FPS_30
    );

    assert_eq!(set.apply_setup(CanvasSetup::MobileOnly), Ok(vec![]));
    assert_eq!(set.setup(), CanvasSetup::MobileOnly);
    assert!(!set.is_enabled(pc) && set.is_enabled(mobile));

    assert_eq!(set.apply_setup(CanvasSetup::Dual), Ok(vec![]));
    assert_eq!(set.setup(), CanvasSetup::Dual);
    assert_eq!(
        set.apply_setup(CanvasSetup::Custom),
        Err(CanvasError::CustomNotPickable)
    );
}

#[test]
fn a_setup_adds_the_canvas_it_lacks() {
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    set.set_enabled(mobile, false).unwrap();
    set.remove(mobile).unwrap();
    assert_eq!(set.setup(), CanvasSetup::PcOnly);

    let added = set.apply_setup(CanvasSetup::Dual).unwrap();
    assert_eq!(added.len(), 1);
    let new = set.get(added[0]).unwrap();
    assert_eq!(new.name(), "Mobile");
    assert_eq!(new.settings(), CanvasSettings::standard_mobile());
    assert_ne!(added[0], mobile, "identifiers are never reused");
    assert_eq!(set.setup(), CanvasSetup::Dual);
}

#[test]
fn an_added_canvas_takes_a_free_name() {
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    set.set_preset(mobile, AspectPreset::Square).unwrap();
    set.rename(mobile, "Mobile").unwrap();
    // "Mobile" is now a square canvas, so Mobile only adds a new one.
    let added = set.apply_setup(CanvasSetup::MobileOnly).unwrap();
    assert_eq!(set.get(added[0]).unwrap().name(), "Mobile 2");
}

#[test]
fn custom_setups_come_from_the_enabled_canvases() {
    let mut set = CanvasSet::standard();
    let square = set
        .add(
            "Square",
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            true,
        )
        .unwrap();
    assert_eq!(set.setup(), CanvasSetup::Custom);
    set.set_enabled(square, false).unwrap();
    assert_eq!(set.setup(), CanvasSetup::Dual);

    let second_pc = set
        .add(
            "PC ultrawide",
            CanvasSettings::preset(AspectPreset::Ultrawide, FrameRate::FPS_60),
            true,
        )
        .unwrap();
    assert_eq!(set.setup(), CanvasSetup::Custom, "two PC canvases");
    set.apply_setup(CanvasSetup::PcOnly).unwrap();
    assert!(
        !set.is_enabled(second_pc),
        "the first PC canvas is the one kept"
    );

    let only_custom = CanvasSet::from_canvases(vec![ConfiguredCanvas::new(
        CanvasId::from_raw(7),
        "Wall",
        CanvasSettings {
            mode: CanvasMode::Custom,
            size: size(5120, 1440),
            frame_rate: FrameRate::FPS_60,
            color: ColorSpace::BT709_SDR,
        },
        true,
    )])
    .unwrap();
    assert_eq!(only_custom.setup(), CanvasSetup::Custom);
}

#[test]
fn each_canvas_has_its_own_resolution_rate_and_color() {
    let mut set = CanvasSet::standard();
    let pc = set.canvases()[0].id();
    let mobile = set.canvases()[1].id();
    set.set_size(pc, size(2560, 1440)).unwrap();
    set.set_frame_rate(pc, rate(120, 1)).unwrap();
    set.set_color(pc, ColorSpace::BT2020_HDR10).unwrap();
    set.set_preset(mobile, AspectPreset::Portrait).unwrap();
    set.set_frame_rate(mobile, rate(30_000, 1_001)).unwrap();

    let pc = set.get(pc).unwrap().settings();
    let mobile = set.get(mobile).unwrap().settings();
    assert_eq!(
        (pc.size, pc.frame_rate, pc.color),
        (size(2560, 1440), rate(120, 1), ColorSpace::BT2020_HDR10)
    );
    assert_eq!(
        (mobile.mode, mobile.size, mobile.frame_rate, mobile.color),
        (
            CanvasMode::Mobile,
            size(1080, 1350),
            rate(30_000, 1_001),
            ColorSpace::BT709_SDR
        )
    );
}

#[test]
fn refused_changes_leave_the_set_as_it_was() {
    let mut set = CanvasSet::standard();
    let before = set.clone();
    let pc = set.canvases()[0].id();
    let mobile = set.canvases()[1].id();
    let missing = CanvasId::from_raw(99);

    assert!(matches!(
        set.set_size(pc, size(1080, 1920)),
        Err(CanvasError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        set.set_size(pc, size(1921, 1080)),
        Err(CanvasError::Size(_))
    ));
    assert!(matches!(
        set.set_frame_rate(pc, rate(500, 1)),
        Err(CanvasError::Rate(_))
    ));
    assert!(matches!(
        set.set_color(pc, ColorSpace::SRGB),
        Err(CanvasError::Color(_))
    ));
    assert_eq!(set.rename(pc, "Mobile"), Err(CanvasError::DuplicateName));
    assert_eq!(set.rename(pc, "  "), Err(CanvasError::NameEmpty));
    assert_eq!(set.rename(pc, "a\tb"), Err(CanvasError::NameControl));
    assert_eq!(
        set.rename(pc, &"x".repeat(MAX_CANVAS_NAME_BYTES + 1)),
        Err(CanvasError::NameTooLong)
    );
    assert_eq!(
        set.set_enabled(missing, true),
        Err(CanvasError::NotFound(missing))
    );
    assert_eq!(set.remove(missing), Err(CanvasError::NotFound(missing)));
    assert_eq!(set, before);

    set.set_enabled(mobile, false).unwrap();
    assert_eq!(set.set_enabled(pc, false), Err(CanvasError::NoneEnabled));
    assert_eq!(set.remove(pc), Err(CanvasError::NoneEnabled));
    set.remove(mobile).unwrap();
    assert_eq!(set.remove(pc), Err(CanvasError::Empty));
}

#[test]
fn renaming_trims_and_may_keep_its_own_name() {
    let mut set = CanvasSet::standard();
    let pc = set.canvases()[0].id();
    set.rename(pc, "PC").unwrap();
    set.rename(pc, "  Desk  ").unwrap();
    assert_eq!(set.get(pc).unwrap().name(), "Desk");
}

#[test]
fn a_set_holds_at_most_max_canvases() {
    let mut set = CanvasSet::standard();
    for n in set.canvases().len()..MAX_CANVASES {
        set.add(
            &format!("Extra {n}"),
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            false,
        )
        .unwrap();
    }
    assert_eq!(
        set.add(
            "One more",
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            false,
        ),
        Err(CanvasError::TooMany)
    );
    // Four canvases, none Mobile: Mobile only cannot add one.
    let mobile = set.canvases()[1].id();
    set.set_preset(mobile, AspectPreset::Ultrawide).unwrap();
    let before = set.clone();
    assert_eq!(
        set.apply_setup(CanvasSetup::MobileOnly),
        Err(CanvasError::TooMany)
    );
    assert_eq!(set, before);
}

#[test]
fn stored_sets_are_checked() {
    let pc = |id: u64, name: &str, enabled: bool| {
        ConfiguredCanvas::new(
            CanvasId::from_raw(id),
            name,
            CanvasSettings::standard_pc(),
            enabled,
        )
    };
    assert_eq!(CanvasSet::from_canvases(vec![]), Err(CanvasError::Empty));
    assert_eq!(
        CanvasSet::from_canvases(vec![pc(1, "A", false)]),
        Err(CanvasError::NoneEnabled)
    );
    assert_eq!(
        CanvasSet::from_canvases(vec![pc(1, "A", true), pc(1, "B", true)]),
        Err(CanvasError::DuplicateId(CanvasId::from_raw(1)))
    );
    assert_eq!(
        CanvasSet::from_canvases(vec![pc(1, "A", true), pc(2, "A", true)]),
        Err(CanvasError::DuplicateName)
    );
    assert_eq!(
        CanvasSet::from_canvases((1..=5).map(|id| pc(id, &format!("C{id}"), true)).collect()),
        Err(CanvasError::TooMany)
    );
    let bad = ConfiguredCanvas::new(
        CanvasId::from_raw(1),
        "A",
        CanvasSettings {
            size: size(1080, 1920),
            ..CanvasSettings::standard_pc()
        },
        true,
    );
    assert!(matches!(
        CanvasSet::from_canvases(vec![bad]),
        Err(CanvasError::ShapeMismatch { .. })
    ));

    let mut set = CanvasSet::from_canvases(vec![pc(5, "A", true), pc(2, "B", false)]).unwrap();
    let id = set
        .add("C", CanvasSettings::standard_mobile(), false)
        .unwrap();
    assert_eq!(
        id,
        CanvasId::from_raw(6),
        "new ids follow the largest stored one"
    );
}

#[test]
fn a_configured_canvas_describes_its_canvas() {
    let set = CanvasSet::standard();
    let canvas = set.canvases()[1].canvas();
    assert_eq!(canvas.id, set.canvases()[1].id());
    assert_eq!(canvas.name, "Mobile");
    assert_eq!(canvas.mode, CanvasMode::Mobile);
    assert_eq!(canvas.size, size(1080, 1920));
    assert_eq!(canvas.frame_rate, FrameRate::FPS_60);
}

#[test]
fn a_stored_set_keeps_its_next_identifier() {
    let mut set = CanvasSet::standard();
    let added = set
        .add(
            "Square",
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            true,
        )
        .unwrap();
    set.remove(added).unwrap();
    assert_eq!(set.next_id(), added.get() + 1);

    // Read back with the stored counter: the removed identifier stays used.
    let mut read = CanvasSet::from_stored(set.canvases().to_vec(), set.next_id()).unwrap();
    assert_eq!(read, set);
    let again = read
        .add(
            "Square",
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            true,
        )
        .unwrap();
    assert_ne!(again, added);

    // A counter lower than the canvases' identifiers is raised past them.
    let low = CanvasSet::from_stored(set.canvases().to_vec(), 0).unwrap();
    assert_eq!(low.next_id(), 3);
    // The rules of `from_canvases` still apply.
    assert_eq!(
        CanvasSet::from_stored(Vec::new(), 9),
        Err(CanvasError::Empty)
    );
}

#[test]
fn every_colour_offered_is_a_canvas_colour_of_its_own() {
    assert_eq!(CanvasColor::Rec709.space(), ColorSpace::BT709_SDR);
    for color in CanvasColor::ALL {
        assert_eq!(check_color(color.space()), Ok(()));
        assert_eq!(CanvasColor::of(color.space()), Some(color));
    }
    assert_eq!(CanvasColor::of(ColorSpace::BT2020_HDR10), None);
}
