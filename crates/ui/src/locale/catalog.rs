//! The string catalog (ADR-0118): one [`Key`] per user-facing string,
//! each with a stable dotted identifier, and the tables of each language
//! mapping every key to its text: one per area (`english.rs` and
//! `french.rs` for the first ones, `*_settings.rs` for the other Settings
//! pages, `*_production.rs` for the Production tab).
//!
//! A table is built into an array indexed by key the first time it is
//! read; a lookup after that is an index, and returns `&'static str`. A
//! key a table lacks falls back to English, and to its identifier if
//! English lacks it too; the tests below make sure neither happens.

use std::sync::LazyLock;

use super::{english, french, german, portuguese, russian, spanish, Language};

/// Declares [`Key`], [`Key::ALL`] and [`Key::id`] from one list, so a key
/// and its identifier cannot drift apart.
macro_rules! keys {
    ($($(#[$doc:meta])* $key:ident = $id:literal,)*) => {
        /// A user-facing string of the catalog, named by its area: a
        /// destination's stream key and the name of a key are areas' own
        /// words, not this type's.
        #[allow(clippy::enum_variant_names)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub(crate) enum Key {
            $($(#[$doc])* $key,)*
        }

        impl Key {
            /// Every key, in declaration order.
            pub(crate) const ALL: &'static [Key] = &[$(Key::$key,)*];

            /// The key's stable identifier: lower case, dotted by area.
            /// It never changes once shipped, so a translation file can
            /// name it; renaming the variant does not change it.
            pub(crate) fn id(self) -> &'static str {
                match self {
                    $(Key::$key => $id,)*
                }
            }
        }
    };
}

keys! {
    /// A button that saves what was typed.
    CommonSave = "common.save",
    /// A button that goes back to the default.
    CommonUseDefault = "common.use_default",
    // The names of keys in a shortcut (ADR-0294).
    KeyNameCtrl = "keys.ctrl",
    KeyNameCmd = "keys.cmd",
    KeyNameCommand = "keys.command",
    KeyNameShift = "keys.shift",
    KeyNameAlt = "keys.alt",
    KeyNameOption = "keys.option",
    KeyNameEsc = "keys.esc",
    KeyNameEnter = "keys.enter",
    KeyNameReturn = "keys.return",
    KeyNameBackspace = "keys.backspace",
    KeyNameDel = "keys.del",
    KeyNameDelete = "keys.delete",
    KeyNameForwardDelete = "keys.forward_delete",
    KeyNameUp = "keys.up",
    KeyNameDown = "keys.down",
    /// The left arrow key.
    KeyNameLeft = "keys.left",
    /// The right arrow key.
    KeyNameRight = "keys.right",
    KeyNameMenu = "keys.menu",
    // The Hotkeys page and the shortcuts it lists (ADR-0294).
    HotkeysProduction = "settings.hotkeys.production",
    HotkeysProductionScope = "settings.hotkeys.production_scope",
    HotkeysScenes = "settings.hotkeys.scenes",
    HotkeysScenesScope = "settings.hotkeys.scenes_scope",
    HotkeysPreview = "settings.hotkeys.preview",
    HotkeysPreviewScope = "settings.hotkeys.preview_scope",
    HotkeysChat = "settings.hotkeys.chat",
    HotkeysPerformance = "settings.hotkeys.performance",
    HotkeysMixer = "settings.hotkeys.mixer",
    HotkeysClose = "settings.hotkeys.close",
    HotkeysPreviewOnly = "settings.hotkeys.preview_only",
    HotkeysRecord = "settings.hotkeys.record",
    HotkeysSaveClip = "settings.hotkeys.save_clip",
    HotkeysSaveClip1 = "settings.hotkeys.save_clip_1",
    HotkeysSaveClip2 = "settings.hotkeys.save_clip_2",
    HotkeysSaveClip3 = "settings.hotkeys.save_clip_3",
    HotkeysStudioMode = "settings.hotkeys.studio_mode",
    HotkeysTransition = "settings.hotkeys.transition",
    HotkeysSwap = "settings.hotkeys.swap",
    HotkeysCanvas = "settings.hotkeys.canvas",
    HotkeysLibrary = "settings.hotkeys.library",
    HotkeysDelayOn = "settings.hotkeys.delay_on",
    HotkeysDelayOff = "settings.hotkeys.delay_off",
    HotkeysDelayIncrease = "settings.hotkeys.delay_increase",
    HotkeysDelayDecrease = "settings.hotkeys.delay_decrease",
    HotkeysDelayPreset = "settings.hotkeys.delay_preset",
    HotkeysDelayEmergency = "settings.hotkeys.delay_emergency",
    HotkeysDelayReturn = "settings.hotkeys.delay_return",
    HotkeysScene1 = "settings.hotkeys.scene_1",
    HotkeysScene2 = "settings.hotkeys.scene_2",
    HotkeysScene3 = "settings.hotkeys.scene_3",
    HotkeysScene4 = "settings.hotkeys.scene_4",
    HotkeysScene5 = "settings.hotkeys.scene_5",
    HotkeysScene6 = "settings.hotkeys.scene_6",
    HotkeysScene7 = "settings.hotkeys.scene_7",
    HotkeysScene8 = "settings.hotkeys.scene_8",
    HotkeysScene9 = "settings.hotkeys.scene_9",
    HotkeysLayer1 = "settings.hotkeys.layer_1",
    HotkeysLayer2 = "settings.hotkeys.layer_2",
    HotkeysLayer3 = "settings.hotkeys.layer_3",
    HotkeysLayer4 = "settings.hotkeys.layer_4",
    HotkeysLayer5 = "settings.hotkeys.layer_5",
    HotkeysLayer6 = "settings.hotkeys.layer_6",
    HotkeysLayer7 = "settings.hotkeys.layer_7",
    HotkeysLayer8 = "settings.hotkeys.layer_8",
    HotkeysLayer9 = "settings.hotkeys.layer_9",
    HotkeysUndo = "settings.hotkeys.undo",
    HotkeysRedo = "settings.hotkeys.redo",
    HotkeysRename = "settings.hotkeys.rename",
    HotkeysRemove = "settings.hotkeys.remove",
    HotkeysDuplicate = "settings.hotkeys.duplicate",
    HotkeysRowMenu = "settings.hotkeys.row_menu",
    HotkeysMoveUp = "settings.hotkeys.move_up",
    HotkeysMoveDown = "settings.hotkeys.move_down",
    HotkeysCancel = "settings.hotkeys.cancel",
    HotkeysVisibility = "settings.hotkeys.visibility",
    HotkeysLock = "settings.hotkeys.lock",
    HotkeysFit = "settings.hotkeys.fit",
    HotkeysResetTransform = "settings.hotkeys.reset_transform",
    HotkeysEditTransform = "settings.hotkeys.edit_transform",
    HotkeysInspect = "settings.hotkeys.inspect",
    HotkeysNudgeLeft = "settings.hotkeys.nudge_left",
    HotkeysNudgeRight = "settings.hotkeys.nudge_right",
    HotkeysNudgeUp = "settings.hotkeys.nudge_up",
    HotkeysNudgeDown = "settings.hotkeys.nudge_down",
    HotkeysNudgeLeftFar = "settings.hotkeys.nudge_left_far",
    HotkeysNudgeRightFar = "settings.hotkeys.nudge_right_far",
    HotkeysNudgeUpFar = "settings.hotkeys.nudge_up_far",
    HotkeysNudgeDownFar = "settings.hotkeys.nudge_down_far",
    HotkeysNoKeys = "settings.hotkeys.no_keys",
    HotkeysSavedNone = "settings.hotkeys.saved_none",
    HotkeysFixedScenes = "settings.hotkeys.fixed_scenes",
    HotkeysFixedPreview = "settings.hotkeys.fixed_preview",
    HotkeysMovesInLists = "settings.hotkeys.moves_in_lists",
    HotkeysMovesInListsMac = "settings.hotkeys.moves_in_lists_mac",
    HotkeysMixerKeys = "settings.hotkeys.mixer_keys",
    HotkeysHeldByMixer = "settings.hotkeys.held_by_mixer",
    HotkeysStopDrag = "settings.hotkeys.stop_drag",
    HotkeysItemMenu = "settings.hotkeys.item_menu",
    HotkeysItemVisibility = "settings.hotkeys.item_visibility",
    HotkeysItemLock = "settings.hotkeys.item_lock",
    HotkeysItemFit = "settings.hotkeys.item_fit",
    HotkeysItemReset = "settings.hotkeys.item_reset",
    HotkeysItemRemove = "settings.hotkeys.item_remove",
    HotkeysUnreadable = "settings.hotkeys.unreadable",
    HotkeysControlKey = "settings.hotkeys.control_key",
    HotkeysNeedsModifier = "settings.hotkeys.needs_modifier",
    HotkeysNeedsModifierMac = "settings.hotkeys.needs_modifier_mac",
    HotkeysSystemKey = "settings.hotkeys.system_key",
    HotkeysTextEditing = "settings.hotkeys.text_editing",
    HotkeysTaken = "settings.hotkeys.taken",
    HotkeysTakenByPreset = "settings.hotkeys.taken_by_preset",
    HotkeysRegistering = "settings.hotkeys.registering",
    HotkeysUnfit = "settings.hotkeys.unfit",
    HotkeysWindowsKey = "settings.hotkeys.windows_key",
    HotkeysF12 = "settings.hotkeys.f12",
    HotkeysHeldByOther = "settings.hotkeys.held_by_other",
    HotkeysRefused = "settings.hotkeys.refused",
    HotkeysUnavailable = "settings.hotkeys.unavailable",
    HotkeysNeedsPermission = "settings.hotkeys.needs_permission",
    HotkeysBusy = "settings.hotkeys.busy",
    HotkeysNotRegistered = "settings.hotkeys.not_registered",
    HotkeysSwitchNotSaved = "settings.hotkeys.switch_not_saved",
    HotkeysOr = "settings.hotkeys.or",
    HotkeysSpoken = "settings.hotkeys.spoken",
    HotkeysInBackground = "settings.hotkeys.in_background",
    HotkeysPageHint = "settings.hotkeys.page_hint",
    HotkeysResetAll = "settings.hotkeys.reset_all",
    HotkeysResetAllName = "settings.hotkeys.reset_all_name",
    HotkeysCancelRecording = "settings.hotkeys.cancel_recording",
    HotkeysChange = "settings.hotkeys.change",
    HotkeysStopRecording = "settings.hotkeys.stop_recording",
    HotkeysChangeName = "settings.hotkeys.change_name",
    HotkeysReset = "settings.hotkeys.reset",
    HotkeysResetName = "settings.hotkeys.reset_name",
    HotkeysBackgroundName = "settings.hotkeys.background_name",
    HotkeysPressName = "settings.hotkeys.press_name",
    HotkeysPress = "settings.hotkeys.press",
    HotkeysSaved = "settings.hotkeys.saved",
    HotkeysSavedDefault = "settings.hotkeys.saved_default",
    HotkeysAllDefault = "settings.hotkeys.all_default",
    HotkeysNotSaved = "settings.hotkeys.not_saved",
    // The Destinations page (ADR-0294).
    DestNoServer = "settings.destinations.no_server",
    DestAutomaticServer = "settings.destinations.automatic_server",
    DestAdd = "settings.destinations.add",
    DestUnreadable = "settings.destinations.unreadable",
    DestYours = "settings.destinations.yours",
    DestNone = "settings.destinations.none",
    DestCount = "settings.destinations.count",
    DestEdit = "settings.destinations.edit",
    DestEditName = "settings.destinations.edit_name",
    DestRemove = "settings.destinations.remove",
    DestRemoveName = "settings.destinations.remove_name",
    DestKeep = "settings.destinations.keep",
    DestRemoveQuestion = "settings.destinations.remove_question",
    DestUnknownPlatform = "settings.destinations.unknown_platform",
    DestMemoryNote = "settings.destinations.memory_note",
    DestSavedNote = "settings.destinations.saved_note",
    DestSaveGone = "settings.destinations.save_gone",
    DestNotSaved = "settings.destinations.not_saved",
    DestNoStorage = "settings.destinations.no_storage",
    DestNotChanged = "settings.destinations.not_changed",
    DestNotRemoved = "settings.destinations.not_removed",
    DestPasteKey = "settings.destinations.paste_key",
    DestPasteStreamId = "settings.destinations.paste_stream_id",
    DestPasteToken = "settings.destinations.paste_token",
    DestSearch = "settings.destinations.search",
    DestChannelPlaceholder = "settings.destinations.channel_placeholder",
    DestChannel = "settings.destinations.channel",
    DestAddress = "settings.destinations.address",
    DestPastePassphrase = "settings.destinations.paste_passphrase",
    DestSrtPassphrase = "settings.destinations.srt_passphrase",
    DestCancel = "settings.destinations.cancel",
    DestDimmed = "settings.destinations.dimmed",
    DestPlatforms = "settings.destinations.platforms",
    DestPick = "settings.destinations.pick",
    DestSignInOnly = "settings.destinations.sign_in_only",
    DestAllCategories = "settings.destinations.all_categories",
    DestCategories = "settings.destinations.categories",
    DestNoPlatforms = "settings.destinations.no_platforms",
    DestNoMatch = "settings.destinations.no_match",
    DestMatches = "settings.destinations.matches",
    DestKeyKept = "settings.destinations.key_kept",
    DestNoKeySaved = "settings.destinations.no_key_saved",
    DestOptional = "settings.destinations.optional",
    DestKeyHelp = "settings.destinations.key_help",
    DestPassphraseRemoved = "settings.destinations.passphrase_removed",
    DestPassphraseKept = "settings.destinations.passphrase_kept",
    DestPassphraseHelp = "settings.destinations.passphrase_help",
    DestSignInNote = "settings.destinations.sign_in_note",
    DestPassphrase = "settings.destinations.passphrase",
    DestUrlHelp = "settings.destinations.url_help",
    DestUrlHelpCustom = "settings.destinations.url_help_custom",
    DestAutomaticRegion = "settings.destinations.automatic_region",
    DestCustomAddress = "settings.destinations.custom_address",
    DestTypedBelow = "settings.destinations.typed_below",
    DestEditTitle = "settings.destinations.edit_title",
    DestAddSummary = "settings.destinations.add_summary",
    DestEditSummary = "settings.destinations.edit_summary",
    DestBack = "settings.destinations.back",
    DestNew = "settings.destinations.new",
    DestForm = "settings.destinations.form",
    DestChannelHelp = "settings.destinations.channel_help",
    DestProtocol = "settings.destinations.protocol",
    DestServer = "settings.destinations.server",
    DestGuide = "settings.destinations.guide",
    DestGuideOpens = "settings.destinations.guide_opens",
    DestKeepPassphrase = "settings.destinations.keep_passphrase",
    DestRemovePassphrase = "settings.destinations.remove_passphrase",
    DestSaving = "settings.destinations.saving",
    DestSave = "settings.destinations.save",
    DestAnyServer = "settings.destinations.any_server",
    /// A destination that is an installed plugin (ADR-0452).
    DestPluginName = "settings.destinations.plugin.name",
    DestPluginDetail = "settings.destinations.plugin.detail",
    DestPluginChoice = "settings.destinations.plugin.choice",
    DestPluginHelp = "settings.destinations.plugin.help",
    DestPluginNone = "settings.destinations.plugin.none",
    DestPluginNoneInstalled = "settings.destinations.plugin.none_installed",
    DestPluginMissing = "settings.destinations.plugin.missing",
    DestPluginTaken = "settings.destinations.plugin.taken",
    DestRegionAccount = "settings.destinations.region_account",
    DestRegionGlobal = "settings.destinations.region_global",
    DestRegionStream = "settings.destinations.region_stream",
    DestSecretInUrl = "settings.destinations.secret_in_url",
    DestSrtSecretInUrl = "settings.destinations.srt_secret_in_url",
    DestKeyStream = "settings.destinations.key_stream",
    DestKeyStreamId = "settings.destinations.key_stream_id",
    DestKeyToken = "settings.destinations.key_token",
    DestKeyCleared = "settings.destinations.key_cleared",
    DestPassphraseCleared = "settings.destinations.passphrase_cleared",
    DestChannelEmpty = "settings.destinations.channel_empty",
    DestChannelTooLong = "settings.destinations.channel_too_long",
    DestControlCharacters = "settings.destinations.control_characters",
    DestTaken = "settings.destinations.taken",
    DestUrlEmpty = "settings.destinations.url_empty",
    DestTooLong = "settings.destinations.too_long",
    DestSpaces = "settings.destinations.spaces",
    DestAscii = "settings.destinations.ascii",
    DestScheme = "settings.destinations.scheme",
    DestWhipHttps = "settings.destinations.whip_https",
    DestSchemeOther = "settings.destinations.scheme_other",
    DestSchemeWrong = "settings.destinations.scheme_wrong",
    DestIpv6Open = "settings.destinations.ipv6_open",
    DestIpv6 = "settings.destinations.ipv6",
    DestPort = "settings.destinations.port",
    DestHostMissing = "settings.destinations.host_missing",
    DestHost = "settings.destinations.host",
    DestSrtPort = "settings.destinations.srt_port",
    DestPathMissing = "settings.destinations.path_missing",
    DestPassphraseEmpty = "settings.destinations.passphrase_empty",
    DestPassphraseLength = "settings.destinations.passphrase_length",
    DestKeyMissing = "settings.destinations.key_missing",
    DestStreamIdMissing = "settings.destinations.stream_id_missing",
    DestTokenMissing = "settings.destinations.token_missing",
    DestKeySpaces = "settings.destinations.key_spaces",
    DestStreamIdSpaces = "settings.destinations.stream_id_spaces",
    DestTokenSpaces = "settings.destinations.token_spaces",
    DestTitlePlaceholder = "settings.destinations.title_placeholder",
    DestStreamTitle = "settings.destinations.stream_title",
    DestCategoryPlaceholder = "settings.destinations.category_placeholder",
    DestCategory = "settings.destinations.category",
    DestCustomNoTitle = "settings.destinations.custom_no_title",
    DestTitleApi = "settings.destinations.title_api",
    DestTitleNoApi = "settings.destinations.title_no_api",
    /// `{platform}` has an official API for titles Open Record cannot use.
    DestTitleApiUnused = "settings.destinations.title_api_unused",
    /// What `{platform}` says about streaming elsewhere at the same time
    /// (ADR-0341): it allows it.
    DestTermsAllowed = "settings.destinations.terms.allowed",
    /// It allows it under conditions, which a detail after it says.
    DestTermsConditions = "settings.destinations.terms.conditions",
    /// It forbids it.
    DestTermsForbidden = "settings.destinations.terms.forbidden",
    /// No page read says.
    DestTermsUnknown = "settings.destinations.terms.unknown",
    /// The page read, `{source}`, and the day it was, `{date}`.
    DestTermsSource = "settings.destinations.terms.source",
    DestTermsTwitch = "settings.destinations.terms.twitch",
    DestTermsYoutube = "settings.destinations.terms.youtube",
    DestTermsKick = "settings.destinations.terms.kick",
    DestTermsTiktok = "settings.destinations.terms.tiktok",
    DestTermsInstagram = "settings.destinations.terms.instagram",
    DestTermsFacebook = "settings.destinations.terms.facebook",
    DestTermsX = "settings.destinations.terms.x",
    DestTermsLinkedin = "settings.destinations.terms.linkedin",
    DestTermsSteam = "settings.destinations.terms.steam",
    DestTermsVimeo = "settings.destinations.terms.vimeo",
    DestTermsDailymotion = "settings.destinations.terms.dailymotion",
    DestTermsMixcloud = "settings.destinations.terms.mixcloud",
    DestTermsTelegram = "settings.destinations.terms.telegram",
    DestTermsHuya = "settings.destinations.terms.huya",
    DestTermsDouyu = "settings.destinations.terms.douyu",
    DestTermsWeibo = "settings.destinations.terms.weibo",
    DestTermsNiconico = "settings.destinations.terms.niconico",
    DestTermsOk = "settings.destinations.terms.ok",
    DestTermsRestream = "settings.destinations.terms.restream",
    DestTermsCloudflare = "settings.destinations.terms.cloudflare",
    DestTermsOwncast = "settings.destinations.terms.owncast",
    DestTitle = "settings.destinations.title",
    DestTitleHelp = "settings.destinations.title_help",
    DestCategoryTwitch = "settings.destinations.category_twitch",
    DestCategoryYoutube = "settings.destinations.category_youtube",
    DestCategoryKick = "settings.destinations.category_kick",
    DestCategoryX = "settings.destinations.category_x",
    DestCategoryNotANumber = "settings.destinations.category_not_a_number",
    DestTitleBothNeeded = "settings.destinations.title_both_needed",
    /// The platform takes a title of up to `{max}` characters.
    DestTitlePlatformMax = "settings.destinations.title_platform_max",
    /// The platform refuses the characters `{characters}` in a title.
    DestTitleRefuses = "settings.destinations.title_refuses",
    DestTitleTooLong = "settings.destinations.title_too_long",
    DestCategoryTooLong = "settings.destinations.category_too_long",
    DestTitleControl = "settings.destinations.title_control",
    DestCategoryControl = "settings.destinations.category_control",
    DestAutomatic = "settings.destinations.automatic",
    DestCanvasNumber = "settings.destinations.canvas_number",
    DestAutomaticCanvas = "settings.destinations.automatic_canvas",
    DestCanvasOff = "settings.destinations.canvas_off",
    DestCanvasGone = "settings.destinations.canvas_gone",
    DestBitrateHelpLimit = "settings.destinations.bitrate_help_limit",
    DestBitrateHelp = "settings.destinations.bitrate_help",
    DestBitrateWhole = "settings.destinations.bitrate_whole",
    DestBitrateTooLarge = "settings.destinations.bitrate_too_large",
    DestProgramBitrate = "settings.destinations.program_bitrate",
    DestAtMost = "settings.destinations.at_most",
    DestProgramCodec = "settings.destinations.program_codec",
    DestStreamsDisplay = "settings.destinations.streams_display",
    DestStreamsCanvas = "settings.destinations.streams_canvas",
    DestStreamsSmaller = "settings.destinations.streams_smaller",
    DestRoutedSound = "settings.destinations.routed_sound",
    DestSoundAt = "settings.destinations.sound_at",
    DestFrameRate = "settings.destinations.frame_rate",
    DestAudioBitrate = "settings.destinations.audio_bitrate",
    DestAudioChannels = "settings.destinations.audio_channels",
    DestLowerRate = "settings.destinations.lower_rate",
    DestCanvas = "settings.destinations.canvas",
    DestVideoCodec = "settings.destinations.video_codec",
    DestStream = "settings.destinations.stream",
    DestVideoBitrate = "settings.destinations.video_bitrate",
    DestLandscapeOnly = "settings.destinations.landscape_only",
    DestLargerThanDocumented = "settings.destinations.larger_than_documented",
    DestWhyGone = "settings.destinations.why_gone",
    DestWhyPlatform = "settings.destinations.why_platform",
    DestWhyChannel = "settings.destinations.why_channel",
    DestWhyProtocol = "settings.destinations.why_protocol",
    DestWhyUrl = "settings.destinations.why_url",
    DestWhyUrlNeeded = "settings.destinations.why_url_needed",
    DestWhyKey = "settings.destinations.why_key",
    DestWhyPassphrase = "settings.destinations.why_passphrase",
    DestWhyPassphraseSrt = "settings.destinations.why_passphrase_srt",
    DestWhyOauth = "settings.destinations.why_oauth",
    DestWhyNoKey = "settings.destinations.why_no_key",
    DestWhyStorage = "settings.destinations.why_storage",
    DestWhyNoEncoder = "settings.destinations.why_no_encoder",
    DestWhyNoCodec = "settings.destinations.why_no_codec",
    DestWhyTooLarge = "settings.destinations.why_too_large",
    DestWhyTooFast = "settings.destinations.why_too_fast",
    DestWhyVideo = "settings.destinations.why_video",
    DestWhyCanvasMissing = "settings.destinations.why_canvas_missing",
    DestWhyCanvasOff = "settings.destinations.why_canvas_off",
    DestWhyCodec = "settings.destinations.why_codec",
    DestWhyBitrateRange = "settings.destinations.why_bitrate_range",
    DestWhyBitratePlatform = "settings.destinations.why_bitrate_platform",
    DestWhyRateRange = "settings.destinations.why_rate_range",
    DestWhyRatePlatform = "settings.destinations.why_rate_platform",
    DestWhyRateCanvas = "settings.destinations.why_rate_canvas",
    DestWhyAudioBitrate = "settings.destinations.why_audio_bitrate",
    // The platforms' restrictions in the destination form (ADR-0294).
    PlatformTwitch = "platforms.twitch",
    PlatformYoutube = "platforms.youtube",
    PlatformTiktok = "platforms.tiktok",
    PlatformInstagram = "platforms.instagram",
    PlatformKick = "platforms.kick",
    PlatformFacebook = "platforms.facebook",
    PlatformX = "platforms.x",
    PlatformLinkedin = "platforms.linkedin",
    PlatformSteam = "platforms.steam",
    PlatformVimeo = "platforms.vimeo",
    PlatformDailymotion = "platforms.dailymotion",
    PlatformMixcloud = "platforms.mixcloud",
    PlatformTelegram = "platforms.telegram",
    PlatformHuya = "platforms.huya",
    PlatformDouyu = "platforms.douyu",
    PlatformSinaweibo = "platforms.sinaweibo",
    PlatformNiconico = "platforms.niconico",
    PlatformOdnoklassniki = "platforms.odnoklassniki",
    PlatformRestream = "platforms.restream",
    PlatformAmazonIvs = "platforms.amazon_ivs",
    PlatformAmazonIvsRealTime = "platforms.amazon_ivs_real_time",
    PlatformCloudflare = "platforms.cloudflare",
    PlatformOwncast = "platforms.owncast",
    // The settings backup (ADR-0294).
    BackupTitle = "settings.backup.title",
    BackupIntro = "settings.backup.intro",
    BackupImportQuestion = "settings.backup.import_question",
    BackupResetQuestion = "settings.backup.reset_question",
    BackupExportFailed = "settings.backup.export_failed",
    BackupImportFailed = "settings.backup.import_failed",
    BackupResetFailed = "settings.backup.reset_failed",
    BackupCancelFailed = "settings.backup.cancel_failed",
    BackupNoDialog = "settings.backup.no_dialog",
    BackupListLast = "settings.backup.list_last",
    BackupPreferences = "settings.backup.preferences",
    BackupWorkspace = "settings.backup.workspace",
    BackupScenes = "settings.backup.scenes",
    BackupCollections = "settings.backup.collections",
    BackupAudio = "settings.backup.audio",
    BackupDestinations = "settings.backup.destinations",
    BackupSecrets = "settings.backup.secrets",
    BackupExported = "settings.backup.exported",
    BackupExportedNoKeys = "settings.backup.exported_no_keys",
    BackupLeftOut = "settings.backup.left_out",
    BackupReplaces = "settings.backup.replaces",
    BackupAdds = "settings.backup.adds",
    BackupLeaves = "settings.backup.leaves",
    BackupOneKeyless = "settings.backup.one_keyless",
    BackupManyKeyless = "settings.backup.many_keyless",
    BackupOneKeyDeleted = "settings.backup.one_key_deleted",
    BackupManyKeysDeleted = "settings.backup.many_keys_deleted",
    BackupImportWaiting = "settings.backup.import_waiting",
    BackupResetWaiting = "settings.backup.reset_waiting",
    BackupCancelled = "settings.backup.cancelled",
    BackupImport = "settings.backup.import",
    BackupExporting = "settings.backup.exporting",
    BackupExport = "settings.backup.export",
    BackupChecking = "settings.backup.checking",
    BackupImportSettings = "settings.backup.import_settings",
    BackupResetting = "settings.backup.resetting",
    BackupResetAsk = "settings.backup.reset_ask",
    BackupCancelImport = "settings.backup.cancel_import",
    BackupCancelReset = "settings.backup.cancel_reset",
    BackupReset = "settings.backup.reset",
    BackupCancel = "settings.backup.cancel",
    BackupWhyUnavailable = "settings.backup.why_unavailable",
    BackupWhyUnreadable = "settings.backup.why_unreadable",
    BackupWhyNotArchive = "settings.backup.why_not_archive",
    BackupWhyTooLarge = "settings.backup.why_too_large",
    BackupWhyNewer = "settings.backup.why_newer",
    BackupWhyDamaged = "settings.backup.why_damaged",
    BackupWhyEmpty = "settings.backup.why_empty",
    BackupWhyNewerFile = "settings.backup.why_newer_file",
    BackupWhyUnsupportedFile = "settings.backup.why_unsupported_file",
    BackupWhyDamagedFile = "settings.backup.why_damaged_file",
    BackupWhyNothing = "settings.backup.why_nothing",
    BackupWhySettings = "settings.backup.why_settings",
    BackupWhyInside = "settings.backup.why_inside",
    BackupWhyUnwritable = "settings.backup.why_unwritable",
    // Advanced Automation (ADR-0466).
    CategoryAutomation = "settings.category.automation",
    CategoryAutomationSummary = "settings.category.automation_summary",
    SearchWordsAutomation = "settings.search.words.automation",
    SystemNoticeRuleTurnedOff = "system_notice.rule_turned_off",
    SystemNoticeRuleTurnedOffBody = "system_notice.rule_turned_off_body",
    AutomationNone = "automation.none",
    AutomationRules = "automation.rules",
    AutomationFollow = "automation.follow",
    AutomationFollowNote = "automation.follow_note",
    AutomationResting = "automation.resting",
    AutomationEmpty = "automation.empty",
    AutomationNew = "automation.new",
    AutomationNewName = "automation.new_name",
    AutomationImport = "automation.import",
    AutomationImportName = "automation.import_name",
    AutomationExport = "automation.export",
    AutomationExportName = "automation.export_name",
    AutomationExportNote = "automation.export_note",
    AutomationExported = "automation.exported",
    AutomationImported = "automation.imported",
    AutomationTooMany = "automation.too_many",
    AutomationNoDialog = "automation.no_dialog",
    AutomationFileUnreadable = "automation.file_unreadable",
    AutomationFileNotRules = "automation.file_not_rules",
    AutomationFileNewer = "automation.file_newer",
    AutomationFileUnwritable = "automation.file_unwritable",
    AutomationInvalid = "automation.invalid",
    AutomationNotSaved = "automation.not_saved",
    AutomationSaved = "automation.saved",
    AutomationRun = "automation.run",
    AutomationRunName = "automation.run_name",
    AutomationEdit = "automation.edit",
    AutomationEditName = "automation.edit_name",
    AutomationDelete = "automation.delete",
    AutomationDeleteName = "automation.delete_name",
    AutomationDeleteQuestion = "automation.delete_question",
    AutomationDeleteNow = "automation.delete_now",
    AutomationDeleteNowName = "automation.delete_now_name",
    AutomationKeep = "automation.keep",
    AutomationKeepName = "automation.keep_name",
    AutomationRuleSwitch = "automation.rule_switch",
    AutomationGroupSwitch = "automation.group_switch",
    AutomationMet = "automation.met",
    AutomationNotMet = "automation.not_met",
    AutomationNotKnown = "automation.not_known",
    AutomationIsEvent = "automation.is_event",
    AutomationOff = "automation.off",
    AutomationMacro = "automation.macro",
    AutomationElsewhere = "automation.elsewhere",
    AutomationVariables = "automation.variables",
    AutomationVariablesNote = "automation.variables_note",
    AutomationVariableLine = "automation.variable_line",
    AutomationVariableName = "automation.variable_name",
    AutomationVariableStart = "automation.variable_start",
    AutomationAddVariable = "automation.add_variable",
    AutomationAddVariableName = "automation.add_variable_name",
    AutomationDeleteVariable = "automation.delete_variable",
    AutomationWrongVariable = "automation.wrong_variable",
    AutomationHistory = "automation.history",
    AutomationHistoryNote = "automation.history_note",
    AutomationNoRun = "automation.no_run",
    AutomationAllRuns = "automation.all_runs",
    AutomationFewerRuns = "automation.fewer_runs",
    AutomationRunLine = "automation.run_line",
    AutomationCauseConditions = "automation.cause.conditions",
    AutomationCauseEvent = "automation.cause.event",
    AutomationCauseHand = "automation.cause.hand",
    AutomationCauseRule = "automation.cause.rule",
    AutomationRunning = "automation.running",
    AutomationDone = "automation.done",
    AutomationReplaced = "automation.replaced",
    AutomationStopped = "automation.stopped",
    AutomationFailed = "automation.failed",
    AutomationTooOften = "automation.too_often",
    AutomationLoop = "automation.loop",
    AutomationGoneScene = "automation.gone.scene",
    AutomationGoneItem = "automation.gone.item",
    AutomationGoneFilter = "automation.gone.filter",
    AutomationGoneSound = "automation.gone.sound",
    AutomationGoneVariable = "automation.gone.variable",
    AutomationGoneRule = "automation.gone.rule",
    AutomationRuleNotKnown = "automation.rule_not_known",
    AutomationRuleElsewhere = "automation.rule_elsewhere",
    AutomationStepUnavailable = "automation.step_unavailable",
    AutomationStepBusy = "automation.step_busy",
    AutomationBack = "automation.back",
    AutomationName = "automation.name",
    AutomationGroup = "automation.group",
    AutomationIf = "automation.if",
    AutomationThen = "automation.then",
    AutomationElse = "automation.else",
    AutomationNow = "automation.now",
    AutomationMacroNote = "automation.macro_note",
    AutomationNoPrograms = "automation.no_programs",
    AutomationMoved = "automation.moved",
    AutomationThenNote = "automation.then_note",
    AutomationElseNote = "automation.else_note",
    AutomationRuns = "automation.runs",
    AutomationAtStart = "automation.at_start",
    AutomationAtStartNote = "automation.at_start_note",
    AutomationCooldown = "automation.cooldown",
    AutomationCooldownNote = "automation.cooldown_note",
    AutomationCancel = "automation.cancel",
    AutomationSave = "automation.save",
    AutomationWrongField = "automation.wrong.field",
    AutomationWrongName = "automation.wrong.name",
    AutomationWrongLong = "automation.wrong.long",
    AutomationWrongNoStep = "automation.wrong.no_step",
    AutomationWrongEmptyGroup = "automation.wrong.empty_group",
    AutomationWrongTooMuch = "automation.wrong.too_much",
    AutomationWrongNotNamed = "automation.wrong.not_named",
    AutomationWrongNoDay = "automation.wrong.no_day",
    AutomationWrongDates = "automation.wrong.dates",
    AutomationWrongRange = "automation.wrong.range",
    AutomationWrongEvent = "automation.wrong.event",
    AutomationWrongFilter = "automation.wrong.filter",
    AutomationJoin = "automation.join",
    AutomationJoinAll = "automation.join_all",
    AutomationJoinAny = "automation.join_any",
    AutomationJoinNone = "automation.join_none",
    AutomationAddCheck = "automation.add_check",
    AutomationAddGroup = "automation.add_group",
    AutomationFull = "automation.full",
    AutomationAddStep = "automation.add_step",
    AutomationAddStepName = "automation.add_step_name",
    AutomationCheckPart = "automation.check_part",
    AutomationGroupPart = "automation.group_part",
    AutomationStepPart = "automation.step_part",
    AutomationCondition = "automation.condition",
    AutomationKind = "automation.kind",
    AutomationRemove = "automation.remove",
    AutomationUp = "automation.up",
    AutomationDown = "automation.down",
    AutomationNot = "automation.not",
    AutomationNotName = "automation.not_name",
    AutomationFor = "automation.for",
    AutomationForName = "automation.for_name",
    AutomationSeconds = "automation.seconds",
    AutomationDb = "automation.db",
    AutomationGone = "automation.gone",
    AutomationGroupItem = "automation.group_item",
    AutomationOnMobile = "automation.on_mobile",
    AutomationColorCorrection = "automation.color_correction",
    AutomationChromaKey = "automation.chroma_key",
    AutomationImageMask = "automation.image_mask",
    AutomationCheckScene = "automation.check.scene",
    AutomationCheckStream = "automation.check.stream",
    AutomationCheckRecording = "automation.check.recording",
    AutomationCheckItemOnAir = "automation.check.item_on_air",
    AutomationCheckShown = "automation.check.shown",
    AutomationCheckSound = "automation.check.sound",
    AutomationCheckInFront = "automation.check.in_front",
    AutomationCheckRuns = "automation.check.runs",
    AutomationCheckStarts = "automation.check.starts",
    AutomationCheckEnds = "automation.check.ends",
    AutomationCheckTime = "automation.check.time",
    AutomationCheckDates = "automation.check.dates",
    AutomationCheckVariable = "automation.check.variable",
    AutomationCheckPlugin = "automation.check.plugin",
    AutomationStepScene = "automation.step.scene",
    AutomationStepShow = "automation.step.show",
    AutomationStepFilter = "automation.step.filter",
    AutomationStepFilterSettings = "automation.step.filter_settings",
    AutomationStepVolume = "automation.step.volume",
    AutomationStepMute = "automation.step.mute",
    AutomationStepAnimate = "automation.step.animate",
    AutomationStepStartRecording = "automation.step.start_recording",
    AutomationStepStopRecording = "automation.step.stop_recording",
    AutomationStepClip = "automation.step.clip",
    AutomationStepRule = "automation.step.rule",
    AutomationStepSetVariable = "automation.step.set_variable",
    AutomationStepAddVariable = "automation.step.add_variable",
    AutomationStepWait = "automation.step.wait",
    AutomationProgram = "automation.program",
    AutomationOpenPrograms = "automation.open_programs",
    AutomationTitleHolds = "automation.title_holds",
    AutomationTitle = "automation.title",
    AutomationSound = "automation.sound",
    AutomationSide = "automation.side",
    AutomationAbove = "automation.above",
    AutomationBelow = "automation.below",
    AutomationLevel = "automation.level",
    AutomationFrom = "automation.from",
    AutomationTo = "automation.to",
    AutomationFirstDay = "automation.first_day",
    AutomationLastDay = "automation.last_day",
    AutomationMon = "automation.mon",
    AutomationTue = "automation.tue",
    AutomationWed = "automation.wed",
    AutomationThu = "automation.thu",
    AutomationFri = "automation.fri",
    AutomationSat = "automation.sat",
    AutomationSun = "automation.sun",
    AutomationMonday = "automation.monday",
    AutomationTuesday = "automation.tuesday",
    AutomationWednesday = "automation.wednesday",
    AutomationThursday = "automation.thursday",
    AutomationFriday = "automation.friday",
    AutomationSaturday = "automation.saturday",
    AutomationSunday = "automation.sunday",
    AutomationScene = "automation.scene",
    AutomationCanvas = "automation.canvas",
    AutomationBoth = "automation.both",
    AutomationPc = "automation.pc",
    AutomationMobile = "automation.mobile",
    AutomationState = "automation.state",
    AutomationLive = "automation.live",
    AutomationReconnecting = "automation.reconnecting",
    AutomationChannelFailed = "automation.channel_failed",
    AutomationRecordingRuns = "automation.recording_runs",
    AutomationRecordingPaused = "automation.recording_paused",
    AutomationItem = "automation.item",
    AutomationVariable = "automation.variable",
    AutomationCompare = "automation.compare",
    AutomationIs = "automation.is",
    AutomationMoreThan = "automation.more_than",
    AutomationLessThan = "automation.less_than",
    AutomationValue = "automation.value",
    AutomationEvent = "automation.event",
    AutomationOfPlugin = "automation.of_plugin",
    AutomationPlugin = "automation.plugin",
    AutomationRule = "automation.rule",
    AutomationWaitFor = "automation.wait_for",
    AutomationChange = "automation.change",
    AutomationToggle = "automation.toggle",
    AutomationShow = "automation.show",
    AutomationHide = "automation.hide",
    AutomationTurnOn = "automation.turn_on",
    AutomationTurnOff = "automation.turn_off",
    AutomationMute = "automation.mute",
    AutomationUnmute = "automation.unmute",
    AutomationFilter = "automation.filter",
    AutomationTakeSettings = "automation.take_settings",
    AutomationSettingsAsOf = "automation.settings_as_of",
    AutomationAnimation = "automation.animation",
    AutomationWholeClip = "automation.whole_clip",
    AutomationShortClip = "automation.short_clip",
    AutomationClipLength = "automation.clip_length",
    AutomationAdded = "automation.added",
    // The effects of plugins on the graphics card (ADR-0467).
    /// It is drawn.
    EffectReady = "production.inspector.effect.ready",
    /// Its shaders are being made ready.
    EffectPreparing = "production.inspector.effect.preparing",
    /// A shader does not run, with the `{error}` of its author.
    EffectFailed = "production.inspector.effect.failed",
    /// The user has not chosen the file of its shader.
    EffectNoFile = "production.inspector.effect.no_file",
    /// That file cannot be used.
    EffectFileUnreadable = "production.inspector.effect.file_unreadable",
    /// It was turned off for taking too long.
    EffectTooSlow = "production.inspector.effect.too_slow",
    /// This system draws no effect.
    EffectNotHere = "production.inspector.effect.not_here",
    /// The button that draws it again.
    EffectTryAgain = "production.inspector.effect.try_again",
    /// Beside the menu of its presets.
    EffectPreset = "production.inspector.effect.preset",
    /// In that menu, values that are those of no preset.
    EffectOwnValues = "production.inspector.effect.own_values",
    /// The button that puts its first values back.
    EffectReset = "production.inspector.effect.reset",
    /// A view failed to draw it.
    EffectNotDrawn = "production.inspector.effect.not_drawn",
    /// After "The source is hidden": why, here and below.
    EffectWhyMissing = "production.inspector.effect.why_missing",
    EffectWhyOff = "production.inspector.effect.why_off",
    EffectWhyPreparing = "production.inspector.effect.why_preparing",
    EffectWhyNoFile = "production.inspector.effect.why_no_file",
    EffectWhyFile = "production.inspector.effect.why_file",
    EffectWhySlow = "production.inspector.effect.why_slow",
    EffectWhyNotHere = "production.inspector.effect.why_not_here",
    EffectWhyNotDrawn = "production.inspector.effect.why_not_drawn",
    // The settings of plugins (ADR-0468).
    SettingValueOf = "setting.value_of",
    SettingPartOf = "setting.part_of",
    SettingColorSliders = "setting.color_sliders",
    SettingHue = "setting.hue",
    SettingFileNone = "setting.file_none",
    SettingFileChoose = "setting.file_choose",
    SettingFileClear = "setting.file_clear",
    SettingFilePrompt = "setting.file_prompt",
    SettingSoundMix = "setting.sound_mix",
    SettingSoundGone = "setting.sound_gone",
    InspectPluginSettings = "production.inspector.plugin_settings",
    PluginSettingsOpen = "production.scenes.plugin_settings_open",
    PluginFileNotThatKind = "production.scenes.plugin_file_not_that_kind",
    // The report of an import (ADR-0457).
    ImportReportTitle = "import_report.title",
    ImportReportIntro = "import_report.intro",
    ImportReportClose = "import_report.close",
    ImportReportShow = "import_report.show",
    ImportReportAgain = "import_report.again",
    ImportReportCount = "import_report.count",
    ImportReportAll = "import_report.all",
    ImportReportCompatible = "import_report.compatible",
    ImportReportConverted = "import_report.converted",
    ImportReportPartly = "import_report.partly",
    ImportReportPluginNeeded = "import_report.plugin_needed",
    ImportReportNotSupported = "import_report.not_supported",
    ImportReportNone = "import_report.none",
    ImportReportMore = "import_report.more",
    ImportReportScene = "import_report.scene",
    ImportReportGroup = "import_report.group",
    ImportReportSource = "import_report.source",
    ImportReportFilter = "import_report.filter",
    ImportReportFilterOf = "import_report.filter_of",
    ImportReportShortcuts = "import_report.shortcuts",
    ImportReportTransition = "import_report.transition",
    ImportReportScript = "import_report.script",
    ImportReportRow = "import_report.row",
    ImportReportOffered = "import_report.offered",
    ImportReportOpen = "import_report.open",
    ImportReportOpenName = "import_report.open_name",
    ImportReportNotYet = "import_report.not_yet",
    ImportReportNothing = "import_report.nothing",
    ImportWhyTarget = "import_report.why.target",
    ImportWhyContent = "import_report.why.content",
    ImportWhySound = "import_report.why.sound",
    ImportWhySoundEffect = "import_report.why.sound_effect",
    ImportWhyVolume = "import_report.why.volume",
    ImportWhyUnused = "import_report.why.unused",
    ImportWhyMissing = "import_report.why.missing",
    ImportWhyOwnerLeftOut = "import_report.why.owner_left_out",
    ImportWhyNotOnSource = "import_report.why.not_on_source",
    ImportWhyBlend = "import_report.why.blend",
    ImportWhyScaling = "import_report.why.scaling",
    ImportWhyBounds = "import_report.why.bounds",
    ImportWhyGroupBox = "import_report.why.group_box",
    ImportWhyItemTransition = "import_report.why.item_transition",
    ImportWhyNested = "import_report.why.nested",
    ImportWhyFolders = "import_report.why.folders",
    ImportWhyTooMany = "import_report.why.too_many",
    ImportWhyFont = "import_report.why.font",
    ImportWhyCropOff = "import_report.why.crop_off",
    ImportWhyCropBySize = "import_report.why.crop_by_size",
    ImportWhyMaskKind = "import_report.why.mask_kind",
    ImportWhyStrength = "import_report.why.strength",
    ImportWhySettings = "import_report.why.settings",
    ImportWhyNeverBrought = "import_report.why.never_brought",
    // What is brought from other programs (ADR-0428).
    OtherTitle = "settings.other.title",
    OtherIntro = "settings.other.intro",
    OtherLooking = "settings.other.looking",
    OtherNothing = "settings.other.nothing",
    OtherMore = "settings.other.more",
    OtherCollectionAbout = "settings.other.collection_about",
    OtherCollectionAdded = "settings.other.collection_added",
    OtherNoLibrary = "settings.other.no_library",
    OtherProfileAbout = "settings.other.profile_about",
    OtherImport = "settings.other.import",
    OtherImporting = "settings.other.importing",
    OtherSee = "settings.other.see",
    OtherReading = "settings.other.reading",
    OtherChange = "settings.other.change",
    OtherContainer = "settings.other.container",
    OtherBitrate = "settings.other.bitrate",
    OtherSize = "settings.other.size",
    OtherRate = "settings.other.rate",
    OtherClips = "settings.other.clips",
    OtherDelay = "settings.other.delay",
    OtherKbps = "settings.other.kbps",
    OtherFps = "settings.other.fps",
    OtherSeconds = "settings.other.seconds",
    OtherProfileQuestion = "settings.other.profile_question",
    OtherApply = "settings.other.apply",
    OtherCancel = "settings.other.cancel",
    OtherProfileDone = "settings.other.profile_done",
    OtherProfileSame = "settings.other.profile_same",
    OtherProfileFailed = "settings.other.profile_failed",
    OtherLeftOut = "settings.other.left_out",
    OtherLeftContainer = "settings.other.left_container",
    OtherLeftQuality = "settings.other.left_quality",
    OtherLeftBitrate = "settings.other.left_bitrate",
    OtherLeftSize = "settings.other.left_size",
    OtherLeftRate = "settings.other.left_rate",
    OtherLeftClips = "settings.other.left_clips",
    OtherLeftDelay = "settings.other.left_delay",
    OtherLeftSound = "settings.other.left_sound",
    OtherLeftSplit = "settings.other.left_split",
    OtherLeftReconnect = "settings.other.left_reconnect",
    OtherWhyProfileUnreadable = "settings.other.why_profile_unreadable",
    OtherWhyProfileLarge = "settings.other.why_profile_large",
    OtherWhyProfileNone = "settings.other.why_profile_none",
    OtherMedal = "settings.other.medal",
    OtherMedalFound = "settings.other.medal_found",
    OtherMedalChoose = "settings.other.medal_choose",
    OtherMedalLook = "settings.other.medal_look",
    OtherMedalPick = "settings.other.medal_pick",
    OtherMedalQuestionOne = "settings.other.medal_question_one",
    OtherMedalQuestion = "settings.other.medal_question",
    OtherMedalAlready = "settings.other.medal_already",
    OtherMedalMore = "settings.other.medal_more",
    OtherMedalCopy = "settings.other.medal_copy",
    OtherMedalCopying = "settings.other.medal_copying",
    OtherMedalNone = "settings.other.medal_none",
    OtherMedalNoNew = "settings.other.medal_no_new",
    OtherMedalDone = "settings.other.medal_done",
    OtherMedalFailed = "settings.other.medal_failed",
    OtherNoDialog = "settings.other.no_dialog",
    OtherWhyFolder = "settings.other.why_folder",
    OtherWhyOwnFolder = "settings.other.why_own_folder",
    OtherWhyNoRecordings = "settings.other.why_no_recordings",
    OtherWhyNoSpace = "settings.other.why_no_space",
    OtherWhyCancelled = "settings.other.why_cancelled",
    OtherWhyClip = "settings.other.why_clip",
    OtherWhyWrite = "settings.other.why_write",
    // The reasons a service gives for a failure (ADR-0294).
    CauseDiskFull = "reason.disk_full",
    CauseAccessDenied = "reason.access_denied",
    CauseReadOnly = "reason.read_only",
    CauseInUse = "reason.in_use",
    CauseMissing = "reason.missing",
    CauseCredentialsLocked = "reason.credentials_locked",
    CauseCredentialsUnavailable = "reason.credentials_unavailable",
    CauseSecretUnreadable = "reason.secret_unreadable",
    CauseSecretTooLong = "reason.secret_too_long",
    CauseNewerVersion = "reason.newer_version",
    CauseUnreadable = "reason.unreadable",
    CauseTooLarge = "reason.too_large",
    CauseNotValid = "reason.not_valid",
    CauseOffline = "reason.offline",
    CauseCancelled = "reason.cancelled",
    CauseNotAvailable = "reason.not_available",
    CauseOther = "reason.other",
    // What the services word as they refuse (ADR-0294).
    RefusedItemFlattened = "service.refused.item_flattened",
    RefusedItemCut = "service.refused.item_cut",
    /// An effect that hides its source cannot run (ADR-0467).
    RefusedItemHidden = "service.refused.item_hidden",
    RefusedAlertsNotDrawn = "service.refused.alerts_not_drawn",
    RefusedAlertsRange = "service.refused.alerts_range",
    RefusedAlertsNoFont = "service.refused.alerts_no_font",
    RefusedChatRange = "service.refused.chat_range",
    RefusedChatNoFont = "service.refused.chat_no_font",
    RefusedTextNotDrawn = "service.refused.text_not_drawn",
    RefusedTextNoFont = "service.refused.text_no_font",
    RefusedTextTooLarge = "service.refused.text_too_large",
    RefusedPlaylistNone = "service.refused.playlist_none",
    RefusedSlideImage = "service.refused.slide_image",
    RefusedNoVideoHere = "service.refused.no_video_here",
    RefusedSwitchNotSaved = "service.refused.switch_not_saved",
    RefusedSetupNotFinished = "service.refused.setup_not_finished",
    RefusedSetupInstalling = "service.refused.setup_installing",
    RefusedSetupRemoving = "service.refused.setup_removing",
    RefusedOwnEncoder = "service.refused.own_encoder",
    RefusedOwnEncoderWhy = "service.refused.own_encoder_why",
    RefusedOwnPicture = "service.refused.own_picture",
    RefusedOwnCodec = "service.refused.own_codec",
    RefusedOwnSize = "service.refused.own_size",
    RefusedOwnRate = "service.refused.own_rate",
    RefusedOwnContainer = "service.refused.own_container",
    RefusedOwnFixedRate = "service.refused.own_fixed_rate",
    RefusedDelayNotHere = "service.refused.delay_not_here",
    RefusedDelayAsk = "service.refused.delay_ask",
    RefusedStreamSettings = "service.refused.stream_settings",
    RefusedRelayUrl = "service.refused.relay_url",
    RefusedRelayKey = "service.refused.relay_key",
    RefusedRelayNone = "service.refused.relay_none",
    RefusedRelayTaken = "service.refused.relay_taken",
    RefusedUploadRange = "service.refused.upload_range",
    RefusedUrlTooLong = "service.refused.url_too_long",
    RefusedUrlAscii = "service.refused.url_ascii",
    RefusedUrlSpaces = "service.refused.url_spaces",
    RefusedUrlControl = "service.refused.url_control",
    RefusedUrlNoScheme = "service.refused.url_no_scheme",
    RefusedUrlScheme = "service.refused.url_scheme",
    RefusedUrlWhip = "service.refused.url_whip",
    RefusedUrlNoHost = "service.refused.url_no_host",
    RefusedUrlHost = "service.refused.url_host",
    RefusedUrlPort = "service.refused.url_port",
    RefusedUrlUser = "service.refused.url_user",
    RefusedUrlFragment = "service.refused.url_fragment",
    RefusedUrlSecret = "service.refused.url_secret",
    RefusedKeyEmpty = "service.refused.key_empty",
    RefusedKeyTooLong = "service.refused.key_too_long",
    RefusedKeySpaces = "service.refused.key_spaces",
    RefusedKeyControl = "service.refused.key_control",
    RefusedNodeInput = "service.refused.node_input",
    RefusedNodeTrack = "service.refused.node_track",
    RefusedNodeProcessor = "service.refused.node_processor",
    RefusedNodeConnection = "service.refused.node_connection",
    RefusedNodeGroup = "service.refused.node_group",
    RefusedNodePreset = "service.refused.node_preset",
    RefusedNodeEffectPreset = "service.refused.node_effect_preset",
    RefusedWhatTracks = "service.refused.what_tracks",
    RefusedWhatInputs = "service.refused.what_inputs",
    RefusedWhatNodes = "service.refused.what_nodes",
    RefusedWhatConnections = "service.refused.what_connections",
    RefusedWhatMixes = "service.refused.what_mixes",
    RefusedWhatGroups = "service.refused.what_groups",
    RefusedWhatMetadata = "service.refused.what_metadata",
    RefusedWhatChains = "service.refused.what_chains",
    RefusedRouteRecording = "service.refused.route_recording",
    RefusedRouteStreaming = "service.refused.route_streaming",
    RefusedRouteMonitoring = "service.refused.route_monitoring",
    RefusedOutputRecorded = "service.refused.output_recorded",
    RefusedOutputStreaming = "service.refused.output_streaming",
    RefusedOutputVod = "service.refused.output_vod",
    RefusedOutputDestination = "service.refused.output_destination",
    RefusedIdInUse = "service.refused.id_in_use",
    RefusedIndexPastEnd = "service.refused.index_past_end",
    RefusedWrongEffect = "service.refused.wrong_effect",
    RefusedSendLevel = "service.refused.send_level",
    RefusedLimitReached = "service.refused.limit_reached",
    RefusedPasteLimit = "service.refused.paste_limit",
    RefusedNameRules = "service.refused.name_rules",
    RefusedNoRoom = "service.refused.no_room",
    RefusedAlreadyCaptured = "service.refused.already_captured",
    RefusedNoFactoryPreset = "service.refused.no_factory_preset",
    RefusedEffectPresetLimit = "service.refused.effect_preset_limit",
    RefusedNoEffectToSave = "service.refused.no_effect_to_save",
    RefusedTrimRange = "service.refused.trim_range",
    RefusedSyncRange = "service.refused.sync_range",
    RefusedLinkGainRange = "service.refused.link_gain_range",
    RefusedNoLink = "service.refused.no_link",
    RefusedNothingToUndo = "service.refused.nothing_to_undo",
    RefusedNothingToRedo = "service.refused.nothing_to_redo",
    RefusedIdTwice = "service.refused.id_twice",
    RefusedIdCounter = "service.refused.id_counter",
    RefusedOverLimit = "service.refused.over_limit",
    RefusedInvalidName = "service.refused.invalid_name",
    RefusedGainOutside = "service.refused.gain_outside",
    RefusedPanOutside = "service.refused.pan_outside",
    RefusedTrimOutside = "service.refused.trim_outside",
    RefusedSyncOutside = "service.refused.sync_outside",
    RefusedMetadataInvalid = "service.refused.metadata_invalid",
    RefusedBalanceOutside = "service.refused.balance_outside",
    RefusedBalanceStereo = "service.refused.balance_stereo",
    RefusedKeyNodeMissing = "service.refused.key_node_missing",
    RefusedKeyOfKey = "service.refused.key_of_key",
    RefusedKeyTwice = "service.refused.key_twice",
    RefusedLinkIntoInput = "service.refused.link_into_input",
    RefusedLinkFromKey = "service.refused.link_from_key",
    RefusedLinkToItself = "service.refused.link_to_itself",
    RefusedLinkMissingNode = "service.refused.link_missing_node",
    RefusedLinkTwice = "service.refused.link_twice",
    RefusedLoop = "service.refused.loop",
    RefusedChannelOutside = "service.refused.channel_outside",
    RefusedNoRecordedTrack = "service.refused.no_recorded_track",
    RefusedDefaultTrack = "service.refused.default_track",
    RefusedRouteNoTrack = "service.refused.route_no_track",
    RefusedTrackTwice = "service.refused.track_twice",
    RefusedRouteNoBus = "service.refused.route_no_bus",
    RefusedNotMonitorBus = "service.refused.not_monitor_bus",
    RefusedNotDeviceOutput = "service.refused.not_device_output",
    RefusedTwoMasters = "service.refused.two_masters",
    RefusedMixNoInput = "service.refused.mix_no_input",
    RefusedTwoMixes = "service.refused.two_mixes",
    RefusedMonitorFeeds = "service.refused.monitor_feeds",
    RefusedLayoutNoNode = "service.refused.layout_no_node",
    RefusedChainNoNode = "service.refused.chain_no_node",
    RefusedEffectAt = "service.refused.effect_at",
    RefusedEffectsOf = "service.refused.effects_of",
    RefusedLayoutNotEncoded = "service.refused.layout_not_encoded",
    RefusedBitrateNotEncoded = "service.refused.bitrate_not_encoded",
    RefusedLayoutStereo = "service.refused.layout_stereo",
    RefusedNoDefaultOutput = "service.refused.no_default_output",
    RefusedNoDefaultInput = "service.refused.no_default_input",
    RefusedNotAnOutput = "service.refused.not_an_output",
    RefusedNotAnInput = "service.refused.not_an_input",
    RefusedDeviceDisabled = "service.refused.device_disabled",
    RefusedDeviceNotPresent = "service.refused.device_not_present",
    RefusedDeviceUnplugged = "service.refused.device_unplugged",
    RefusedAudioBackend = "service.refused.audio_backend",
    RefusedMixPlan = "service.refused.mix_plan",
    RefusedNoTap = "service.refused.no_tap",
    RefusedTapLimit = "service.refused.tap_limit",
    RefusedBufferShort = "service.refused.buffer_short",
    RefusedBufferLong = "service.refused.buffer_long",
    RefusedBufferStep = "service.refused.buffer_step",
    RefusedBufferLatency = "service.refused.buffer_latency",
    RefusedAtCapture = "service.refused.at_capture",
    RefusedAtEncoder = "service.refused.at_encoder",
    RefusedAtFile = "service.refused.at_file",
    RefusedAtThread = "service.refused.at_thread",
    RefusedAtSound = "service.refused.at_sound",
    RefusedAtPause = "service.refused.at_pause",
    RefusedBadPlan = "service.refused.bad_plan",
    RefusedCapturePermission = "service.refused.capture_permission",
    RefusedCaptureWindowRefused = "service.refused.capture_window_refused",
    RefusedCaptureConfig = "service.refused.capture_config",
    RefusedCaptureInit = "service.refused.capture_init",
    RefusedCaptureLost = "service.refused.capture_lost",
    RefusedCaptureLostForGood = "service.refused.capture_lost_for_good",
    RefusedSourceClosed = "service.refused.source_closed",
    RefusedBackendFailed = "service.refused.backend_failed",
    RefusedEncoderConfig = "service.refused.encoder_config",
    RefusedEncoderInit = "service.refused.encoder_init",
    RefusedEncoderLost = "service.refused.encoder_lost",
    RefusedEncoderFrame = "service.refused.encoder_frame",
    RefusedEncoderBusy = "service.refused.encoder_busy",
    RefusedFileUnsupported = "service.refused.file_unsupported",
    RefusedFilePacket = "service.refused.file_packet",
    RefusedFileState = "service.refused.file_state",
    RefusedFileIo = "service.refused.file_io",
    RefusedStingerRate = "service.refused.stinger_rate",
    RefusedDefectIndex = "service.refused.defect_index",
    // The sentences the services say through their ports (ADR-0294).
    ServiceImportingAndExportingScenesIsNot = "service.importing_and_exporting_scenes_is_not",
    ServiceTheProgramViewIsNotAvailable = "service.the_program_view_is_not_available",
    ServiceThePreviewIsNotAvailableIn = "service.the_preview_is_not_available_in",
    ServiceTheVirtualCameraIsNotAvailable = "service.the_virtual_camera_is_not_available",
    ServiceTheDisplaysCannotBePicturedIn = "service.the_displays_cannot_be_pictured_in",
    ServiceRecordingIsNotAvailableInThis = "service.recording_is_not_available_in_this",
    ServiceStreamingIsNotAvailableInThis = "service.streaming_is_not_available_in_this",
    ServiceRecoveryIsNotAvailableInThis = "service.recovery_is_not_available_in_this",
    ServiceAudioIsNotAvailableInThis = "service.audio_is_not_available_in_this",
    ServiceProjectorsAreNotAvailableInThis = "service.projectors_are_not_available_in_this",
    ServiceEffectPresetsCannotBeExportedOr = "service.effect_presets_cannot_be_exported_or",
    ServiceChoosingARecordingsFolderIsNot = "service.choosing_a_recordings_folder_is_not",
    ServiceSettingsAreNotSavedInThis = "service.settings_are_not_saved_in_this",
    ServiceNoStreamRunsSetADelay = "service.no_stream_runs_set_a_delay",
    ServiceTheDelayNeedsMoreThanItsLimitOnDisk = "service.the_delay_needs_more_than_its_limit_on_disk",
    ServiceTheDelayNeedsMoreThanItsLimitOfMemory = "service.the_delay_needs_more_than_its_limit_of_memory",
    ServiceDisplayCaptureIsNotAvailableOn = "service.display_capture_is_not_available_on",
    ServiceRecordingIsNotAvailableOnThis = "service.recording_is_not_available_on_this",
    ServiceThisBuildRecordsThePcCanvas = "service.this_build_records_the_pc_canvas",
    ServiceThisBuildRecordsEveryAudioTrack = "service.this_build_records_every_audio_track",
    ServiceThisEncoderRecordsThePcCanvas = "service.this_encoder_records_the_pc_canvas",
    ServiceThisEncoderRecordsMp4Only = "service.this_encoder_records_mp4_only",
    ServiceThisCannotBeDoneHere = "service.this_cannot_be_done_here",
    ServiceNotImplementedOnThisPlatform = "service.not_implemented_on_this_platform",
    ServiceStorageFailed = "service.storage_failed",
    ServiceCouldNotReadTheSavedAppearance = "service.could_not_read_the_saved_appearance",
    ServiceOperationCancelled = "service.operation_cancelled",
    ServiceDisplayCaptureNeedsANewerWindows = "service.display_capture_needs_a_newer_windows",
    ServiceARecordingThreadFailed = "service.a_recording_thread_failed",
    ServiceTheRecordingHasNotStartedYet = "service.the_recording_has_not_started_yet",
    ServiceTheRecordingCouldNotResume = "service.the_recording_could_not_resume",
    ServiceNoDisplayToRecord = "service.no_display_to_record",
    ServiceTheCanvasCouldNotBeMade = "service.the_canvas_could_not_be_made",
    ServiceTheFolderMayNotBeWritten = "service.the_folder_may_not_be_written",
    ServiceTheDiskIsFull = "service.the_disk_is_full",
    ServiceTheFileCouldNotBeCreated = "service.the_file_could_not_be_created",
    ServiceTheDisplayCaptureFailed = "service.the_display_capture_failed",
    ServiceTheEncoderCouldNotStart = "service.the_encoder_could_not_start",
    ServiceOneEncoderMoreCouldNotStart = "service.one_encoder_more_could_not_start",
    ServiceTheEncoderCouldNotOpen = "service.the_encoder_could_not_open",
    ServiceTheFileCouldNotBeWritten = "service.the_file_could_not_be_written",
    ServiceTheThreadsCouldNotStart = "service.the_threads_could_not_start",
    ServiceTheSettingsAreNotValid = "service.the_settings_are_not_valid",
    ServiceTheNameHasAnotherFileType = "service.the_name_has_another_file_type",
    ServicePrimaryDisplayAtFps = "service.primary_display_at_fps",
    ServiceTheActiveSceneAtFps = "service.the_active_scene_at_fps",
    ServiceSoftware = "service.software",
    ServiceCannotHoldSound = "service.cannot_hold_sound",
    ServiceCannotHoldVideo = "service.cannot_hold_video",
    ServiceTheRecordingCouldNotStart = "service.the_recording_could_not_start",
    ServicePauseIsNotAvailableWhileLive = "service.pause_is_not_available_while_live",
    ServiceTheSceneShowsNothingTheRecording = "service.the_scene_shows_nothing_the_recording",
    ServiceNoSourceOfTheSceneIs = "service.no_source_of_the_scene_is",
    ServiceTheVendorsEncoderGaveWayToMicrosofts = "service.the_vendors_encoder_gave_way_to_microsofts",
    ServiceTheVendorsEncoderGaveWayToAv1 = "service.the_vendors_encoder_gave_way_to_av1",
    ServiceTheChosenCardIsNotThere = "service.the_chosen_card_is_not_there",
    ServiceTheCardsEncoderGaveWayToMicrosofts = "service.the_cards_encoder_gave_way_to_microsofts",
    ServiceTheCardsEncoderGaveWayToAv1 = "service.the_cards_encoder_gave_way_to_av1",
    ServiceMicrosoftsEncoderGaveWayToAv1 = "service.microsofts_encoder_gave_way_to_av1",
    ServiceRecordingOnTheStreamEncoderThe = "service.recording_on_the_stream_encoder_the",
    ServiceRecordingInVp9OnAnEncoder = "service.recording_in_vp9_on_an_encoder",
    ServiceVp9HasNoWorkingEncoderOn = "service.vp9_has_no_working_encoder_on",
    ServiceNoVp9EncoderWorksHere = "service.no_vp9_encoder_works_here",
    ServiceRecordingInAv1OnAnEncoder = "service.recording_in_av1_on_an_encoder",
    ServiceAv1HasNoWorkingEncoderOn = "service.av1_has_no_working_encoder_on",
    ServiceNoAv1EncoderWorksHere = "service.no_av1_encoder_works_here",
    ServiceNoSceneIsOnAirOn = "service.no_scene_is_on_air_on",
    ServiceTheEncoderRefusesASetting = "service.the_encoder_refuses_a_setting",
    Service1SourceOfTheSceneIs = "service.1_source_of_the_scene_is",
    ServiceSourcesOfTheSceneAreNot = "service.sources_of_the_scene_are_not",
    ServiceRecordingWithoutSoundNoAudioOn = "service.recording_without_sound_no_audio_on",
    ServiceRecordingWithoutSoundAudioDidNot = "service.recording_without_sound_audio_did_not",
    ServiceRecordingWithoutSoundAudioIsStill = "service.recording_without_sound_audio_is_still",
    ServiceRecordingWithoutSoundAudioHasStopped = "service.recording_without_sound_audio_has_stopped",
    ServiceRecordingWithoutSoundTheRoutingIs = "service.recording_without_sound_the_routing_is",
    ServiceRecordingWithoutSoundTheTracksFailed = "service.recording_without_sound_the_tracks_failed",
    ServiceARecordingIsAlreadyStartingRunning = "service.a_recording_is_already_starting_running",
    ServiceNothingIsBeingRecorded = "service.nothing_is_being_recorded",
    ServiceTheFileAlreadyExists = "service.the_file_already_exists",
    ServiceThisRecordingCannotBePaused = "service.this_recording_cannot_be_paused",
    ServiceTheRecordingEndedWithAnError = "service.the_recording_ended_with_an_error",
    ServiceNothingWasRecordedStopped = "service.nothing_was_recorded_stopped",
    ServiceEveryNameIsTakenTryAgain = "service.every_name_is_taken_try_again",
    ServiceTheCanvasIsNotRecorded = "service.the_canvas_is_not_recorded",
    ServiceCouldNotStartRecording = "service.could_not_start_recording",
    ServiceCouldNotStopRecording = "service.could_not_stop_recording",
    ServiceTheRecordingStoppedBecauseItsFile = "service.the_recording_stopped_because_its_file",
    ServiceTheRecordingStoppedBecauseItsFileCould = "service.the_recording_stopped_because_its_file_could",
    ServiceTheRecordingStoppedBecauseItsDisk = "service.the_recording_stopped_because_its_disk",
    ServiceTheRecordingStoppedBecauseTheCapture = "service.the_recording_stopped_because_the_capture",
    ServiceTheRecordingHasNoFrameYet = "service.the_recording_has_no_frame_yet",
    ServiceTheRecordingIsPausedAlready = "service.the_recording_is_paused_already",
    ServiceTheRecordingIsNotPaused = "service.the_recording_is_not_paused",
    ServiceTheTimeCannotBePlacedOn = "service.the_time_cannot_be_placed_on",
    ServiceTheRecordingFolderIsNotKnown = "service.the_recording_folder_is_not_known",
    ServiceTheChannelsCouldNotBeRead = "service.the_channels_could_not_be_read",
    ServiceTheStreamCouldNotStart = "service.the_stream_could_not_start",
    ServiceResumeTheRecordingBeforeGoingLive = "service.resume_the_recording_before_going_live",
    ServiceTheChannelCouldNotBeConnected = "service.the_channel_could_not_be_connected",
    ServiceTheRelaySettingsCouldNotBe = "service.the_relay_settings_could_not_be",
    ServiceThatChannelIsAlreadyOn = "service.that_channel_is_already_on",
    ServiceThatChannelIsNotPartOf = "service.that_channel_is_not_part_of",
    ServiceTheChannelCouldNotBeStopped = "service.the_channel_could_not_be_stopped",
    ServiceTheStreamGoesThroughYourRelay = "service.the_stream_goes_through_your_relay",
    ServiceCouldNotGoLive = "service.could_not_go_live",
    ServiceAStreamIsAlreadyStartingRunning = "service.a_stream_is_already_starting_running",
    ServiceNoStreamIsRunning = "service.no_stream_is_running",
    ServiceTurnOnAChannelFirst = "service.turn_on_a_channel_first",
    ServiceAddASceneFirst = "service.add_a_scene_first",
    ServiceThatChannelHasNotFailed = "service.that_channel_has_not_failed",
    ServiceThisStreamCannotStopOrStart = "service.this_stream_cannot_stop_or_start",
    ServiceTheStreamStoppedBecauseTheCapture = "service.the_stream_stopped_because_the_capture",
    ServiceTheCanvasCannotStream = "service.the_canvas_cannot_stream",
    ServiceItsStreamCouldNotStart = "service.its_stream_could_not_start",
    ServiceTheChosenCanvasNoLongerExists = "service.the_chosen_canvas_no_longer_exists",
    ServiceTheChosenCanvasIsTurnedOff = "service.the_chosen_canvas_is_turned_off",
    ServiceThisBuildComposesOneCanvasOnly = "service.this_build_composes_one_canvas_only",
    ServiceTheCanvasesCouldNotBeRead = "service.the_canvases_could_not_be_read",
    ServiceTooManyCanvases = "service.too_many_canvases",
    ServiceThisEncoderCannotChangeItsBitrate = "service.this_encoder_cannot_change_its_bitrate",
    ServiceTheEncoderCouldNotChangeIts = "service.the_encoder_could_not_change_its",
    ServiceTheProgramPipelineHasEnded = "service.the_program_pipeline_has_ended",
    ServiceTheProgramPipelineEnded = "service.the_program_pipeline_ended",
    ServiceARecordingIsAlreadyRunning = "service.a_recording_is_already_running",
    ServiceAStreamIsAlreadyRunning = "service.a_stream_is_already_running",
    ServiceARecordingCannotPauseWhileLive = "service.a_recording_cannot_pause_while_live",
    ServiceTheRecordingIsPaused = "service.the_recording_is_paused",
    ServiceTheDelayIsFixedWhileThe = "service.the_delay_is_fixed_while_the",
    ServiceTheStreamStartedWithoutADelay = "service.the_stream_started_without_a_delay",
    ServiceEmergencyProtectionHoldsEveryChannelBack =
        "service.emergency_protection_holds_every_channel_back",
    ServiceYourRelayGivesAllItsChannels = "service.your_relay_gives_all_its_channels",
    ServiceThisChannelIsFinishingWhatIt = "service.this_channel_is_finishing_what_it",
    ServiceThisChannelIsNoLongerIn = "service.this_channel_is_no_longer_in",
    ServiceTooManyChannelsToGiveEach = "service.too_many_channels_to_give_each",
    ServiceTheDelaySettingCouldNotBe = "service.the_delay_setting_could_not_be",
    ServiceTheStorageSettingsOfTheDelay = "service.the_storage_settings_of_the_delay",
    ServiceTheStreamEndedBecauseEveryChannel = "service.the_stream_ended_because_every_channel",
    ServiceThisStreamIsNotDelayed = "service.this_stream_is_not_delayed",
    ServiceTheStreamIsStartingChangeThe = "service.the_stream_is_starting_change_the",
    ServiceThisStreamCannotBeDelayedWhile = "service.this_stream_cannot_be_delayed_while",
    ServiceTheStreamIsFinishingWhatIt = "service.the_stream_is_finishing_what_it",
    ServiceTheDelayCouldNotStart = "service.the_delay_could_not_start",
    ServiceNoFolderCanHoldTheDelay = "service.no_folder_can_hold_the_delay",
    ServiceTheFolderForTheDelayCould = "service.the_folder_for_the_delay_could",
    ServiceTheDelayNeedsGbOnDisk = "service.the_delay_needs_gb_on_disk",
    ServiceTheDelayIsTooLongFor = "service.the_delay_is_too_long_for",
    ServiceMarksAreForADelayedStream = "service.marks_are_for_a_delayed_stream",
    ServiceTheReplayBufferIsOff = "service.the_replay_buffer_is_off",
    ServiceTheReplayBufferHoldsNothingYet = "service.the_replay_buffer_holds_nothing_yet",
    ServiceTheReplayBufferKeepsTheCanvas = "service.the_replay_buffer_keeps_the_canvas",
    ServiceTheReplayBufferHoldsNothingTo = "service.the_replay_buffer_holds_nothing_to",
    ServiceThereIsNotEnoughFreeDisk = "service.there_is_not_enough_free_disk",
    ServiceTooManyReplaysHaveTheSame = "service.too_many_replays_have_the_same",
    ServiceTheDiskFilledUpWhileThe = "service.the_disk_filled_up_while_the",
    ServiceTheClipSettingsCouldNotBeRead = "service.the_clip_settings_could_not_be_read",
    ServiceTheReplayCouldNotBeWritten = "service.the_replay_could_not_be_written",
    ServiceThereIsNoProgramPictureTo = "service.there_is_no_program_picture_to",
    ServiceTheProgramPictureCannotBeSaved = "service.the_program_picture_cannot_be_saved",
    ServiceThereIsNotEnoughFreeDiskSpace = "service.there_is_not_enough_free_disk_space",
    ServiceTheFrameCannotBeSavedAs = "service.the_frame_cannot_be_saved_as",
    ServiceTooManyScreenshotsHaveTheSame = "service.too_many_screenshots_have_the_same",
    ServiceTheImageCouldNotBeWritten = "service.the_image_could_not_be_written",
    ServiceTheFolderOrItsDriveIs = "service.the_folder_or_its_drive_is",
    ServiceTheFolderIsNotAvailable = "service.the_folder_is_not_available",
    ServiceNoPermissionForTheFolder = "service.no_permission_for_the_folder",
    ServiceWindowsProtectsThisFolder = "service.windows_protects_this_folder",
    ServiceFreeSpaceCouldNotBeRead = "service.free_space_could_not_be_read",
    ServiceTheRecordingsCouldNotBeListed = "service.the_recordings_could_not_be_listed",
    ServiceThisRecordingIsStillBeingWritten = "service.this_recording_is_still_being_written",
    ServiceThisRecordingCannotBeConvertedTo = "service.this_recording_cannot_be_converted_to",
    ServiceThisRecordingFormatCannotBeConverted = "service.this_recording_format_cannot_be_converted",
    ServiceTheRecordingIsNotCompleteRepair = "service.the_recording_is_not_complete_repair",
    ServiceTheRecordingHasAGapAnd = "service.the_recording_has_a_gap_and",
    ServiceTheRecordingCouldNotBeRead = "service.the_recording_could_not_be_read",
    ServiceTooManyConvertedCopiesHaveThe = "service.too_many_converted_copies_have_the",
    ServiceTheConversionWasCancelled = "service.the_conversion_was_cancelled",
    ServiceTheRecordingChangedTryAgain = "service.the_recording_changed_try_again",
    ServiceTheConvertedFileCouldNotBe = "service.the_converted_file_could_not_be",
    /// An exact cut: the encoder does not match the file.
    ServiceEditOtherSettings = "service.edit_other_settings",
    /// An edit: nothing encodes pictures here.
    ServiceEditNotHere = "service.edit_not_here",
    /// An edit: the encoder failed.
    ServiceEditNoEncoder = "service.edit_no_encoder",
    /// An exact cut of an HDR video.
    ServiceEditHdr = "service.edit_hdr",
    /// A tall version of a tall video.
    ServiceEditAlreadyTall = "service.edit_already_tall",
    /// An edit: the reader gave other pictures.
    ServiceEditOtherPictures = "service.edit_other_pictures",
    ServiceThereIsNotEnoughFreeDiskSpaceTo = "service.there_is_not_enough_free_disk_space_to",
    ServiceFreeSpaceFellUnderTheStop = "service.free_space_fell_under_the_stop",
    ServiceThereIsNotEnoughFreeDiskSpaceToExport = "service.there_is_not_enough_free_disk_space_to_export",
    ServiceFreeSpaceFellUnderTheStopLevel = "service.free_space_fell_under_the_stop_level",
    ServiceOpenRecordCannotDecodeTracksYet = "service.open_record_cannot_decode_tracks_yet",
    ServiceThisTrackCannotBeDecoded = "service.this_track_cannot_be_decoded",
    ServiceThisRecordingFormatCannotBeRead = "service.this_recording_format_cannot_be_read",
    ServiceTheRecordingHasNoAudioTrack = "service.the_recording_has_no_audio_track",
    ServiceNoAudioTrackCanBeExported = "service.no_audio_track_can_be_exported",
    ServiceTooManyStemFoldersHaveThe = "service.too_many_stem_folders_have_the",
    ServiceTheExportWasCancelled = "service.the_export_was_cancelled",
    ServiceATrackCouldNotBeDecoded = "service.a_track_could_not_be_decoded",
    ServiceTheStemsCouldNotBeWritten = "service.the_stems_could_not_be_written",
    ServiceMovingFilesToTheTrashIs = "service.moving_files_to_the_trash_is",
    ServiceTheFileIsNoLongerThere = "service.the_file_is_no_longer_there",
    ServiceTheFileWasKept = "service.the_file_was_kept",
    ServiceThisDriveHasNoRecycleBin = "service.this_drive_has_no_recycle_bin",
    ServiceTheRecycleBinOfThisDrive = "service.the_recycle_bin_of_this_drive",
    ServiceTheFileIsLargerThanThe = "service.the_file_is_larger_than_the",
    ServiceThisFileCannotGoToThe = "service.this_file_cannot_go_to_the",
    ServiceTheSystemRemovedTheFileFor = "service.the_system_removed_the_file_for",
    ServiceTheSystemDidNotMoveThe = "service.the_system_did_not_move_the",
    ServiceAnotherRecoveryStepIsStillRunning = "service.another_recovery_step_is_still_running",
    ServiceTheRecordingFileIsMissing = "service.the_recording_file_is_missing",
    ServiceTheRecordingFileCouldNotBe = "service.the_recording_file_could_not_be",
    ServiceTheFileIsEmpty = "service.the_file_is_empty",
    ServiceTheFileEndsBeforeItsHeader = "service.the_file_ends_before_its_header",
    ServiceTheFileHeaderIsDamaged = "service.the_file_header_is_damaged",
    ServiceTheFileIsNotAFragmented = "service.the_file_is_not_a_fragmented",
    ServiceTheFileIsAClassicMp4 = "service.the_file_is_a_classic_mp4",
    ServiceNoFragmentWasCompletelyWritten = "service.no_fragment_was_completely_written",
    ServiceTheRecordingUsesAFormatRecovery = "service.the_recording_uses_a_format_recovery",
    ServiceItIsCompleteAndWasStopped = "service.it_is_complete_and_was_stopped",
    ServiceItIsNotAnOpenRecord = "service.it_is_not_an_open_record",
    ServiceItDoesNotReadAsComplete = "service.it_does_not_read_as_complete",
    ServiceNotEnoughFreeSpace = "service.not_enough_free_space",
    ServiceTheCopyDoesNotMatchThe = "service.the_copy_does_not_match_the",
    ServiceTheCopyCouldNotBeChecked = "service.the_copy_could_not_be_checked",
    ServiceTheCopyWasNotChecked = "service.the_copy_was_not_checked",
    ServiceTheFolderCouldNotBeRead = "service.the_folder_could_not_be_read",
    ServiceTheFolderCouldNotBeReadNamed = "service.the_folder_could_not_be_read_named",
    ServicePermissionDenied = "service.permission_denied",
    ServiceThisRecordingIsNoLongerListed = "service.this_recording_is_no_longer_listed",
    ServiceThisRecordingCannotBeRepaired = "service.this_recording_cannot_be_repaired",
    ServiceThisRecordingWasAlreadyRepaired = "service.this_recording_was_already_repaired",
    ServiceTheOriginalCanOnlyBeRemoved = "service.the_original_can_only_be_removed",
    ServiceTheQuestionNoLongerMatchesThe = "service.the_question_no_longer_matches_the",
    ServiceItIsBeingRecorded = "service.it_is_being_recorded",
    ServiceOnlyACompleteRecordingCanBe = "service.only_a_complete_recording_can_be",
    ServiceThisRecordingWasAlreadyKeptAs = "service.this_recording_was_already_kept_as",
    ServiceOnlyARecordingNothingCanBe = "service.only_a_recording_nothing_can_be",
    ServiceNoShorterPartOfItIs = "service.no_shorter_part_of_it_is",
    ServiceCanBeKept = "service.can_be_kept",
    ServiceConfirmedAsSavedToDisk = "service.confirmed_as_saved_to_disk",
    ServiceRepairedCopiesMadeEarlier = "service.repaired_copies_made_earlier",
    ServiceInFragments = "service.in_fragments",
    ServiceIn1Fragment = "service.in1_fragment",
    ServiceBytes = "service.bytes",
    ServiceKb = "service.kb",
    ServiceMb = "service.mb",
    ServiceGb = "service.gb",
    ServiceTb = "service.tb",
    ServiceLostAtLeastFramesStillBeing = "service.lost_at_least_frames_still_being",
    ServiceLostAtLeastInTheLast = "service.lost_at_least_in_the_last",
    ServiceLostTheLastOfTheFile = "service.lost_the_last_of_the_file",
    ServiceTheLastWereWrittenButNot = "service.the_last_were_written_but_not",
    ServiceTheFileLastsButItsJournal = "service.the_file_lasts_but_its_journal",
    ServiceAnEarlierRepairWasInterruptedAnd = "service.an_earlier_repair_was_interrupted_and",
    ServiceAnEarlierRepairWasInterruptedAndLeft = "service.an_earlier_repair_was_interrupted_and_left",
    ServiceTheFileCouldNotBeRead = "service.the_file_could_not_be_read",
    ServiceTheRecoveryJournalIsDamagedAnd = "service.the_recovery_journal_is_damaged_and",
    ServiceTheRecoveryJournalCouldNotBe = "service.the_recovery_journal_could_not_be",
    ServicePartOfTheRecoveryJournalIs = "service.part_of_the_recovery_journal_is",
    ServiceTheRecoveryJournalNamesADifferent = "service.the_recovery_journal_names_a_different",
    ServiceTheRecoveryJournalSaysMoreWas = "service.the_recovery_journal_says_more_was",
    ServiceTheRecoveryJournalDoesNotMatch = "service.the_recovery_journal_does_not_match",
    ServiceTheRecordingWasStoppedCleanlyBut = "service.the_recording_was_stopped_cleanly_but",
    ServiceThisFileChangedAFewSeconds = "service.this_file_changed_a_few_seconds",
    ServiceItWasDismissedEarlierButIt = "service.it_was_dismissed_earlier_but_it",
    ServiceANoteThatItWasDismissed = "service.a_note_that_it_was_dismissed",
    ServiceTheFileEndsInTheMiddle = "service.the_file_ends_in_the_middle",
    ServiceTheFragmentIndexAtTheEnd = "service.the_fragment_index_at_the_end",
    ServiceThisRecordingShowsTheDisplay = "service.this_recording_shows_the_display",
    // Why a step of the recovery report failed, and what a damaged
    // recording holds.
    ServiceRecoveryNotRepairable = "service.recovery_not_repairable",
    ServiceRecoveryNothingConfirmed = "service.recovery_nothing_confirmed",
    ServiceRecoveryChangedSinceScan = "service.recovery_changed_since_scan",
    ServiceRecoveryNoSpace = "service.recovery_no_space",
    ServiceRecoveryFreeSpaceUnknown = "service.recovery_free_space_unknown",
    ServiceRecoveryNoCopyName = "service.recovery_no_copy_name",
    ServiceRecoveryCancelled = "service.recovery_cancelled",
    ServiceRecoveryNotACopy = "service.recovery_not_a_copy",
    ServiceRecoveryCopyRemoved = "service.recovery_copy_removed",
    ServiceRecoveryNotValidated = "service.recovery_not_validated",
    ServiceRecoveryChangedSinceCheck = "service.recovery_changed_since_check",
    ServiceRecoveryMayStillRecord = "service.recovery_may_still_record",
    ServiceRecoveryNotDismissable = "service.recovery_not_dismissable",
    ServiceRecoveryDismissUnsupported = "service.recovery_dismiss_unsupported",
    ServiceRecoveryFileFailed = "service.recovery_file_failed",
    ServiceRecoveryFileHeld = "service.recovery_file_held",
    ServiceRecoveryFileGone = "service.recovery_file_gone",
    ServiceRecoveryNoRoomFor = "service.recovery_no_room_for",
    ServiceRecoveryAnotherProgram = "service.recovery_another_program",
    ServiceRecoveryFolderGone = "service.recovery_folder_gone",
    ServiceRecoveryIsWhole = "service.recovery_is_whole",
    ServiceRecoveryIsPart = "service.recovery_is_part",
    ServiceRecoveryIsLost = "service.recovery_is_lost",
    ServiceRecoveryIsNewer = "service.recovery_is_newer",
    ServiceRecoveryDamaged = "service.recovery_damaged",
    ServiceRecoveryBlank = "service.recovery_blank",
    ServiceRecoveryTrackSkips = "service.recovery_track_skips",
    ServiceRecoveryTrackGoesBack = "service.recovery_track_goes_back",
    ServiceRecoveryMoreJumps = "service.recovery_more_jumps",
    ServiceRecoveryBoxSize = "service.recovery_box_size",
    ServiceRecoveryUnexpectedBox = "service.recovery_unexpected_box",
    ServiceRecoveryHeaderTooLarge = "service.recovery_header_too_large",
    ServiceRecoveryOutOfSequence = "service.recovery_out_of_sequence",
    ServiceRecoveryUnknownTrack = "service.recovery_unknown_track",
    ServiceRecoveryMalformedHeader = "service.recovery_malformed_header",
    ServiceRecoveryDataLayout = "service.recovery_data_layout",
    ServiceRecoveryChecksum = "service.recovery_checksum",
    ServiceTheGraphicsDeviceWasResetThe = "service.the_graphics_device_was_reset_the",
    ServiceThePreviewCouldNotStart = "service.the_preview_could_not_start",
    ServiceThePreviewCouldNotBeDrawn = "service.the_preview_could_not_be_drawn",
    ServiceTheSceneCouldNotBeLaid = "service.the_scene_could_not_be_laid",
    ServiceTheTransitionCouldNotBeDrawn = "service.the_transition_could_not_be_drawn",
    ServiceTheFiltersCouldNotBeDrawn = "service.the_filters_could_not_be_drawn",
    ServiceTheMaskImageCouldNotBe = "service.the_mask_image_could_not_be",
    ServiceThisSourceHasNotSentA = "service.this_source_has_not_sent_a",
    ServiceChooseACameraOrCaptureCard = "service.choose_a_camera_or_capture_card",
    ServiceChooseAnImageFile = "service.choose_an_image_file",
    ServiceChooseADisplay = "service.choose_a_display",
    ServiceChooseAWindow = "service.choose_a_window",
    ServiceTextIsNotDrawnYet = "service.text_is_not_drawn_yet",
    ServiceTheChatWidgetIsNotDrawn = "service.the_chat_widget_is_not_drawn",
    ServiceTheAlertWidgetIsNotDrawn = "service.the_alert_widget_is_not_drawn",
    ServiceTheSourceStoppedBeforeItWas = "service.the_source_stopped_before_it_was",
    ServiceTheCaptureDeliveredFramesThePreview = "service.the_capture_delivered_frames_the_preview",
    ServiceTheSourceCouldNotBeOpened = "service.the_source_could_not_be_opened",
    ServiceTheDisplaysCouldNotBeListed = "service.the_displays_could_not_be_listed",
    ServiceThisDisplayIsNotConnected = "service.this_display_is_not_connected",
    ServiceTheDisplayCouldNotBeCaptured = "service.the_display_could_not_be_captured",
    ServicePortalChooseAScreen = "service.portal_choose_a_screen",
    ServicePortalChooseAWindow = "service.portal_choose_a_window",
    ServiceChosenScreen = "service.chosen_screen",
    ServiceChosenWindow = "service.chosen_window",
    ServiceNoDesktopSession = "service.no_desktop_session",
    ServiceNoCapturePortal = "service.no_capture_portal",
    ServiceNoPipeWire = "service.no_pipewire",
    ServiceNoXServer = "service.no_x_server",
    ServiceXDesktopColours = "service.x_desktop_colours",
    ServiceMacosKeepsFromRecordingTheScreen = "service.macos_keeps_from_recording_the_screen",
    ServiceTheSystemDoesNotAllowDisplays = "service.the_system_does_not_allow_displays",
    ServiceTheDisplayIsNoLongerAvailable = "service.the_display_is_no_longer_available",
    ServiceTheWindowsCouldNotBeListed = "service.the_windows_could_not_be_listed",
    ServiceThisWindowIsNotOpen = "service.this_window_is_not_open",
    ServiceTheWindowCouldNotBeCaptured = "service.the_window_could_not_be_captured",
    ServiceTheSystemDoesNotAllowWindows = "service.the_system_does_not_allow_windows",
    ServiceThisVersionOfWindowsDoesNot = "service.this_version_of_windows_does_not",
    ServiceTheWindowWasClosed = "service.the_window_was_closed",
    ServiceThisBuildCannotCapturePartOf = "service.this_build_cannot_capture_part_of",
    ServiceTheChosenPartDoesNotFit = "service.the_chosen_part_does_not_fit",
    ServiceWaitingForTheFirstFrame = "service.waiting_for_the_first_frame",
    ServiceSkewedItemsAreNotDrawnYet = "service.skewed_items_are_not_drawn_yet",
    ServiceItemsCutByANestedScene = "service.items_cut_by_a_nested_scene",
    ServiceThePictureOfTheDisplayCould = "service.the_picture_of_the_display_could",
    ServiceTheDisplaysCouldNotBePlaced = "service.the_displays_could_not_be_placed",
    ServiceNoPictureOfTheDisplayCould = "service.no_picture_of_the_display_could",
    ServiceTheDisplayIsNotConnected = "service.the_display_is_not_connected",
    ServiceScreenCaptureIsNotAllowedFor = "service.screen_capture_is_not_allowed_for",
    ServiceTheSlideshowFolderCouldNotBe = "service.the_slideshow_folder_could_not_be",
    ServiceChooseTheSlideshowFolderNotA = "service.choose_the_slideshow_folder_not_a",
    ServiceTheSlideshowFolderCouldNotBeRead = "service.the_slideshow_folder_could_not_be_read",
    ServiceTheSlideshowFolderHoldsNoPng = "service.the_slideshow_folder_holds_no_png",
    ServiceTheSlideshowFolderHoldsImagesAt = "service.the_slideshow_folder_holds_images_at",
    ServiceTheImageIsTooLargeAt = "service.the_image_is_too_large_at",
    ServiceTheImageFileCouldNotBe = "service.the_image_file_could_not_be",
    ServiceChooseAFileNotAFolder = "service.choose_a_file_not_a_folder",
    ServiceTheImageFileIsLargerThan = "service.the_image_file_is_larger_than",
    ServiceChooseAPngJpegBmpGif = "service.choose_a_png_jpeg_bmp_gif",
    ServiceTheImageIsTooLarge = "service.the_image_is_too_large",
    ServiceTheImageFileCouldNotBeRead = "service.the_image_file_could_not_be_read",
    ServiceTheImageFileIsDamagedOr = "service.the_image_file_is_damaged_or",
    ServiceTheVideoFileIsMissing = "service.the_video_file_is_missing",
    ServiceThisIsAFolderNotA = "service.this_is_a_folder_not_a",
    ServiceTheVideoCouldNotBeOpened = "service.the_video_could_not_be_opened",
    ServiceMediaFoundationIsNotAvailableOn = "service.media_foundation_is_not_available_on",
    ServiceTheVideoFileCannotBeRead = "service.the_video_file_cannot_be_read",
    ServiceTheVideoFileIsInUse = "service.the_video_file_is_in_use",
    ServiceWindowsCannotReadThisKindOf = "service.windows_cannot_read_this_kind_of",
    ServiceThisComputerCannotReadThisKindOf = "service.this_computer_cannot_read_this_kind_of",
    ServiceTheVideoFileCouldNotBe = "service.the_video_file_could_not_be",
    ServiceWindowsHasNoDecoderForThis = "service.windows_has_no_decoder_for_this",
    ServiceThisComputerHasNoDecoderForThis = "service.this_computer_has_no_decoder_for_this",
    ServiceWindowsHasNoDecoderForThisVideo = "service.windows_has_no_decoder_for_this_video",
    ServiceThisComputerHasNoDecoderForThisVideo = "service.this_computer_has_no_decoder_for_this_video",
    ServiceThisFileHasNoVideo = "service.this_file_has_no_video",
    ServiceTheVideoFileCouldNotBeRead = "service.the_video_file_could_not_be_read",
    ServiceTheVideoFileCannotBeReadFrom = "service.the_video_file_cannot_be_read_from",
    ServiceAPictureOfTheVideoCould = "service.a_picture_of_the_video_could",
    ServiceThatDisplayIsNotConnected = "service.that_display_is_not_connected",
    ServiceThatCanvasNoLongerExists = "service.that_canvas_no_longer_exists",
    ServiceThatCanvasIsTurnedOff = "service.that_canvas_is_turned_off",
    ServiceThatSceneNoLongerExists = "service.that_scene_no_longer_exists",
    ServiceStudioModeIsOff = "service.studio_mode_is_off",
    ServiceInStudioModeTheProgramChanges = "service.in_studio_mode_the_program_changes",
    ServiceSceneDoesNotExist = "service.scene_does_not_exist",
    ServiceTheRequestedSizeIsEmpty = "service.the_requested_size_is_empty",
    ServiceTheRequestedFrameRateIsNot = "service.the_requested_frame_rate_is_not",
    ServiceTheDeviceListsNoVideoModes = "service.the_device_lists_no_video_modes",
    ServiceTheDeviceOnlyOffersFormatsOpen = "service.the_device_only_offers_formats_open",
    ServiceTheDeviceDoesNotOfferThe = "service.the_device_does_not_offer_the",
    ServiceTheDeviceDoesNotOffer = "service.the_device_does_not_offer",
    ServiceTheDeviceOffersNoModeAt = "service.the_device_offers_no_mode_at",
    ServiceEnterAName = "service.enter_a_name",
    ServiceUseAtMost64Characters = "service.use_at_most64_characters",
    ServiceRemoveControlCharacters = "service.remove_control_characters",
    ServiceWindowsDidNotGetPermissionSo = "service.windows_did_not_get_permission_so",
    ServiceThisBuildOfOpenRecordHas = "service.this_build_of_open_record_has",
    ServiceAnAppIsUsingTheCamera = "service.an_app_is_using_the_camera",
    ServiceCouldNotSaveTheName = "service.could_not_save_the_name",
    ServiceVirtualCamera = "service.virtual_camera",
    ServiceVirtualCameraFeed = "service.virtual_camera_feed",
    ServiceTheProgramStoppedSendingPicturesTo = "service.the_program_stopped_sending_pictures_to",
    ServiceTheCameraAskedForAPicture = "service.the_camera_asked_for_a_picture",
    ServiceTheProgramHasNoPictureFor = "service.the_program_has_no_picture_for",
    ServiceCannotStoreTheAudioRouting = "service.cannot_store_the_audio_routing",
    ServiceTheAudioEngineRefusedTheRouting = "service.the_audio_engine_refused_the_routing",
    ServiceDoesNotExist = "service.does_not_exist",
    ServiceAtMostPresetsAreAllowed = "service.at_most_presets_are_allowed",
    ServiceInvalidPresetName = "service.invalid_preset_name",
    ServiceCannotReadThePreset = "service.cannot_read_the_preset",
    ServiceThePresetIsNotAValid = "service.the_preset_is_not_a_valid",
    ServiceTheEffectPresetHasNoEffect = "service.the_effect_preset_has_no_effect",
    ServiceAChainHoldsAtMostEffects = "service.a_chain_holds_at_most_effects",
    ServiceThereIsNoEffectTheChain = "service.there_is_no_effect_the_chain",
    ServiceAtMostNodesMayCarryEffects = "service.at_most_nodes_may_carry_effects",
    ServiceCannotBeMonitored = "service.cannot_be_monitored",
    ServiceThereIsNothingToPaste = "service.there_is_nothing_to_paste",
    ServiceANodeCannotFeedItself = "service.a_node_cannot_feed_itself",
    ServiceAnInputDoesNotReceiveSignal = "service.an_input_does_not_receive_signal",
    ServiceAlreadyJoinsTheseNodes = "service.already_joins_these_nodes",
    ServiceAlreadyReadsThatPoint = "service.already_reads_that_point",
    ServiceEveryPointIsRead = "service.every_point_is_read",
    ServiceThisLinkWouldMakeAFeedback = "service.this_link_would_make_a_feedback",
    ServiceARecordingTakesTracksOnly = "service.a_recording_takes_tracks_only",
    ServiceAChannelTakesATrackOrABus = "service.a_channel_takes_a_track_or_a_bus",
    ServiceAChannelCannotCarryAMonitoring = "service.a_channel_cannot_carry_a_monitoring",
    ServiceAChannelCarriesTwoAudioChannels = "service.a_channel_carries_two_audio_channels",
    ServiceTheseTwoAreAlreadyWired = "service.these_two_are_already_wired",
    ServiceTheseTwoAreNotWired = "service.these_two_are_not_wired",
    ServiceARecordingKeepsAtLeastOneTrack = "service.a_recording_keeps_at_least_one_track",
    ServiceAChannelAlwaysCarriesOneSound = "service.a_channel_always_carries_one_sound",
    ServiceAtMostChannelsCarryTheirOwn = "service.at_most_channels_carry_their_own",
    ServiceTheGainMustBeFromSilence = "service.the_gain_must_be_from_silence",
    ServiceAlwaysHasAColour = "service.always_has_a_colour",
    ServiceHasNoFaderToMute = "service.has_no_fader_to_mute",
    ServiceNothingIsSelected = "service.nothing_is_selected",
    ServiceIsNotAnAuxBus = "service.is_not_an_aux_bus",
    ServiceIsNotASend = "service.is_not_a_send",
    ServiceAudioDevicesAreNotSupported = "service.audio_devices_are_not_supported",
    ServiceAudioEndpointNotFound = "service.audio_endpoint_not_found",
    ServiceSeveralAudioEndpointsShareTheRemembered = "service.several_audio_endpoints_share_the_remembered",
    ServiceUnsupportedAudioFormat = "service.unsupported_audio_format",
    ServiceAudioDeviceLost = "service.audio_device_lost",
    ServiceAudioEngineStopped = "service.audio_engine_stopped",
    ServiceTheMonitorWouldFeedBack = "service.the_monitor_would_feed_back",
    ServiceThisDeviceDoesNotReportThe = "service.this_device_does_not_report_the",
    ServiceThisDeviceReportsBufferSizesThat = "service.this_device_reports_buffer_sizes_that",
    ServiceThisInputIsNoLongerIn = "service.this_input_is_no_longer_in",
    ServiceSafeModeTheSavedAudioRouting = "service.safe_mode_the_saved_audio_routing",
    ServiceTheAudioRoutingCouldNotBe = "service.the_audio_routing_could_not_be",
    ServiceTheLowestStreamBitrateMustBe = "service.the_lowest_stream_bitrate_must_be",
    ServiceTheSignInConfigurationIsInvalid = "service.the_sign_in_configuration_is_invalid",
    ServiceTheSignInListenerCouldNot = "service.the_sign_in_listener_could_not",
    ServiceTheSignInTimedOut = "service.the_sign_in_timed_out",
    ServiceTheSignInWasCancelled = "service.the_sign_in_was_cancelled",
    ServiceTheSignInReplyCouldNot = "service.the_sign_in_reply_could_not",
    ServiceTheSignInReplyCarriedNo = "service.the_sign_in_reply_carried_no",
    ServiceThePlatformRefusedTheSignIn = "service.the_platform_refused_the_sign_in",
    ServiceThePlatformRefusedTheRequest = "service.the_platform_refused_the_request",
    ServiceThePlatformAnsweredWithHttpStatus = "service.the_platform_answered_with_http_status",
    ServiceThePlatformAnswerCouldNotBe = "service.the_platform_answer_could_not_be",
    ServiceThePlatformCouldNotBeReached = "service.the_platform_could_not_be_reached",
    ServiceSigningInToThisPlatformIs = "service.signing_in_to_this_platform_is",
    ServiceNoAccountIsLinkedToThis = "service.no_account_is_linked_to_this",
    ServiceTheSignInHasExpiredOr = "service.the_sign_in_has_expired_or",
    ServiceThePlatformGaveNoWayTo = "service.the_platform_gave_no_way_to",
    ServiceSecureCredentialStorageFailed = "service.secure_credential_storage_failed",
    ServiceNoSecretService = "service.no_secret_service",
    ServiceTheSystemRandomSourceFailed = "service.the_system_random_source_failed",
    ServiceARecordingIsRunningStopIt = "service.a_recording_is_running_stop_it",
    ServiceAStreamIsRunningEndIt = "service.a_stream_is_running_end_it",
    ServiceCannotListTheReleasesOnGithub = "service.cannot_list_the_releases_on_github",
    ServiceCannotStartTheInstaller = "service.cannot_start_the_installer",
    ServiceThePackageIsNotSignedBy = "service.the_package_is_not_signed_by",
    ServiceThePackageIsDamagedOrWas = "service.the_package_is_damaged_or_was",
    ServiceThePackageIsNotAValid = "service.the_package_is_not_a_valid",
    ServiceThisPluginNeedsADifferentVersion = "service.this_plugin_needs_a_different_version",
    ServiceThisPluginDoesNotRunOn = "service.this_plugin_does_not_run_on",
    ServiceThePluginNeedsPermissionsThatWere = "service.the_plugin_needs_permissions_that_were",
    ServiceNoSuchPluginIsInstalled = "service.no_such_plugin_is_installed",
    ServicePluginsCouldNotBeReadOr = "service.plugins_could_not_be_read_or",
    ServiceTooLittleFreeSpaceToRecord = "service.too_little_free_space_to_record",
    ServiceDiskSpaceIsLowTheRecording = "service.disk_space_is_low_the_recording",
    ServiceFreeSpaceFellUnderTheStopLevelSo = "service.free_space_fell_under_the_stop_level_so",
    ServiceNoMobileCanvasIsOnTurn = "service.no_mobile_canvas_is_on_turn",
    ServiceNoPcCanvasIsOnTurn = "service.no_pc_canvas_is_on_turn",
    ServiceDoesNotTakeSoundChooseMp4 = "service.does_not_take_sound_choose_mp4",
    ServiceMp4OrMkv = "service.mp4_or_mkv",
    ServiceMp4MkvOrWebm = "service.mp4_mkv_or_webm",
    ServiceThereIsNotEnoughFreeSpace = "service.there_is_not_enough_free_space",
    ServiceTheEmergencyReserveCouldNotBe = "service.the_emergency_reserve_could_not_be",
    ServiceChoosingAFolderForTheDelay = "service.choosing_a_folder_for_the_delay",
    ServiceThisPermissionCannotBeAskedFor = "service.this_permission_cannot_be_asked_for",
    ServiceThePermissionRequestFailed = "service.the_permission_request_failed",
    ServiceTooManyAlertsAreWaitingTo = "service.too_many_alerts_are_waiting_to",
    ServiceThisAlertWidgetIsNotIn = "service.this_alert_widget_is_not_in",
    ServiceTheCouldNotBeListed = "service.the_could_not_be_listed",
    ServiceTheChatWidgetCouldNotBe = "service.the_chat_widget_could_not_be",
    ServiceThisBuildCannotCaptureCamerasOr = "service.this_build_cannot_capture_cameras_or",
    ServiceAddVideosToThePlaylist = "service.add_videos_to_the_playlist",
    ServiceVideoFilesAreNotPlayedIn = "service.video_files_are_not_played_in",
    ServiceThePlaylistCouldNotBeOpened = "service.the_playlist_could_not_be_opened",
    ServiceThisVideoHasNoPicture = "service.this_video_has_no_picture",
    ServiceThisVideoIsLargerThan3840 = "service.this_video_is_larger_than3840",
    ServiceConnectingToTheAddress = "service.connecting_to_the_address",
    ServiceTheAddressCouldNotBeOpened = "service.the_address_could_not_be_opened",
    ServiceTheStreamEnded = "service.the_stream_ended",
    ServiceTypeTheAddressOfTheStream = "service.type_the_address_of_the_stream",
    ServiceNetworkStreamsAreNotPlayedIn = "service.network_streams_are_not_played_in",
    ServiceWindowsCannotReadWhatThis = "service.windows_cannot_read_what_this",
    ServiceThisComputerCannotReadWhatThisAddress = "service.this_computer_cannot_read_what_this_address",
    ServiceChooseTheSlideshowImages = "service.choose_the_slideshow_images",
    ServiceSlideshowFoldersAreNotReadIn = "service.slideshow_folders_are_not_read_in",
    ServiceTheSlideshowFolderHoldsNoImage = "service.the_slideshow_folder_holds_no_image",
    ServiceTheImageCouldNotBeDecoded = "service.the_image_could_not_be_decoded",
    ServiceTheImageWasNotDecodedInto = "service.the_image_was_not_decoded_into",
    ServiceTheImageWasDecodedIntoA = "service.the_image_was_decoded_into_a",
    ServiceTheDecodedImageIsIncomplete = "service.the_decoded_image_is_incomplete",
    ServiceTheImageIsEmpty = "service.the_image_is_empty",
    ServiceChooseAVideoFile = "service.choose_a_video_file",
    ServiceTheCameraOrCaptureCardIs = "service.the_camera_or_capture_card_is",
    ServiceAnotherApplicationIsUsingTheCamera = "service.another_application_is_using_the_camera",
    ServiceCameraAccessIsTurnedOffIn = "service.camera_access_is_turned_off_in",
    ServiceTheDeviceOffersNoFormatThe = "service.the_device_offers_no_format_the",
    ServiceTheDeviceCouldNotBeOpened = "service.the_device_could_not_be_opened",
    ServiceTheCameraOrCaptureCardStopped = "service.the_camera_or_capture_card_stopped",
    ServiceTheCameraOrCaptureCardCould = "service.the_camera_or_capture_card_could",
    ServiceTheStingerFolderCouldNotBe = "service.the_stinger_folder_could_not_be",
    ServiceChooseTheFolderOfTheStinger = "service.choose_the_folder_of_the_stinger",
    ServiceTheStingerFolderCouldNotBeRead = "service.the_stinger_folder_could_not_be_read",
    ServiceTheStingerFolderHoldsNoPng = "service.the_stinger_folder_holds_no_png",
    ServiceTheStingerHasFramesAtMost = "service.the_stinger_has_frames_at_most",
    ServiceStingerFrameIsXPixelsAnd = "service.stinger_frame_is_x_pixels_and",
    ServiceTheStingerFramesOfPixelsWould = "service.the_stinger_frames_of_pixels_would",
    ServiceChooseTheFolderOfTheStingerFrames = "service.choose_the_folder_of_the_stinger_frames",
    ServiceThisOperatingSystemHasNoSupported = "service.this_operating_system_has_no_supported",
    ServiceOnLinuxTheCameraIsA = "service.on_linux_the_camera_is_a",
    ServiceV4l2loopbackIsNotLoaded = "service.v4l2loopback_is_not_loaded",
    ServiceV4l2loopbackHasNoDevice = "service.v4l2loopback_has_no_device",
    ServiceThisAccountMayNotWriteTo = "service.this_account_may_not_write_to",
    ServiceMacosTakesASignedCamera = "service.macos_takes_a_signed_camera",
    ServiceTheStoreCopyHasNoCamera = "service.the_store_copy_has_no_camera",
    ServiceTheVirtualCameraNeedsWindows11 = "service.the_virtual_camera_needs_windows11",
    ServiceTheCameraIsNotInstalledYet = "service.the_camera_is_not_installed_yet",
    ServiceTheCameraComponentIsMissingInstall = "service.the_camera_component_is_missing_install",
    ServiceThisWindowsAccountIsNotSet = "service.this_windows_account_is_not_set",
    ServiceThisWindowsAccountCannotBeIdentified = "service.this_windows_account_cannot_be_identified",
    ServiceMediaFoundationVirtualCamerasAreNot = "service.media_foundation_virtual_cameras_are_not",
    ServiceWindowsDeniedCameraAccessTurnOn = "service.windows_denied_camera_access_turn_on",
    ServiceTheVirtualCameraNeeds64Bit = "service.the_virtual_camera_needs64_bit",
    ServiceOpenRecordCouldNotAskWindows = "service.open_record_could_not_ask_windows",
    ServiceTheCameraComponentOfThisBuild = "service.the_camera_component_of_this_build",
    ServiceThisWindowsAccountCannotBeGiven = "service.this_windows_account_cannot_be_given",
    ServiceTheListeningDeviceDidNotStart = "service.the_listening_device_did_not_start",
    ServiceNoListeningDeviceWasFound = "service.no_listening_device_was_found",
    ServiceTheListeningDeviceCouldNotBeOpened = "service.the_listening_device_could_not_be_opened",
    ServiceTheSoundOfThisVideoStopped = "service.the_sound_of_this_video_stopped",
    ServiceOpenRecordCannotPlaySoundOn = "service.open_record_cannot_play_sound_on",
    ServiceAPictureOfThisVideoCould = "service.a_picture_of_this_video_could",
    ServiceThisPictureCouldNotBeRead = "service.this_picture_could_not_be_read",
    ServiceOpenRecordCannotPlayVideosOn = "service.open_record_cannot_play_videos_on",
    ServiceClipsNeedAnEncoder = "service.clips_need_an_encoder",
    /// Clips are kept of the Mobile canvas, which is off.
    ServiceClipsNeedMobile = "service.clips_need_mobile",
    /// One canvas of a clip was not saved.
    ServiceClipOneCanvas = "service.clip_one_canvas",
    /// Nothing keeps clips on the disk on this system.
    ServiceClipsNoDisk = "service.clips_no_disk",
    /// The file of the clips failed.
    ServiceClipsDiskFailed = "service.clips_disk_failed",
    /// No room for the clips' file.
    ServiceClipsDiskFull = "service.clips_disk_full",
    /// The folder takes no file.
    ServiceClipsNoFolder = "service.clips_no_folder",
    /// Too little space for the clips' file.
    ServiceClipsNeedGbOnDisk = "service.clips_need_gb_on_disk",
    ServiceClipsCouldNotStart = "service.clips_could_not_start",

    /// The language section's header.
    LanguageSection = "settings.language.section",
    /// The language setting's title.
    LanguageTitle = "settings.language.title",
    /// The choice that follows the system.
    LanguageSystem = "settings.language.system",
    /// System follows the computer, in `{language}`.
    LanguageFollowsSystem = "settings.language.follows_system",
    /// The computer's language is not one the interface has.
    LanguageSystemUnsupported = "settings.language.system_unsupported",
    /// The computer's language could not be read.
    LanguageSystemUnread = "settings.language.system_unread",
    /// The choice could not be saved, for `{reason}`.
    LanguageNotSaved = "settings.language.not_saved",

    /// The Recording page's title.
    RecordingTitle = "settings.recording.title",
    /// Under the title, when the choice is kept in memory.
    RecordingNoteMemory = "settings.recording.note_memory",
    /// A fact: what Record captures.
    RecordingFactCapture = "settings.recording.fact_capture",
    /// A fact: Record captures the scene on air, on this computer.
    RecordingFactScene = "settings.recording.fact_scene",
    /// A fact: Record captures the display, on this computer.
    RecordingFactDisplay = "settings.recording.fact_display",

    /// The folder section's header.
    FolderSection = "settings.recording.folder.section",
    /// The folder row's title.
    FolderLabel = "settings.recording.folder.label",
    /// While the folder is read.
    FolderReading = "settings.recording.folder.reading",
    /// When nothing names a folder.
    FolderNone = "settings.recording.folder.none",
    /// The folder dialog did not open.
    FolderDialogFailed = "settings.recording.folder.dialog_failed",
    /// The default folder is not made yet.
    FolderDefaultNotMade = "settings.recording.folder.default_not_made",
    /// The chosen folder is not there.
    FolderChosenMissing = "settings.recording.folder.chosen_missing",
    /// Choose…
    FolderChoose = "settings.recording.folder.choose",
    /// What Choose… does.
    FolderChooseDescription = "settings.recording.folder.choose_description",
    /// What Use default does.
    FolderResetDescription = "settings.recording.folder.reset_description",
    /// Open folder.
    FolderOpen = "settings.recording.folder.open",
    /// What Open folder does.
    FolderOpenDescription = "settings.recording.folder.open_description",
    /// The folder dialog's button.
    FolderPrompt = "settings.recording.folder.prompt",
    /// Named by the debug override.
    FolderOriginOverride = "settings.recording.folder.origin_override",
    /// Named by the user.
    FolderOriginChosen = "settings.recording.folder.origin_chosen",
    /// The default folder.
    FolderOriginDefault = "settings.recording.folder.origin_default",
    /// The system names no Videos folder.
    FolderOriginNoVideos = "settings.recording.folder.origin_no_videos",
    /// The setting could not be read.
    FolderOriginUnreadable = "settings.recording.folder.origin_unreadable",
    /// A folder was refused: `{problem}`.
    FolderRefused = "settings.recording.folder.refused",
    /// The default folder was not saved: `{reason}`.
    FolderNotSavedDefault = "settings.recording.folder.not_saved_default",
    /// The chosen folder was not saved: `{reason}`.
    FolderNotSavedChosen = "settings.recording.folder.not_saved_chosen",
    /// Choosing a folder is not in this build.
    FolderUnavailable = "settings.recording.folder.unavailable",
    /// `FolderProblem::NoFolder`.
    FolderProblemNoFolder = "settings.recording.folder.problem.no_folder",
    /// `FolderProblem::SettingUnreadable`.
    FolderProblemSettingUnreadable = "settings.recording.folder.problem.setting_unreadable",
    /// `FolderProblem::Unavailable`.
    FolderProblemUnavailable = "settings.recording.folder.problem.unavailable",
    /// `FolderProblem::NotAFolder`.
    FolderProblemNotAFolder = "settings.recording.folder.problem.not_a_folder",
    /// `FolderProblem::Denied`.
    FolderProblemDenied = "settings.recording.folder.problem.denied",
    FolderProblemProtected = "settings.recording.folder.problem.protected",
    /// `FolderProblem::ReadOnly`.
    FolderProblemReadOnly = "settings.recording.folder.problem.read_only",
    /// `FolderProblem::Full`.
    FolderProblemFull = "settings.recording.folder.problem.full",
    /// `FolderProblem::NotMade`.
    FolderProblemNotMade = "settings.recording.folder.problem.not_made",
    /// `FolderProblem::NotWritable`.
    FolderProblemNotWritable = "settings.recording.folder.problem.not_writable",

    /// The file names section's header.
    NamesSection = "settings.recording.names.section",
    /// The pattern field's label.
    NamesField = "settings.recording.names.field",
    /// Under the pattern field.
    NamesHelp = "settings.recording.names.help",
    /// While the pattern is read.
    NamesReading = "settings.recording.names.reading",
    /// After a save.
    NamesSaved = "settings.recording.names.saved",
    /// The example name: `{name}`.
    NamesExample = "settings.recording.names.example",
    /// The canvas the example is named after.
    NamesExampleCanvas = "settings.recording.names.example_canvas",
    /// The scene the example is named after.
    NamesExampleScene = "settings.recording.names.example_scene",
    /// The pattern was not saved: `{reason}`.
    NamesNotSaved = "settings.recording.names.not_saved",
    /// Patterns cannot be saved in this build.
    NamesUnavailable = "settings.recording.names.unavailable",
    /// `TemplateError::Empty`.
    TemplateEmpty = "settings.recording.names.error.empty",
    /// `TemplateError::TooLong`.
    TemplateTooLong = "settings.recording.names.error.too_long",
    /// `TemplateError::ForbiddenCharacter`.
    TemplateForbiddenCharacter = "settings.recording.names.error.forbidden_character",
    /// `TemplateError::ControlCharacter`.
    TemplateControlCharacter = "settings.recording.names.error.control_character",
    /// `TemplateError::UnmatchedBrace`.
    TemplateUnmatchedBrace = "settings.recording.names.error.unmatched_brace",
    /// `TemplateError::UnknownToken`.
    TemplateUnknownToken = "settings.recording.names.error.unknown_token",

    /// The disk space section's header.
    SpaceSection = "settings.recording.space.section",
    /// The warning field's label.
    SpaceWarnLabel = "settings.recording.space.warn_label",
    /// The stop field's label.
    SpaceStopLabel = "settings.recording.space.stop_label",
    /// Under the warning field.
    SpaceWarnHelp = "settings.recording.space.warn_help",
    /// Under the stop field.
    SpaceStopHelp = "settings.recording.space.stop_help",
    /// While the levels are read.
    SpaceReading = "settings.recording.space.reading",
    /// After a save.
    SpaceSaved = "settings.recording.space.saved",
    /// A field holds no whole number.
    SpaceNotANumber = "settings.recording.space.not_a_number",
    /// A stop level under 1 GB.
    SpaceStopTooLow = "settings.recording.space.stop_too_low",
    /// A warning level at or under the stop level.
    SpaceWarnNotAbove = "settings.recording.space.warn_not_above",
    /// A level above the largest.
    SpaceTooHigh = "settings.recording.space.too_high",
    /// A stop level that leaves no room for the warning.
    SpaceStopTooHigh = "settings.recording.space.stop_too_high",
    /// The button that restores both levels.
    SpaceUseDefaults = "settings.recording.space.use_defaults",
    /// The levels were not saved: `{reason}`.
    SpaceNotSaved = "settings.recording.space.not_saved",

    /// The output section's header.
    OutputSection = "settings.recording.output.section",
    /// While the output choices are read.
    OutputReading = "settings.recording.output.reading",
    /// The recording format's title.
    OutputContainerLabel = "settings.recording.output.container_label",
    /// Under the recording format.
    OutputContainerHelp = "settings.recording.output.container_help",
    /// Under the recording format, when WebM is chosen.
    OutputWebmHelp = "settings.recording.output.webm_help",
    /// The title of the codec of recordings (ADR-0343).
    OutputCodecLabel = "settings.recording.output.codec_label",
    /// The codec is chosen for the user (ADR-0435).
    OutputCodecAutomatic = "settings.recording.output.codec_automatic",
    /// Under the codec, on a card that encodes AV1, without a choice.
    OutputCodecAutomaticHelp = "settings.recording.output.codec_automatic_help",
    /// The codec of the encoder Record and Go Live share.
    OutputCodecUsual = "settings.recording.output.codec_usual",
    /// Under the codec, when AV1 is chosen (ADR-0360).
    OutputCodecAv1Help = "settings.recording.output.codec_av1_help",
    /// When AV1 is chosen and the graphics card does not encode it.
    OutputCodecNoAv1 = "settings.recording.output.codec_no_av1",
    /// Under the codec, when VP9 is chosen.
    OutputCodecVp9Help = "settings.recording.output.codec_vp9_help",
    /// Where the format takes VP9 and the computer has no encoder for it.
    OutputCodecNoVp9 = "settings.recording.output.codec_no_vp9",
    /// Under the automatic conversion, when recordings are in VP9.
    RemuxNotVp9 = "settings.recording.output.remux_not_vp9",
    /// After a save.
    OutputSaved = "settings.recording.output.saved",
    /// The choice was not saved: `{reason}`.
    OutputNotSaved = "settings.recording.output.not_saved",
    /// The replay buffer's title.
    ReplaySection = "settings.recording.output.replay_section",
    /// The replay length field's label.
    ReplaySecondsLabel = "settings.recording.output.replay_seconds_label",
    /// Under the replay length field.
    ReplaySecondsHelp = "settings.recording.output.replay_seconds_help",
    /// The replay memory field's label.
    ReplayMemoryLabel = "settings.recording.output.replay_memory_label",
    /// Under the replay memory field.
    ReplayMemoryHelp = "settings.recording.output.replay_memory_help",
    /// What the replay holds where Record does not feed it.
    ReplayStreamOnly = "settings.recording.output.replay_stream_only",
    /// Clips kept with no recording and no stream: the choice's title.
    ClipsLabel = "settings.recording.output.clips_label",
    /// They are kept only while recording or live.
    ClipsOff = "settings.recording.output.clips_off",
    /// They are always kept.
    ClipsOn = "settings.recording.output.clips_on",
    /// Under the choice; `{shortcut}` saves one.
    ClipsHelp = "settings.recording.output.clips_help",
    /// The title of the Saved clips section.
    ClipsSection = "settings.recording.clips.title",
    /// The shorter lengths' title.
    ClipLengths = "settings.recording.clips.lengths",
    /// What the shorter lengths do.
    ClipLengthsHelp = "settings.recording.clips.lengths_help",
    /// A length's field: `{shortcut}`.
    ClipLengthLabel = "settings.recording.clips.length_label",
    /// What a length may be.
    ClipLengthHelp = "settings.recording.clips.length_help",
    /// The audio tracks of clips: the title.
    ClipTracks = "settings.recording.clips.tracks",
    /// Every recorded track goes in clips.
    ClipEveryTrack = "settings.recording.clips.every_track",
    /// When the choice of tracks applies.
    ClipTracksHelp = "settings.recording.clips.tracks_help",
    /// No track is chosen for clips.
    ClipNoTrack = "settings.recording.clips.no_track",
    /// The full-screen game's switch.
    ClipGame = "settings.recording.clips.game",
    /// When the clips show it.
    ClipGameHelp = "settings.recording.clips.game_help",
    /// The notice's switch.
    ClipNotice = "settings.recording.clips.notice",
    /// Where the notice shows.
    ClipNoticeHelp = "settings.recording.clips.notice_help",
    /// The sound's switch.
    ClipSound = "settings.recording.clips.sound",
    /// When the sound plays.
    ClipSoundHelp = "settings.recording.clips.sound_help",
    /// The part about games.
    ClipGames = "settings.recording.clips.games",
    /// The switch that keeps clips while a game is open.
    ClipWithGames = "settings.recording.clips.with_games",
    /// Under it.
    ClipWithGamesHelp = "settings.recording.clips.with_games.help",
    /// The switch that gives each game its folder.
    ClipGameFolders = "settings.recording.clips.game_folders",
    /// Under it.
    ClipGameFoldersHelp = "settings.recording.clips.game_folders.help",
    /// The list of the programs seen.
    ClipPrograms = "settings.recording.clips.programs",
    /// Under it.
    ClipProgramsHelp = "settings.recording.clips.programs.help",
    /// No program was seen.
    ClipProgramsNone = "settings.recording.clips.programs.none",
    /// The field of a program's name.
    ClipProgramName = "settings.recording.clips.programs.name",
    /// The switch that says a program is a game.
    ClipProgramGame = "settings.recording.clips.programs.game",
    /// The button that forgets a program.
    ClipProgramForget = "settings.recording.clips.programs.forget",
    /// Its accessible name.
    ClipProgramForgetName = "settings.recording.clips.programs.forget.name",
    /// The list could not be written.
    ClipProgramsNotKept = "settings.recording.clips.programs.not_kept",
    /// The switch that limits the space of clips.
    ClipLimit = "settings.recording.clips.limit",
    /// Keeps the content of clips on the disk.
    ClipOnDisk = "settings.recording.clips.on_disk",
    /// Help of the switch.
    ClipOnDiskHelp = "settings.recording.clips.on_disk.help",
    /// The size of the file.
    ClipOnDiskNow = "settings.recording.clips.on_disk.now",
    /// Under it.
    ClipLimitHelp = "settings.recording.clips.limit.help",
    /// The field of the limit.
    ClipLimitField = "settings.recording.clips.limit.field",
    /// Under it.
    ClipLimitFieldHelp = "settings.recording.clips.limit.field.help",
    /// A limit that cannot be used.
    ClipLimitRange = "settings.recording.clips.limit.range",
    /// Which canvases clips are kept of.
    ClipCanvases = "settings.recording.clips.canvases",
    /// Under the choice.
    ClipCanvasesHelp = "settings.recording.clips.canvases.help",
    /// The switch that keeps clipping once the window is closed.
    ClipInBackground = "settings.recording.clips.in_background",
    /// Under it.
    ClipInBackgroundHelp = "settings.recording.clips.in_background.help",
    /// The switch that starts Open Record with Windows.
    ClipWithSystem = "settings.recording.clips.with_system",
    /// Under it.
    ClipWithSystemHelp = "settings.recording.clips.with_system.help",
    /// Under it, when the user turned the start off in Windows.
    ClipWithSystemRefused = "settings.recording.clips.with_system.refused",
    /// The start with Windows was not read or changed.
    ClipWithSystemFailed = "settings.recording.clips.with_system.failed",
    /// A replay field holds no whole number.
    ReplayNotANumber = "settings.recording.output.replay_not_a_number",
    /// A replay length outside 1 to 1200.
    ReplaySecondsOutOfRange = "settings.recording.output.replay_seconds_out_of_range",
    /// A replay memory outside 1 to 4096.
    ReplayMemoryOutOfRange = "settings.recording.output.replay_memory_out_of_range",
    /// The automatic conversion's title.
    RemuxLabel = "settings.recording.output.remux_label",
    /// Under the automatic conversion.
    RemuxHelp = "settings.recording.output.remux_help",
    /// The automatic conversion, off.
    RemuxOff = "settings.recording.output.remux_off",
    /// The automatic conversion to classic MP4.
    RemuxClassicMp4 = "settings.recording.output.remux_classic_mp4",
    // Settings > Recording: the File splitting section (ADR-0176).
    /// The section's title.
    SplitSection = "settings.recording.split.section",
    /// What splitting does, under the title.
    SplitHelp = "settings.recording.split.help",
    /// The minutes field.
    SplitMinutesLabel = "settings.recording.split.minutes_label",
    /// Under the minutes field.
    SplitMinutesHelp = "settings.recording.split.minutes_help",
    /// The size field.
    SplitSizeLabel = "settings.recording.split.size_label",
    /// Under the size field.
    SplitSizeHelp = "settings.recording.split.size_help",
    /// Before the first read.
    SplitReading = "settings.recording.split.reading",
    /// A field that holds no whole number.
    SplitNotANumber = "settings.recording.split.not_a_number",
    /// Minutes outside their bounds.
    SplitMinutesOutOfRange = "settings.recording.split.minutes_out_of_range",
    /// A size outside its bounds.
    SplitSizeOutOfRange = "settings.recording.split.size_out_of_range",
    /// The button that stops splitting.
    SplitTurnOff = "settings.recording.split.turn_off",
    /// After a save.
    SplitSaved = "settings.recording.split.saved",
    /// A save that failed; `{reason}` is the port's.
    SplitNotSaved = "settings.recording.split.not_saved",
    // Settings: the rail and the categories.
    SettingsRail = "settings.rail",
    CategoryGeneral = "settings.category.general",
    CategoryGeneralSummary = "settings.category.general_summary",
    CategoryAppearance = "settings.category.appearance",
    CategoryAppearanceSummary = "settings.category.appearance_summary",
    CategoryAccounts = "settings.category.accounts",
    CategoryAccountsSummary = "settings.category.accounts_summary",
    CategoryDestinations = "settings.category.destinations",
    CategoryDestinationsSummary = "settings.category.destinations_summary",
    CategoryOutput = "settings.category.output",
    CategoryOutputSummary = "settings.category.output_summary",
    CategoryRecordingSummary = "settings.category.recording_summary",
    CategoryRecovery = "settings.category.recovery",
    CategoryRecoverySummary = "settings.category.recovery_summary",
    CategoryVideo = "settings.category.video",
    CategoryVideoSummary = "settings.category.video_summary",
    CategoryAudio = "settings.category.audio",
    CategoryAudioSummary = "settings.category.audio_summary",
    CategoryVirtualCamera = "settings.category.virtual_camera",
    CategoryVirtualCameraSummary = "settings.category.virtual_camera_summary",
    CategoryHotkeys = "settings.category.hotkeys",
    CategoryHotkeysSummary = "settings.category.hotkeys_summary",
    CategoryAdvanced = "settings.category.advanced",
    CategoryAdvancedSummary = "settings.category.advanced_summary",
    CategoryPrivacy = "settings.category.privacy",
    CategoryPrivacySummary = "settings.category.privacy_summary",
    CategoryUpdates = "settings.category.updates",
    CategoryUpdatesSummary = "settings.category.updates_summary",
    /// The Plugins category in the rail and its page title.
    CategoryPlugins = "settings.category.plugins",
    /// What the Plugins page covers.
    CategoryPluginsSummary = "settings.category.plugins_summary",
    /// The line under the title when there is no plugin catalog: the
    /// plugins' data folder could not be opened or read at the start.
    PluginsUnavailable = "settings.plugins.unavailable",
    /// The title of the list of installed plugins.
    PluginsInstalled = "settings.plugins.installed",
    /// The list while it is read.
    PluginsReading = "settings.plugins.reading",
    /// The list when no plugin is installed.
    PluginsNone = "settings.plugins.none",
    /// The list when the catalog could not read it.
    PluginsNotRead = "settings.plugins.not_read",
    /// Who publishes a plugin, `{publisher}`, and its `{version}`.
    PluginsBy = "settings.plugins.by",
    /// A process plugin: it runs with the user's rights.
    PluginsRunsAsProgram = "settings.plugins.runs_as_program",
    /// A component plugin: it runs in the sandbox.
    PluginsRunsSandboxed = "settings.plugins.runs_sandboxed",
    /// A script: Open Record runs it in a sandbox, in a process of its own.
    PluginsRunsAsScript = "settings.plugins.runs_as_script",
    /// How an effect runs.
    PluginsRunsOnTheCard = "settings.plugins.runs_on_the_card",
    /// The `{version}` a rollback returns to.
    PluginsRollback = "settings.plugins.rollback",
    /// The title of a plugin's granted permissions.
    PluginsPermissions = "settings.plugins.permissions",
    /// A plugin granted no permission.
    PluginsNoPermissions = "settings.plugins.no_permissions",
    /// A plugin that is installed and not running.
    PluginsStateOff = "settings.plugins.state.off",
    /// A plugin turned on that this run did not start, as in safe mode.
    PluginsStateNotStarted = "settings.plugins.state.not_started",
    /// A plugin enabled and being started.
    PluginsStateStarting = "settings.plugins.state.starting",
    /// A plugin running.
    PluginsStateRunning = "settings.plugins.state.running",
    /// A plugin stopped by a fault, `{faults}` within 10 minutes.
    PluginsStateFaulted = "settings.plugins.state.faulted",
    /// A plugin turned off after too many faults.
    PluginsStateQuarantined = "settings.plugins.state.quarantined",
    /// A size of `{count}` bytes.
    PluginsSizeBytes = "settings.plugins.size.bytes",
    /// A size of `{count}` KiB.
    PluginsSizeKib = "settings.plugins.size.kib",
    /// A size of `{count}` MiB.
    PluginsSizeMib = "settings.plugins.size.mib",
    /// A size of `{count}` GiB.
    PluginsSizeGib = "settings.plugins.size.gib",
    /// Permission `read-scenes`.
    PluginsConsentReadScenes = "plugins.consent.read_scenes",
    /// Permission `switch-scenes`.
    PluginsConsentSwitchScenes = "plugins.consent.switch_scenes",
    /// Permission `read-output-state`.
    PluginsConsentReadOutputState = "plugins.consent.read_output_state",
    /// Permission `control-outputs`.
    PluginsConsentControlOutputs = "plugins.consent.control_outputs",
    /// Permission `read-chat`.
    PluginsConsentReadChat = "plugins.consent.read_chat",
    /// Permission `send-chat`.
    PluginsConsentSendChat = "plugins.consent.send_chat",
    /// Permission `notify`.
    PluginsConsentNotify = "plugins.consent.notify",
    /// Permission `storage`, up to `{size}`.
    PluginsConsentStorage = "plugins.consent.storage",
    /// Permission `video-source`.
    PluginsConsentVideoSource = "plugins.consent.video_source",
    /// Permission `audio-source`.
    PluginsConsentAudioSource = "plugins.consent.audio_source",
    /// Permission `audio-effect`.
    PluginsConsentAudioEffect = "plugins.consent.audio_effect",
    /// Permission `video-filter`.
    PluginsConsentVideoFilter = "plugins.consent.video_filter",
    /// Permission: receive the encoded stream.
    PluginsConsentStreamOutput = "plugins.consent.stream_output",
    /// Permission `read-viewers`.
    PluginsConsentReadViewers = "plugins.consent.read_viewers",
    PluginsConsentGpuFilter = "plugins.consent.gpu_filter",
    /// Permission `audio-analysis`.
    PluginsConsentAudioAnalysis = "plugins.consent.audio_analysis",
    /// The warning of the permission prompt of a plugin that runs as a program.
    PluginsConsentRunsAsProgram = "plugins.consent.runs_as_program",
    /// The line of the permission prompt of a plugin that runs in the
    /// sandbox.
    PluginsConsentRunsSandboxed = "plugins.consent.runs_sandboxed",
    /// The check box of the permission prompt.
    PluginsConsentCheckBox = "plugins.consent.check_box",
    /// The button that asks to turn a plugin on.
    PluginsTurnOn = "settings.plugins.turn_on",
    /// The button that turns a plugin off.
    PluginsTurnOff = "settings.plugins.turn_off",
    /// A plugin being turned on.
    PluginsTurningOn = "settings.plugins.turning_on",
    /// A plugin being turned off.
    PluginsTurningOff = "settings.plugins.turning_off",
    /// The permission prompt's question, `{name}` the plugin.
    PluginsConsentTitle = "settings.plugins.consent.title",
    /// What the permission prompt's list says, `{name}` and `{publisher}` the plugin's.
    PluginsConsentIntro = "settings.plugins.consent.intro",
    /// A permission prompt of a plugin that asks for no permission.
    PluginsConsentNothing = "settings.plugins.consent.nothing",
    /// The permission prompt's button that allows the plugin and turns it on.
    PluginsConsentAllow = "settings.plugins.consent.allow",
    /// The permission prompt's button that closes it and turns nothing on.
    PluginsConsentCancel = "settings.plugins.consent.cancel",
    /// A plugin that could not be turned on, `{name}` it and `{reason}` why.
    PluginsNotTurnedOn = "settings.plugins.not_turned_on",
    /// A plugin that could not be turned off, `{name}` it and `{reason}` why.
    PluginsNotTurnedOff = "settings.plugins.not_turned_off",
    /// Why: the package is not signed by a trusted key.
    PluginsWhyUntrusted = "settings.plugins.why.untrusted",
    /// Why: the plugin's files changed.
    PluginsWhyDamaged = "settings.plugins.why.damaged",
    /// Why: not a valid plugin.
    PluginsWhyInvalid = "settings.plugins.why.invalid",
    /// Why: it needs another version of Open Record.
    PluginsWhyIncompatible = "settings.plugins.why.incompatible",
    /// Why: it does not run on this system.
    PluginsWhyWrongSystem = "settings.plugins.why.wrong_system",
    /// Why: permissions were not granted.
    PluginsWhyNotGranted = "settings.plugins.why.not_granted",
    /// Why: it is no longer installed.
    PluginsWhyNotInstalled = "settings.plugins.why.not_installed",
    /// Why: the plugins folder could not be used.
    PluginsWhyStorage = "settings.plugins.why.storage",
    /// Why: the program that runs scripts is missing.
    PluginsWhyNoScriptHost = "settings.plugins.why.no_script_host",
    /// The notification of a plugin that stopped unexpectedly, `{name}` it.
    PluginsNoticeStopped = "plugins.notice.stopped",
    /// What happens to a plugin that stopped.
    PluginsNoticeStoppedBody = "plugins.notice.stopped_body",
    /// The same when the plugin said why, `{reason}`: an error of its code,
    /// with its file and line.
    PluginsNoticeStoppedWhy = "plugins.notice.stopped_why",
    /// The notification of a plugin turned off after too many stops, `{name}` it.
    PluginsNoticeTurnedOff = "plugins.notice.turned_off",
    /// Why a plugin was turned off, and how to turn it on again.
    PluginsNoticeTurnedOffBody = "plugins.notice.turned_off_body",
    /// The same when the plugin said why it stopped last, `{reason}`.
    PluginsNoticeTurnedOffWhy = "plugins.notice.turned_off_why",
    /// The notification of a plugin that could not start at launch, `{name}` it.
    PluginsNoticeNotStarted = "plugins.notice.not_started",
    /// Why a plugin did not start, `{reason}` the reason; it was turned off.
    PluginsNoticeNotStartedBody = "plugins.notice.not_started_body",
    // Settings > Plugins: installing, updating and removing (ADR-0290).
    /// The title of the panel that installs a plugin.
    PluginsInstallTitle = "settings.plugins.install.title",
    /// Which file to choose, and that nothing is installed before the user agrees.
    PluginsInstallBody = "settings.plugins.install.body",
    /// No publisher's key is trusted, so every package is refused.
    PluginsInstallNoTrust = "settings.plugins.install.no_trust",
    /// `plugin-trust.json` could not be read, so nobody is trusted.
    PluginsTrustUnreadable = "settings.plugins.trust_unreadable",
    /// The title of the Marketplace's panel when `plugin-trust.json` could
    /// not be read.
    MarketplaceTrustUnreadable = "marketplace.trust_unreadable",
    /// The button that opens the system's file dialog.
    PluginsInstallButton = "settings.plugins.install.button",
    /// The button that opens the folder of the plugins in the file manager.
    PluginsOpenFolder = "settings.plugins.open_folder",
    /// The file dialog's confirm button.
    PluginsInstallPick = "settings.plugins.install.pick",
    /// A package being checked.
    PluginsInstallChecking = "settings.plugins.install.checking",
    /// A plugin being installed.
    PluginsInstalling = "settings.plugins.install.installing",
    /// The system's file dialog did not open.
    PluginsInstallNoDialog = "settings.plugins.install.no_dialog",
    /// The question before a new plugin is installed.
    PluginsReviewNew = "settings.plugins.review.new",
    /// The question before an update from version `{from}` to `{version}`.
    PluginsReviewUpdate = "settings.plugins.review.update",
    /// The question before the version installed is installed again.
    PluginsReviewRepair = "settings.plugins.review.repair",
    /// The question before an older version replaces version `{from}`.
    PluginsReviewOlder = "settings.plugins.review.older",
    /// The plugin's identifier.
    PluginsReviewIdentifier = "settings.plugins.review.identifier",
    /// Signed by a key of the user's trust file, under the name `{signer}`.
    PluginsReviewSignedByPublisher = "settings.plugins.review.signed_key",
    /// Listed by the registry the user trusts.
    PluginsReviewSignedRegistry = "settings.plugins.review.signed_registry",
    /// An unsigned package (ADR-0448).
    PluginsReviewUnsigned = "settings.plugins.review.unsigned",
    /// Signed by a key nobody knows (ADR-0448).
    PluginsReviewUnknownKey = "settings.plugins.review.unknown_key",
    /// The warning about a plugin nobody vouches for.
    PluginsReviewUnvouched = "settings.plugins.review.unvouched",
    /// The box to tick before such a plugin is installed.
    PluginsReviewUnvouchedBox = "settings.plugins.review.unvouched_box",
    /// A permission the installed version did not ask for.
    PluginsReviewAdded = "settings.plugins.review.added",
    /// A new plugin is not started by its installation.
    PluginsReviewStaysOff = "settings.plugins.review.stays_off",
    /// A plugin that is on is stopped while its files change.
    PluginsStoppedFirst = "settings.plugins.review.stopped_first",
    /// The button that installs the plugin shown.
    PluginsReviewAllow = "settings.plugins.review.allow",
    /// A plugin installed and off.
    PluginsDoneInstalled = "settings.plugins.done.installed",
    /// A plugin that was on, replaced.
    PluginsDoneInstalledOn = "settings.plugins.done.installed_on",
    /// A package refused, `{reason}` why.
    PluginsNotInstalled = "settings.plugins.not_installed",
    /// The package picked to update `{name}` holds the plugin `{other}`.
    PluginsNotInstalledOther = "settings.plugins.not_installed_other",
    /// Why a package is refused: its key.
    PluginsWhyPackageUntrusted = "settings.plugins.why.package_untrusted",
    /// Why a package is refused: its files.
    PluginsWhyPackageDamaged = "settings.plugins.why.package_damaged",
    /// Why a package is refused: not one.
    PluginsWhyPackageInvalid = "settings.plugins.why.package_invalid",
    /// Why: the package holds no signature.
    PluginsWhyUnsigned = "settings.plugins.why.unsigned",
    /// Why: the registry withdrew the version.
    PluginsWhyRevoked = "settings.plugins.why.revoked",
    /// The row of an installed plugin, `{id}`, whose files cannot be read.
    PluginsFilesUnreadable = "settings.plugins.files_unreadable",
    /// Why: the package's format is newer than this build.
    PluginsWhyNewerFormat = "settings.plugins.why.newer_format",
    /// The button of a plugin's row that picks the package of another version.
    PluginsUpdateButton = "settings.plugins.update",
    /// The button of a plugin's row that asks to go back to `{version}`.
    PluginsRollBackButton = "settings.plugins.roll_back",
    /// The question before going back.
    PluginsRollBackTitle = "settings.plugins.roll_back.title",
    /// What going back to `{version}` removes, `{current}`, and when the plugin then stays off.
    PluginsRollBackBody = "settings.plugins.roll_back.body",
    /// The button that goes back.
    PluginsRollBackConfirm = "settings.plugins.roll_back.confirm",
    /// A plugin going back to its earlier version.
    PluginsRollingBack = "settings.plugins.rolling_back",
    /// A plugin back to its earlier version.
    PluginsDoneRolledBack = "settings.plugins.done.rolled_back",
    /// A plugin back to its earlier version, and off for want of a permission.
    PluginsRolledBackOff = "settings.plugins.rolled_back_off",
    /// A plugin that could not go back, `{reason}` why.
    PluginsNotRolledBack = "settings.plugins.not_rolled_back",
    /// The button of a plugin's row that asks to uninstall it.
    PluginsUninstallButton = "settings.plugins.uninstall",
    /// The question before a plugin is uninstalled.
    PluginsUninstallTitle = "settings.plugins.uninstall.title",
    /// What uninstalling removes.
    PluginsUninstallBody = "settings.plugins.uninstall.body",
    /// A plugin that is on is stopped before it is uninstalled.
    PluginsUninstallStops = "settings.plugins.uninstall.stops",
    /// The box that deletes the plugin's data too.
    PluginsUninstallData = "settings.plugins.uninstall.data",
    /// The button that uninstalls.
    PluginsUninstallConfirm = "settings.plugins.uninstall.confirm",
    /// A plugin being uninstalled.
    PluginsUninstalling = "settings.plugins.uninstalling",
    /// A plugin uninstalled, its data kept.
    PluginsDoneUninstalled = "settings.plugins.done.uninstalled",
    /// A plugin uninstalled with its data.
    PluginsDoneUninstalledData = "settings.plugins.done.uninstalled_data",
    /// A plugin not removed, or not entirely, `{reason}` why.
    PluginsNotUninstalled = "settings.plugins.not_uninstalled",
    // What the registry says of the plugins installed (ADR-0346).
    /// The title of the panel.
    PluginsNewsTitle = "settings.plugins.news.title",
    /// Nothing new in the last list read.
    PluginsNewsNone = "settings.plugins.news.none",
    /// A newer version, `{version}`, of an installed plugin.
    PluginsNewsUpdate = "settings.plugins.news.update",
    /// An installed version the registry withdrew.
    PluginsNewsWithdrawn = "settings.plugins.news.withdrawn",
    /// The button that reads the registry's list.
    PluginsNewsCheck = "settings.plugins.news.check",
    /// Search words for the Plugins page.
    SearchWordsPlugins = "settings.search.words.plugins",
    // Settings > General.
    PageThisComputer = "settings.page.this_computer",
    PageVersion = "settings.page.version",
    GeneralAtStartup = "settings.general.at_startup",
    // Settings > Privacy.
    PrivacyNoLogFile = "settings.privacy.no_log_file",
    /// The Telemetry section of the Privacy page.
    PrivacyTelemetry = "settings.privacy.telemetry",
    /// The telemetry consent switch, and its accessible name.
    PrivacyTelemetryConsent = "settings.privacy.telemetry_consent",
    /// The telemetry answer was not saved; `{reason}` says why.
    PrivacyTelemetryNotSaved = "settings.privacy.telemetry_not_saved",
    /// The performance statistics' section, of a consent of its own
    /// (ADR-0368).
    PrivacyStatistics = "settings.privacy.statistics",
    /// Its switch, and its accessible name.
    PrivacyStatisticsConsent = "settings.privacy.statistics_consent",
    /// The answer was not saved; `{reason}` says why.
    PrivacyStatisticsNotSaved = "settings.privacy.statistics_not_saved",
    /// How much the performance statistics measure (ADR-0369).
    PrivacyLevel = "settings.privacy.level",
    PrivacyLevelStandard = "settings.privacy.level_standard",
    PrivacyLevelAdvanced = "settings.privacy.level_advanced",
    PrivacyLevelDiagnostic = "settings.privacy.level_diagnostic",
    PrivacyLevelStandardHelp = "settings.privacy.level_standard_help",
    PrivacyLevelAdvancedHelp = "settings.privacy.level_advanced_help",
    PrivacyLevelDiagnosticHelp = "settings.privacy.level_diagnostic_help",
    /// Shows the last summary written, to the letter.
    PrivacySummaryShow = "settings.privacy.summary_show",
    PrivacySummaryHide = "settings.privacy.summary_hide",
    PrivacySummaryCopy = "settings.privacy.summary_copy",
    PrivacySummaryNone = "settings.privacy.summary_none",
    /// The usage statistics' section, of a consent of its own (ADR-0369).
    PrivacyUsage = "settings.privacy.usage",
    /// Its switch, and its accessible name.
    PrivacyUsageConsent = "settings.privacy.usage_consent",
    // The safe mode notice above every tab (ADR-0265).
    /// Its title.
    SafeModeTitle = "shell.safe_mode.title",
    /// Why: `--safe-mode` was given.
    SafeModeAsked = "shell.safe_mode.asked",
    /// Why: `{count}` starts in a row did not finish.
    SafeModeFailedStarts = "shell.safe_mode.failed_starts",
    /// What a safe start leaves closed.
    SafeModeClosed = "shell.safe_mode.closed",
    /// How to leave it when it was asked for.
    SafeModeLeaveAsked = "shell.safe_mode.leave_asked",
    /// How to leave it after starts that did not finish.
    SafeModeLeaveAgain = "shell.safe_mode.leave_again",
    /// A start with `--safe-mode` found Open Record running already.
    SafeModeAlreadyOpen = "shell.safe_mode.already_open",
    /// How to start in safe mode then.
    SafeModeAlreadyOpenBody = "shell.safe_mode.already_open_body",
    UpdatesNeverChecks = "settings.updates.never_checks",
    UpdatesNotSaved = "settings.updates.not_saved",
    UpdatesAtStartup = "settings.updates.at_startup",
    UpdatesAtStartupName = "settings.updates.at_startup_name",
    UpdatesAtStartupHelp = "settings.updates.at_startup_help",
    UpdatesCheckNow = "settings.updates.check_now",
    UpdatesCheckNowName = "settings.updates.check_now_name",
    UpdatesUpdate = "settings.updates.update",
    UpdatesDownload = "settings.updates.download",
    UpdatesUpdateName = "settings.updates.update_name",
    UpdatesDownloadName = "settings.updates.download_name",
    // Settings > Accounts.
    AccountsPlatforms = "settings.accounts.platforms",
    AccountsNone = "settings.accounts.none",
    AccountsUnavailable = "settings.accounts.unavailable",
    /// Sign-in works, but the user set no platform up for it (ADR-0253).
    AccountsNoneSetUp = "settings.accounts.none_set_up",
    AccountsConnect = "settings.accounts.connect",
    AccountsConnectName = "settings.accounts.connect_name",
    /// On the first steps, once the platform has an account.
    AccountsConnected = "settings.accounts.connected",
    AccountsConnectedName = "settings.accounts.connected_name",
    AccountsNotYet = "settings.accounts.not_yet",
    AccountsUseKeyButton = "settings.accounts.use_key",
    AccountsUseKeyName = "settings.accounts.use_key_name",
    AccountsSignInOnly = "settings.accounts.sign_in_only",
    AccountsKind = "settings.accounts.kind",
    /// What the page says when this build offers a sign-in.
    AccountsBrowserNote = "settings.accounts.browser_note",
    /// Why a platform's Connect button is disabled when no sign-in is set up for it.
    AccountsNotSetUp = "settings.accounts.not_set_up",
    /// Under a platform with a sign-in, when it has no destination.
    AccountsNoDestination = "settings.accounts.no_destination",
    /// A destination's account while it is read or an action runs.
    AccountsWorking = "settings.accounts.working",
    /// The destinations could not be read, `{error}` why.
    AccountsReadFailed = "settings.accounts.read_failed",
    /// A destination with an account connected.
    AccountsLinked = "settings.accounts.linked",
    /// A destination with an account connected, `{scope}` the access granted.
    AccountsLinkedScope = "settings.accounts.linked_scope",
    /// A destination without an account.
    AccountsNotLinked = "settings.accounts.not_linked",
    /// A sign-in waiting for the browser.
    AccountsWaiting = "settings.accounts.waiting",
    /// The button that stops waiting for the browser.
    AccountsCancelSignIn = "settings.accounts.cancel_sign_in",
    /// Its name, `{channel}` the destination.
    AccountsCancelName = "settings.accounts.cancel_name",
    /// The name of a destination's Connect button.
    AccountsConnectChannel = "settings.accounts.connect_channel",
    /// The button that asks the platform for a fresh token.
    AccountsRefresh = "settings.accounts.refresh",
    /// Its name, `{channel}` the destination.
    AccountsRefreshName = "settings.accounts.refresh_name",
    /// The button that revokes and forgets an account.
    AccountsDisconnect = "settings.accounts.disconnect",
    /// Its name, `{channel}` and `{platform}` the destination.
    AccountsDisconnectName = "settings.accounts.disconnect_name",
    /// A refresh the platform answered.
    AccountsRefreshed = "settings.accounts.refreshed",
    /// A sign-in that nothing renews: connected until it expires.
    AccountsNotRenewable = "settings.accounts.not_renewable",
    /// A sign-in the platform no longer accepts.
    AccountsRelink = "settings.accounts.relink",
    /// A disconnect the platform confirmed.
    AccountsRevoked = "settings.accounts.revoked",
    /// A disconnect the platform did not confirm, `{platform}` it.
    AccountsForgottenHere = "settings.accounts.forgotten_here",
    /// A sign-in that did not finish, `{error}` why.
    AccountsSignInFailed = "settings.accounts.sign_in_failed",
    /// A refresh that failed, `{error}` why.
    AccountsRefreshFailed = "settings.accounts.refresh_failed",
    /// A disconnect that failed, `{error}` why.
    AccountsDisconnectFailed = "settings.accounts.disconnect_failed",
    /// Whether an account is connected could not be read, `{error}` why.
    AccountsReadLinkFailed = "settings.accounts.read_link_failed",
    /// A sign-in added the channel `{channel}` with its key.
    AccountsChannelAdded = "settings.accounts.channel_added",
    /// It was there already: its key was brought up to date.
    AccountsChannelUpdated = "settings.accounts.channel_updated",
    /// `{platform}` gives no key to this account yet.
    AccountsCannotStream = "settings.accounts.cannot_stream",
    /// The account has no channel on `{platform}`.
    AccountsNoChannel = "settings.accounts.no_channel",
    /// The platforms whose key is copied from a page of theirs.
    AccountsKeyPages = "settings.accounts.key_pages",
    /// The button that opens that page.
    AccountsOpenKeyPage = "settings.accounts.open_key_page",
    /// Its name, `{platform}` the platform.
    AccountsOpenKeyPageName = "settings.accounts.open_key_page_name",
    /// How TikTok gives its server and key.
    AccountsTikTokKey = "settings.accounts.tiktok_key",
    /// How Instagram gives its server and key.
    AccountsInstagramKey = "settings.accounts.instagram_key",
    // The platform catalog's words.
    PlatformGaming = "settings.platform.gaming",
    PlatformSocial = "settings.platform.social",
    PlatformVideo = "settings.platform.video",
    PlatformRegional = "settings.platform.regional",
    PlatformProfessional = "settings.platform.professional",
    PlatformSelfHosted = "settings.platform.self_hosted",
    AuthKeyOnly = "settings.platform.auth_stream_key",
    AuthEither = "settings.platform.auth_either",
    AuthOAuth = "settings.platform.auth_oauth",
    // Settings > Output, Recovery and the Audio page's facts.
    StatusNotWired = "settings.status.not_wired",
    StatusChosen = "settings.status.chosen",
    StatusRecordingRuns = "settings.status.recording_runs",
    StatusShared = "settings.status.shared",
    /// Go Live and Record do not share an encoder on this computer.
    StatusSeparate = "settings.status.separate",
    StatusSilent = "settings.status.silent",
    StatusReadingRouting = "settings.status.reading_routing",
    /// The recorder has not said yet what it captures and encodes with.
    StatusReadingSetup = "settings.status.reading_setup",
    StatusNotScanned = "settings.status.not_scanned",
    StatusScanning = "settings.status.scanning",
    StatusScanFailed = "settings.status.scan_failed",
    StatusNoneFound = "settings.status.none_found",
    StatusOneFound = "settings.status.one_found",
    StatusManyFound = "settings.status.many_found",
    /// The Recovery page's section of the last look and Scan now.
    RecoverySettingsScanSection = "settings.recovery.scan_section",
    /// The button that looks for unfinished recordings now.
    RecoverySettingsScanNow = "settings.recovery.scan_now",
    /// Its accessible name.
    RecoverySettingsScanNowName = "settings.recovery.scan_now_name",
    /// Said before what Scan now found.
    RecoverySettingsLookedNow = "settings.recovery.looked_now",
    /// Scan now was refused, for `{reason}`.
    RecoverySettingsScanRefused = "settings.recovery.scan_refused",
    /// The switch of the look at startup.
    RecoverySettingsAtStartup = "settings.recovery.at_startup",
    /// Under the switch.
    RecoverySettingsAtStartupHelp = "settings.recovery.at_startup_help",
    /// The switch could not be saved, for `{reason}`.
    RecoverySettingsNotSaved = "settings.recovery.not_saved",
    // The folder of repaired copies and the emergency reserve on Settings >
    // Recovery, the crash logs and how long files are kept on Settings >
    // Privacy (ADR-0344).
    /// The section of the folder for repaired copies.
    CopiesSection = "settings.recovery.copies.section",
    /// What the folder is for, and what happens when it cannot be used.
    CopiesHelp = "settings.recovery.copies.help",
    /// Before the folder is read.
    CopiesReading = "settings.recovery.copies.reading",
    /// No folder is chosen.
    CopiesBeside = "settings.recovery.copies.beside",
    /// The folder chosen cannot be reached now.
    CopiesGone = "settings.recovery.copies.gone",
    /// The button that picks the folder.
    CopiesChoose = "settings.recovery.copies.choose",
    /// The button that gives the folder up.
    CopiesReset = "settings.recovery.copies.reset",
    /// The choice was not saved; `{reason}` says why.
    CopiesNotSaved = "settings.recovery.copies.not_saved",
    /// The choice was not read; `{reason}` says why.
    CopiesNotRead = "settings.recovery.copies.not_read",
    /// This build has no folder to choose.
    CopiesUnavailable = "settings.recovery.copies.unavailable",
    /// The section of the emergency reserve.
    ReserveSection = "settings.recovery.reserve.section",
    /// The size field of the emergency reserve.
    ReserveLabel = "settings.recovery.reserve.label",
    /// What the emergency reserve is, and what its size changes. `{min}` and `{max}` bound it.
    ReserveHelp = "settings.recovery.reserve.help",
    /// The size of the reserve was saved.
    ReserveSaved = "settings.recovery.reserve.saved",
    /// The size was not saved; `{reason}` says why.
    ReserveNotSaved = "settings.recovery.reserve.not_saved",
    /// A field that holds no whole number.
    NumberWhole = "settings.number.whole",
    /// A number out of `{min}` to `{max}`.
    NumberBounds = "settings.number.bounds",
    /// The section of the crash logs.
    CrashSection = "settings.privacy.crash.section",
    /// What becomes of the crash logs.
    CrashHelp = "settings.privacy.crash.help",
    /// No crash log is kept.
    CrashNone = "settings.privacy.crash.none",
    /// How many crash logs are kept.
    CrashCount = "settings.privacy.crash.count",
    /// The button that opens the crash logs folder.
    CrashOpen = "settings.privacy.crash.open",
    /// The button that asks before deleting the crash logs.
    CrashDelete = "settings.privacy.crash.delete",
    /// The question before the crash logs are deleted.
    CrashQuestion = "settings.privacy.crash.question",
    /// The button that deletes the crash logs.
    CrashConfirm = "settings.privacy.crash.confirm",
    /// The crash logs were deleted.
    CrashDeleted = "settings.privacy.crash.deleted",
    /// The section of how long files are kept.
    KeepSection = "settings.privacy.keep.section",
    /// What is removed by age, and what never is.
    KeepWhat = "settings.privacy.keep.what",
    /// Nothing is removed by age.
    KeepOff = "settings.privacy.keep.off",
    /// Files older than `{days}` days are removed.
    KeepOn = "settings.privacy.keep.on",
    /// The days field.
    KeepLabel = "settings.privacy.keep.label",
    /// The bounds of the days field.
    KeepHelp = "settings.privacy.keep.help",
    /// The button that shows what would be removed before it is turned on.
    KeepTurnOn = "settings.privacy.keep.turn_on",
    /// The same button once it is on.
    KeepChange = "settings.privacy.keep.change",
    /// The button that turns it off.
    KeepTurnOff = "settings.privacy.keep.turn_off",
    /// The question before files are removed by age.
    KeepQuestion = "settings.privacy.keep.question",
    /// The crash logs that would go now.
    KeepCrashNow = "settings.privacy.keep.crash_now",
    /// The update installers that would go now.
    KeepInstallersNow = "settings.privacy.keep.installers_now",
    /// The question says recordings are safe.
    KeepNever = "settings.privacy.keep.never",
    /// The button that turns it on.
    KeepConfirm = "settings.privacy.keep.confirm",
    /// The choice was saved and old files removed.
    KeepSaved = "settings.privacy.keep.saved",
    /// Removing by age was turned off.
    KeepStopped = "settings.privacy.keep.stopped",
    /// The button that leaves both questions.
    OwnFilesCancel = "settings.privacy.own_files.cancel",
    /// The files were not read; `{reason}` says why.
    OwnFilesNotRead = "settings.privacy.own_files.not_read",
    /// Some files stayed.
    OwnFilesNotDeleted = "settings.privacy.own_files.not_deleted",
    /// The choice was not saved; `{reason}` says why.
    OwnFilesNotSaved = "settings.privacy.own_files.not_saved",
    /// Said after a repair: the copy is in the folder chosen.
    RecoveryCopyChosen = "recovery.copy_place.chosen",
    /// Said after a repair: the folder chosen was not there.
    RecoveryCopyMissing = "recovery.copy_place.missing",
    /// Said after a repair: the folder chosen had no room.
    RecoveryCopyFull = "recovery.copy_place.full",
    /// Said after a repair: the folder chosen could not be written.
    RecoveryCopyUnusable = "recovery.copy_place.unusable",
    /// Words that find the folder of repaired copies.
    SearchWordsCopies = "settings.search.words.copies",
    /// Words that find the emergency reserve.
    SearchWordsReserve = "settings.search.words.reserve",
    /// Words that find the crash logs.
    SearchWordsCrash = "settings.search.words.crash",
    /// Words that find how long files are kept.
    SearchWordsKeep = "settings.search.words.keep",
    // Settings > Audio.
    AudioOutputsRun = "settings.audio.outputs_run",
    AudioSeveralTracks = "settings.audio.several_tracks",
    AudioSeveralTracksCaption = "settings.audio.several_tracks_caption",
    AudioSeveralTracksKept = "settings.audio.several_tracks_kept",
    AudioTracksCaption = "settings.audio.tracks_caption",
    AudioStreamCaption = "settings.audio.stream_caption",
    AudioDefaultCaption = "settings.audio.default_caption",
    AudioNoStreamMix = "settings.audio.no_stream_mix",
    AudioMono = "settings.audio.mono",
    AudioStereo = "settings.audio.stereo",
    AudioCannotStart = "settings.audio.cannot_start",
    AudioRateRefused = "settings.audio.rate_refused",
    AudioLastTrack = "settings.audio.last_track",
    AudioRecorded = "settings.audio.recorded",
    AudioNotRecorded = "settings.audio.not_recorded",
    AudioPending = "settings.audio.pending",
    AudioPendingBare = "settings.audio.pending_bare",
    AudioEditFailed = "settings.audio.edit_failed",
    AudioRecordedTracks = "settings.audio.recorded_tracks",
    AudioDefaultTrack = "settings.audio.default_track",
    AudioKbps = "settings.audio.kbps",
    AudioUseKbps = "settings.audio.use_kbps",
    AudioUseKbpsName = "settings.audio.use_kbps_name",
    AudioRecordName = "settings.audio.record_name",
    AudioBitrateName = "settings.audio.bitrate_name",
    AudioCodecName = "settings.audio.codec_name",
    RecordingOpusNote = "settings.recording.opus_note",
    AudioLayoutName = "settings.audio.layout_name",
    AudioStreamMix = "settings.audio.stream_mix",
    AudioStreamsCarry = "settings.audio.streams_carry",
    AudioStreamName = "settings.audio.stream_name",
    AudioRoutingTitle = "settings.audio.routing",
    AudioMonitorFeedsTrack = "settings.audio.monitor_feeds_track",
    AudioMonitorFeedsStream = "settings.audio.monitor_feeds_stream",
    AudioMonitorFeedsVod = "settings.audio.monitor_feeds_vod",
    AudioMonitorFeedsChannel = "settings.audio.monitor_feeds_channel",
    AudioMonitorFeedsNamedTrack = "settings.audio.monitor_feeds_named_track",
    /// The panel of the routing's inputs.
    AudioSourcesTitle = "settings.audio.sources",
    /// Under its title.
    AudioSourcesCaption = "settings.audio.sources.caption",
    /// The button that lists what can be added.
    AudioSourcesAdd = "settings.audio.sources.add",
    /// The devices are being listed.
    AudioSourcesReading = "settings.audio.sources.reading",
    /// They could not be listed, for `{reason}`.
    AudioSourcesNotRead = "settings.audio.sources.not_read",
    /// Every device is an input already, or there is none.
    AudioSourcesNoDevice = "settings.audio.sources.no_device",
    /// No application can be captured here, for `{reason}`.
    AudioSourcesRefused = "settings.audio.sources.refused",
    /// The button that adds a source.
    AudioSourceAdd = "settings.audio.source.add",
    /// The same for a screen reader, with `{source}`.
    AudioSourceAddName = "settings.audio.source.add_name",
    /// The button that removes a source.
    AudioSourceRemove = "settings.audio.source.remove",
    /// The same for a screen reader, with `{source}`.
    AudioSourceRemoveName = "settings.audio.source.remove_name",
    /// The name of a new input on the default microphone.
    AudioSourceMicrophone = "settings.audio.source.microphone",
    /// The name of a new input on the default playback device.
    AudioSourceDesktop = "settings.audio.source.desktop",
    /// What an input captures: the default microphone.
    AudioSourceDefaultMic = "settings.audio.source.default_mic",
    /// What an input captures: the default playback device.
    AudioSourceDefaultPlayback = "settings.audio.source.default_playback",
    /// What an input captures: what `{device}` plays.
    AudioSourcePlayedBy = "settings.audio.source.played_by",
    /// What an input captures: the application `{name}`.
    AudioSourceApplication = "settings.audio.source.application",
    /// What an input captures: the sound served at `{address}`.
    AudioSourceNetwork = "settings.audio.source.network",
    /// The name of a new input on a sound of the network.
    AudioSourceNetworkName = "settings.audio.source.network_name",
    /// What an input captures: a plugin that is not known yet.
    AudioSourcePluginUnread = "settings.audio.source.plugin_unread",
    /// What an input captures: the plugin `{name}`, which runs.
    AudioSourcePlugin = "settings.audio.source.plugin",
    /// The plugin `{name}` is starting.
    AudioSourcePluginStarting = "settings.audio.source.plugin_starting",
    /// The plugin `{name}` is off.
    AudioSourcePluginOff = "settings.audio.source.plugin_off",
    /// The plugin `{name}` stopped by a fault.
    AudioSourcePluginStopped = "settings.audio.source.plugin_stopped",
    /// The plugin whose identifier is `{plugin}` is not installed, or
    /// provides no sound any more.
    AudioSourcePluginMissing = "settings.audio.source.plugin_missing",
    /// How many moments, `{count}`, a plugin was late for.
    AudioSourcePluginLate = "settings.audio.source.plugin_late",
    /// The button that opens the form of a source from the network.
    AudioNetworkAdd = "settings.audio.network.add",
    /// The button that closes it.
    AudioNetworkClose = "settings.audio.network.close",
    /// Over its field.
    AudioNetworkCaption = "settings.audio.network.caption",
    /// The field of the address.
    AudioNetworkAddress = "settings.audio.network.address",
    /// Under it.
    AudioNetworkAddressHelp = "settings.audio.network.address_help",
    /// It is not an address.
    AudioNetworkAddressWrong = "settings.audio.network.address_wrong",
    /// It is of another protocol.
    AudioNetworkProtocol = "settings.audio.network.protocol",
    /// It holds a password.
    AudioNetworkPassword = "settings.audio.network.password",
    /// The button that adds what the field says.
    AudioNetworkAddThis = "settings.audio.network.add_this",
    /// What an input captures: an audio file.
    AudioSourceFile = "settings.audio.source.file",
    /// What an input captures: a kind that is not heard yet.
    AudioSourceSilent = "settings.audio.source.silent",
    /// A device whose name is not known.
    AudioSourceUnnamed = "settings.audio.source.unnamed",
    /// How much later a source is mixed, `{ms}`.
    AudioDelayShown = "settings.audio.source.delay",
    /// The button that mixes `{source}` sooner.
    AudioDelayLess = "settings.audio.source.delay_less",
    /// The button that mixes `{source}` later.
    AudioDelayMore = "settings.audio.source.delay_more",
    /// The panel of the VOD track and the mix of each channel.
    AudioChannelsTitle = "settings.audio.channels",
    /// Under its title.
    AudioChannelsCaption = "settings.audio.channels.caption",
    /// The choice of the VOD track.
    AudioVodTrack = "settings.audio.channels.vod",
    /// Under it.
    AudioVodCaption = "settings.audio.channels.vod_caption",
    /// The option that keeps no VOD track.
    AudioVodNone = "settings.audio.channels.vod_none",
    /// No channel is saved.
    AudioChannelsNone = "settings.audio.channels.none",
    /// The channels could not be read, for `{reason}`.
    AudioChannelsNotRead = "settings.audio.channels.not_read",
    /// The option of a channel that carries the stream mix.
    AudioMixStream = "settings.audio.channels.mix_stream",
    /// The option of a channel that carries a mix of the inputs.
    AudioMixOwn = "settings.audio.channels.mix_own",
    /// What `{channel}`'s mix choice is, for a screen reader.
    AudioMixName = "settings.audio.channels.mix_name",
    /// A channel carries the mix `{mix}`.
    AudioMixCarries = "settings.audio.channels.mix_carries",
    /// A channel carries a mix of its own.
    AudioMixCarriesOwn = "settings.audio.channels.mix_carries_own",
    /// A channel's mix has more than two channels, so it streams the
    /// stream mix.
    AudioMixTooWide = "settings.audio.channels.mix_too_wide",
    /// The switch of `{input}` in the mix of `{channel}`.
    AudioOwnHeard = "settings.audio.channels.own_heard",
    /// Lower `{input}` in the mix of `{channel}`.
    AudioOwnLower = "settings.audio.channels.own_lower",
    /// Raise `{input}` in the mix of `{channel}`.
    AudioOwnRaise = "settings.audio.channels.own_raise",
    /// An input a channel's own mix leaves out.
    AudioOwnLeftOut = "settings.audio.channels.own_left_out",
    MatrixMute = "audio.matrix.mute",
    MatrixUnmute = "audio.matrix.unmute",
    MatrixMuteName = "audio.matrix.mute_name",
    MatrixUnmuteName = "audio.matrix.unmute_name",
    MatrixMuteHint = "audio.matrix.mute_hint",
    // The update notice and the Updates page's status line.
    UpdateAvailable = "update.available",
    UpdateInstalling = "update.installing",
    UpdateDidNotStart = "update.did_not_start",
    UpdateWhileRecording = "update.while_recording",
    UpdateWhileLive = "update.while_live",
    UpdateEndedEarly = "update.ended_early",
    UpdateUnchecked = "update.unchecked",
    UpdateChecking = "update.checking",
    UpdateUpToDate = "update.up_to_date",
    UpdateDownloading = "update.downloading",
    UpdateCheckFailed = "update.check_failed",
    UpdateInstallName = "update.install_name",
    UpdatePageName = "update.page_name",
    UpdateNotesName = "update.notes_name",
    UpdateWhatsNew = "update.whats_new",
    UpdateHideName = "update.hide_name",
    UpdateHide = "update.hide",
    // The question at startup.
    UpdateAskTitle = "update.ask.title",
    UpdateAskInstall = "update.ask.install",
    /// The same on macOS, where the user replaces the program.
    UpdateAskDiskImage = "update.ask.disk_image",
    UpdateAskDownload = "update.ask.download",
    UpdateYesInstall = "update.ask.yes_install",
    UpdateYesDownload = "update.ask.yes_download",
    UpdateNo = "update.ask.no",
    /// The first step of an update.
    UpdateStepDownload = "update.step.download",
    /// The heading while an update is downloaded.
    UpdateDownloadTitle = "update.download.title",
    /// What comes after the download.
    UpdateDownloadHelp = "update.download.help",
    /// The same on macOS.
    UpdateDownloadDiskImageHelp = "update.download.disk_image_help",
    /// How much of the update is downloaded.
    UpdatePercent = "update.download.percent",
    /// The heading when an update did not start; the reason follows.
    UpdateFailedTitle = "update.failed.title",
    /// Why a check or an update failed, and what to do.
    UpdateProblemUnreachable = "update.problem.unreachable",
    UpdateProblemBusy = "update.problem.busy",
    UpdateProblemUnavailable = "update.problem.unavailable",
    UpdateProblemCut = "update.problem.cut",
    UpdateProblemMismatch = "update.problem.mismatch",
    UpdateProblemNoChecksum = "update.problem.no_checksum",
    UpdateProblemDiskFull = "update.problem.disk_full",
    UpdateProblemNotSaved = "update.problem.not_saved",
    UpdateProblemNotStarted = "update.problem.not_started",
    UpdateProblemOther = "update.problem.other",
    // Production: the stream's status, beside Go Live and on each channel's row.
    StreamNoServer = "production.stream.reason.not_configured",
    StreamNoProtocol = "production.stream.reason.unsupported_protocol",
    StreamNoCodec = "production.stream.reason.unsupported_codec",
    StreamNoAac = "production.stream.reason.no_aac_encoder",
    StreamBadUrl = "production.stream.reason.invalid_server_url",
    StreamNoHost = "production.stream.reason.host_not_found",
    StreamRefused = "production.stream.reason.connection_refused",
    StreamTimedOut = "production.stream.reason.timed_out",
    StreamLost = "production.stream.reason.connection_lost",
    StreamStalled = "production.stream.reason.stalled",
    StreamCertificate = "production.stream.reason.certificate",
    StreamTls = "production.stream.reason.tls",
    StreamHandshake = "production.stream.reason.handshake",
    StreamRejected = "production.stream.reason.rejected",
    StreamProtocolError = "production.stream.reason.protocol",
    StreamPluginOff = "production.stream.reason.plugin_off",
    StreamPluginBehind = "production.stream.reason.plugin_behind",
    StreamPluginRefused = "production.stream.reason.plugin_refused",
    StreamInternal = "production.stream.reason.internal",
    StreamWhyNotConfigured = "production.stream.why.not_configured",
    StreamWhyUnsupportedProtocol = "production.stream.why.unsupported_protocol",
    StreamWhyUnsupportedCodec = "production.stream.why.unsupported_codec",
    StreamWhyNoAac = "production.stream.why.no_aac_encoder",
    StreamWhyInvalidServerUrl = "production.stream.why.invalid_server_url",
    StreamWhyHostNotFound = "production.stream.why.host_not_found",
    StreamWhyConnectionRefused = "production.stream.why.connection_refused",
    StreamWhyTimedOut = "production.stream.why.timed_out",
    StreamWhyConnectionLost = "production.stream.why.connection_lost",
    StreamWhyStalled = "production.stream.why.stalled",
    StreamWhyCertificate = "production.stream.why.certificate",
    StreamWhyTls = "production.stream.why.tls",
    StreamWhyHandshake = "production.stream.why.handshake",
    StreamWhyRejected = "production.stream.why.rejected",
    StreamWhyProtocol = "production.stream.why.protocol",
    StreamWhyPluginOff = "production.stream.why.plugin_off",
    StreamWhyPluginBehind = "production.stream.why.plugin_behind",
    StreamWhyPluginRefused = "production.stream.why.plugin_refused",
    StreamWhyInternal = "production.stream.why.internal",
    /// What to do about a channel that failed, whole sentences after the
    /// `StreamWhy*` one.
    StreamDoKey = "production.stream.do.key",
    StreamDoSetup = "production.stream.do.setup",
    StreamDoCodec = "production.stream.do.codec",
    StreamDoAac = "production.stream.do.aac",
    StreamDoAddress = "production.stream.do.address",
    StreamDoServer = "production.stream.do.server",
    StreamDoNetwork = "production.stream.do.network",
    StreamDoCertificate = "production.stream.do.certificate",
    StreamDoPlugin = "production.stream.do.plugin",
    StreamDoAgain = "production.stream.do.again",
    StreamFailedShort = "production.stream.failed_short",
    StreamFailedSentence = "production.stream.failed_sentence",
    StreamKbps = "production.stream.kbps",
    StreamMbps = "production.stream.mbps",
    StreamLiveFor = "production.stream.live_for",
    StreamLiveForAt = "production.stream.live_for_at",
    StreamLive = "production.stream.live",
    StreamLiveAt = "production.stream.live_at",
    StreamDroppedOne = "production.stream.dropped_one",
    StreamDroppedMany = "production.stream.dropped_many",
    StreamDroppedSentenceOne = "production.stream.dropped_sentence_one",
    StreamDroppedSentenceMany = "production.stream.dropped_sentence_many",
    StreamShare = "production.stream.share",
    StreamShareUnder = "production.stream.share_under",
    StreamCongested = "production.stream.congested",
    StreamCongestedSentence = "production.stream.congested_sentence",
    StreamReconnecting = "production.stream.reconnecting",
    StreamReconnectingWhy = "production.stream.reconnecting_why",
    StreamChannelsOne = "production.stream.channels_one",
    StreamChannelsMany = "production.stream.channels_many",
    StreamOnOf = "production.stream.on_of",
    StreamCongestedOn = "production.stream.congested_on",
    StreamConnecting = "production.stream.connecting",
    StreamStopping = "production.stream.stopping",
    StreamFailedOn = "production.stream.failed_on",
    StreamFailedOnMany = "production.stream.failed_on_many",
    StreamOnAir = "production.stream.on_air",
    StreamNoteJoin = "production.stream.note_join",
    StreamLostFramesOne = "production.stream.health.lost_one",
    StreamLostFramesMany = "production.stream.health.lost_many",
    StreamLeftOutOne = "production.stream.health.left_out_one",
    StreamLeftOutMany = "production.stream.health.left_out_many",
    StreamJumpedOne = "production.stream.health.jumped_one",
    StreamJumpedMany = "production.stream.health.jumped_many",
    StreamDriftedOne = "production.stream.health.drifted_one",
    StreamDriftedMany = "production.stream.health.drifted_many",
    // Production's panels, transport bar, studio mode and layouts (ADR-0294).
    PanelIdleNone = "production.panels.idle_none",
    PanelIdleBoth = "production.panels.idle_both",
    PanelIdleReplay = "production.panels.idle_replay",
    PanelIdleScreenshot = "production.panels.idle_screenshot",
    PanelReadoutHint = "production.panels.readout_hint",
    PanelChatHint = "production.panels.chat_hint",
    PanelLibraryHint = "production.panels.library_hint",
    PanelReplayUnwired = "production.panels.replay_unwired",
    PanelScreenshotUnwired = "production.panels.screenshot_unwired",
    PanelReplayReady = "production.panels.replay_ready",
    /// The same on the status line, with its shortcut.
    PanelReplayHint = "production.panels.replay_hint",
    /// The status line over Replay while clips are kept without a
    /// recording.
    PanelClipsOnHint = "production.panels.clips_on_hint",
    /// The same, short, for a screen reader.
    PanelClipsOn = "production.panels.clips_on",
    /// The switch of the clips, in the bar.
    PanelClips = "production.panels.clips",
    /// The switch's accessible name.
    PanelClipsName = "production.panels.clips_name",
    /// What turning it on does.
    PanelClipsTurnOn = "production.panels.clips_turn_on",
    /// What turning it off does.
    PanelClipsTurnOff = "production.panels.clips_turn_off",
    /// The switch could not be saved.
    PanelClipsNotSaved = "production.panels.clips_not_saved",
    /// The switch in the menu: clips are kept ready.
    PanelClipsAreOn = "production.panels.clips_are_on",
    /// The switch in the menu: they are not.
    PanelClipsAreOff = "production.panels.clips_are_off",
    /// The menu of the icon in the notification area: shows the window.
    AreaOpen = "notification_area.open",
    /// It: saves a clip.
    AreaSaveClip = "notification_area.save_clip",
    /// It: keeps clips ready, ticked while it does.
    AreaKeepClips = "notification_area.keep_clips",
    /// It: ends Open Record.
    AreaQuit = "notification_area.quit",
    /// Asked when Open Record is closed while something records or streams.
    QuitAskTitle = "quit.ask.title",
    /// It: what closing would do.
    QuitAskBody = "quit.ask.body",
    /// It: the answer that ends nothing.
    QuitAskKeep = "quit.ask.keep",
    /// It: the answer that ends everything.
    QuitAskEnd = "quit.ask.end",
    /// The menu of the clips' length: its name and heading.
    PanelClipLength = "production.panels.clip_length",
    /// A length under a minute, or not in whole minutes: `{n}` seconds.
    PanelClipSeconds = "production.panels.clip_seconds",
    /// A length of `{n}` whole minutes.
    PanelClipMinutes = "production.panels.clip_minutes",
    /// The most memory a length may take: `{size}` MB.
    PanelClipMemory = "production.panels.clip_memory",
    /// The entry that opens Settings > Recording.
    PanelClipMore = "production.panels.clip_more",
    /// The length was saved: `{length}`.
    PanelClipLengthKept = "production.panels.clip_length_kept",
    /// The length could not be saved.
    PanelClipLengthNotKept = "production.panels.clip_length_not_kept",
    /// The notice over the game: a clip was saved.
    PanelClipSaved = "production.panels.clip_saved",
    /// The notice over the game: it was not.
    PanelClipNotSaved = "production.panels.clip_not_saved",
    /// Clips are on but cannot be kept: `{reason}`.
    PanelClipsWaiting = "production.panels.clips_waiting",
    PanelScreenshotReady = "production.panels.screenshot_ready",
    PanelReplaySaving = "production.panels.replay_saving",
    PanelScreenshotSaving = "production.panels.screenshot_saving",
    PanelCameraStart = "production.panels.camera_start",
    PanelCameraInstalling = "production.panels.camera_installing",
    PanelShowInFolder = "production.panels.show_in_folder",
    PanelSettings = "production.panels.settings",
    PanelShowRecording = "production.panels.show_recording",
    PanelShowSaved = "production.panels.show_saved",
    PanelOpenSettings = "production.panels.open_settings",
    PanelSavedMissing = "production.panels.saved_missing",
    PanelReplaySaved = "production.panels.replay_saved",
    PanelScreenshotSaved = "production.panels.screenshot_saved",
    PanelReplayFailed = "production.panels.replay_failed",
    PanelScreenshotFailed = "production.panels.screenshot_failed",
    PanelStarting = "production.panels.starting",
    PanelCameraStarting = "production.panels.camera_starting",
    PanelStopping = "production.panels.stopping",
    PanelCameraStopping = "production.panels.camera_stopping",
    PanelInstalling = "production.panels.installing",
    PanelCamera = "production.panels.camera",
    PanelCameraChecking = "production.panels.camera_checking",
    PanelCameraOn = "production.panels.camera_on",
    PanelCameraStop = "production.panels.camera_stop",
    PanelReplayBody = "production.panels.replay_body",
    PanelCameraNotStarted = "production.panels.camera_not_started",
    PanelCameraNotStopped = "production.panels.camera_not_stopped",
    PanelCameraNoPicture = "production.panels.camera_no_picture",
    PanelRetryAll = "production.panels.retry_all",
    PanelReplay = "production.panels.replay",
    PanelScreenshot = "production.panels.screenshot",
    PanelLibraryName = "production.panels.library_name",
    PanelLibrary = "production.panels.library",
    PanelChat = "production.panels.chat",
    PanelSetupTitle = "production.panels.setup_title",
    PanelSetupPermission = "production.panels.setup_permission",
    PanelSetupNoComponent = "production.panels.setup_no_component",
    PanelSetupNameHelp = "production.panels.setup_name_help",
    PanelSetupName = "production.panels.setup_name",
    PanelInstall = "production.panels.install",
    PanelCancel = "production.panels.cancel",
    PanelRetry = "production.panels.retry",
    PanelRetrying = "production.panels.retrying",
    PanelChannelsUnread = "production.panels.channels_unread",
    PanelSwitchNotSaved = "production.panels.switch_not_saved",
    /// The switch of a channel is saved, and the running stream did not
    /// take it: `{error}` is a sentence.
    PanelSwitchNotFollowed = "production.panels.switch_not_followed",
    /// A Retry the running stream refused: `{error}` is a sentence.
    PanelNotRetried = "production.panels.not_retried",
    /// A destination removed while live that the stream still goes to:
    /// `{error}` is a sentence.
    DestRemovedNotFollowed = "settings.destinations.removed_not_followed",
    /// A destination added in Settings while a stream runs.
    DestJoinsNextStream = "settings.destinations.joins_next_stream",
    /// A destination edited in Settings while the stream reaches it.
    DestEditedOnAir = "settings.destinations.edited_on_air",
    PanelChannelsOn = "production.panels.channels_on",
    PanelChannels = "production.panels.channels",
    PanelManageName = "production.panels.manage_name",
    PanelManage = "production.panels.manage",
    PanelLoadingChannels = "production.panels.loading_channels",
    PanelChannelsNote = "production.panels.channels_note",
    PanelNoChannels = "production.panels.no_channels",
    PanelNoChannelsBody = "production.panels.no_channels_body",
    PanelAddDestination = "production.panels.add_destination",
    PanelSaving = "production.panels.saving",
    PanelRecordings = "production.panels.recordings",
    PanelCloseRecordings = "production.panels.close_recordings",
    PanelGpu = "production.panels.gpu",
    PanelGpuDrawing = "production.panels.gpu_drawing",
    PanelGpuCopy = "production.panels.gpu_copy",
    PanelGpuEncoder = "production.panels.gpu_encoder",
    PanelGpuDecoder = "production.panels.gpu_decoder",
    PanelMemoryReserved = "production.panels.memory_reserved",
    PanelVideoMemory = "production.panels.video_memory",
    PanelSystem = "production.panels.system",
    PanelMemoryInUse = "production.panels.memory_in_use",
    PanelUpdated = "production.panels.updated",
    PanelPerformance = "production.panels.performance",
    PanelClosePerformance = "production.panels.close_performance",
    PanelUnderMib = "production.panels.under_mib",
    PanelMib = "production.panels.mib",
    PanelGibTenths = "production.panels.gib_tenths",
    PanelGib = "production.panels.gib",
    PanelMemoryOf = "production.panels.memory_of",
    PanelReadoutName = "production.panels.readout_name",
    PanelPreview = "production.panels.preview",
    PanelNotDrawnOne = "production.panels.not_drawn_one",
    PanelNotDrawnMany = "production.panels.not_drawn_many",
    PanelPcCanvas = "production.panels.pc_canvas",
    PanelMobileCanvas = "production.panels.mobile_canvas",
    PanelBothCanvases = "production.panels.both_canvases",
    /// What the stage says with nothing selected, and with the item `{name}`
    /// selected on `{canvas}`: a source, a group, one that is locked, or
    /// `{count}` of them.
    PanelHintPick = "production.panels.hint_pick",
    PanelHintPickShort = "production.panels.hint_pick_short",
    PanelHintOne = "production.panels.hint_one",
    PanelHintGroup = "production.panels.hint_group",
    PanelHintLocked = "production.panels.hint_locked",
    PanelHintSeveral = "production.panels.hint_several",
    PanelHintSeveralShort = "production.panels.hint_several_short",
    PanelNoScene = "production.panels.no_scene",
    PanelCanvasLine = "production.panels.canvas_line",
    PanelStudioMode = "production.panels.studio_mode",
    PanelStudioCanvases = "production.panels.studio_canvases",
    PanelSwap = "production.panels.swap",
    PanelTransition = "production.panels.transition",
    PanelNotDrawn = "production.panels.not_drawn",
    PanelProgram = "production.panels.program",
    PanelProgramPc = "production.panels.program_pc",
    PanelLayoutLeft = "production.panels.layout_left",
    PanelLayoutRight = "production.panels.layout_right",
    PanelPreviewOnly = "production.panels.preview_only",
    PanelLayout = "production.panels.layout",
    PanelLayoutsSaved = "production.panels.layouts_saved",
    PanelLayoutDeleteAsk = "production.panels.layout_delete_ask",
    PanelLayoutReset = "production.panels.layout_reset",
    PanelLayoutSave = "production.panels.layout_save",
    PanelLayoutReplaces = "production.panels.layout_replaces",
    PanelHideScenes = "production.panels.hide_scenes",
    PanelShowScenes = "production.panels.show_scenes",
    PanelHideChannels = "production.panels.hide_channels",
    PanelShowChannels = "production.panels.show_channels",
    PanelDockRight = "production.panels.dock_right",
    PanelDockBottom = "production.panels.dock_bottom",
    PanelDelete = "production.panels.delete",
    PanelDeleteName = "production.panels.delete_name",
    PanelKeep = "production.panels.keep",
    PanelKeepName = "production.panels.keep_name",
    PanelRename = "production.panels.rename",
    PanelRenameName = "production.panels.rename_name",
    PanelName = "production.panels.name",
    PanelLayoutName = "production.panels.layout_name",
    PanelResizeLeft = "production.panels.resize_left",
    PanelResizeRight = "production.panels.resize_right",
    PanelResizeMixer = "production.panels.resize_mixer",
    PanelNameBlank = "production.panels.name_blank",
    PanelNameTooLong = "production.panels.name_too_long",
    PanelNameControl = "production.panels.name_control",
    PanelNameTaken = "production.panels.name_taken",
    PanelNameGone = "production.panels.name_gone",
    PanelLayoutNumber = "production.panels.layout_number",
    // A channel's row in the Channels panel.
    ChannelOffline = "production.channel.offline",
    ChannelStopped = "production.channel.stopped",
    ChannelConnecting = "production.channel.connecting",
    ChannelReconnecting = "production.channel.reconnecting",
    ChannelStopping = "production.channel.stopping",
    ChannelFailed = "production.channel.failed",
    ChannelDetail = "production.channel.detail",
    ChannelUnnamed = "production.channel.unnamed",
    PlatformUnknown = "production.channel.unknown_platform",
    ChannelRetryName = "production.channel.retry_name",
    ChannelSwitchName = "production.channel.switch_name",
    // Settings > Virtual camera.
    CameraNameHelp = "settings.camera.name_help",
    CameraChecking = "settings.camera.checking",
    CameraInstalled = "settings.camera.installed",
    CameraInstalledOn = "settings.camera.installed_on",
    CameraInstallHint = "settings.camera.install_hint",
    CameraNoComponent = "settings.camera.no_component",
    CameraRemoveQuestion = "settings.camera.remove_question",
    CameraRemoved = "settings.camera.removed",
    CameraSaved = "settings.camera.saved",
    CameraRestarted = "settings.camera.restarted",
    CameraNameField = "settings.camera.name_field",
    CameraNameSection = "settings.camera.name_section",
    CameraSaving = "settings.camera.saving",
    CameraComponent = "settings.camera.component",
    CameraRemoving = "settings.camera.removing",
    CameraRemove = "settings.camera.remove",
    CameraKeep = "settings.camera.keep",
    CameraRemoveConfirm = "settings.camera.remove_confirm",
    // Settings > Video.
    VideoNotPixels = "settings.video.not_pixels",
    VideoTooSmall = "settings.video.too_small",
    VideoTooLarge = "settings.video.too_large",
    VideoOdd = "settings.video.odd",
    VideoTooManyPixels = "settings.video.too_many_pixels",
    VideoNotWide = "settings.video.not_wide",
    VideoNotTall = "settings.video.not_tall",
    VideoNotSquare = "settings.video.not_square",
    VideoNotARate = "settings.video.not_a_rate",
    VideoRateOutOfRange = "settings.video.rate_out_of_range",
    VideoRateDenominator = "settings.video.rate_denominator",
    VideoSizeHelp = "settings.video.size_help",
    VideoRateHelp = "settings.video.rate_help",
    VideoReading = "settings.video.reading",
    /// Record and Go Live draw the canvases, on this computer.
    VideoCanvasesDrawn = "settings.video.canvases_drawn",
    VideoCanvasesDrawnSmall = "settings.video.canvases_drawn_small",
    /// They do not, on this computer.
    VideoCanvasesNotDrawn = "settings.video.canvases_not_drawn",
    /// Whether they do, while this computer's encoder is not known.
    VideoUsedAtStart = "settings.video.used_at_start",
    VideoPcOnly = "settings.video.pc_only",
    VideoMobileOnly = "settings.video.mobile_only",
    VideoDual = "settings.video.dual",
    VideoCustom = "settings.video.custom",
    VideoCustomSize = "settings.video.custom_size",
    VideoSummary = "settings.video.summary",
    VideoSummaryCustom = "settings.video.summary_custom",
    VideoTooMany = "settings.video.too_many",
    VideoNoneEnabled = "settings.video.none_enabled",
    VideoEmpty = "settings.video.empty",
    VideoCanvasName = "settings.video.canvas_name",
    VideoCanvas = "settings.video.canvas",
    VideoSaved = "settings.video.saved",
    VideoNotSaved = "settings.video.not_saved",
    VideoWidthName = "settings.video.width_name",
    VideoHeightName = "settings.video.height_name",
    VideoRateName = "settings.video.rate_name",
    VideoColourChoice = "settings.video.colour_choice",
    /// The caption of a canvas's shape choice.
    VideoShapeChoice = "settings.video.shape_choice",
    /// The accessible name of a canvas's colour choice: `{name}` is the
    /// canvas.
    VideoColourName = "settings.video.colour_name",
    VideoRec709 = "settings.video.rec709",
    VideoRec709Full = "settings.video.rec709_full",
    VideoRec601 = "settings.video.rec601",
    VideoRec601Full = "settings.video.rec601_full",
    VideoCanvases = "settings.video.canvases",
    VideoAdd = "settings.video.add",
    VideoUseDefaults = "settings.video.use_defaults",
    VideoCustomCaption = "settings.video.custom_caption",
    VideoSetupCaption = "settings.video.setup_caption",
    VideoApply = "settings.video.apply",
    VideoWidth = "settings.video.width",
    VideoHeight = "settings.video.height",
    VideoRate = "settings.video.rate",
    VideoOnName = "settings.video.on_name",
    VideoRemove = "settings.video.remove",
    // Production: the Go Live and Record controls.
    GoLiveLabel = "production.go_live.label",
    GoLiveEnd = "production.go_live.end",
    GoLiveStartingLabel = "production.go_live.starting_label",
    GoLiveEndingLabel = "production.go_live.ending_label",
    GoLiveChecking = "production.go_live.checking",
    GoLiveNoChannel = "production.go_live.no_channel",
    GoLiveNoScene = "production.go_live.no_scene",
    /// The question End Live asks (ADR-0413).
    GoLiveAskTitle = "production.go_live.ask.title",
    GoLiveAskPlain = "production.go_live.ask.plain",
    /// `{left}` is how far behind the viewers are.
    GoLiveAskDelayed = "production.go_live.ask.delayed",
    /// The question while the stream plays out what it holds.
    GoLiveCutTitle = "production.go_live.cut.title",
    /// `{left}` is what the viewers did not see yet.
    GoLiveCutBody = "production.go_live.cut.body",
    GoLiveCutNow = "production.go_live.cut.now",
    GoLiveCutKeep = "production.go_live.cut.keep",
    /// The button while the stream plays out: `{left}` before it ends.
    GoLiveEndsIn = "production.go_live.ends_in",
    GoLiveCutHint = "production.go_live.cut.hint",
    GoLiveStart = "production.go_live.start",
    GoLiveStop = "production.go_live.stop",
    GoLiveStarting = "production.go_live.starting",
    GoLiveStopping = "production.go_live.stopping",
    GoLiveUploadWarning = "production.go_live.upload_warning",
    /// Channels, before Go Live on several platforms (ADR-0341): what the
    /// lines after it are about.
    GoLiveTermsTitle = "production.go_live.terms.title",
    /// `{platforms}` forbid it.
    GoLiveTermsForbidden = "production.go_live.terms.forbidden",
    /// `{platforms}` allow it under conditions.
    GoLiveTermsConditions = "production.go_live.terms.conditions",
    /// `{platforms}`: no rule was found.
    GoLiveTermsUnknown = "production.go_live.terms.unknown",
    /// Where the rules are told in full.
    GoLiveTermsMore = "production.go_live.terms.more",
    /// The notification of a channel that dropped and connects again
    /// (ADR-0206): `{reason}` is a `StreamWhy*` clause.
    NotifyDroppedOne = "notifications.stream.dropped_one",
    NotifyDroppedMany = "notifications.stream.dropped_many",
    /// The same of one channel whose name is known: `{channel}` as the user
    /// named it, with its platform.
    NotifyDroppedNamed = "notifications.stream.dropped_named",
    NotifyDroppedBody = "notifications.stream.dropped_body",
    /// The notification of a channel that gave up (ADR-0206).
    NotifyStoppedOne = "notifications.stream.stopped_one",
    NotifyStoppedMany = "notifications.stream.stopped_many",
    NotifyStoppedNamed = "notifications.stream.stopped_named",
    /// What the system shows of a saved replay while the window is not in
    /// front (ADR-0247); fixed text, as it can show on the lock screen.
    SystemNoticeReplaySaved = "notifications.system.replay_saved",
    /// Its body.
    SystemNoticeReplaySavedBody = "notifications.system.replay_saved_body",
    /// What the system shows of a replay that was not saved.
    SystemNoticeReplayFailed = "notifications.system.replay_failed",
    /// Its body.
    SystemNoticeReplayFailedBody = "notifications.system.replay_failed_body",
    /// What the system shows of a finished remux.
    SystemNoticeRemuxDone = "notifications.system.remux_done",
    /// Its body.
    SystemNoticeRemuxDoneBody = "notifications.system.remux_done_body",
    /// What the system shows of an automatic conversion that failed.
    SystemNoticeRemuxFailed = "notifications.system.remux_failed",
    /// Its body.
    SystemNoticeRemuxFailedBody = "notifications.system.remux_failed_body",
    /// What the system shows of a title not set at Go Live.
    SystemNoticeTitleNotSet = "notifications.system.title_not_set",
    /// Its body.
    SystemNoticeTitleNotSetBody = "notifications.system.title_not_set_body",
    /// The window's title of a channel whose title was not set.
    NotifyTitleNotSet = "notifications.title_not_set",
    /// The same for a channel the user left unnamed.
    NotifyTitleNotSetOn = "notifications.title_not_set_on",
    /// The window's title of a channel whose platform opened no broadcast.
    NotifyBroadcastNotOpened = "notifications.broadcast_not_opened",
    /// The same for a channel the user left unnamed.
    NotifyBroadcastNotOpenedOn = "notifications.broadcast_not_opened_on",
    /// What the system shows of it.
    SystemNoticeBroadcastNotOpened = "notifications.system.broadcast_not_opened",
    /// Its body.
    SystemNoticeBroadcastNotOpenedBody = "notifications.system.broadcast_not_opened_body",
    /// Why: no broadcast, or several, to put the title on.
    SystemNoticeTitleNoBroadcastBody = "notifications.system.title_no_broadcast_body",
    /// Why: the platform refused the title or the category.
    SystemNoticeTitleRefusedBody = "notifications.system.title_refused_body",
    /// Why: the platform did not answer, or asked to wait.
    SystemNoticeTitleUnreachableBody = "notifications.system.title_unreachable_body",
    /// What the system shows of a live channel that dropped.
    SystemNoticeChannelDropped = "notifications.system.channel_dropped",
    /// Its body.
    SystemNoticeChannelDroppedBody = "notifications.system.channel_dropped_body",
    /// What the system shows of a recording stopped for low disk space.
    SystemNoticeLowSpace = "notifications.system.low_space",
    /// Its body.
    SystemNoticeLowSpaceBody = "notifications.system.low_space_body",
    /// What the system shows of a recording that ended on its own.
    SystemNoticeRecordingEnded = "notifications.system.recording_ended",
    /// Why: its file could not be written.
    SystemNoticeRecordingWriteBody = "notifications.system.recording_write_body",
    /// Why: its disk stopped taking data while live.
    SystemNoticeRecordingStalledBody = "notifications.system.recording_stalled_body",
    /// Why: the capture or the encoder failed.
    SystemNoticeRecordingPipelineBody = "notifications.system.recording_pipeline_body",
    /// What the system shows of an input whose device is missing while the
    /// user records or streams.
    SystemNoticeInputMissing = "notifications.system.input_missing",
    /// Its body.
    SystemNoticeInputMissingBody = "notifications.system.input_missing_body",
    /// What the system shows once that device is back.
    SystemNoticeInputBack = "notifications.system.input_back",
    /// Its body.
    SystemNoticeInputBackBody = "notifications.system.input_back_body",
    /// What the system shows of a recording or a stream without any sound.
    SystemNoticeNoSound = "notifications.system.no_sound",
    /// Its body.
    SystemNoticeNoSoundBody = "notifications.system.no_sound_body",
    /// What the system shows of a recording or a stream in which nothing
    /// was heard since it started.
    SystemNoticeNothingHeard = "notifications.system.nothing_heard",
    /// Its body.
    SystemNoticeNothingHeardBody = "notifications.system.nothing_heard_body",
    /// The window's title of a missing `{input}`, and of its return.
    NotifyInputMissing = "notifications.input_missing",
    NotifyInputBack = "notifications.input_back",
    /// What is shown when the settings could not be read at startup.
    SystemNoticeSettingsAside = "notifications.system.settings_aside",
    SystemNoticeSettingsAsideBody = "notifications.system.settings_aside_body",
    /// The same of the channels.
    SystemNoticeChannelsAside = "notifications.system.channels_aside",
    SystemNoticeChannelsAsideBody = "notifications.system.channels_aside_body",
    /// The same of the audio routing.
    SystemNoticeAudioAside = "notifications.system.audio_aside",
    SystemNoticeAudioAsideBody = "notifications.system.audio_aside_body",
    /// What became of the settings at a start.
    SettingsNewsNewer = "notifications.system.settings_newer",
    SettingsNewsNewerBody = "notifications.system.settings_newer_body",
    SettingsNewsNotOpened = "notifications.system.settings_not_opened",
    SettingsNewsNotOpenedBody = "notifications.system.settings_not_opened_body",
    SettingsNewsScenes = "notifications.system.scenes_unread",
    SettingsNewsScenesBody = "notifications.system.scenes_unread_body",
    SettingsNewsImported = "notifications.system.settings_imported",
    SettingsNewsImportedBody = "notifications.system.settings_imported_body",
    SettingsNewsReset = "notifications.system.settings_reset",
    SettingsNewsResetBody = "notifications.system.settings_reset_body",
    SettingsNewsKeysLeftBody = "notifications.system.settings_keys_left_body",
    SettingsNewsUnchanged = "notifications.system.settings_unchanged",
    SettingsNewsUnreadableBody = "notifications.system.settings_unreadable_body",
    SettingsNewsPreparedNewerBody = "notifications.system.settings_prepared_newer_body",
    SettingsNewsWaitsBody = "notifications.system.settings_waits_body",
    /// What the system shows once the content the viewers of a delayed
    /// stream did not see was saved.
    SystemNoticeDelayClip = "notifications.system.delay_clip",
    /// Its body.
    SystemNoticeDelayClipBody = "notifications.system.delay_clip_body",
    /// What the system shows when it could not be saved.
    SystemNoticeDelayClipFailed = "notifications.system.delay_clip_failed",
    /// Its body.
    SystemNoticeDelayClipFailedBody = "notifications.system.delay_clip_failed_body",
    /// The clips are near their limit.
    SystemNoticeClipsNear = "notifications.system.clips_near",
    /// What the next clips do.
    SystemNoticeClipsNearBody = "notifications.system.clips_near_body",
    /// The oldest clips went to the recycle bin.
    SystemNoticeClipsRemoved = "notifications.system.clips_removed",
    /// Why and where.
    SystemNoticeClipsRemovedBody = "notifications.system.clips_removed_body",
    /// The clips are past their limit.
    SystemNoticeClipsNotRemoved = "notifications.system.clips_not_removed",
    /// Nothing could go.
    SystemNoticeClipsNotRemovedBody = "notifications.system.clips_not_removed_body",
    /// The General page's Notifications section header.
    GeneralNotifications = "settings.general.notifications",
    /// The Hotkeys page refuses `{keys}`: they open the notifications.
    HotkeyOpensNotifications = "settings.hotkeys.opens_notifications",
    /// The switch of system notifications.
    GeneralSystemNotices = "settings.general.system_notices",
    /// Its accessible name.
    GeneralSystemNoticesName = "settings.general.system_notices_name",
    /// What it does.
    GeneralSystemNoticesHelp = "settings.general.system_notices_help",
    /// Why it does nothing in this copy.
    GeneralSystemNoticesUnavailable = "settings.general.system_notices_unavailable",
    /// The switch could not be saved: `{reason}`.
    GeneralSystemNoticesNotSaved = "settings.general.system_notices_not_saved",
    /// Notifications are off in the system's own settings.
    GeneralSystemNoticesRefused = "settings.general.system_notices_refused",
    /// The button that opens the system's notification settings.
    GeneralSystemNoticesOpen = "settings.general.system_notices_open",
    RecordLabel = "production.record.label",
    RecordStopLabel = "production.record.stop_label",
    RecordStopName = "production.record.stop_name",
    RecordStartingLabel = "production.record.starting_label",
    RecordStoppingLabel = "production.record.stopping_label",
    RecordChecking = "production.record.checking",
    RecordStarting = "production.record.starting",
    RecordStopping = "production.record.stopping",
    RecordStartHint = "production.record.start_hint",
    RecordStopHint = "production.record.stop_hint",
    RecordPauseLabel = "production.record.pause_label",
    RecordResumeLabel = "production.record.resume_label",
    RecordPauseName = "production.record.pause_name",
    RecordResumeName = "production.record.resume_name",
    RecordPauseHint = "production.record.pause_hint",
    RecordResumeHint = "production.record.resume_hint",
    RecordSaved = "production.record.saved",
    /// `{file}` was saved without one of its frames.
    RecordSavedLostOne = "production.record.saved_lost_one",
    /// `{file}` was saved without `{count}` of its frames.
    RecordSavedLost = "production.record.saved_lost",
    RecordPaused = "production.record.paused",
    RecordRecordingTo = "production.record.recording_to",
    RecordSaving = "production.record.saving",
    RecordMissing = "production.record.missing",
    // Audio: what the routing views say about a change.
    RoutingPendingOne = "audio.routing.pending_one",
    RoutingPendingMany = "audio.routing.pending_many",
    /// A change that works but could not be written, for `{error}`.
    RoutingUnsaved = "audio.routing.unsaved",
    RoutingNotApplied = "audio.routing.not_applied",
    // Audio: the routing matrix.
    MatrixHint = "audio.matrix.hint",
    MatrixUnavailable = "audio.matrix.unavailable",
    MatrixReading = "audio.matrix.reading",
    MatrixReadingDetail = "audio.matrix.reading_detail",
    MatrixEmpty = "audio.matrix.empty",
    MatrixEmptyDetail = "audio.matrix.empty_detail",
    MatrixName = "audio.matrix.name",
    MatrixCorner = "audio.matrix.corner",
    MatrixCellName = "audio.matrix.cell_name",
    MatrixSaid = "audio.matrix.said",
    MatrixGainReset = "audio.matrix.gain_reset",
    MatrixGainRaise = "audio.matrix.gain_raise",
    MatrixGainLower = "audio.matrix.gain_lower",
    MatrixConnected = "audio.matrix.connected",
    MatrixConnectedMuted = "audio.matrix.connected_muted",
    MatrixNotConnected = "audio.matrix.not_connected",
    MatrixThrough = "audio.matrix.through",
    MatrixBadName = "audio.matrix.bad_name",
    MatrixTrackName = "audio.matrix.track_name",
    MatrixRenameField = "audio.matrix.rename_field",
    MatrixRenameTitle = "audio.matrix.rename_title",
    MatrixNotRenamed = "audio.matrix.not_renamed",
    MatrixHistoryFailed = "audio.matrix.history_failed",
    // Audio: the Simple and Advanced modes on the Audio page.
    RoutingModeName = "audio.mode.name",
    RoutingModeSimple = "audio.mode.simple",
    RoutingModeAdvanced = "audio.mode.advanced",
    RoutingModeSimpleCaption = "audio.mode.simple_caption",
    RoutingModeAdvancedCaption = "audio.mode.advanced_caption",
    RoutingModeNotSaved = "audio.mode.not_saved",
    SimpleMicrophones = "audio.simple.microphones",
    SimpleDesktopAudio = "audio.simple.desktop_audio",
    SimpleApplications = "audio.simple.applications",
    SimpleSourceGone = "audio.simple.source_gone",
    SimpleUnavailable = "audio.simple.unavailable",
    SimpleReadingDetail = "audio.simple.reading_detail",
    SimpleEmpty = "audio.simple.empty",
    SimpleEmptyDetail = "audio.simple.empty_detail",
    SimpleHiddenOne = "audio.simple.hidden_one",
    SimpleHiddenMany = "audio.simple.hidden_many",
    SimpleVolumeName = "audio.simple.volume_name",
    SimpleMuteName = "audio.simple.mute_name",
    SimpleMuted = "audio.simple.muted",
    SimpleMute = "audio.simple.mute",
    SimpleThroughName = "audio.simple.through_name",
    SimpleVia = "audio.simple.via",
    // Audio: the mixer's dock, strips, sends and colours.
    MixerTitle = "audio.mixer.title",
    MixerDockRightName = "audio.mixer.dock_right_name",
    MixerDockBelowName = "audio.mixer.dock_below_name",
    MixerShowName = "audio.mixer.show_name",
    MixerHideName = "audio.mixer.hide_name",
    MixerViewName = "audio.mixer.view_name",
    MixerTabStrips = "audio.mixer.tab_strips",
    MixerTabStripsName = "audio.mixer.tab_strips_name",
    MixerTabPatchbay = "audio.mixer.tab_patchbay",
    MixerTabPatchbayName = "audio.mixer.tab_patchbay_name",
    MixerUnavailable = "audio.mixer.unavailable",
    MixerEmpty = "audio.mixer.empty",
    MixerEmptyDetail = "audio.mixer.empty_detail",
    MixerNotApplied = "audio.mixer.not_applied",
    MixerTrimNotApplied = "audio.mixer.trim_not_applied",
    MixerHistoryFailed = "audio.mixer.history_failed",
    StripLabelName = "audio.strip.label_name",
    StripFaderName = "audio.strip.fader_name",
    StripSoloName = "audio.strip.solo_name",
    StripClipName = "audio.strip.clip_name",
    StripEffectsName = "audio.strip.effects_name",
    StripPanName = "audio.strip.pan_name",
    StripTrimName = "audio.strip.trim_name",
    PanCentreShort = "audio.pan.centre_short",
    PanLeftShort = "audio.pan.left_short",
    PanRightShort = "audio.pan.right_short",
    PanCentre = "audio.pan.centre",
    PanLeft = "audio.pan.left",
    PanRight = "audio.pan.right",
    /// `{input}` records what the monitor plays.
    MonitorRecorded = "audio.monitor.recorded",
    MonitorFeedback = "audio.monitor.feedback",
    MonitorOff = "audio.monitor.off",
    MonitorOnly = "audio.monitor.only",
    MonitorAndOutput = "audio.monitor.and_output",
    MonitorNotChanged = "audio.monitor.not_changed",
    MonitorMenuName = "audio.monitor.menu_name",
    /// The switch of a source not listened to.
    ListenTo = "audio.listen.to",
    /// The switch of a source listened to.
    ListenToStop = "audio.listen.to_stop",
    /// The line that says who is heard, when nobody is.
    ListenOff = "audio.listen.off",
    /// Who is heard and where: `{names}` on `{device}`.
    ListenWho = "audio.listen.who",
    ListenWhere = "audio.listen.where",
    ListenGoneShort = "audio.listen.gone_short",
    /// What is listened to is muted on its strip.
    ListenMuted = "audio.listen.muted",
    /// The listening device is unplugged.
    ListenGone = "audio.listen.gone",
    /// More names than the line has room for.
    ListenMore = "audio.listen.more",
    /// Several devices play what is listened to.
    ListenDevices = "audio.listen.devices",
    ListenStop = "audio.listen.stop",
    /// The same where there is little room.
    ListenStopShort = "audio.listen.stop_short",
    ListenStopName = "audio.listen.stop_name",
    /// The menu of the listening devices.
    ListenMenu = "audio.listen.menu",
    /// The line that says who is heard, a button: `{state}`.
    ListenMenuName = "audio.listen.menu_name",
    /// What the menu says while nothing is listened to.
    ListenHelp = "audio.listen.help",
    ListenAll = "audio.listen.all_devices",
    /// The title of the three ways to listen.
    ListenChoices = "audio.listen.choices",
    /// A bus or a track that is heard, for a screen reader.
    ListenHeardName = "audio.listen.heard_name",
    /// The device of a strip, a button: `{device}`.
    StripDevice = "audio.strip.device",
    /// The same, unplugged.
    StripDeviceGone = "audio.strip.device_gone",
    /// The same for a program that is closed.
    StripAppGone = "audio.strip.app_gone",
    StripDeviceMenu = "audio.strip.device_menu",
    /// What a device menu says while it lists them.
    StripDeviceReading = "audio.strip.device_reading",
    /// What a source takes its sound from.
    StripCaptures = "audio.strip.captures",
    /// What an output or the listening plays on.
    StripPlays = "audio.strip.plays",
    /// An output that plays on nothing.
    StripNoDevice = "audio.strip.no_device",
    /// The default microphone, short.
    StripDefaultMic = "audio.strip.default_mic",
    /// The sound of the computer, short.
    StripDefaultSound = "audio.strip.default_sound",
    /// The default playback device, short.
    StripDefaultOutput = "audio.strip.default_output",
    StripRemoveSource = "audio.strip.remove_source",
    StripRemoveOutput = "audio.strip.remove_output",
    StripDeviceNotChanged = "audio.strip.device_not_changed",
    MixerAddSource = "audio.mixer.add_source",
    MixerAddSourceName = "audio.mixer.add_source_name",
    MixerAddApplications = "audio.mixer.add_applications",
    MixerAddDevices = "audio.mixer.add_devices",
    MixerAddPlugins = "audio.mixer.add_plugins",
    MixerAddMore = "audio.mixer.add_more",
    SendLevelName = "audio.send.level_name",
    SendTapName = "audio.send.tap_name",
    SendTapEffectsName = "audio.send.tap_effects_name",
    SendPreEffects = "audio.send.pre_effects",
    SendMuteName = "audio.send.mute_name",
    SendPre = "audio.send.pre",
    SendPost = "audio.send.post",
    SendGone = "audio.send.gone",
    SendNotApplied = "audio.send.not_applied",
    ColourSection = "audio.colour.section",
    ColourBlue = "audio.colour.blue",
    ColourGreen = "audio.colour.green",
    ColourAmber = "audio.colour.amber",
    ColourRed = "audio.colour.red",
    ColourViolet = "audio.colour.violet",
    ColourCyan = "audio.colour.cyan",
    ColourSilver = "audio.colour.silver",
    ColourNone = "audio.colour.none",
    LabelBadName = "audio.label.bad_name",
    LabelFieldName = "audio.label.field_name",
    LabelNotChanged = "audio.label.not_changed",
    LabelMenuName = "audio.label.menu_name",
    LabelRename = "audio.label.rename",
    // Audio: the patchbay's menus, fields and link labels.
    /// The nodes whose compressor listens to a sidechain input.
    PatchKeySection = "audio.patchbay.key",
    /// A sidechain input that no compressor listens to.
    PatchKeyNothing = "audio.patchbay.key_nothing",
    /// No node has a compressor to key.
    PatchKeyNoCompressor = "audio.patchbay.key_no_compressor",
    /// The device a device output plays on.
    PatchPlaysOn = "audio.patchbay.plays_on",
    /// A device output that plays nowhere.
    PatchPlaysNowhere = "audio.patchbay.plays_nowhere",
    /// Where the playback devices go while they cannot be shown.
    PatchPlaysDevices = "audio.patchbay.plays_devices",
    PatchCurrent = "audio.patchbay.current",
    PatchAddNode = "audio.patchbay.add_node",
    PatchPaste = "audio.patchbay.paste",
    PatchNothingCopied = "audio.patchbay.nothing_copied",
    PatchFit = "audio.patchbay.fit",
    PatchNothingToFit = "audio.patchbay.nothing_to_fit",
    PatchUnmute = "audio.patchbay.unmute",
    PatchNoFader = "audio.patchbay.no_fader",
    PatchGroup = "audio.patchbay.group",
    PatchGroupNodes = "audio.patchbay.group_nodes",
    PatchRemove = "audio.patchbay.remove",
    PatchRemoveNodes = "audio.patchbay.remove_nodes",
    PatchArrange = "audio.patchbay.arrange",
    PatchSelectBoxes = "audio.patchbay.select_boxes",
    PatchAlignLeft = "audio.patchbay.align_left",
    PatchAlignRight = "audio.patchbay.align_right",
    PatchAlignTop = "audio.patchbay.align_top",
    PatchAlignBottom = "audio.patchbay.align_bottom",
    PatchAlignCentresX = "audio.patchbay.align_centres_x",
    PatchAlignCentresY = "audio.patchbay.align_centres_y",
    PatchDistributeX = "audio.patchbay.distribute_x",
    PatchDistributeY = "audio.patchbay.distribute_y",
    PatchExpand = "audio.patchbay.expand",
    PatchCollapse = "audio.patchbay.collapse",
    PatchUngroup = "audio.patchbay.ungroup",
    PatchMakePre = "audio.patchbay.make_pre",
    PatchMakePreMany = "audio.patchbay.make_pre_many",
    PatchMakePreEffects = "audio.patchbay.make_pre_effects",
    PatchMakePreEffectsMany = "audio.patchbay.make_pre_effects_many",
    PatchTapTaken = "audio.patchbay.tap_taken",
    PatchDuplicate = "audio.patchbay.duplicate",
    PatchDuplicateLinks = "audio.patchbay.duplicate_links",
    PatchEveryTapRead = "audio.patchbay.every_tap_read",
    PatchCopyPreEffects = "audio.patchbay.copy_pre_effects",
    PatchCopyPre = "audio.patchbay.copy_pre",
    PatchCopyPost = "audio.patchbay.copy_post",
    PatchCopies = "audio.patchbay.copies",
    PatchMakePost = "audio.patchbay.make_post",
    PatchMakePostMany = "audio.patchbay.make_post_many",
    PatchMuteLinks = "audio.patchbay.mute_links",
    PatchUnmuteLinks = "audio.patchbay.unmute_links",
    PatchRemoveLinks = "audio.patchbay.remove_links",
    PatchResetGain = "audio.patchbay.reset_gain",
    PatchAtUnity = "audio.patchbay.at_unity",
    PatchNodeActions = "audio.patchbay.node_actions",
    PatchGroupActions = "audio.patchbay.group_actions",
    PatchLinkActions = "audio.patchbay.link_actions",
    PatchActions = "audio.patchbay.actions",
    PatchFind = "audio.patchbay.find",
    /// The patchbay's button that finds a box.
    PatchFindTip = "audio.patchbay.find_tip",
    /// The patchbay's button that adds a box.
    PatchAddTip = "audio.patchbay.add_tip",
    /// The patchbay's button that places the boxes in columns.
    PatchTidyTip = "audio.patchbay.tidy_tip",
    /// The patchbay's button that shows the whole graph.
    PatchFitTip = "audio.patchbay.fit_tip",
    PatchZoomIn = "audio.patchbay.zoom_in",
    PatchZoomOut = "audio.patchbay.zoom_out",
    /// The zoom shown, a button that goes back to 100%, for a screen reader.
    PatchZoomReset = "audio.patchbay.zoom_reset",
    /// What the patchbay says while nothing is pointed at.
    PatchHelp = "audio.patchbay.help",
    /// While a link is drawn from a box and no target is chosen.
    PatchLinking = "audio.patchbay.linking",
    /// What a click or Enter does.
    PatchWillConnect = "audio.patchbay.will_connect",
    /// What a click or Enter does.
    PatchWillDisconnect = "audio.patchbay.will_disconnect",
    /// A box without a link that carries sound.
    PatchUnconnected = "audio.patchbay.unconnected",
    /// What a box is: a source.
    PatchKindSource = "audio.patchbay.kind.source",
    /// What a box is: a mix of several sounds.
    PatchKindMix = "audio.patchbay.kind.mix",
    /// What a box is: what the user hears.
    PatchKindListening = "audio.patchbay.kind.listening",
    /// What a box is: a mix played on a device.
    PatchKindOutput = "audio.patchbay.kind.output",
    /// What a box is: a track.
    PatchKindTrack = "audio.patchbay.kind.track",
    /// What a box is: a processor.
    PatchKindEffect = "audio.patchbay.kind.effect",
    /// What a box is: a collapsed group.
    PatchKindGroup = "audio.patchbay.kind.group",
    /// The kind of a box whose sound is muted.
    PatchKindMuted = "audio.patchbay.kind.muted",
    /// The box of the recording, where tracks end.
    PatchSinkRecording = "audio.patchbay.sink.recording",
    /// What a box is: a stream channel.
    PatchKindChannel = "audio.patchbay.kind.channel",
    /// What a box is: a channel whose mix is made in the settings.
    PatchKindChannelOwn = "audio.patchbay.kind.channel_own",
    /// What the recording box is, with one track wired.
    PatchKindRecordingOne = "audio.patchbay.kind.recording_one",
    /// What the recording box is, with several tracks wired.
    PatchKindRecordingMany = "audio.patchbay.kind.recording_many",
    /// What a click or Enter does on a channel that carries another sound.
    PatchWillReplace = "audio.patchbay.will_replace",
    /// The section of the wires in the menu of a recording or channel box.
    PatchSinkWires = "audio.patchbay.sink.wires",
    /// A recording or channel box without a wire.
    PatchSinkNoWire = "audio.patchbay.sink.no_wire",
    /// The menu entry that takes a wire away.
    PatchUnwire = "audio.patchbay.unwire",
    /// The name of the menu of a recording or channel box.
    PatchSinkActions = "audio.patchbay.sink_actions",
    PatchAdd = "audio.patchbay.add",
    PatchGroupName = "audio.patchbay.group_name",
    PatchNodeName = "audio.patchbay.node_name",
    PatchRenameGroup = "audio.patchbay.rename_group",
    PatchRenameNode = "audio.patchbay.rename_node",
    PatchNoMatch = "audio.patchbay.no_match",
    PatchOneMatch = "audio.patchbay.one_match",
    PatchMatches = "audio.patchbay.matches",
    PatchNothingToAdd = "audio.patchbay.nothing_to_add",
    PatchPreGain = "audio.patchbay.pre_gain",
    PatchPreEffectsGain = "audio.patchbay.pre_effects_gain",
    PatchSilent = "audio.patchbay.silent",
    // The mixer's effect editor and its presets (ADR-0294).
    FxEq = "mixer.effects.eq",
    FxCompressor = "mixer.effects.compressor",
    FxLimiter = "mixer.effects.limiter",
    FxGate = "mixer.effects.gate",
    FxExpander = "mixer.effects.expander",
    FxDelay = "mixer.effects.delay",
    FxReverb = "mixer.effects.reverb",
    FxDenoise = "mixer.effects.denoise",
    /// Under an effect a plugin makes: it runs, and adds 20 ms.
    FxPluginRunning = "mixer.effects.plugin_running",
    /// Its plugin is starting.
    FxPluginStarting = "mixer.effects.plugin_starting",
    /// Its plugin is off.
    FxPluginOff = "mixer.effects.plugin_off",
    /// Its plugin stopped by a fault.
    FxPluginStopped = "mixer.effects.plugin_stopped",
    /// No installed plugin makes it.
    FxPluginMissing = "mixer.effects.plugin_missing",
    /// How many pieces of sound, `{count}`, came back too late.
    FxPluginLate = "mixer.effects.plugin_late",
    FxFrequency = "mixer.effects.frequency",
    FxQ = "mixer.effects.q",
    FxGain = "mixer.effects.gain",
    FxThreshold = "mixer.effects.threshold",
    FxRatio = "mixer.effects.ratio",
    FxKnee = "mixer.effects.knee",
    FxAttack = "mixer.effects.attack",
    FxRelease = "mixer.effects.release",
    FxMakeup = "mixer.effects.makeup",
    FxLookahead = "mixer.effects.lookahead",
    FxCeiling = "mixer.effects.ceiling",
    FxHysteresis = "mixer.effects.hysteresis",
    FxRange = "mixer.effects.range",
    FxHold = "mixer.effects.hold",
    FxLongestTime = "mixer.effects.longest_time",
    FxTime = "mixer.effects.time",
    FxFeedback = "mixer.effects.feedback",
    FxMix = "mixer.effects.mix",
    FxRoomSize = "mixer.effects.room_size",
    FxDamping = "mixer.effects.damping",
    FxReduction = "mixer.effects.reduction",
    FxSensitivity = "mixer.effects.sensitivity",
    FxBandName = "mixer.effects.band_name",
    FxBandSpoken = "mixer.effects.band_spoken",
    FxSpoken = "mixer.effects.spoken",
    FxBypassName = "mixer.effects.bypass_name",
    FxMixName = "mixer.effects.mix_name",
    FxEarlierName = "mixer.effects.earlier_name",
    FxLaterName = "mixer.effects.later_name",
    FxRemoveName = "mixer.effects.remove_name",
    FxLowPass = "mixer.effects.low_pass",
    FxHighPass = "mixer.effects.high_pass",
    FxLowShelf = "mixer.effects.low_shelf",
    FxHighShelf = "mixer.effects.high_shelf",
    FxBell = "mixer.effects.bell",
    FxBandResponse = "mixer.effects.band_response",
    FxOff = "mixer.effects.off",
    FxOption = "mixer.effects.option",
    FxBand = "mixer.effects.band",
    FxDetector = "mixer.effects.detector",
    FxDetectorOf = "mixer.effects.detector_of",
    FxPeak = "mixer.effects.peak",
    FxRms = "mixer.effects.rms",
    FxMode = "mixer.effects.mode",
    FxModeOf = "mixer.effects.mode_of",
    FxApplyPreset = "mixer.effects.apply_preset",
    FxRenamePreset = "mixer.effects.rename_preset",
    FxExportPreset = "mixer.effects.export_preset",
    FxDeletePreset = "mixer.effects.delete_preset",
    FxDeletePresetAgain = "mixer.effects.delete_preset_again",
    FxApplyFactory = "mixer.effects.apply_factory",
    FxVoice = "mixer.effects.voice",
    FxVoiceNoisy = "mixer.effects.voice_noisy",
    FxEvenLevels = "mixer.effects.even_levels",
    FxNoClipping = "mixer.effects.no_clipping",
    FxNoPresets = "mixer.effects.no_presets",
    FxBadName = "mixer.effects.bad_name",
    FxHeading = "mixer.effects.heading",
    FxNone = "mixer.effects.none",
    FxPresetName = "mixer.effects.preset_name",
    FxBypass = "mixer.effects.bypass",
    FxUp = "mixer.effects.up",
    FxDown = "mixer.effects.down",
    FxRemove = "mixer.effects.remove",
    FxWetDry = "mixer.effects.wet_dry",
    FxAddFull = "mixer.effects.add_full",
    FxAddName = "mixer.effects.add_name",
    FxAdd = "mixer.effects.add",
    FxPresetsName = "mixer.effects.presets_name",
    FxPresets = "mixer.effects.presets",
    FxCloseName = "mixer.effects.close_name",
    FxClose = "mixer.effects.close",
    FxSaveFirst = "mixer.effects.save_first",
    FxSaveName = "mixer.effects.save_name",
    FxSaveAs = "mixer.effects.save_as",
    FxImportName = "mixer.effects.import_name",
    FxImport = "mixer.effects.import",
    FxRenameField = "mixer.effects.rename_field",
    FxSaveField = "mixer.effects.save_field",
    FxRename = "mixer.effects.rename",
    FxSave = "mixer.effects.save",
    FxKeepName = "mixer.effects.keep_name",
    FxCancelNew = "mixer.effects.cancel_new",
    FxCancel = "mixer.effects.cancel",
    FxApply = "mixer.effects.apply",
    FxExport = "mixer.effects.export",
    FxConfirmDelete = "mixer.effects.confirm_delete",
    FxDelete = "mixer.effects.delete",
    FxReading = "mixer.effects.reading",
    FxBuiltIn = "mixer.effects.built_in",
    FxNotApplied = "mixer.effects.not_applied",
    FxPresetNotApplied = "mixer.effects.preset_not_applied",
    FxPresetNotSaved = "mixer.effects.preset_not_saved",
    FxPresetNotDeleted = "mixer.effects.preset_not_deleted",
    FxPresetNotRenamed = "mixer.effects.preset_not_renamed",
    FxPresetNotImported = "mixer.effects.preset_not_imported",
    FxPresetField = "mixer.effects.preset_field",
    FxFileName = "mixer.effects.file_name",
    FxImportPrompt = "mixer.effects.import_prompt",
    FxNoDialog = "mixer.effects.no_dialog",
    FxFileNotImported = "mixer.effects.file_not_imported",
    FxFileNotExported = "mixer.effects.file_not_exported",
    // Settings search (ADR-0208).
    /// The search field's placeholder and accessible name.
    SearchField = "settings.search.field",
    /// The accessible name of the list of results.
    SearchResults = "settings.search.results",
    /// Nothing matches `{query}`.
    SearchNone = "settings.search.none",
    /// The keys of the results, under them.
    SearchKeys = "settings.search.keys",
    /// Keywords of the Appearance page's Theme section.
    SearchWordsTheme = "settings.search.words.theme",
    /// Keywords of the Glass section.
    SearchWordsGlass = "settings.search.words.glass",
    /// Keywords of the Display section.
    SearchWordsDisplay = "settings.search.words.display",
    /// Keywords of Window opacity.
    SearchWordsOpacity = "settings.search.words.opacity",
    /// Keywords of Background blur.
    SearchWordsBlur = "settings.search.words.blur",
    /// Keywords of Blur material.
    SearchWordsMaterial = "settings.search.words.material",
    /// Keywords of Ambient light.
    SearchWordsLight = "settings.search.words.light",
    /// Keywords of Glow.
    SearchWordsGlow = "settings.search.words.glow",
    /// Keywords of Opaque mode.
    SearchWordsOpaque = "settings.search.words.opaque",
    /// Keywords of Opaque canvases.
    SearchWordsOpaqueCanvases = "settings.search.words.opaque_canvases",
    /// Keywords of Pointer light.
    SearchWordsPointer = "settings.search.words.pointer",
    /// Keywords of Interface scale.
    SearchWordsScale = "settings.search.words.scale",
    /// Keywords of Motion.
    SearchWordsMotion = "settings.search.words.motion",
    /// Keywords of Preview quality.
    SearchWordsPreviewQuality = "settings.search.words.preview_quality",
    /// Keywords of Layout.
    SearchWordsLayout = "settings.search.words.layout",
    /// Keywords of the Recording page's Canvases and tracks section.
    SearchWordsSelection = "settings.search.words.selection",
    /// Keywords of the Recording page's Saved clips section.
    SearchWordsClips = "settings.search.words.clips",
    /// Keywords of the Output page's Video encoder section.
    SearchWordsEncoder = "settings.search.words.encoder",
    /// Words that find the audio sources.
    SearchWordsSources = "settings.search.words.sources",
    /// Keywords of the Advanced page's System section.
    SearchWordsSystem = "settings.search.words.system",
    /// Keywords of the Advanced page's section about other programs.
    SearchWordsOther = "settings.search.words.other_programs",
    /// Keywords of the General page's Notifications section.
    SearchWordsNotifications = "settings.search.words.notifications",
    /// Keywords of the Hotkeys page's switches that let a shortcut work
    /// while Open Record is in the background.
    SearchWordsBackground = "settings.search.words.background",
    // The recovery notice and report (ADR-0207).
    RecoveryRefused = "recovery.refused",
    RecoveryScanFailed = "recovery.scan_failed",
    RecoveryDoneCopies = "recovery.done_copies",
    RecoveryDoneKept = "recovery.done_kept",
    RecoveryDoneDismissed = "recovery.done_dismissed",
    RecoveryNeedsOne = "recovery.needs_one",
    RecoveryNeedsMany = "recovery.needs_many",
    RecoveryReview = "recovery.review",
    RecoveryReviewName = "recovery.review_name",
    RecoveryChecking = "recovery.checking",
    RecoveryCheckAgain = "recovery.check_again",
    RecoveryRescanName = "recovery.rescan_name",
    RecoveryHide = "recovery.hide",
    RecoveryHideName = "recovery.hide_name",
    RecoveryTitle = "recovery.title",
    RecoveryNothingLeft = "recovery.nothing_left",
    RecoveryToReview = "recovery.to_review",
    RecoveryExplain = "recovery.explain",
    RecoveryOneStep = "recovery.one_step",
    RecoveryFoundWhole = "recovery.found_whole",
    RecoveryFoundRecoverable = "recovery.found_recoverable",
    RecoveryFoundUnrecoverable = "recovery.found_unrecoverable",
    RecoveryFoundNewer = "recovery.found_newer",
    RecoveryFoundUnreadable = "recovery.found_unreadable",
    RecoveryRepairingConfirmed = "recovery.repairing_confirmed",
    RecoveryRepairingComplete = "recovery.repairing_complete",
    RecoveryRepairFailed = "recovery.repair_failed",
    RecoveryRemovingOriginal = "recovery.removing_original",
    RecoveryRemoveFailed = "recovery.remove_failed",
    RecoveryRemoved = "recovery.removed",
    RecoveryKeepingCheck = "recovery.keeping_check",
    RecoveryKeepFailed = "recovery.keep_failed",
    RecoveryKept = "recovery.kept",
    RecoveryDismissingNote = "recovery.dismissing_note",
    RecoveryDismissFailed = "recovery.dismiss_failed",
    RecoveryDismissed = "recovery.dismissed",
    RecoveryRepairedWhole = "recovery.repaired_whole",
    RecoveryRepairedPartial = "recovery.repaired_partial",
    RecoveryCutEnd = "recovery.cut_end",
    RecoveryAtLeastEnd = "recovery.at_least_end",
    RecoveryRepair = "recovery.repair",
    RecoveryTryAgain = "recovery.try_again",
    RecoveryRepairing = "recovery.repairing",
    RecoveryRemoving = "recovery.removing",
    RecoveryKeeping = "recovery.keeping",
    RecoveryDismissing = "recovery.dismissing",
    RecoveryActionName = "recovery.action_name",
    RecoveryRemoveOriginalAsk = "recovery.remove_original_ask",
    RecoveryRemoveOriginalName = "recovery.remove_original_name",
    RecoveryKeepAsIs = "recovery.keep_as_is",
    RecoveryKeepAsIsName = "recovery.keep_as_is_name",
    RecoveryCopyConfirmed = "recovery.copy_confirmed",
    RecoveryCopyConfirmedName = "recovery.copy_confirmed_name",
    RecoveryDismissAsk = "recovery.dismiss_ask",
    RecoveryDismissName = "recovery.dismiss_name",
    RecoveryRemoveQuestionWhole = "recovery.remove_question_whole",
    RecoveryRemoveQuestionPartial = "recovery.remove_question_partial",
    RecoveryDismissQuestion = "recovery.dismiss_question",
    RecoveryDismissUnreadQuestion = "recovery.dismiss_unread_question",
    RecoveryKeep = "recovery.keep",
    RecoveryKeepListed = "recovery.keep_listed",
    RecoveryRemoveOriginal = "recovery.remove_original",
    RecoveryDismiss = "recovery.dismiss",
    // Panels in windows of their own (ADR-0315).
    /// The scenes and sources rail.
    PanelWindowScenes = "production.panel_windows.scenes",
    /// The title of the window of `{panel}`, as the system shows it.
    PanelWindowTitle = "production.panel_windows.title",
    /// The tooltip of the button that opens a panel's window.
    PanelWindowOpen = "production.panel_windows.open",
    /// That button's name for the `{panel}`.
    PanelWindowOpenName = "production.panel_windows.open_name",
    /// The button that brings a panel back.
    PanelWindowReturn = "production.panel_windows.return",
    /// In the right rail while the channels are in their window.
    PanelWindowChannelsAway = "production.panel_windows.channels_away",
    /// Over a chat whose window opened with the app.
    PanelWindowChatWaits = "production.panel_windows.chat_waits",
    /// The button that joins the chats then.
    PanelWindowChatJoin = "production.panel_windows.chat_join",
    /// The window of `{panel}` could not be opened.
    PanelWindowNotOpened = "production.panel_windows.not_opened",
    /// Where the windows are could not be saved, for `{reason}`.
    PanelWindowNotSaved = "production.panel_windows.not_saved",
    // The recordings library (ADR-0207).
    LibraryUnavailable = "library.unavailable",
    LibraryReading = "library.reading",
    LibraryNoFolder = "library.no_folder",
    LibraryNoFolderYet = "library.no_folder_yet",
    LibraryEmpty = "library.empty",
    LibraryConvertUnavailable = "library.convert_unavailable",
    LibraryDeleteUnavailable = "library.delete_unavailable",
    LibraryDeleteRecording = "library.delete_recording",
    LibraryBusy = "library.busy",
    LibraryStemsUnavailable = "library.stems_unavailable",
    LibraryDateUnknown = "library.date_unknown",
    LibraryJustNow = "library.just_now",
    LibraryMinutesAgo = "library.minutes_ago",
    LibraryHoursAgo = "library.hours_ago",
    LibraryYesterday = "library.yesterday",
    LibraryDaysAgo = "library.days_ago",
    LibraryFragmentedMp4 = "library.fragmented_mp4",
    LibraryInterrupted = "library.interrupted",
    LibraryUnreadable = "library.unreadable",
    LibraryBeingRecorded = "library.being_recorded",
    LibraryNewerVersion = "library.newer_version",
    LibraryRepairedCopy = "library.repaired_copy",
    LibraryBrought = "library.brought",
    LibraryRefresh = "library.refresh",
    LibraryRefreshName = "library.refresh_name",
    LibraryRefreshHint = "library.refresh_hint",
    LibraryOpenFolder = "library.open_folder",
    LibraryOpenFolderName = "library.open_folder_name",
    LibraryOpenFolderHint = "library.open_folder_hint",
    LibraryShowInFolder = "library.show_in_folder",
    LibraryShowInFolderHint = "library.show_in_folder_hint",
    LibraryConvert = "library.convert",
    LibraryConvertHint = "library.convert_hint",
    LibraryCancel = "library.cancel",
    LibraryCancelName = "library.cancel_name",
    LibraryDelete = "library.delete",
    LibraryDeleteHint = "library.delete_hint",
    LibraryDeleteName = "library.delete_name",
    LibraryDeleteQuestion = "library.delete_question",
    LibraryKeep = "library.keep",
    LibraryRecordings = "library.recordings",
    LibraryStems = "library.stems",
    LibraryCopyName = "library.copy_name",
    LibraryCopyNameName = "library.copy_name_name",
    LibraryCopyNameHint = "library.copy_name_hint",
    LibraryConvertedBody = "library.converted_body",
    LibraryNotConvertedBody = "library.not_converted_body",
    LibraryStemsHint = "library.stems_hint",
    LibraryStemsCancelName = "library.stems_cancel_name",
    LibraryStemsProgress = "library.stems_progress",
    LibraryConverted = "library.converted",
    LibraryCancelled = "library.cancelled",
    LibraryNotConverted = "library.not_converted",
    LibraryDeleted = "library.deleted",
    LibraryNotDeleted = "library.not_deleted",
    LibraryStemsExportedOne = "library.stems_exported_one",
    LibraryStemsExportedMany = "library.stems_exported_many",
    LibraryStemSkipped = "library.stem_skipped",
    LibraryStemsCancelled = "library.stems_cancelled",
    LibraryStemsNotExported = "library.stems_not_exported",
    LibraryNoMatch = "library.no_match",
    // The Library tab (ADR-0354).
    LibraryNoRecordings = "library.no_recordings",
    LibraryNoReplays = "library.no_replays",
    LibraryNoScreenshots = "library.no_screenshots",
    LibraryReplays = "library.replays",
    LibraryScreenshots = "library.screenshots",
    LibraryKinds = "library.kinds",
    LibraryPlace = "library.place",
    LibraryPrevious = "library.previous",
    LibraryNext = "library.next",
    LibraryNoResult = "library.no_result",
    LibrarySearch = "library.search",
    LibrarySort = "library.sort",
    LibraryShow = "library.show",
    LibraryPeriod = "library.period",
    LibraryPeriodAny = "library.period_any",
    LibraryPeriodDay = "library.period_day",
    LibraryPeriodWeek = "library.period_week",
    LibraryPeriodMonth = "library.period_month",
    /// The control that chooses clips by game.
    LibraryShelf = "library.shelf",
    /// Clips of every game.
    LibraryShelfEvery = "library.shelf.every",
    /// The clips marked as favourites.
    LibraryShelfFavourites = "library.shelf.favourites",
    /// Clips whose name says no game.
    LibraryShelfNoGame = "library.shelf.no_game",
    /// The button that marks a clip as a favourite.
    LibraryMark = "library.mark",
    /// The button that takes the mark off.
    LibraryUnmark = "library.unmark",
    /// What the mark does.
    LibraryMarkHint = "library.mark.hint",
    /// A favourite's card, to a screen reader.
    LibraryFavouriteName = "library.favourite.name",
    /// The mark was not kept.
    LibraryNotMarked = "library.not_marked",
    /// Takes the position of the player as the start of the part to keep.
    LibraryTrimStart = "library.trim.start",
    /// Takes the position of the player as the end of the part to keep.
    LibraryTrimEnd = "library.trim.end",
    /// The part to keep.
    LibraryTrimPart = "library.trim.part",
    /// Saves the part as a new file.
    LibraryTrimSave = "library.trim.save",
    /// What the button does.
    LibraryTrimSaveHint = "library.trim.save.hint",
    /// Why Save this part is off.
    LibraryTrimNothing = "library.trim.nothing",
    /// Why Save this part is off.
    LibraryTrimBackwards = "library.trim.backwards",
    /// A part was saved.
    LibraryTrimSaved = "library.trim.saved",
    /// The saving was cancelled.
    LibraryTrimCancelled = "library.trim.cancelled",
    /// The part was not saved.
    LibraryTrimNotSaved = "library.trim.not_saved",
    /// Library: save the part from its exact frame.
    LibraryTrimExact = "library.trim.exact",
    /// Library: what the exact part does.
    LibraryTrimExactHint = "library.trim.exact.hint",
    /// Library: no picture can be encoded again here.
    LibraryEditsUnavailable = "library.trim.edits_unavailable",
    /// Library: the exact part could not be saved.
    LibraryTrimOffer = "library.trim.offer",
    /// Library: save the part from the keyframe before.
    LibraryTrimOfferSave = "library.trim.offer.save",
    /// Library: frame a vertical version of the video.
    LibraryTall = "library.tall.open",
    /// Library: what the vertical version is.
    LibraryTallHint = "library.tall.open.hint",
    /// Library: the video shows no picture yet.
    LibraryTallNoPicture = "library.tall.no_picture",
    /// Library: the video is not wider than a vertical one.
    LibraryTallAlready = "library.tall.already",
    /// Library: the frame over the picture, for a screen reader.
    LibraryTallFrame = "library.tall.frame",
    /// Library: where the frame is.
    LibraryTallWhere = "library.tall.where",
    /// Library: how to move the frame.
    LibraryTallMove = "library.tall.move",
    /// Library: save the vertical version.
    LibraryTallSave = "library.tall.save",
    /// Library: what saving it does.
    LibraryTallSaveHint = "library.tall.save.hint",
    /// Library: take the frame away.
    LibraryTallCancelHint = "library.tall.cancel.hint",
    /// Library: the vertical version was saved.
    LibraryTallSaved = "library.tall.saved",
    /// Library: the vertical version was cancelled.
    LibraryTallCancelled = "library.tall.cancelled",
    /// Library: the vertical version failed.
    LibraryTallNotSaved = "library.tall.not_saved",
    /// Library: a file is being written.
    LibraryTrimSaving = "library.tall.saving",
    LibraryCloseFile = "library.close_file",
    LibraryPlayLater = "library.play_later",
    LibraryPlayer = "library.player",
    LibraryPlayerUnavailable = "library.player_unavailable",
    LibraryOpening = "library.opening",
    LibraryPlay = "library.play",
    LibraryPause = "library.pause",
    LibraryPosition = "library.position",
    LibraryMute = "library.mute",
    LibraryUnmute = "library.unmute",
    LibraryVolume = "library.volume",
    LibraryPhoto = "library.photo",
    LibraryPhotoUnavailable = "library.photo_unavailable",
    LibraryZoom = "library.zoom",
    LibraryZoomFit = "library.zoom_fit",
    LibraryTrashUnavailable = "library.trash_unavailable",
    LibraryMissing = "library.missing",
    LibraryOrderName = "library.order_name",
    LibraryOrderHint = "library.order_hint",
    LibraryOrderNewest = "library.order_newest",
    LibraryOrderOldest = "library.order_oldest",
    LibraryOrderByName = "library.order_by_name",
    LibraryOrderLargest = "library.order_largest",
    LibraryOrderLongest = "library.order_longest",
    LibraryFilterName = "library.filter_name",
    LibraryFilterHint = "library.filter_hint",
    LibraryFilterAll = "library.filter_all",
    LibraryFilterFinished = "library.filter_finished",
    LibraryFilterRepaired = "library.filter_repaired",
    LibraryFilterAttention = "library.filter_attention",
    LibraryFilterInProgress = "library.filter_in_progress",
    LibraryFolderMissing = "library.folder_missing",
    LibraryUnreadFolder = "library.unread_folder",
    LibraryUnreadFolders = "library.unread_folders",
    LibraryConverting = "library.converting",
    LibraryStemsExportedBody = "library.stems_exported_body",
    ServiceLibraryFolderMissing = "service.library_folder_missing",
    ServiceLibraryFolderUnreachable = "service.library_folder_unreachable",
    ServiceLibraryFolderDenied = "service.library_folder_denied",
    // Production: the resource indicators of the transport bar (ADR-0207).
    IndicatorNameEncoder = "production.indicator.name_encoder",
    IndicatorNameMemory = "production.indicator.name_memory",
    IndicatorNameVram = "production.indicator.name_vram",
    IndicatorNameDropped = "production.indicator.name_dropped",
    IndicatorNameDisk = "production.indicator.name_disk",
    IndicatorSpoken = "production.indicator.spoken",
    IndicatorSpokenHigh = "production.indicator.spoken_high",
    IndicatorSpokenVeryHigh = "production.indicator.spoken_very_high",
    IndicatorJoin = "production.indicator.join",
    IndicatorReadout = "production.indicator.readout",
    IndicatorAlsoHigh = "production.indicator.also_high",
    IndicatorCaptionEncoder = "production.indicator.caption_encoder",
    IndicatorCaptionDropped = "production.indicator.caption_dropped",
    IndicatorCaptionDisk = "production.indicator.caption_disk",
    IndicatorProcessor = "production.indicator.processor",
    IndicatorBusiestEngine = "production.indicator.busiest_engine",
    IndicatorBusyVeryHigh = "production.indicator.busy_very_high",
    IndicatorBusyHigh = "production.indicator.busy_high",
    IndicatorBusyBoth = "production.indicator.busy_both",
    IndicatorBusyOwn = "production.indicator.busy_own",
    IndicatorBusySystem = "production.indicator.busy_system",
    IndicatorUnmeasured = "production.indicator.unmeasured",
    IndicatorMemoryInUse = "production.indicator.memory_in_use",
    IndicatorMemoryFull = "production.indicator.memory_full",
    IndicatorMemoryBoth = "production.indicator.memory_both",
    IndicatorMemoryOwn = "production.indicator.memory_own",
    IndicatorMemorySystem = "production.indicator.memory_system",
    IndicatorMemoryUnmeasured = "production.indicator.memory_unmeasured",
    IndicatorVramUses = "production.indicator.vram_uses",
    IndicatorVramUnmeasured = "production.indicator.vram_unmeasured",
    IndicatorEncoder = "production.indicator.encoder",
    IndicatorEncoderHigh = "production.indicator.encoder_high",
    IndicatorNoFrame = "production.indicator.no_frame",
    IndicatorOneFrame = "production.indicator.one_frame",
    IndicatorFrames = "production.indicator.frames",
    IndicatorDropped = "production.indicator.dropped",
    IndicatorDroppedRising = "production.indicator.dropped_rising",
    IndicatorDroppedMany = "production.indicator.dropped_many",
    IndicatorDiskAmple = "production.indicator.disk_ample",
    IndicatorDiskLow = "production.indicator.disk_low",
    IndicatorDiskCritical = "production.indicator.disk_critical",
    /// The Performance panel's render section title (ADR-0240).
    StatsRender = "production.stats.render",
    /// Its dropped frames section title.
    StatsDropped = "production.stats.dropped",
    /// Its audio and upload section title.
    StatsAudioUpload = "production.stats.audio_upload",
    /// The title over each live channel's upload.
    StatsUploadByChannel = "production.stats.upload_by_channel",
    /// The program canvas's time per frame.
    StatsFrameTime = "production.stats.frame_time",
    /// From a frame's capture to the composed output.
    StatsCaptureToOutput = "production.stats.capture_to_output",
    /// From a frame's capture to the preview on screen.
    StatsCaptureToPreview = "production.stats.capture_to_preview",
    /// The encode latency.
    StatsEncode = "production.stats.encode",
    /// Frames lost at capture.
    StatsLostCapture = "production.stats.lost_capture",
    /// Frames lost by the canvas.
    StatsLostCanvas = "production.stats.lost_canvas",
    /// Frames skipped while the encoder was busy.
    StatsLostEncoder = "production.stats.lost_encoder",
    /// Frames the destinations dropped.
    StatsLostNetwork = "production.stats.lost_network",
    /// Audio blocks filled with silence for want of data.
    StatsAudioUnderruns = "production.stats.audio_underruns",
    /// The upload to every destination together.
    StatsUpload = "production.stats.upload",
    /// p50, p95 and p99 of a latency, in milliseconds.
    StatsQuantiles = "production.stats.quantiles",
    /// A bitrate from 1 Mbit/s.
    StatsMegabits = "production.stats.megabits",
    /// The dropped frames pill when none was lost.
    StatsNoneLost = "production.stats.none_lost",
    /// The dropped frames pill for one frame.
    StatsLostOne = "production.stats.lost_one",
    /// The dropped frames pill for more frames.
    StatsLostMany = "production.stats.lost_many",
    // Production: the scenes rail (ADR-0207).
    CollectionBusy = "production.scenes.collection_busy",
    CollectionNameTaken = "production.scenes.collection_name_taken",
    CollectionDeleteOpen = "production.scenes.collection_delete_open",
    CollectionUnknown = "production.scenes.collection_unknown",
    CollectionNotChanged = "production.scenes.collection_not_changed",
    CollectionSection = "production.scenes.collection_section",
    CollectionListingOthers = "production.scenes.collection_listing_others",
    CollectionOpenHint = "production.scenes.collection_open_hint",
    CollectionNew = "production.scenes.collection_new",
    CollectionDuplicate = "production.scenes.collection_duplicate",
    CollectionRename = "production.scenes.collection_rename",
    CollectionListing = "production.scenes.collection_listing",
    CollectionAddAnother = "production.scenes.collection_add_another",
    CollectionRemove = "production.scenes.collection_remove",
    CollectionImport = "production.scenes.collection_import",
    CollectionExport = "production.scenes.collection_export",
    CollectionUnreadable = "production.scenes.collection_unreadable",
    CollectionRemoveUnreadable = "production.scenes.collection_remove_unreadable",
    CollectionRemoveUnreadableQuestion = "production.scenes.collection_remove_unreadable_question",
    CollectionRemoveOpenQuestionOne = "production.scenes.collection_remove_open_question_one",
    CollectionRemoveOpenQuestionMany = "production.scenes.collection_remove_open_question_many",
    CollectionRemoveQuestion = "production.scenes.collection_remove_question",
    CollectionNotListed = "production.scenes.collection_not_listed",
    CollectionNoScenes = "production.scenes.collection_no_scenes",
    CollectionNotOpened = "production.scenes.collection_not_opened",
    CollectionMadeNotOpened = "production.scenes.collection_made_not_opened",
    CollectionCopyNotOpened = "production.scenes.collection_copy_not_opened",
    CollectionNotRemoved = "production.scenes.collection_not_removed",
    CollectionImportPrompt = "production.scenes.collection_import_prompt",
    CollectionImportNoDialog = "production.scenes.collection_import_no_dialog",
    CollectionImportFailed = "production.scenes.collection_import_failed",
    CollectionNotImported = "production.scenes.collection_not_imported",
    CollectionImportedNotOpened = "production.scenes.collection_imported_not_opened",
    CollectionNameNotChanged = "production.scenes.collection_name_not_changed",
    CollectionButtonName = "production.scenes.collection_button_name",
    ScenesImportNoDialog = "production.scenes.scenes_import_no_dialog",
    ScenesExportNoDialog = "production.scenes.scenes_export_no_dialog",
    ScenesImportFailed = "production.scenes.scenes_import_failed",
    ScenesExportFailed = "production.scenes.scenes_export_failed",
    ScenesImportedOne = "production.scenes.scenes_imported_one",
    ScenesImportedMany = "production.scenes.scenes_imported_many",
    ScenesExported = "production.scenes.scenes_exported",
    ScenesFilesMissing = "production.scenes.files_missing",
    ScenesFilesMissingMore = "production.scenes.files_missing_more",
    ScenesImportTarget = "production.scenes.import_target",
    ScenesImportContent = "production.scenes.import_content",
    ScenesImportSound = "production.scenes.import_sound",
    ScenesImportUnknown = "production.scenes.import_unknown",
    ScenesImportFilters = "production.scenes.import_filters",
    ScenesImportLook = "production.scenes.import_look",
    ScenesImportMore = "production.scenes.import_more",
    SourceKindDisplay = "production.scenes.source_kind_display",
    SourceKindWindow = "production.scenes.source_kind_window",
    SourceFullScreenGame = "production.scenes.source_full_screen_game",
    SourceKindVideoDevice = "production.scenes.source_kind_video_device",
    SourceKindImage = "production.scenes.source_kind_image",
    SourceKindColor = "production.scenes.source_kind_color",
    SourceKindText = "production.scenes.source_kind_text",
    SourceKindSlideshow = "production.scenes.source_kind_slideshow",
    SourceKindVideoFile = "production.scenes.source_kind_video_file",
    SourceKindMediaPlaylist = "production.scenes.source_kind_media_playlist",
    SourceKindAudioFile = "production.scenes.source_kind_audio_file",
    SourceKindPlugin = "production.scenes.source_kind_plugin",
    // The menu of a plugin source, and why it is not shown (ADR-0306).
    PluginSourceLoading = "production.scenes.plugin.loading",
    PluginSourceNone = "production.scenes.plugin.none",
    PluginSourceMissing = "production.scenes.plugin.missing",
    PluginSourceUnreadable = "production.scenes.plugin.unreadable",
    PluginSourceNotChosen = "production.scenes.plugin.not_chosen",
    PluginSourceNotInThisBuild = "production.scenes.plugin.not_in_this_build",
    PluginSourceNotRunning = "production.scenes.plugin.not_running",
    PluginSourceTextNotDrawn = "production.scenes.plugin.text_not_drawn",
    /// Take away the picture chosen for a setting of a plugin source.
    PluginSettingNoPicture = "production.scenes.plugin.no_picture",
    // Why the picture chosen there cannot be given to the plugin.
    PluginPictureNotFound = "production.scenes.plugin.picture_not_found",
    PluginPictureNotOne = "production.scenes.plugin.picture_not_one",
    PluginPictureTooLarge = "production.scenes.plugin.picture_too_large",
    // Production: browser sources (ADR-0313).
    SourceKindBrowser = "production.scenes.source_kind_browser",
    BrowserNoPage = "production.browser.browser_no_page",
    BrowserAddress = "production.browser.browser_address",
    BrowserFile = "production.browser.browser_file",
    BrowserSize = "production.browser.browser_size",
    BrowserFps = "production.browser.browser_fps",
    BrowserCss = "production.browser.browser_css",
    BrowserMuted = "production.browser.browser_muted",
    BrowserReload = "production.browser.browser_reload",
    BrowserSwitch = "production.browser.browser_switch",
    BrowserAddressField = "production.browser.browser_address_field",
    BrowserSizeField = "production.browser.browser_size_field",
    BrowserCssField = "production.browser.browser_css_field",
    BrowserNotChanged = "production.browser.browser_not_changed",
    BrowserRefusedScheme = "production.browser.browser_refused_scheme",
    BrowserRefusedAddress = "production.browser.browser_refused_address",
    BrowserRefusedLong = "production.browser.browser_refused_long",
    BrowserRefusedFile = "production.browser.browser_refused_file",
    BrowserRefusedSize = "production.browser.browser_refused_size",
    BrowserRefusedFps = "production.browser.browser_refused_fps",
    BrowserRefusedCss = "production.browser.browser_refused_css",
    PageNoPage = "production.browser.page_no_page",
    PageNotInThisBuild = "production.browser.page_not_in_this_build",
    PageTurnedOff = "production.browser.page_turned_off",
    PageRuntimeMissing = "production.browser.page_runtime_missing",
    PageBrowserMissing = "production.browser.page_browser_missing",
    PageNotLoaded = "production.browser.page_not_loaded",
    PageFileMissing = "production.browser.page_file_missing",
    PageStopped = "production.browser.page_stopped",
    PageStoppedTooOften = "production.browser.page_stopped_too_often",
    PageTooMuchMemory = "production.browser.page_too_much_memory",
    PageNotOpened = "production.browser.page_not_opened",
    SourceKindChatWidget = "production.scenes.source_kind_chat_widget",
    ScenesMissing = "production.scenes.scenes_missing",
    ScenesGroup = "production.scenes.scenes_group",
    ScenesNestedScene = "production.scenes.scenes_nested_scene",
    ScenesGroupEmpty = "production.scenes.scenes_group_empty",
    ScenesGroupOne = "production.scenes.scenes_group_one",
    ScenesGroupMany = "production.scenes.scenes_group_many",
    ScenesNotChosen = "production.scenes.scenes_not_chosen",
    ScenesTextEmpty = "production.scenes.scenes_text_empty",
    ScenesContainsThis = "production.scenes.scenes_contains_this",
    ScenesTooDeep = "production.scenes.scenes_too_deep",
    ScenesCannotPlace = "production.scenes.scenes_cannot_place",
    ScenesRemoveScene = "production.scenes.scenes_remove_scene",
    ScenesRemoveSceneHostedOne = "production.scenes.scenes_remove_scene_hosted_one",
    ScenesRemoveSceneHostedMany = "production.scenes.scenes_remove_scene_hosted_many",
    ScenesRemoveItem = "production.scenes.scenes_remove_item",
    ScenesRemoveInstanceOne = "production.scenes.scenes_remove_instance_one",
    ScenesRemoveInstanceMany = "production.scenes.scenes_remove_instance_many",
    ScenesRemoveGroupOne = "production.scenes.scenes_remove_group_one",
    ScenesRemoveGroupMany = "production.scenes.scenes_remove_group_many",
    ScenesRemoveItems = "production.scenes.scenes_remove_items",
    ScenesRemoveItemsGroupedOne = "production.scenes.scenes_remove_items_grouped_one",
    ScenesRemoveItemsGroupedMany = "production.scenes.scenes_remove_items_grouped_many",
    ScenesNameTaken = "production.scenes.scenes_name_taken",
    ScenesNameEmpty = "production.scenes.scenes_name_empty",
    ScenesNameTooLong = "production.scenes.scenes_name_too_long",
    ScenesNameControl = "production.scenes.scenes_name_control",
    ScenesCycle = "production.scenes.scenes_cycle",
    ScenesNestTooDeep = "production.scenes.scenes_nest_too_deep",
    ScenesGroupInGroup = "production.scenes.scenes_group_in_group",
    ScenesGroupNotUniform = "production.scenes.scenes_group_not_uniform",
    ScenesLocked = "production.scenes.scenes_locked",
    DeviceLooking = "production.scenes.device_looking",
    DeviceNoneFound = "production.scenes.device_none_found",
    DeviceChosenMissing = "production.scenes.device_chosen_missing",
    DeviceUnsupported = "production.scenes.device_unsupported",
    DeviceNotConnected = "production.scenes.device_not_connected",
    DeviceAccessDenied = "production.scenes.device_access_denied",
    DeviceBusy = "production.scenes.device_busy",
    DeviceUnreadable = "production.scenes.device_unreadable",
    DeviceFormat = "production.scenes.device_format",
    DeviceReadingFormats = "production.scenes.device_reading_formats",
    DeviceAutomatic = "production.scenes.device_automatic",
    DeviceMoreNotListed = "production.scenes.device_more_not_listed",
    DeviceClosestFormat = "production.scenes.device_closest_format",
    DeviceRunsIn = "production.scenes.device_runs_in",
    DeviceReadFormats = "production.scenes.device_read_formats",
    DeviceOtherFormat = "production.scenes.device_other_format",
    DeviceOtherFormatSentence = "production.scenes.device_other_format_sentence",
    SlideshowNoImage = "production.scenes.slideshow_no_image",
    SlideshowOneImage = "production.scenes.slideshow_one_image",
    SlideshowImages = "production.scenes.slideshow_images",
    PlaylistOneVideo = "production.scenes.playlist_one_video",
    PlaylistVideos = "production.scenes.playlist_videos",
    SlideshowAFolder = "production.scenes.slideshow_a_folder",
    SlideshowFolder = "production.scenes.slideshow_folder",
    SlideshowChooseImages = "production.scenes.slideshow_choose_images",
    SlideshowChooseFolder = "production.scenes.slideshow_choose_folder",
    SlideshowDuration = "production.scenes.slideshow_duration",
    SlideshowOther = "production.scenes.slideshow_other",
    SlideshowTransition = "production.scenes.slideshow_transition",
    SlideshowCut = "production.scenes.slideshow_cut",
    SlideshowFade = "production.scenes.slideshow_fade",
    SlideshowAtTheEnd = "production.scenes.slideshow_at_the_end",
    SlideshowLoop = "production.scenes.slideshow_loop",
    SlideshowStop = "production.scenes.slideshow_stop",
    SlideshowShuffle = "production.scenes.slideshow_shuffle",
    SlideshowOn = "production.scenes.slideshow_on",
    SlideshowOff = "production.scenes.slideshow_off",
    SlideshowTooMany = "production.scenes.slideshow_too_many",
    SlideshowBadPath = "production.scenes.slideshow_bad_path",
    SlideshowChoosePrompt = "production.scenes.slideshow_choose_prompt",
    SlideshowNoDialog = "production.scenes.slideshow_no_dialog",
    // The media playlist and audio file menus.
    MediaAddVideosFirst = "production.scenes.media_add_videos_first",
    MediaAddVideos = "production.scenes.media_add_videos",
    MediaAddPrompt = "production.scenes.media_add_prompt",
    MediaPlay = "production.scenes.media_play",
    MediaPause = "production.scenes.media_pause",
    MediaPlaying = "production.scenes.media_playing",
    MediaPaused = "production.scenes.media_paused",
    MediaPrevious = "production.scenes.media_previous",
    MediaNext = "production.scenes.media_next",
    MediaOrder = "production.scenes.media_order",
    MediaInOrder = "production.scenes.media_in_order",
    MediaShuffled = "production.scenes.media_shuffled",
    MediaWhenShown = "production.scenes.media_when_shown",
    MediaRestart = "production.scenes.media_restart",
    MediaResume = "production.scenes.media_resume",
    MediaPlayOn = "production.scenes.media_play_on",
    MediaNoVideo = "production.scenes.media_no_video",
    MediaVideos = "production.scenes.media_videos",
    MediaMoreVideos = "production.scenes.media_more_videos",
    MediaOneVideo = "production.scenes.media_one_video",
    MediaPlayingEarlier = "production.scenes.media_playing_earlier",
    MediaPlayingLater = "production.scenes.media_playing_later",
    MediaRemovePlaying = "production.scenes.media_remove_playing",
    MediaPlayingFile = "production.scenes.media_playing_file",
    MediaNotPlaying = "production.scenes.media_not_playing",
    MediaVideoBadPath = "production.scenes.media_video_bad_path",
    MediaPlaylistFull = "production.scenes.media_playlist_full",
    MediaNoAudio = "production.scenes.media_no_audio",
    MediaAudioHeard = "production.scenes.media_audio_heard",
    MediaChooseAudio = "production.scenes.media_choose_audio",
    MediaSoundNone = "production.scenes.media_sound_none",
    MediaSoundFormat = "production.scenes.media_sound_format",
    MediaSoundMissing = "production.scenes.media_sound_missing",
    MediaSoundUnreadable = "production.scenes.media_sound_unreadable",
    MediaSoundOfFile = "production.scenes.media_sound_of_file",
    MediaSoundNoRoom = "production.scenes.media_sound_no_room",
    // The scenes rail's menus, rows and source settings (ADR-0294).
    RailRename = "production.rail.rename",
    RailDuplicate = "production.rail.duplicate",
    RailDuplicateInstance = "production.rail.duplicate_instance",
    RailMoveUp = "production.rail.move_up",
    RailAlreadyFirst = "production.rail.already_first",
    RailMoveDown = "production.rail.move_down",
    RailAlreadyLast = "production.rail.already_last",
    RailRemoveAsk = "production.rail.remove_ask",
    RailHide = "production.rail.hide",
    RailShow = "production.rail.show",
    RailUnlock = "production.rail.unlock",
    RailLock = "production.rail.lock",
    RailUngroup = "production.rail.ungroup",
    RailSelectOutsideGroups = "production.rail.select_outside_groups",
    RailGroupItems = "production.rail.group_items",
    RailGroup = "production.rail.group",
    RailAlreadyInFront = "production.rail.already_in_front",
    RailAlreadyAtTheBack = "production.rail.already_at_the_back",
    RailRemoveItems = "production.rail.remove_items",
    RailTransform = "production.rail.transform",
    RailEditTransform = "production.rail.edit_transform",
    RailUnlockFirst = "production.rail.unlock_first",
    RailFit = "production.rail.fit",
    RailStretch = "production.rail.stretch",
    RailBlurredBackground = "production.rail.blurred_background",
    RailBackgroundOn = "production.rail.background_on",
    RailBackgroundOff = "production.rail.background_off",
    RailCenter = "production.rail.center",
    RailResetTransform = "production.rail.reset_transform",
    RailSource = "production.rail.source",
    RailScene = "production.rail.scene",
    RailInCollection = "production.rail.in_collection",
    RailInCollectionUsed = "production.rail.in_collection_used",
    RailWithInstances = "production.rail.with_instances",
    RailShowInPreview = "production.rail.show_in_preview",
    RailImport = "production.rail.import",
    RailExport = "production.rail.export",
    RailHideSafeAreas = "production.rail.hide_safe_areas",
    RailShowSafeAreas = "production.rail.show_safe_areas",
    RailUndo = "production.rail.undo",
    RailRedo = "production.rail.redo",
    RailUndoEdit = "production.rail.undo_edit",
    RailRedoEdit = "production.rail.redo_edit",
    RailNothingToUndo = "production.rail.nothing_to_undo",
    RailNothingToRedo = "production.rail.nothing_to_redo",
    RailSceneActions = "production.rail.scene_actions",
    RailSourceActions = "production.rail.source_actions",
    RailAddToScene = "production.rail.add_to_scene",
    RailMoreActions = "production.rail.more_actions",
    RailCollections = "production.rail.collections",
    RailCanvasActions = "production.rail.canvas_actions",
    RailEditAddScene = "production.rail.edit_add_scene",
    RailEditDuplicateScene = "production.rail.edit_duplicate_scene",
    RailEditRemoveScene = "production.rail.edit_remove_scene",
    RailEditRenameScene = "production.rail.edit_rename_scene",
    RailEditMoveScene = "production.rail.edit_move_scene",
    RailEditAddSource = "production.rail.edit_add_source",
    RailEditPlaceSource = "production.rail.edit_place_source",
    RailEditAddNestedScene = "production.rail.edit_add_nested_scene",
    RailEditRemoveItems = "production.rail.edit_remove_items",
    RailEditRenameItem = "production.rail.edit_rename_item",
    RailEditDuplicateItem = "production.rail.edit_duplicate_item",
    RailEditMoveItem = "production.rail.edit_move_item",
    RailEditShowItem = "production.rail.edit_show_item",
    RailEditHideItem = "production.rail.edit_hide_item",
    RailEditLockItem = "production.rail.edit_lock_item",
    RailEditUnlockItem = "production.rail.edit_unlock_item",
    RailEditTransformItem = "production.rail.edit_transform_item",
    RailEditGroup = "production.rail.edit_group",
    RailEditUngroup = "production.rail.edit_ungroup",
    RailEditRenameSource = "production.rail.edit_rename_source",
    RailEditEditSource = "production.rail.edit_edit_source",
    RailEditImport = "production.rail.edit_import",
    RailEditRenameCollection = "production.rail.edit_rename_collection",
    RailEditBlendItem = "production.rail.edit_blend_item",
    RailEditAddFilter = "production.rail.edit_add_filter",
    RailEditRemoveFilter = "production.rail.edit_remove_filter",
    RailEditMoveFilter = "production.rail.edit_move_filter",
    RailEditEditFilter = "production.rail.edit_edit_filter",
    RailEditEnableFilter = "production.rail.edit_enable_filter",
    RailEditDisableFilter = "production.rail.edit_disable_filter",
    RailEditScaleItem = "production.rail.edit_scale_item",
    RailEditBackgroundItem = "production.rail.edit_background_item",
    RailEditOpacityItem = "production.rail.edit_opacity_item",
    /// The animation of an item changed.
    RailEditAnimateItem = "production.rail.edit_animate_item",
    RailEditPasteItems = "production.rail.edit_paste_items",
    RailEditPasteFilters = "production.rail.edit_paste_filters",
    RailEditPutOnCanvas = "production.rail.edit_put_on_canvas",
    RailEditAddLayer = "production.rail.edit_add_layer",
    RailEditRemoveLayer = "production.rail.edit_remove_layer",
    RailEditMoveLayer = "production.rail.edit_move_layer",
    RailEditShowLayer = "production.rail.edit_show_layer",
    RailEditHideLayer = "production.rail.edit_hide_layer",
    RailEditEditLayer = "production.rail.edit_edit_layer",
    // The layers over all scenes (ADR-0464).
    LayersShowOverAll = "production.layers.show_over_all",
    LayersTitle = "production.layers.title",
    LayersNone = "production.layers.none",
    LayersAddName = "production.layers.add_name",
    LayersAddScene = "production.layers.add_scene",
    LayersNewScene = "production.layers.new_scene",
    LayersNewName = "production.layers.new_name",
    LayersShow = "production.layers.show",
    LayersSettings = "production.layers.settings",
    LayersTransition = "production.layers.transition",
    LayersSlide = "production.layers.slide",
    LayersFrom = "production.layers.from",
    LayersFromLeft = "production.layers.from_left",
    LayersFromRight = "production.layers.from_right",
    LayersFromTop = "production.layers.from_top",
    LayersFromBottom = "production.layers.from_bottom",
    LayersDuration150 = "production.layers.duration_150",
    LayersDuration300 = "production.layers.duration_300",
    LayersDuration600 = "production.layers.duration_600",
    LayersDuration1000 = "production.layers.duration_1000",
    LayersShownOn = "production.layers.shown_on",
    LayersOnPc = "production.layers.on_pc",
    LayersOnMobile = "production.layers.on_mobile",
    LayersShownIn = "production.layers.shown_in",
    LayersInRecording = "production.layers.in_recording",
    LayersInStream = "production.layers.in_stream",
    LayersCost = "production.layers.cost",
    LayersOver = "production.layers.over",
    LayersOverScene = "production.layers.over_scene",
    LayersForward = "production.layers.forward",
    LayersForwardName = "production.layers.forward_name",
    LayersBack = "production.layers.back",
    LayersBackName = "production.layers.back_name",
    LayersOpenScene = "production.layers.open_scene",
    LayersOpenSceneName = "production.layers.open_scene_name",
    LayersRemove = "production.layers.remove",
    LayersRemoveName = "production.layers.remove_name",
    LayersRecordingOnly = "production.layers.recording_only",
    LayersStreamOnly = "production.layers.stream_only",
    LayersPcOnly = "production.layers.pc_only",
    LayersMobileOnly = "production.layers.mobile_only",
    LayersLimited = "production.layers.limited",
    LayersNowhere = "production.layers.nowhere",
    LayersRefused = "production.layers.refused",
    // Copy and paste between scenes.
    RailCopy = "production.rail.copy",
    RailCopyItems = "production.rail.copy_items",
    RailCopyFilters = "production.rail.copy_filters",
    RailNoFilters = "production.rail.no_filters",
    RailCopied = "production.rail.copied",
    RailCopiedFilters = "production.rail.copied_filters",
    RailCopiedGone = "production.rail.copied_gone",
    RailPaste = "production.rail.paste",
    RailPasteItems = "production.rail.paste_items",
    RailPasteNothing = "production.rail.paste_nothing",
    RailPasteFilters = "production.rail.paste_filters",
    RailPasteFiltersGone = "production.rail.paste_filters_gone",
    RailPasted = "production.rail.pasted",
    RailChooseVideo = "production.rail.choose_video",
    RailInUse = "production.rail.in_use",
    RailBlack = "production.rail.black",
    RailWhite = "production.rail.white",
    RailGrey = "production.rail.grey",
    RailChromaGreen = "production.rail.chroma_green",
    RailChromaBlue = "production.rail.chroma_blue",
    RailYellow = "production.rail.yellow",
    RailNone = "production.rail.none",
    RailThin = "production.rail.thin",
    RailThick = "production.rail.thick",
    RailLookingForDisplays = "production.rail.looking_for_displays",
    RailNoDisplay = "production.rail.no_display",
    RailDisplayMissing = "production.rail.display_missing",
    RailLookingForWindows = "production.rail.looking_for_windows",
    RailNoWindow = "production.rail.no_window",
    RailWindowMissing = "production.rail.window_missing",
    RailHideCursor = "production.rail.hide_cursor",
    RailShowCursor = "production.rail.show_cursor",
    RailChooseImage = "production.rail.choose_image",
    RailEditText = "production.rail.edit_text",
    RailAreaWhole = "production.rail.area_whole",
    RailArea = "production.rail.area",
    RailDisplayAndArea = "production.rail.display_and_area",
    RailAlignment = "production.rail.alignment",
    RailAlignLeft = "production.rail.align_left",
    RailAlignCenter = "production.rail.align_center",
    RailAlignRight = "production.rail.align_right",
    RailTextSize = "production.rail.text_size",
    RailLargerText = "production.rail.larger_text",
    RailLargestSize = "production.rail.largest_size",
    RailSmallerText = "production.rail.smaller_text",
    RailSmallestSize = "production.rail.smallest_size",
    RailTextColor = "production.rail.text_color",
    RailOutline = "production.rail.outline",
    RailSizeUnknown = "production.rail.size_unknown",
    RailNoReconnect = "production.rail.no_reconnect",
    RailStatusLine = "production.rail.status_line",
    RailStatusOpen = "production.rail.status_open",
    RailStatusOpenBody = "production.rail.status_open_body",
    RailStatusWaiting = "production.rail.status_waiting",
    RailStatusWaitingBody = "production.rail.status_waiting_body",
    RailStatusProtected = "production.rail.status_protected",
    RailStatusProtectedBody = "production.rail.status_protected_body",
    RailStatusExcluded = "production.rail.status_excluded",
    RailStatusExcludedBody = "production.rail.status_excluded_body",
    RailStatusUnplugged = "production.rail.status_unplugged",
    RailStatusUnpluggedBody = "production.rail.status_unplugged_body",
    RailStatusLost = "production.rail.status_lost",
    RailStatusNotShown = "production.rail.status_not_shown",
    RailReconnect = "production.rail.reconnect",
    RailScenes = "production.rail.scenes",
    RailOneScene = "production.rail.one_scene",
    RailManyScenes = "production.rail.many_scenes",
    RailNotSaved = "production.rail.not_saved",
    RailNoScenes = "production.rail.no_scenes",
    RailNoScenesBody = "production.rail.no_scenes_body",
    RailAddScene = "production.rail.add_scene",
    RailAdd = "production.rail.add",
    RailAddEverywhere = "production.rail.add_everywhere",
    RailAddOnBoth = "production.rail.add_on_both",
    RailAddOnOne = "production.rail.add_on_one",
    RailAlreadyOnPc = "production.rail.already_on_pc",
    RailAlreadyOnMobile = "production.rail.already_on_mobile",
    RailOnBoth = "production.rail.on_both",
    RailOnPcOnly = "production.rail.on_pc_only",
    RailOnMobileOnly = "production.rail.on_mobile_only",
    RailNoSourcesOn = "production.rail.no_sources_on",
    RailNameOn = "production.rail.name_on",
    RailActionsOf = "production.rail.actions_of",
    RailFill = "production.rail.fill",
    RailPutOn = "production.rail.put_on",
    RailKeepOn = "production.rail.keep_on",
    RailRemoveFrom = "production.rail.remove_from",
    RailRemoveItemsFrom = "production.rail.remove_items_from",
    RailRemoveOnOne = "production.rail.remove_on_one",
    RailKeep = "production.rail.keep",
    RailRemove = "production.rail.remove",
    RailMemoryNote = "production.rail.memory_note",
    RailSources = "production.rail.sources",
    RailOneItem = "production.rail.one_item",
    RailManyItems = "production.rail.many_items",
    RailNoSources = "production.rail.no_sources",
    RailNoSourcesBody = "production.rail.no_sources_body",
    RailNoSelection = "production.rail.no_selection",
    RailNoSelectionBody = "production.rail.no_selection_body",
    RailAddSceneFirst = "production.rail.add_scene_first",
    RailSourcesIn = "production.rail.sources_in",
    RailCollapse = "production.rail.collapse",
    RailExpand = "production.rail.expand",
    RailShowName = "production.rail.show_name",
    RailLockName = "production.rail.lock_name",
    RailSceneName = "production.rail.scene_name",
    RailSourceName = "production.rail.source_name",
    RailCollectionName = "production.rail.collection_name",
    RailSourceText = "production.rail.source_text",
    RailText = "production.rail.text",
    RailName = "production.rail.name",
    RailTextNotChanged = "production.rail.text_not_changed",
    RailNameNotChanged = "production.rail.name_not_changed",
    RailRefusedGone = "production.rail.refused_gone",
    RailRefusedNotAGroup = "production.rail.refused_not_a_group",
    RailRefusedTransform = "production.rail.refused_transform",
    RailRefusedSource = "production.rail.refused_source",
    RailRefusedTextLength = "production.rail.refused_text_length",
    RailRefusedTextControl = "production.rail.refused_text_control",
    RailRefusedEffect = "production.rail.refused_effect",
    RailRefusedTooMany = "production.rail.refused_too_many",
    RailRefusedInUse = "production.rail.refused_in_use",
    RailRefusedNothing = "production.rail.refused_nothing",
    RailRefusedOther = "production.rail.refused_other",
    PickerCloseName = "production.rail.picker_close_name",
    PickerClose = "production.rail.picker_close",
    PickerTitle = "production.rail.picker_title",
    PickerDisplays = "production.rail.picker_displays",
    PickerChoose = "production.rail.picker_choose",
    PickerDisplay = "production.rail.picker_display",
    PickerMainDisplay = "production.rail.picker_main_display",
    PickerPicture = "production.rail.picker_picture",
    PickerTakingPicture = "production.rail.picker_taking_picture",
    PickerKeepArea = "production.rail.picker_keep_area",
    PickerWhole = "production.rail.picker_whole",
    PickerKeepWhole = "production.rail.picker_keep_whole",
    PickerCursor = "production.rail.picker_cursor",
    PickerNote = "production.rail.picker_note",
    PickerNoPicture = "production.rail.picker_no_picture",
    PickerNotANumberLeft = "production.rail.picker_not_a_number_left",
    PickerNotANumberTop = "production.rail.picker_not_a_number_top",
    PickerNotANumberWidth = "production.rail.picker_not_a_number_width",
    PickerNotANumberHeight = "production.rail.picker_not_a_number_height",
    PickerTooSmall = "production.rail.picker_too_small",
    PickerOutside = "production.rail.picker_outside",
    PickerLeft = "production.rail.picker_left",
    PickerTop = "production.rail.picker_top",
    PickerWidth = "production.rail.picker_width",
    PickerHeight = "production.rail.picker_height",
    // Production: network sources (ADR-0304).
    SourceKindNetwork = "production.scenes.source_kind_network",
    NetworkNoAddress = "production.scenes.network_no_address",
    NetworkHow = "production.scenes.network_how",
    NetworkType = "production.scenes.network_type",
    /// The accessible name of the field.
    NetworkField = "production.scenes.network_field",
    /// Why an address is refused.
    NetworkRefused = "production.scenes.network_refused",
    // Production: the source inspector (ADR-0207).
    InspectorColorCorrection = "production.inspector.color_correction",
    InspectorChroma = "production.inspector.chroma",
    InspectorImageMask = "production.inspector.image_mask",
    InspectorAddColorCorrection = "production.inspector.add_color_correction",
    InspectorAddChroma = "production.inspector.add_chroma",
    InspectorAddImageMask = "production.inspector.add_image_mask",
    InspectorBlendNormal = "production.inspector.blend_normal",
    InspectorBlendAdd = "production.inspector.blend_add",
    InspectorBlendMultiply = "production.inspector.blend_multiply",
    InspectorBlendScreen = "production.inspector.blend_screen",
    InspectorBrightness = "production.inspector.brightness",
    InspectorContrast = "production.inspector.contrast",
    InspectorSaturation = "production.inspector.saturation",
    InspectorGamma = "production.inspector.gamma",
    InspectorHueShift = "production.inspector.hue_shift",
    InspectorOpacity = "production.inspector.opacity",
    InspectorSimilarity = "production.inspector.similarity",
    InspectorSmoothness = "production.inspector.smoothness",
    InspectorSpill = "production.inspector.spill",
    InspectorKeyRed = "production.inspector.key_red",
    InspectorKeyGreen = "production.inspector.key_green",
    InspectorKeyBlue = "production.inspector.key_blue",
    InspectorSource = "production.inspector.source",
    InspectorScene = "production.inspector.scene",
    InspectorKnobName = "production.inspector.knob_name",
    InspectorFilterName = "production.inspector.filter_name",
    InspectorFilterNameOff = "production.inspector.filter_name_off",
    // The source inspector's panel (ADR-0294).
    InspectCloseName = "production.inspector.panel.close_name",
    InspectClose = "production.inspector.panel.close",
    InspectInstances = "production.inspector.panel.instances",
    InspectItemOpacity = "production.inspector.panel.item_opacity",
    InspectBlend = "production.inspector.panel.blend",
    InspectBlendName = "production.inspector.panel.blend_name",
    InspectFilterOn = "production.inspector.panel.filter_on",
    InspectUp = "production.inspector.panel.up",
    InspectDown = "production.inspector.panel.down",
    InspectRemove = "production.inspector.panel.remove",
    InspectUpName = "production.inspector.panel.up_name",
    InspectDownName = "production.inspector.panel.down_name",
    InspectRemoveName = "production.inspector.panel.remove_name",
    InspectKeyColor = "production.inspector.panel.key_color",
    InspectKeyColorName = "production.inspector.panel.key_color_name",
    InspectChooseName = "production.inspector.panel.choose_name",
    InspectChoose = "production.inspector.panel.choose",
    InspectNoImage = "production.inspector.panel.no_image",
    /// Over the buttons that add the filter of a plugin (ADR-0451).
    InspectPluginFilters = "production.inspector.plugin.filters",
    /// Such a button, with the plugin's `{name}`.
    InspectPluginAdd = "production.inspector.plugin.add",
    /// Under a filter a plugin makes: it runs.
    InspectPluginRunning = "production.inspector.plugin.running",
    /// Its plugin is starting.
    InspectPluginStarting = "production.inspector.plugin.starting",
    /// Its plugin is off.
    InspectPluginOff = "production.inspector.plugin.off",
    /// Its plugin stopped by a fault.
    InspectPluginStopped = "production.inspector.plugin.stopped",
    /// It is not installed.
    InspectPluginMissing = "production.inspector.plugin.missing",
    /// Its plugin does not answer in time.
    InspectPluginLate = "production.inspector.plugin.late",
    /// The picture of the source cannot be read from the graphics card.
    InspectPluginUnreadable = "production.inspector.plugin.unreadable",
    /// How many times, `{count}`, its plugin was too late.
    InspectPluginLateCount = "production.inspector.plugin.late_count",
    InspectClearName = "production.inspector.panel.clear_name",
    InspectClear = "production.inspector.panel.clear",
    InspectMaskChannel = "production.inspector.panel.mask_channel",
    InspectChannel = "production.inspector.panel.channel",
    InspectAlpha = "production.inspector.panel.alpha",
    InspectLuma = "production.inspector.panel.luma",
    InspectMaskChannelName = "production.inspector.panel.mask_channel_name",
    InspectInvertName = "production.inspector.panel.invert_name",
    InspectInvert = "production.inspector.panel.invert",
    InspectTitle = "production.inspector.panel.title",
    InspectFilters = "production.inspector.panel.filters",
    InspectNoFilter = "production.inspector.panel.no_filter",
    InspectNoSource = "production.inspector.panel.no_source",
    InspectNotApplied = "production.inspector.panel.not_applied",
    InspectMagenta = "production.inspector.panel.magenta",
    InspectReconnectName = "production.inspector.panel.reconnect_name",
    /// The transform editor (ADR-0272).
    /// The transform editor's heading with nothing selected.
    TransformTitle = "production.transform.title",
    /// The transform editor's accessible name, `{name}` what it edits.
    TransformDialogName = "production.transform.dialog_name",
    /// The heading of several items, `{count}` how many.
    TransformSeveral = "production.transform.several",
    /// The editor with nothing selected.
    TransformNothing = "production.transform.nothing",
    /// The button that closes the editor.
    TransformClose = "production.transform.close",
    /// The Close button's accessible name.
    TransformCloseName = "production.transform.close_name",
    /// The position's caption.
    TransformPosition = "production.transform.position",
    /// The size's caption.
    TransformSize = "production.transform.size",
    /// The rotation's caption and field name.
    TransformRotation = "production.transform.rotation",
    /// The caption of the alignment that pins the position.
    TransformAlignment = "production.transform.alignment",
    /// The crop's caption.
    TransformCrop = "production.transform.crop",
    /// The bounds' caption.
    TransformBounds = "production.transform.bounds",
    /// The bounds size's caption.
    TransformBoundsSize = "production.transform.bounds_size",
    /// The caption of the content's alignment in its bounds.
    TransformBoundsAlignment = "production.transform.bounds_alignment",
    /// The short label of the X field.
    TransformX = "production.transform.x",
    /// The short label of the Y field.
    TransformY = "production.transform.y",
    /// The short label of a width field.
    TransformWidth = "production.transform.width",
    /// The short label of a height field.
    TransformHeight = "production.transform.height",
    /// The X field's accessible name.
    TransformPositionX = "production.transform.position_x",
    /// The Y field's accessible name.
    TransformPositionY = "production.transform.position_y",
    /// The width field's accessible name.
    TransformWidthName = "production.transform.width_name",
    /// The height field's accessible name.
    TransformHeightName = "production.transform.height_name",
    /// A crop field's accessible name.
    TransformCropLeft = "production.transform.crop_left",
    /// A crop field's accessible name.
    TransformCropTop = "production.transform.crop_top",
    /// A crop field's accessible name.
    TransformCropRight = "production.transform.crop_right",
    /// A crop field's accessible name.
    TransformCropBottom = "production.transform.crop_bottom",
    /// The bounds width field's accessible name.
    TransformBoundsWidth = "production.transform.bounds_width",
    /// The bounds height field's accessible name.
    TransformBoundsHeight = "production.transform.bounds_height",
    /// An alignment.
    TransformTopLeft = "production.transform.top_left",
    /// An alignment, and a crop field's label.
    TransformTop = "production.transform.top",
    /// An alignment.
    TransformTopRight = "production.transform.top_right",
    /// An alignment, and a crop field's label.
    TransformLeft = "production.transform.left",
    /// An alignment.
    TransformCenter = "production.transform.center",
    /// An alignment, and a crop field's label.
    TransformRight = "production.transform.right",
    /// An alignment.
    TransformBottomLeft = "production.transform.bottom_left",
    /// An alignment, and a crop field's label.
    TransformBottom = "production.transform.bottom",
    /// An alignment.
    TransformBottomRight = "production.transform.bottom_right",
    /// No bounds.
    TransformBoundsNone = "production.transform.bounds_none",
    /// Bounds the content fills exactly.
    TransformBoundsStretch = "production.transform.bounds_stretch",
    /// Bounds the content fits inside.
    TransformBoundsContain = "production.transform.bounds_contain",
    /// Bounds the content covers.
    TransformBoundsCover = "production.transform.bounds_cover",
    /// Bounds whose width the content takes.
    TransformBoundsFitWidth = "production.transform.bounds_fit_width",
    /// Bounds whose height the content takes.
    TransformBoundsFitHeight = "production.transform.bounds_fit_height",
    /// The caption of the buttons that align one item on the canvas.
    TransformAlignOnCanvas = "production.transform.align_on_canvas",
    /// The caption of the buttons that align several items.
    TransformAlignTogether = "production.transform.align_together",
    /// A button that aligns left edges.
    TransformAlignLeft = "production.transform.align_left",
    /// A button that aligns vertical centre lines.
    TransformAlignCenter = "production.transform.align_center",
    /// A button that aligns right edges.
    TransformAlignRight = "production.transform.align_right",
    /// A button that aligns top edges.
    TransformAlignTop = "production.transform.align_top",
    /// A button that aligns horizontal centre lines.
    TransformAlignMiddle = "production.transform.align_middle",
    /// A button that aligns bottom edges.
    TransformAlignBottom = "production.transform.align_bottom",
    /// The button that resets the transform.
    TransformReset = "production.transform.reset",
    /// The Reset button's accessible name.
    TransformResetName = "production.transform.reset_name",
    /// A note on an item that is hidden or whose size is not known.
    TransformNotShown = "production.transform.not_shown",
    /// A note on a locked item.
    TransformLockedNote = "production.transform.locked_note",
    /// A note on several items, some locked.
    TransformSomeLocked = "production.transform.some_locked",
    /// A typed value that is not a number.
    TransformNotANumber = "production.transform.not_a_number",
    /// A typed value the item cannot take.
    TransformOutOfRange = "production.transform.out_of_range",
    /// A change refused because an item is locked.
    TransformLockedNotice = "production.transform.locked_notice",
    /// A change the scene refused.
    TransformNotApplied = "production.transform.not_applied",
    /// The scale filter's caption, and its entry in an item's menu
    /// (ADR-0293).
    ScaleFilterTitle = "production.scale_filter.title",
    ScaleFilterAutomatic = "production.scale_filter.automatic",
    ScaleFilterNearest = "production.scale_filter.nearest",
    ScaleFilterBilinear = "production.scale_filter.bilinear",
    ScaleFilterBicubic = "production.scale_filter.bicubic",
    ScaleFilterArea = "production.scale_filter.area",
    // Production: the chat panel and the chat widget (ADR-0232).
    ChatTitleGlobal = "production.chat.title_global",
    ChatTitleProvider = "production.chat.title_provider",
    ChatHide = "production.chat.hide",
    ChatPin = "production.chat.pin",
    ChatUnpin = "production.chat.unpin",
    ChatPinned = "production.chat.pinned",
    ChatNotConnected = "production.chat.not_connected",
    ChatNotConnectedBody = "production.chat.not_connected_body",
    ChatNoMessages = "production.chat.no_messages",
    ChatNoMessagesBody = "production.chat.no_messages_body",
    ChatNoMatch = "production.chat.no_match",
    ChatRemoved = "production.chat.removed",
    ChatShowingLast = "production.chat.showing_last",
    /// The button that goes to the newest message, `{count}` came since.
    ChatNewMessages = "production.chat.new_messages",
    ChatChannelsJoined = "production.chat.channels_joined",
    /// A chat whose connection was given up, `{channel}` and `{reason}`, a
    /// whole sentence.
    ChatFailed = "production.chat.failed",
    ChatSignInToUse = "production.chat.sign_in_to_use",
    /// A chat whose channel name the platform refuses.
    ChatBadChannel = "production.chat.bad_channel",
    /// A chat only read since its account's sign-in stopped working.
    ChatSignedOut = "production.chat.signed_out",
    /// The button that joins the chats that gave up again.
    ChatTryAgain = "production.chat.try_again",
    /// A chat that dropped or was not reached yet, `{reason}` a sentence.
    ChatReconnecting = "production.chat.reconnecting",
    ChatNotSent = "production.chat.not_sent",
    ChatWriteOnly = "production.chat.write_only",
    ChatNotLive = "production.chat.not_live",
    ChatBadgeBroadcaster = "production.chat.badge_broadcaster",
    ChatBadgeModerator = "production.chat.badge_moderator",
    ChatBadgeVip = "production.chat.badge_vip",
    ChatBadgeSubscriber = "production.chat.badge_subscriber",
    ChatBadgeVerified = "production.chat.badge_verified",
    ChatAllPlatforms = "production.chat.all_platforms",
    ChatSearch = "production.chat.search",
    ChatUser = "production.chat.user",
    ChatLinksAny = "production.chat.links_any",
    ChatLinksOnly = "production.chat.links_only",
    ChatLinksNone = "production.chat.links_none",
    ChatEmotePictures = "production.chat.emote_pictures",
    ChatAvatars = "production.chat.avatars",
    ChatPicturesNote = "production.chat.pictures_note",
    ChatSendTo = "production.chat.send_to",
    ChatNoTargets = "production.chat.no_targets",
    ChatReadOnly = "production.chat.read_only",
    ChatMessage = "production.chat.message",
    ChatSend = "production.chat.send",
    ChatSent = "production.chat.sent",
    /// Under the channels that refused, when others took the message.
    ChatSentToOthers = "production.chat.sent_to_others",
    ChatWriteFirst = "production.chat.write_first",
    ChatTooLong = "production.chat.too_long",
    ChatChooseTarget = "production.chat.choose_target",
    ChatOutcome = "production.chat.outcome",
    ChatReasonNotJoined = "production.chat.reason_not_joined",
    ChatReasonReadOnly = "production.chat.reason_read_only",
    ChatReasonNotSignedIn = "production.chat.reason_not_signed_in",
    ChatReasonTooLong = "production.chat.reason_too_long",
    ChatReasonRateLimited = "production.chat.reason_rate_limited",
    ChatReasonNetwork = "production.chat.reason_network",
    ChatReasonTls = "production.chat.reason_tls",
    ChatReasonCertificate = "production.chat.reason_certificate",
    ChatReasonRefused = "production.chat.reason_refused",
    ChatReasonProtocol = "production.chat.reason_protocol",
    ChatReasonClosed = "production.chat.reason_closed",
    ChatReasonInvalidChannel = "production.chat.reason_invalid_channel",
    ChatReasonQuotaUsed = "production.chat.reason_quota_used",
    ChatReasonMessageRefused = "production.chat.reason_message_refused",
    ChatTimeUtc = "production.chat.time_utc",
    ChatMessageLabel = "production.chat.message_label",
    // Its search, its options and its emoji picker (ADR-0444).
    /// Every platform, or messages with and without links: one word.
    ChatAll = "production.chat.all",
    ChatSearchOpen = "production.chat.search_open",
    ChatSearchActive = "production.chat.search_active",
    /// The button of the pictures' switches.
    ChatOptions = "production.chat.options",
    ChatLinks = "production.chat.links",
    ChatClearFilters = "production.chat.clear_filters",
    ChatOpenDestinations = "production.chat.open_destinations",
    /// How long the message typed is, near the limit.
    ChatCount = "production.chat.count",
    /// The button that opens the emoji picker.
    ChatEmoji = "production.chat.emoji",
    ChatEmojiSearch = "production.chat.emoji_search",
    ChatEmojiNone = "production.chat.emoji_none",
    ChatEmojiFound = "production.chat.emoji_found",
    ChatEmojiRecent = "production.chat.emoji_recent",
    ChatEmojiEmotes = "production.chat.emoji_emotes",
    ChatEmojiSmileys = "production.chat.emoji_smileys",
    ChatEmojiGestures = "production.chat.emoji_gestures",
    ChatEmojiGaming = "production.chat.emoji_gaming",
    ChatEmojiNature = "production.chat.emoji_nature",
    ChatEmojiFood = "production.chat.emoji_food",
    ChatEmojiObjects = "production.chat.emoji_objects",
    ChatEmojiSymbols = "production.chat.emoji_symbols",
    // The chat and alert widget editors, and the alerts drawn on the
    // canvas (ADR-0239).
    SourceKindAlertWidget = "production.scenes.source_kind_alert_widget",
    WidgetFont = "production.widget.font",
    WidgetFontSans = "production.widget.font_sans",
    WidgetFontSerif = "production.widget.font_serif",
    WidgetFontMonospace = "production.widget.font_monospace",
    WidgetTextSize = "production.widget.text_size",
    WidgetLarger = "production.widget.larger",
    WidgetSmaller = "production.widget.smaller",
    WidgetLargest = "production.widget.largest",
    WidgetSmallest = "production.widget.smallest",
    WidgetTextColor = "production.widget.text_color",
    WidgetBackground = "production.widget.background",
    WidgetOpacityValue = "production.widget.opacity_value",
    WidgetMarginValue = "production.widget.margin_value",
    WidgetColorWhite = "production.widget.color_white",
    WidgetColorBlack = "production.widget.color_black",
    WidgetColorViolet = "production.widget.color_violet",
    WidgetColorYellow = "production.widget.color_yellow",
    WidgetColorGrey = "production.widget.color_grey",
    WidgetColorOther = "production.widget.color_other",
    WidgetBackgroundNone = "production.widget.background_none",
    WidgetBackgroundDim = "production.widget.background_dim",
    WidgetBackgroundDark = "production.widget.background_dark",
    WidgetOn = "production.widget.on",
    WidgetOff = "production.widget.off",
    WidgetShown = "production.widget.shown",
    WidgetHidden = "production.widget.hidden",
    WidgetSizeCaption = "production.widget.size_caption",
    WidgetLayoutLandscape = "production.widget.layout_landscape",
    WidgetLayoutPortrait = "production.widget.layout_portrait",
    ChatWidgetAuthorColors = "production.chat_widget.author_colors",
    ChatWidgetSpacingValue = "production.chat_widget.spacing_value",
    ChatWidgetBadges = "production.chat_widget.badges",
    ChatWidgetLifetimeValue = "production.chat_widget.lifetime_value",
    ChatWidgetLifetimeForever = "production.chat_widget.lifetime_forever",
    ChatWidgetCountValue = "production.chat_widget.count_value",
    ChatWidgetLinks = "production.chat_widget.links",
    ChatWidgetPortrait = "production.chat_widget.portrait",
    ChatWidgetPortraitItem = "production.chat_widget.portrait_item",
    ChatWidgetPortraitTop = "production.chat_widget.portrait_top",
    ChatWidgetPortraitMiddle = "production.chat_widget.portrait_middle",
    ChatWidgetPortraitBottom = "production.chat_widget.portrait_bottom",
    AlertWidgetAccent = "production.alert_widget.accent",
    AlertWidgetAnimation = "production.alert_widget.animation",
    AlertAnimationNone = "production.alert.animation_none",
    AlertAnimationFade = "production.alert.animation_fade",
    AlertAnimationSlide = "production.alert.animation_slide",
    AlertAnimationPop = "production.alert.animation_pop",
    AlertWidgetShownValue = "production.alert_widget.shown_value",
    AlertWidgetGapValue = "production.alert_widget.gap_value",
    AlertWidgetPerMinuteValue = "production.alert_widget.per_minute_value",
    AlertWidgetMessages = "production.alert_widget.messages",
    AlertWidgetKinds = "production.alert_widget.kinds",
    /// Which platform tells which alerts.
    AlertWidgetFrom = "production.alert_widget.from",
    AlertWidgetNotFrom = "production.alert_widget.not_from",
    /// Said by the widgets fed by the chats, joined once opened.
    WidgetNeedsChat = "production.widget.needs_chat",
    AlertKindFollow = "production.alert.kind_follow",
    AlertKindSubscription = "production.alert.kind_subscription",
    AlertKindGifted = "production.alert.kind_gifted",
    AlertKindRaid = "production.alert.kind_raid",
    AlertKindCheer = "production.alert.kind_cheer",
    AlertKindDonation = "production.alert.kind_donation",
    AlertWidgetTestSection = "production.alert_widget.test_section",
    AlertWidgetTestCaption = "production.alert_widget.test_caption",
    AlertWidgetTest = "production.alert_widget.test",
    AlertWidgetSkip = "production.alert_widget.skip",
    AlertWidgetClear = "production.alert_widget.clear",
    AlertTestQueued = "production.alert.test_queued",
    AlertTestQueueFull = "production.alert.test_queue_full",
    AlertTestNoWidget = "production.alert.test_no_widget",
    AlertTestNotDrawn = "production.alert.test_not_drawn",
    AlertPhraseFollow = "production.alert.phrase_follow",
    AlertPhraseFollows = "production.alert.phrase_follows",
    AlertPhraseFollowAndOne = "production.alert.phrase_follow_and_one",
    AlertPhraseSubscription = "production.alert.phrase_subscription",
    AlertPhraseResubscription = "production.alert.phrase_resubscription",
    AlertPhraseGiftedSubscription = "production.alert.phrase_gifted_subscription",
    AlertPhraseGiftedSubscriptions = "production.alert.phrase_gifted_subscriptions",
    AlertPhraseOneSubscriptionGiven = "production.alert.phrase_one_subscription_given",
    AlertPhraseRaid = "production.alert.phrase_raid",
    AlertPhraseRaidOfOne = "production.alert.phrase_raid_of_one",
    AlertPhraseCheer = "production.alert.phrase_cheer",
    AlertPhraseCheerOfOne = "production.alert.phrase_cheer_of_one",
    AlertPhraseDonation = "production.alert.phrase_donation",
    AlertTestName = "production.alert.test_name",
    AlertTestMessage = "production.alert.test_message",

    /// The Instant Delay page's name in the rail (ADR-0225).
    CategoryInstantDelay = "settings.category.instant_delay",
    /// What the Instant Delay page covers.
    CategoryInstantDelaySummary = "settings.category.instant_delay_summary",
    /// The words that find the Instant Delay page.
    SearchWordsInstantDelay = "settings.search.words.instant_delay",
    SearchWordsDelayPerformance = "settings.search.words.delay_performance",
    /// The line saying no controller applies the settings yet.
    DelayNotRunning = "settings.delay.not_running",
    /// The page's line when the app delays the stream: when the saved
    /// delay applies.
    DelayAppliesAtGoLive = "settings.delay.applies_at_go_live",
    /// Before the first read.
    DelayReading = "settings.delay.reading",
    /// The delay section's header.
    DelaySection = "settings.delay.section",
    /// The unit choice's title.
    DelayUnitTitle = "settings.delay.unit.title",
    /// The unit of whole seconds.
    DelayUnitSeconds = "settings.delay.unit.seconds",
    /// The unit of minutes and seconds.
    DelayUnitMinutes = "settings.delay.unit.minutes",
    /// The seconds field's label.
    DelaySecondsLabel = "settings.delay.seconds.label",
    /// Under the seconds field.
    DelaySecondsHelp = "settings.delay.seconds.help",
    /// The MM:SS field's label.
    DelayMinutesLabel = "settings.delay.minutes.label",
    /// Under the MM:SS field.
    DelayMinutesHelp = "settings.delay.minutes.help",
    /// A delay in whole seconds, `{seconds}`.
    DelaySecondsValue = "settings.delay.seconds.value",
    /// The slider's accessible name.
    DelaySliderName = "settings.delay.slider",
    /// The step button that takes a second away.
    DelayLess = "settings.delay.less",
    /// The step button that adds a second.
    DelayMore = "settings.delay.more",
    /// The button that puts the saved delay back in the fields.
    DelayRevert = "settings.delay.revert",
    /// After a save.
    DelaySaved = "settings.delay.saved",
    /// A save the port refused, with its `{reason}`.
    DelayNotSaved = "settings.delay.not_saved",
    /// Nothing typed (`DelayError::Empty`).
    DelayErrorEmpty = "settings.delay.error.empty",
    /// A negative delay (`DelayError::Negative`).
    DelayErrorNegative = "settings.delay.error.negative",
    /// A fraction of a second (`DelayError::Fraction`).
    DelayErrorFraction = "settings.delay.error.fraction",
    /// Above 1200 s (`DelayError::AboveMaximum`).
    DelayErrorAboveMaximum = "settings.delay.error.above_maximum",
    /// Seconds of MM:SS above 59 (`DelayError::SecondsField`).
    DelayErrorSecondsField = "settings.delay.error.seconds_field",
    /// Neither seconds nor MM:SS (`DelayError::Invalid`).
    DelayErrorInvalid = "settings.delay.error.invalid",
    /// Asks before a large drop from `{from}` to `{to}`.
    DelayDropQuestion = "settings.delay.drop.question",
    /// Keeps the delay `{from}`.
    DelayDropKeep = "settings.delay.drop.keep",
    /// Lowers the delay to `{to}`.
    DelayDropConfirm = "settings.delay.drop.confirm",
    /// The confirmation section's header.
    DelayDropSection = "settings.delay.drop.section",
    /// The switch that asks before a large drop.
    DelayDropAsk = "settings.delay.drop.ask",
    /// What counts as a large drop.
    DelayDropAskHelp = "settings.delay.drop.ask_help",
    /// The presets section's header.
    DelayPresetsSection = "settings.delay.presets.section",
    /// No preset kept yet.
    DelayPresetsNone = "settings.delay.presets.none",
    /// The new preset's name field.
    DelayPresetNameLabel = "settings.delay.presets.name_label",
    /// Under the new preset's name field.
    DelayPresetNameHelp = "settings.delay.presets.name_help",
    /// Adds the delay typed above as a preset.
    DelayPresetAdd = "settings.delay.presets.add",
    /// Puts a preset's delay in the fields.
    DelayPresetUse = "settings.delay.presets.use",
    /// Its accessible name: `{name}` and its `{delay}`.
    DelayPresetUseName = "settings.delay.presets.use_name",
    /// Opens a preset's rename field.
    DelayPresetRename = "settings.delay.presets.rename",
    /// Its accessible name, `{name}`.
    DelayPresetRenameName = "settings.delay.presets.rename_name",
    /// The rename field's label.
    DelayPresetRenameLabel = "settings.delay.presets.rename_label",
    /// Closes the rename field.
    DelayPresetRenameCancel = "settings.delay.presets.rename_cancel",
    /// Deletes a preset.
    DelayPresetDelete = "settings.delay.presets.delete",
    /// Its accessible name, `{name}`.
    DelayPresetDeleteName = "settings.delay.presets.delete_name",
    /// A name left empty.
    DelayPresetNameEmpty = "settings.delay.presets.name_empty",
    /// A name too long.
    DelayPresetNameTooLong = "settings.delay.presets.name_too_long",
    /// A name with a line break or another control character.
    DelayPresetNameControl = "settings.delay.presets.name_control",
    /// A name another preset has.
    DelayPresetNameTaken = "settings.delay.presets.name_taken",
    /// The list is full.
    DelayPresetFull = "settings.delay.presets.full",
    /// A preset gone from the list.
    DelayPresetMissing = "settings.delay.presets.missing",
    /// Starts recording the shortcut of a preset without one (ADR-0302).
    DelayPresetKeysSet = "settings.delay.presets.keys.set",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysSetName = "settings.delay.presets.keys.set_name",
    /// Starts recording another shortcut.
    DelayPresetKeysChange = "settings.delay.presets.keys.change",
    /// Its accessible name; `{name}` is the preset, `{keys}` its shortcut.
    DelayPresetKeysChangeName = "settings.delay.presets.keys.change_name",
    /// Stops recording.
    DelayPresetKeysCancel = "settings.delay.presets.keys.cancel",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysCancelName = "settings.delay.presets.keys.cancel_name",
    /// Takes the shortcut away.
    DelayPresetKeysRemove = "settings.delay.presets.keys.remove",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysRemoveName = "settings.delay.presets.keys.remove_name",
    /// In the field that records the keys.
    DelayPresetKeysPress = "settings.delay.presets.keys.press",
    /// The field's accessible name; `{name}` is the preset.
    DelayPresetKeysPressName = "settings.delay.presets.keys.press_name",
    /// Keys a shortcut of the tab has; `{keys}`.
    DelayPresetKeysHeld = "settings.delay.presets.keys.held",
    /// Keys another preset has; `{keys}`, `{name}` is that preset.
    DelayPresetKeysHeldBy = "settings.delay.presets.keys.held_by",
    /// Keys no shortcut may have; `{keys}`.
    DelayPresetKeysRefused = "settings.delay.presets.keys.refused",
    /// A saved shortcut that does nothing since another took its keys.
    DelayPresetKeysIdle = "settings.delay.presets.keys.idle",
    /// Keys the preferences do not keep.
    DelayPresetKeysInvalid = "settings.delay.presets.keys.invalid",
    /// Another preset was given these keys meanwhile.
    DelayPresetKeysTaken = "settings.delay.presets.keys.taken",
    /// The ring file folder section's header (ADR-0242).
    DelayFolderSection = "settings.delay.folder.section",
    /// What the ring file is.
    DelayFolderHelp = "settings.delay.folder.help",
    /// Before the folder is read.
    DelayFolderReading = "settings.delay.folder.reading",
    /// The folder is the default one.
    DelayFolderOriginDefault = "settings.delay.folder.origin_default",
    /// No folder chosen and no cache folder.
    DelayFolderNone = "settings.delay.folder.none",
    /// Free space, `{free}` and `{total}` whole gigabytes.
    DelayFolderFree = "settings.delay.folder.free",
    /// Free space that could not be read.
    DelayFolderFreeUnknown = "settings.delay.folder.free_unknown",
    /// The button that picks a folder.
    DelayFolderChoose = "settings.delay.folder.choose",
    /// The button that goes back to the default folder.
    DelayFolderUseDefault = "settings.delay.folder.use_default",
    /// No folder can be chosen in this build.
    DelayFolderUnavailable = "settings.delay.folder.unavailable",
    /// How the delayed content is kept (ADR-0302).
    DelayStorageSection = "settings.delay.storage.section",
    /// The title of the choice of the profile.
    DelayProfileTitle = "settings.delay.storage.profile.title",
    /// The Competitive profile.
    DelayProfileCompetitive = "settings.delay.storage.profile.competitive",
    /// The Balanced profile.
    DelayProfileBalanced = "settings.delay.storage.profile.balanced",
    /// What the Competitive profile does.
    DelayProfileCompetitiveHelp = "settings.delay.storage.profile.competitive_help",
    /// What the Balanced profile does.
    DelayProfileBalancedHelp = "settings.delay.storage.profile.balanced_help",
    /// The title of the choice of the storage.
    DelayStorageTitle = "settings.delay.storage.mode.title",
    /// The disk only.
    DelayStorageDisk = "settings.delay.storage.mode.disk",
    /// The disk and a window of memory.
    DelayStorageHybrid = "settings.delay.storage.mode.hybrid",
    /// Memory only.
    DelayStorageMemory = "settings.delay.storage.mode.memory",
    /// What the disk alone does.
    DelayStorageDiskHelp = "settings.delay.storage.mode.disk_help",
    /// The switch of performance mode (ADR-0414), and what it does.
    DelayPerformance = "settings.delay.performance",
    DelayPerformanceOnHelp = "settings.delay.performance.on_help",
    DelayPerformanceOffHelp = "settings.delay.performance.off_help",
    DelayPerformanceWhere = "settings.delay.performance.where",
    /// What the disk and memory do.
    DelayStorageHybridHelp = "settings.delay.storage.mode.hybrid_help",
    /// What memory alone does.
    DelayStorageMemoryHelp = "settings.delay.storage.mode.memory_help",
    /// The memory limit's field.
    DelayMemoryLimitLabel = "settings.delay.storage.memory.label",
    /// Under it; `{least}` and `{most}` are its bounds.
    DelayMemoryLimitHelp = "settings.delay.storage.memory.help",
    /// A memory limit that does not read; `{least}`, `{most}`.
    DelayMemoryLimitRefused = "settings.delay.storage.memory.refused",
    /// The disk limit's field.
    DelayDiskLimitLabel = "settings.delay.storage.disk.label",
    /// Under it; `{disk}` is the largest.
    DelayDiskLimitHelp = "settings.delay.storage.disk.help",
    /// A disk limit that does not read; `{disk}`.
    DelayDiskLimitRefused = "settings.delay.storage.disk.refused",
    /// What a delay takes; `{delay}`, `{rate}`, `{disk}`, `{memory}`.
    DelayEstimateDisk = "settings.delay.storage.estimate.disk",
    /// What a delay kept in memory takes; `{delay}`, `{rate}`, `{memory}`.
    DelayEstimateMemory = "settings.delay.storage.estimate.memory",
    /// What it writes; `{second}`, `{hour}`.
    DelayEstimateWrites = "settings.delay.storage.estimate.writes",
    /// The limits do not hold the delay.
    DelayEstimateOver = "settings.delay.storage.estimate.over",
    /// The policy could not be read; `{reason}` is the port's.
    DelayPolicyNotRead = "settings.delay.storage.not_read",
    /// The policy could not be saved; `{reason}` is the port's.
    DelayPolicyNotSaved = "settings.delay.storage.not_saved",
    /// What plays beside the delayed content (ADR-0301).
    DelayEffectsSection = "settings.delay.effects.section",
    /// The Competitive profile plays stored packets alone.
    DelayEffectsCompetitive = "settings.delay.effects.competitive",
    /// What only the Cinematic profile plays.
    DelayEffectsBalanced = "settings.delay.effects.balanced",
    /// The Cinematic profile.
    DelayProfileCinematic = "settings.delay.effects.cinematic",
    /// What the Cinematic profile does.
    DelayProfileCinematicHelp = "settings.delay.effects.cinematic_help",
    /// The title of the choice of the filler.
    DelayFiller = "settings.delay.effects.filler.title",
    /// The last moments again.
    DelayFillerReplay = "settings.delay.effects.filler.replay",
    /// A file of the user.
    DelayFillerMedia = "settings.delay.effects.filler.media",
    /// A scene.
    DelayFillerScene = "settings.delay.effects.filler.scene",
    /// What the last moments are.
    DelayFillerReplayHelp = "settings.delay.effects.filler.replay_help",
    /// What a file does.
    DelayFillerMediaHelp = "settings.delay.effects.filler.media_help",
    /// What a scene does.
    DelayFillerSceneHelp = "settings.delay.effects.filler.scene_help",
    /// Picks the file.
    DelayFillerChooseFile = "settings.delay.effects.filler.choose",
    /// The file dialog's button.
    DelayFillerPrompt = "settings.delay.effects.filler.prompt",
    /// There is no scene.
    DelayFillerNoScene = "settings.delay.effects.filler.no_scene",
    /// The scene chosen was removed.
    DelayFillerSceneGone = "settings.delay.effects.filler.scene_gone",
    /// The title of how often a moment is replayed.
    DelayReplays = "settings.delay.effects.replays.title",
    /// Never replay.
    DelayReplaysNever = "settings.delay.effects.replays.never",
    /// What the count does.
    DelayReplaysHelp = "settings.delay.effects.replays.help",
    /// Replays only what was seen.
    DelayReplayBroadcastOnly = "settings.delay.effects.replays.seen",
    /// What it leaves out.
    DelayReplayBroadcastOnlyHelp = "settings.delay.effects.replays.seen_help",
    /// The REPLAY sign.
    DelayReplaySign = "settings.delay.effects.replays.sign",
    /// What the sign is.
    DelayReplaySignHelp = "settings.delay.effects.replays.sign_help",
    /// The title of the replays' speed.
    DelaySlowMotion = "settings.delay.effects.slow.title",
    /// What slow motion does.
    DelaySlowMotionHelp = "settings.delay.effects.slow.help",
    /// The content's own speed.
    DelayOwnSpeed = "settings.delay.effects.speed.own",
    /// The title of the catch-up's speed.
    DelayCatchUp = "settings.delay.effects.catch_up.title",
    /// What the catch-up does.
    DelayCatchUpHelp = "settings.delay.effects.catch_up.help",
    /// Drops frames.
    DelayCatchUpDrops = "settings.delay.effects.catch_up.drops",
    /// Jumps over marked spans.
    DelaySkipMarked = "settings.delay.effects.skip.title",
    /// When it does.
    DelaySkipMarkedHelp = "settings.delay.effects.skip.help",
    /// The marks of the quick control (ADR-0301).
    DelayMarksSection = "production.delay.marks.section",
    /// A menu.
    DelayMarkMenu = "production.delay.marks.menu",
    /// Matchmaking.
    DelayMarkMatchmaking = "production.delay.marks.matchmaking",
    /// A loading screen.
    DelayMarkLoading = "production.delay.marks.loading",
    /// Away.
    DelayMarkBrb = "production.delay.marks.brb",
    /// Never replayed.
    DelayMarkNeverReplay = "production.delay.marks.never",
    /// The sources kept live past the delay (ADR-0243).
    DelayLiveSection = "settings.delay.live.section",
    /// What keeping a source live does.
    DelayLiveHelp = "settings.delay.live.help",
    /// The Competitive profile keeps every source delayed.
    DelayLiveCompetitive = "settings.delay.live.competitive",
    /// An input that records a microphone; `{name}` is the input.
    DelayLiveMicrophone = "settings.delay.live.microphone",
    /// A bus, whose inputs all stay live; `{name}` is the bus.
    DelayLiveBus = "settings.delay.live.bus",
    /// The accessible name of a source's switch; `{name}`.
    DelayLiveKeep = "settings.delay.live.keep",
    /// The list of the channels that hear them.
    DelayLiveChannels = "settings.delay.live.channels",
    /// The accessible name of a channel's switch; `{name}`.
    DelayLiveChannel = "settings.delay.live.channel",
    /// The privacy question; `{inputs}` lists every input heard at once.
    DelayLiveQuestion = "settings.delay.live.question",
    /// The safe answer.
    DelayLiveKeepDelayed = "settings.delay.live.keep_delayed",
    /// The other answer.
    DelayLiveKeepLive = "settings.delay.live.keep_live",
    /// The answer no longer covers the choice.
    DelayLiveOutdated = "settings.delay.live.outdated",
    /// Asks the question again.
    DelayLiveAskAgain = "settings.delay.live.ask_again",
    /// The choice could not be read; `{reason}` is the port's.
    DelayLiveNotRead = "settings.delay.live.not_read",
    /// The choice could not be saved; `{reason}` is the port's.
    DelayLiveNotSaved = "settings.delay.live.not_saved",
    /// Reach a lower delay by dropping the end of each group of frames.
    DelayLowerGradual = "settings.delay.lower.gradual",
    /// Save what a skip to a lower delay jumps over.
    DelayLowerSave = "settings.delay.lower.save",
    /// What a channel does when its delayed content cannot be used.
    DelayFailureSection = "settings.delay.failure.section",
    /// The title of that choice.
    DelayFailureTitle = "settings.delay.failure.title",
    /// Fill, then go on.
    DelayFailureFill = "settings.delay.failure.fill",
    /// Stop the channel.
    DelayFailureStop = "settings.delay.failure.stop",
    /// What filling does.
    DelayFailureFillHelp = "settings.delay.failure.fill_help",
    /// What stopping does.
    DelayFailureStopHelp = "settings.delay.failure.stop_help",
    /// The section of the delay of each channel (ADR-0282).
    DelayPlanSection = "settings.delay.plan.section",
    /// What Competitive Protection does.
    DelayPlanHelp = "settings.delay.plan.help",
    /// The title of the choice between one delay and one each.
    DelayPlanModeTitle = "settings.delay.plan.mode.title",
    /// One delay for every channel.
    DelayPlanModeAll = "settings.delay.plan.mode.all",
    /// A delay of each channel's own.
    DelayPlanModeEach = "settings.delay.plan.mode.each",
    /// The minimum's field.
    DelayPlanMinimumLabel = "settings.delay.plan.minimum.label",
    /// Under the minimum's field.
    DelayPlanMinimumHelp = "settings.delay.plan.minimum.help",
    /// A public channel, in words.
    DelayPlanPublic = "settings.delay.plan.public",
    /// A custom server, in words.
    DelayPlanExempt = "settings.delay.plan.exempt",
    /// A channel the user covered with Competitive Protection, in words.
    DelayPlanCovered = "settings.delay.plan.covered",
    /// A channel the user left out of Competitive Protection, in words.
    DelayPlanLeftOut = "settings.delay.plan.left_out",
    /// The accessible name of the switch that covers a channel; `{name}`
    /// is the channel.
    DelayPlanCover = "settings.delay.plan.cover",
    /// The words before that switch.
    DelayPlanCoverShort = "settings.delay.plan.cover.short",
    /// A channel's delay field; `{name}` is the channel.
    DelayPlanChannelLabel = "settings.delay.plan.channel.label",
    /// The accessible name of a channel's switch; `{name}` is the channel.
    DelayPlanAllowBelow = "settings.delay.plan.allow_below",
    /// The words next to that switch.
    DelayPlanAllowBelowShort = "settings.delay.plan.allow_below_short",
    /// A public channel below the minimum; `{name}`, `{seconds}`,
    /// `{minimum}`.
    DelayPlanBelowMinimum = "settings.delay.plan.below_minimum",
    /// A public channel raised to the minimum; `{name}`, `{minimum}`.
    DelayPlanRaised = "settings.delay.plan.raised",
    /// A channel a delay takes off its canvas; `{name}`, `{program}`,
    /// `{canvas}`.
    DelayPlanOtherCanvas = "settings.delay.plan.other_canvas",
    /// No channel to list.
    DelayPlanNoChannels = "settings.delay.plan.no_channels",
    /// The plan could not be read; `{reason}` is the port's.
    DelayPlanNotRead = "settings.delay.plan.not_read",
    /// The plan could not be saved; `{reason}` is the port's.
    DelayPlanNotSaved = "settings.delay.plan.not_saved",
    /// The plan holds as many channels as it keeps.
    DelayPlanTooMany = "settings.delay.plan.too_many",
    /// The question before a change with a large drop; `{name}` is the
    /// channel, `{seconds}` the delay it would play.
    DelayPlanQuestion = "settings.delay.plan.question",
    /// The quick control with no delay (ADR-0236).
    DelayQuickOff = "production.delay.off",
    /// A `{delay}` set before the stream goes live.
    DelayQuickReady = "production.delay.ready",
    /// The delay builds, `{left}` to go.
    DelayQuickBuilding = "production.delay.building",
    /// The delay builds, time left unknown.
    DelayQuickBuildingUntimed = "production.delay.building_untimed",
    /// Protected at the current `{delay}`.
    DelayQuickProtected = "production.delay.protected",
    /// Protected at `{delay}`, going to `{target}`.
    DelayQuickProtectedTo = "production.delay.protected_to",
    /// Protected at `{delay}` while other channels stream live.
    DelayQuickPartly = "production.delay.partly",
    /// The delay goes down to `{delay}`.
    DelayQuickLowering = "production.delay.lowering",
    /// Going back to no delay.
    DelayQuickReturning = "production.delay.returning",
    /// The destination reconnects.
    DelayQuickReconnecting = "production.delay.reconnecting",
    /// The delayed output stops.
    DelayQuickStopping = "production.delay.stopping",
    /// The delayed data cannot be used: filler plays.
    DelayQuickDegraded = "production.delay.degraded",
    /// No fallback is left: the destination is suspended.
    DelayQuickSuspended = "production.delay.suspended",
    /// The store's medium is gone.
    DelayQuickStorageLost = "production.delay.storage_lost",
    /// The leak guard refused a packet.
    DelayQuickNotProtected = "production.delay.not_protected",
    /// The protection, when no delay is asked.
    DelayQuickProtectionOff = "production.delay.protection.off",
    /// The protection, asked and not built.
    DelayQuickProtectionRequested = "production.delay.protection.requested",
    /// The protection, in force.
    DelayQuickProtectionActive = "production.delay.protection.active",
    /// The protection, in force while other channels stream live.
    DelayQuickProtectionPartly = "production.delay.protection.partly",
    /// The protection, broken.
    DelayQuickProtectionViolated = "production.delay.protection.violated",
    /// The `{current}` and the `{target}` delay.
    DelayQuickDetail = "production.delay.detail",
    /// The control's accessible name: `{name}`, `{state}`, `{detail}`, `{protection}`.
    DelayQuickSentence = "production.delay.sentence",
    /// Each channel has a delay of its own.
    DelayQuickEach = "production.delay.each",
    /// A delay of whole `{minutes}`.
    DelayQuickMinutes = "production.delay.minutes",
    /// A delay of `{minutes}` and `{seconds}`.
    DelayQuickMinutesSeconds = "production.delay.minutes_seconds",
    /// Closes the panel.
    DelayPanelClose = "production.delay.panel.close",
    /// The accessible name of the field.
    DelayPanelField = "production.delay.panel.field",
    /// The unit beside the field.
    DelayPanelSeconds = "production.delay.panel.seconds",
    /// The accessible name of the slider.
    DelayPanelSlider = "production.delay.panel.slider",
    /// The accessible name of the common delays.
    DelayPanelCommon = "production.delay.panel.common",
    /// Which channels the delay is for.
    DelayPanelApplyTo = "production.delay.panel.apply_to",
    /// The delay is for all the channels.
    DelayPanelAll = "production.delay.panel.all",
    /// The delay is for one channel.
    DelayPanelOne = "production.delay.panel.one",
    /// A channel without a delay, in the list.
    DelayPanelNoDelay = "production.delay.panel.no_delay",
    /// A channel that is switched off, in the list.
    DelayPanelChannelOff = "production.delay.panel.channel_off",
    /// Why one channel cannot be chosen: the relay.
    DelayPanelRelay = "production.delay.panel.relay",
    /// The user has no channel.
    DelayPanelNoChannel = "production.delay.panel.no_channel",
    /// What all the channels do with `{delay}`.
    DelayPanelAllDelay = "production.delay.panel.all_delay",
    /// What all the channels do without a delay.
    DelayPanelAllLive = "production.delay.panel.all_live",
    /// All the channels are chosen while each has its own delay.
    DelayPanelEach = "production.delay.panel.each",
    /// What the channel `{name}` will do with `{delay}`.
    DelayPanelOneDelay = "production.delay.panel.one_delay",
    /// What the channel `{name}` will do without a delay.
    DelayPanelOneLive = "production.delay.panel.one_live",
    /// The channel `{name}` streams `{delay}` behind.
    DelayPanelPlays = "production.delay.panel.plays",
    /// The channel `{name}` is `{current}` behind and goes to `{delay}`.
    DelayPanelGoing = "production.delay.panel.going",
    /// The channel `{name}` streams without a delay.
    DelayPanelLiveNow = "production.delay.panel.live_now",
    /// The channel `{name}` was suspended.
    DelayPanelSuspended = "production.delay.panel.suspended",
    /// The channel `{name}` is not in the running stream.
    DelayPanelNotInStream = "production.delay.panel.not_in_stream",
    /// The Competitive Protection minimum, `{delay}`, raised it.
    DelayPanelRaised = "production.delay.panel.raised",
    /// Below the Competitive Protection minimum, `{delay}`.
    DelayPanelBelow = "production.delay.panel.below",
    /// A `{delay}` chosen with the keyboard waits for Enter.
    DelayPanelEnter = "production.delay.panel.enter",
    /// The slider is held.
    DelayPanelRelease = "production.delay.panel.release",
    /// The delay was sent and is not in force yet.
    DelayPanelSending = "production.delay.panel.sending",
    /// Asks before a large drop of the channel `{name}` to `{delay}`.
    DelayPanelQuestion = "production.delay.panel.question",
    /// Unfolds the last part of the panel.
    DelayPanelMore = "production.delay.panel.more",
    /// The preset with no delay.
    DelayQuickPresetOff = "production.delay.preset_off",
    /// Return to live.
    DelayQuickReturnToLive = "production.delay.return_to_live",
    /// Emergency protection.
    DelayQuickEmergency = "production.delay.emergency",
    /// Asks before a large drop to `{delay}`.
    DelayQuickQuestion = "production.delay.question",
    /// Keeps the delay, the safe answer.
    DelayQuickKeep = "production.delay.keep",
    /// Lowers it.
    DelayQuickLower = "production.delay.lower",
    /// No Instant Delay runs in this build.
    DelayQuickUnavailable = "production.delay.unavailable",
    /// The delay goes down little by little, with the time it still takes.
    DelayQuickCatchingUp = "production.delay.catching_up",
    /// The delayed stream plays out what it holds, with the time left.
    DelayQuickFinishing = "production.delay.finishing",
    /// The section on how a lower delay is reached.
    DelayQuickLowerSection = "production.delay.lower_section",
    /// Reach a lower delay little by little.
    DelayQuickGradual = "production.delay.gradual",
    /// Save what a skip to a lower delay jumps over.
    DelayQuickSaveSkipped = "production.delay.save_skipped",
    /// The section on how a delayed stream stops.
    DelayQuickStopSection = "production.delay.stop_section",
    /// Play out what waits, then stop.
    DelayQuickFinish = "production.delay.finish",
    /// Stop now and save what waits.
    DelayQuickSaveAndStop = "production.delay.save_and_stop",
    /// Play out what waits for one channel, then stop it.
    DelayQuickFinishChannel = "production.delay.finish_channel",
    /// Stop one channel now and save what waits.
    DelayQuickSaveChannel = "production.delay.save_channel",
    /// A command refused for a `{reason}`.
    DelayQuickRefused = "production.delay.refused",
    /// The last delay shortcut with no delay used yet.
    DelayQuickNoDelay = "production.delay.no_delay",
    /// Channels at 0 beside delayed ones, in the panel of the quick control;
    /// `{count}`.
    DelayQuickLiveChannels = "production.delay.live_channels",
    /// Emergency protection holds everything back.
    DelayQuickHeldBack = "production.delay.held_back",
    /// Public channels below the minimum, in the panel of the quick control;
    /// `{count}` (ADR-0282).
    DelayQuickBelowMinimum = "production.delay.below_minimum",
    /// Channels suspended rather than sent anything early; `{count}`.
    DelayQuickChannelsSuspended = "production.delay.channels_suspended",

    // The installer's own window (ADR-0371).
    /// The installer's window: its title on a computer without Open Record.
    SetupInstall = "setup.install.title",
    /// Its title when another version is installed.
    SetupUpdate = "setup.update.title",
    /// Its title when this version is installed.
    SetupReinstall = "setup.reinstall.title",
    /// The version it installs; `{version}`.
    SetupVersion = "setup.version",
    /// The same over another one; `{version}` and `{installed}`.
    SetupVersionReplaces = "setup.version_replaces",
    /// The choice of the virtual camera.
    SetupCamera = "setup.camera",
    /// What it is for.
    SetupCameraHelp = "setup.camera.help",
    /// Why it cannot be chosen before Windows 11.
    SetupCameraNeeds = "setup.camera.needs",
    /// The choice of the desktop shortcut.
    SetupDesktop = "setup.desktop",
    /// What comes after the button is pressed.
    SetupPermission = "setup.permission",
    /// While it installs.
    SetupInstalling = "setup.installing",
    /// While it uninstalls.
    SetupUninstalling = "setup.uninstalling",
    /// It is installed.
    SetupInstalled = "setup.installed",
    /// Where to find it.
    SetupInstalledHelp = "setup.installed.help",
    /// It is installed but its camera is not.
    SetupInstalledNoCamera = "setup.installed.no_camera",
    /// The uninstaller's title.
    SetupUninstall = "setup.uninstall.title",
    /// What goes and what stays.
    SetupUninstallHelp = "setup.uninstall.help",
    /// It is uninstalled.
    SetupUninstalled = "setup.uninstalled",
    /// What stayed.
    SetupUninstalledHelp = "setup.uninstalled.help",
    /// Its camera did not go.
    SetupUninstalledCamera = "setup.uninstalled.camera",
    /// It failed.
    SetupNotInstalled = "setup.not_installed",
    /// The removal failed.
    SetupNotUninstalled = "setup.not_uninstalled",
    /// Why: it is open.
    SetupRunning = "setup.problem.running",
    /// Why: its camera is in use.
    SetupCameraInUse = "setup.problem.camera",
    /// Why: no room.
    SetupNoSpace = "setup.problem.space",
    /// Why: no permission.
    SetupDeclined = "setup.problem.declined",
    /// Why: anything else.
    SetupFailed = "setup.problem.failed",
    /// The installer's first step: its terms.
    SetupStepTerms = "setup.step.terms",
    /// The heading of the terms, shown before anything is chosen.
    SetupTerms = "setup.terms",
    /// Terms: this is a test version.
    SetupTermsTestTitle = "setup.terms.test_title",
    /// What an alpha is.
    SetupTermsAlpha = "setup.terms.alpha",
    /// What a beta is.
    SetupTermsBeta = "setup.terms.beta",
    /// Terms: no warranty.
    SetupTermsAsIsTitle = "setup.terms.as_is_title",
    /// The licence, the lack of warranty and its limit.
    SetupTermsAsIs = "setup.terms.as_is",
    /// Terms: what the person answers for.
    SetupTermsUseTitle = "setup.terms.use_title",
    /// Their responsibility for what they record and stream.
    SetupTermsUse = "setup.terms.use",
    /// Terms: the reports and statistics (ADR-0377).
    SetupTermsSentTitle = "setup.terms.sent_title",
    /// That the app asks at its first start.
    /// The same in an alpha or a beta, which need them.
    SetupTermsSentTest = "setup.terms.sent.test",
    SetupTermsSent = "setup.terms.sent",
    /// Terms: what the data hold.
    SetupTermsDataTitle = "setup.terms.data_title",
    /// What is never sent, how long the rest is kept, and when it starts.
    SetupTermsData = "setup.terms.data",
    /// The button to the page that lists every field sent.
    SetupTermsMore = "setup.terms.more",
    /// The button that accepts the terms and goes on.
    SetupTermsAccept = "setup.terms.accept",
    /// The heading while an update is installed.
    SetupUpdating = "setup.updating",
    /// What comes after an update.
    SetupUpdatingHelp = "setup.updating.help",
    /// The button that installs.
    SetupActionInstall = "setup.action.install",
    /// The button that uninstalls.
    SetupActionUninstall = "setup.action.uninstall",
    /// The button that opens the installed app.
    SetupActionOpen = "setup.action.open",
    /// The button that starts again.
    SetupActionRetry = "setup.action.retry",
    /// The button that leaves without a change.
    SetupActionCancel = "setup.action.cancel",
    /// The button that closes the window at the end.
    SetupActionClose = "setup.action.close",
    /// What the installer says of the app, large, beside its logo.
    SetupTagline = "setup.tagline",
    /// The installer's first step, one or two words.
    SetupStepChoose = "setup.step.choose",
    /// Its second step.
    SetupStepInstall = "setup.step.install",
    /// Its last step.
    SetupStepReady = "setup.step.ready",
    /// Under the heading while it installs.
    SetupWorkingHelp = "setup.installing.help",
    /// Once installed, before what the app offers when it first opens.
    SetupNext = "setup.next",
    /// The first of them.
    SetupNextTheme = "setup.next.theme",
    /// The second.
    SetupNextTour = "setup.next.tour",
    /// The third.
    SetupNextChannels = "setup.next.channels",
    /// The folder Open Record is installed in: the name of the field (ADR-0469).
    SetupPlace = "setup.place",
    /// What the empty field shows.
    SetupPlaceHint = "setup.place.hint",
    /// The button that opens the system's folder window.
    SetupPlaceBrowse = "setup.place.browse",
    /// The button of that window that takes the folder.
    SetupPlaceChoose = "setup.place.choose",
    /// Where the program will be; `{folder}`.
    SetupPlaceFinal = "setup.place.final",
    /// The room it takes and the room left; `{needs}`, `{free}`, `{disk}`.
    SetupPlaceRoom = "setup.place.room",
    /// The room it takes, when the room left is not known; `{needs}`.
    SetupPlaceNeeds = "setup.place.needs",
    /// The disk has too little room; `{needs}`, `{free}`, `{disk}`.
    SetupPlaceShort = "setup.place.short",
    /// The system's folder window did not open.
    SetupPlaceNoWindow = "setup.place.no_window",
    /// The folder is not a whole path on a disk.
    SetupPlaceWritten = "setup.place.written",
    /// The path is too long.
    SetupPlaceTooLong = "setup.place.too_long",
    /// A network, removable or substituted drive.
    SetupPlaceDisk = "setup.place.disk",
    /// The disk is not NTFS.
    SetupPlaceFileSystem = "setup.place.file_system",
    /// Windows' folder or the folder of the accounts.
    SetupPlaceProtected = "setup.place.protected",
    /// A link or a short name in the path.
    SetupPlaceLink = "setup.place.link",
    /// A program without administrator rights can change the folder.
    SetupPlaceOpen = "setup.place.open",
    /// The folder holds something else.
    SetupPlaceTaken = "setup.place.taken",
    /// The button that goes back to the choices after a folder was refused.
    SetupActionChoose = "setup.action.choose",

    // The first steps (ADR-0373).
    /// What the first steps are called, in Settings and to a screen reader (ADR-0373).
    WelcomeName = "welcome.name",
    /// The first step, one word.
    WelcomeStepTheme = "welcome.step.theme",
    /// The second step.
    WelcomeStepTour = "welcome.step.tour",
    /// The last step.
    WelcomeStepChannels = "welcome.step.channels",
    /// Heading of the page that offers the themes.
    WelcomeTheme = "welcome.theme",
    /// Under it.
    WelcomeThemeHelp = "welcome.theme.help",
    /// The dark theme.
    WelcomeDark = "welcome.theme.dark",
    /// The light theme.
    WelcomeLight = "welcome.theme.light",
    /// Which page of the tour it is; `{at}` and `{count}`.
    WelcomePlace = "welcome.tour.place",
    /// A page of the tour.
    WelcomeScenes = "welcome.scenes",
    /// Under it.
    WelcomeScenesHelp = "welcome.scenes.help",
    /// A page of the tour.
    WelcomeSound = "welcome.sound",
    /// Under it.
    WelcomeSoundHelp = "welcome.sound.help",
    /// A page of the tour.
    WelcomeRecord = "welcome.record",
    /// Under it.
    WelcomeRecordHelp = "welcome.record.help",
    /// A page of the tour.
    WelcomeLive = "welcome.live",
    /// Under it.
    WelcomeLiveHelp = "welcome.live.help",
    /// Heading of the page that adds channels.
    WelcomeChannels = "welcome.channels",
    /// Under it, when an account can be signed in to.
    WelcomeChannelsHelp = "welcome.channels.help",
    /// Under it, when this build signs in nowhere.
    WelcomeKeysHelp = "welcome.channels.keys",
    /// The first question: may reports and statistics be sent (ADR-0377).
    WelcomeAsk = "welcome.ask",
    /// Under it: what for, and that nothing is sent without a yes.
    WelcomeAskHelp = "welcome.ask.help",
    /// What the crash and error reports hold.
    WelcomeAskReports = "welcome.ask.reports",
    /// What the performance statistics hold.
    WelcomeAskStatistics = "welcome.ask.statistics",
    /// What the usage statistics hold.
    WelcomeAskUsage = "welcome.ask.usage",
    /// Where to change the answer.
    WelcomeAskChange = "welcome.ask.change",
    /// What it says under its title in an alpha or a beta.
    WelcomeAskNeeded = "welcome.ask.needed",
    /// How to stop sending in an alpha or a beta, and what follows.
    WelcomeAskNeededChange = "welcome.ask.needed.change",
    /// The title of the page that keeps an alpha or a beta closed.
    ClosedTitle = "closed.title",
    /// What to do there.
    ClosedHelp = "closed.help",
    /// Which versions leave the choice.
    ClosedStable = "closed.stable",
    /// The button that quits the app.
    ClosedQuit = "closed.quit",
    /// The panel of the Privacy page with the three switches.
    PrivacySending = "settings.privacy.sending",
    /// The button that opens the site's privacy page.
    PrivacyMore = "settings.privacy.more",
    /// The button that allows all three.
    WelcomeAskYes = "welcome.ask.yes",
    /// The button that allows none.
    WelcomeAskNo = "welcome.ask.no",
    /// The button that passes all of it.
    WelcomeSkip = "welcome.skip",
    /// The button that passes the tour.
    WelcomePassTour = "welcome.skip.tour",
    /// The button to the page before.
    WelcomeBack = "welcome.back",
    /// The button to the next page.
    WelcomeNext = "welcome.next",
    /// The button that ends it.
    WelcomeFinish = "welcome.finish",
    /// The button of Settings > General that shows it again.
    WelcomeAgain = "welcome.again",
    /// Beside that button.
    WelcomeAgainHelp = "welcome.again.help",

    // The window's frame: the title bar and the Marketplace tab.
    /// The title bar's badge of an alpha, in small letters.
    TitleBarAlpha = "window.title_bar.alpha",
    /// The title bar's badge of a beta, in small letters.
    TitleBarBeta = "window.title_bar.beta",
    /// The title bar's badge of a debug build, in small letters.
    TitleBarDeveloperMode = "window.title_bar.developer_mode",
    /// The window button that minimizes the window.
    TitleBarMinimize = "window.title_bar.minimize",
    /// The window button that maximizes the window.
    TitleBarMaximize = "window.title_bar.maximize",
    /// The window button that gives a maximized window its size back.
    TitleBarRestore = "window.title_bar.restore",
    /// The window button that closes the window.
    TitleBarClose = "window.title_bar.close",
    /// The Marketplace tab's title.
    MarketplaceTitle = "marketplace.title",
    /// A category of plugins: sources.
    MarketplaceSources = "marketplace.category.sources",
    /// A category of plugins: audio effects.
    MarketplaceAudioEffects = "marketplace.category.audio_effects",
    /// A category of plugins: widgets.
    MarketplaceWidgets = "marketplace.category.widgets",
    /// A category of plugins: destinations.
    MarketplaceDestinations = "marketplace.category.destinations",
    /// A category of plugins: themes.
    MarketplaceThemes = "marketplace.category.themes",
    /// The line over the categories, none of which can be browsed yet.
    MarketplacePlanned = "marketplace.planned",
    /// The title of the panel when no registry is set up.
    MarketplaceNoRegistry = "marketplace.no_registry",
    /// Why there is nothing to browse without a registry.
    MarketplaceNoRegistryBody = "marketplace.no_registry_body",
    /// The title of the panel when the trust file names a registry.
    MarketplaceCannotBrowse = "marketplace.cannot_browse",
    /// What becomes of the registry the trust file names.
    MarketplaceCannotBrowseBody = "marketplace.cannot_browse_body",
    /// How to install a plugin without a registry.
    MarketplaceFromFile = "marketplace.from_file",
    /// How plugins run.
    MarketplaceRights = "marketplace.rights",
    /// The button that opens Settings > Plugins.
    MarketplaceOpenPlugins = "marketplace.open_plugins",

    // Browsing the plugin registry in the Marketplace tab (ADR-0320).
    /// The title of the registry's plugins.
    MarketplaceBrowseTitle = "marketplace.browse.title",
    /// The search field.
    MarketplaceSearch = "marketplace.browse.search",
    /// The categories, for a screen reader.
    MarketplaceCategory = "marketplace.browse.category",
    /// Every category.
    MarketplaceAll = "marketplace.browse.all",
    /// The button that reads the list the first time.
    MarketplaceRead = "marketplace.browse.read",
    /// The button that reads the list again.
    MarketplaceRefresh = "marketplace.browse.refresh",
    /// While the list is read.
    MarketplaceReading = "marketplace.browse.reading",
    /// Before the first read.
    MarketplaceNeverRead = "marketplace.browse.never_read",
    /// The last list has expired.
    MarketplaceExpired = "marketplace.browse.expired",
    /// The registry lists nothing.
    MarketplaceEmpty = "marketplace.browse.empty",
    /// No plugin matches.
    MarketplaceNothingFound = "marketplace.browse.nothing_found",
    /// `{count}` plugins found and not drawn.
    MarketplaceMore = "marketplace.browse.more",
    /// What a plugin asks for, as the list says: `{list}`.
    MarketplaceAsks = "marketplace.browse.asks",
    /// The permission to keep files, whose size the list does not say.
    MarketplaceAskStorage = "marketplace.browse.ask_storage",
    /// A permission of a later version, `{word}` as the list writes it.
    MarketplaceAskUnknown = "marketplace.browse.ask_unknown",
    /// The plugins the user added with `or plugin add` (ADR-0448).
    MarketplaceAdded = "marketplace.added.title",
    /// What that list is.
    MarketplaceAddedBody = "marketplace.added.body",
    /// The package of `{name}` was not found where it was added from.
    MarketplaceAddedFailed = "marketplace.added.failed",
    /// The button that installs a plugin.
    MarketplaceInstall = "marketplace.browse.install",
    /// The same, for a screen reader: `{name}`, `{version}`.
    MarketplaceInstallName = "marketplace.browse.install_name",
    /// The button that updates a plugin to `{version}`.
    MarketplaceUpdate = "marketplace.browse.update",
    /// The same, for a screen reader: `{name}`, `{from}`, `{version}`.
    MarketplaceUpdateName = "marketplace.browse.update_name",
    /// A plugin installed already.
    MarketplaceInstalled = "marketplace.browse.installed",
    /// While `{name}` is downloaded.
    MarketplaceDownloading = "marketplace.browse.downloading",
    /// The registry did not answer.
    MarketplaceWhyOffline = "marketplace.why.offline",
    /// No list was read.
    MarketplaceWhyNotSetUp = "marketplace.why.not_set_up",
    /// The list's signature.
    MarketplaceWhyUntrusted = "marketplace.why.untrusted",
    /// An answer that is not in its format.
    MarketplaceWhyUnreadable = "marketplace.why.unreadable",
    /// A list in a newer format.
    MarketplaceWhyNewer = "marketplace.why.newer",
    /// A list expired or older than the last.
    MarketplaceWhyOutOfDate = "marketplace.why.out_of_date",
    /// A version withdrawn since.
    MarketplaceWhyNotOffered = "marketplace.why.not_offered",
    /// Files that could not be written.
    MarketplaceWhyStorage = "marketplace.why.storage",
    /// The panel that leads to Settings > Plugins, under the registry's.
    MarketplaceManage = "marketplace.browse.manage",
    /// What Settings > Plugins does.
    MarketplaceManageBody = "marketplace.browse.manage_body",

    // The pages of the Marketplace (ADR-0453).
    /// The page that puts plugins forward.
    MarketplaceDiscover = "marketplace.page.discover",
    /// The page of the plugins on this computer.
    MarketplaceMine = "marketplace.page.mine",
    /// Plugins downloaded more than usual lately.
    MarketplaceTrending = "marketplace.page.trending",
    /// New plugins.
    MarketplaceFresh = "marketplace.page.fresh",
    /// Plugins with a new version.
    MarketplaceUpdated = "marketplace.page.updated",
    /// The plugin across the page.
    MarketplaceFeatured = "marketplace.page.featured",
    /// Every plugin of the registry.
    MarketplaceAllPlugins = "marketplace.page.all_plugins",
    /// What a search or a category finds.
    MarketplaceResults = "marketplace.page.results",
    /// Opens the page of a plugin.
    MarketplaceDetails = "marketplace.page.details",
    /// The same, with the plugin's name.
    MarketplaceDetailsName = "marketplace.page.details_name",
    /// Leaves the page of a plugin.
    MarketplaceBack = "marketplace.page.back",
    /// How often a plugin was downloaded.
    MarketplaceDownloads = "marketplace.page.downloads",
    /// The same, once.
    MarketplaceDownloadOne = "marketplace.page.download_one",
    /// The version of a plugin.
    MarketplaceVersion = "marketplace.page.version",
    /// The title of what a plugin asks for.
    MarketplacePermissions = "marketplace.page.permissions",
    /// The pictures of a plugin in use.
    MarketplacePictures = "marketplace.page.pictures",
    /// The arrow to the cards before, in a row.
    MarketplaceBefore = "marketplace.page.before",
    /// The arrow to the cards after, in a row.
    MarketplaceAfter = "marketplace.page.after",
    /// The page before the list was ever read.
    MarketplaceStart = "marketplace.page.start",
    /// The page of a computer without plugins.
    MarketplaceNoneMine = "marketplace.page.none_mine",
    /// Under a plugin the user added.
    MarketplaceUnchecked = "marketplace.page.unchecked",

    // The fullscreen projectors (ADR-0166, ADR-0334).
    /// The button of the projector menu, and the menu's name.
    ProjectorButton = "projector.button",
    /// What the system calls a projector's window.
    ProjectorWindowTitle = "projector.window_title",
    /// The section of the scene being prepared.
    ProjectorPreview = "projector.preview",
    /// The section of the Program of `{canvas}`.
    ProjectorProgram = "projector.program",
    /// The display `{number}`, `{width}` by `{height}`.
    ProjectorDisplay = "projector.display",
    /// Beside the main display.
    ProjectorMainDisplay = "projector.main_display",
    /// Beside a display that shows the projector already.
    ProjectorShowing = "projector.showing",
    /// The entry that closes them all.
    ProjectorCloseAll = "projector.close_all",
    /// Under the entries: the key that closes a projector.
    ProjectorEscape = "projector.escape",
    /// A projector closed: its display is gone.
    ProjectorClosedDisplay = "projector.closed_display",
    /// A projector closed: its canvas is off.
    ProjectorClosedCanvas = "projector.closed_canvas",
    /// A projector closed: its scene is gone.
    ProjectorClosedScene = "projector.closed_scene",
    /// The system opened no window.
    ProjectorNotOpened = "projector.not_opened",
    /// A projector asked for on a display that is gone.
    ProjectorNoDisplay = "projector.no_display",
    /// A projector asked for of a canvas that is off.
    ProjectorNoCanvas = "projector.no_canvas",
    /// A projector asked for of a scene that is gone.
    ProjectorNoScene = "projector.no_scene",
    /// A build without projectors.
    ProjectorUnavailable = "projector.unavailable",
    // Settings > Advanced: the System section (TASK.md 3.2, ADR-0167).
    /// The System section's title on the Advanced page.
    SystemTitle = "settings.system.title",
    /// What the System section says first.
    SystemIntro = "settings.system.intro",
    /// Said while the probes run.
    SystemChecking = "settings.system.checking",
    /// Said where no probe is wired.
    SystemNotWired = "settings.system.not_wired",
    /// The title of the list of what the probes found.
    SystemFound = "settings.system.found",
    /// The title of the list of the path each part takes.
    SystemUsed = "settings.system.used",
    /// The button that probes again.
    SystemCheckAgain = "settings.system.check_again",
    /// The button while the probes run.
    SystemCheckingButton = "settings.system.checking_button",
    /// Said when the report has no notice.
    SystemAllPreferred = "settings.system.all_preferred",
    /// A notice after its `{severity}` word: `{notice}`.
    SystemNoticeLine = "settings.system.notice_line",
    /// The word before an error.
    SystemSeverityError = "settings.system.severity.error",
    /// The word before a warning.
    SystemSeverityWarning = "settings.system.severity.warning",
    /// The word before a note.
    SystemSeverityNote = "settings.system.severity.note",
    /// A feature the probe found.
    SystemAvailable = "settings.system.available",
    /// A feature the probe did not find.
    SystemUnavailable = "settings.system.unavailable",
    /// A feature not probed on this system.
    SystemNotChecked = "settings.system.not_checked",
    /// Direct3D 11, not used on this system.
    SystemNotUsed = "settings.system.not_used",
    /// No path at all.
    SystemNone = "settings.system.none",
    /// The line of the operating system.
    SystemLabelOs = "settings.system.label.os",
    /// The operating system could not be read.
    SystemOsUnread = "settings.system.os_unread",
    /// The line of a graphics adapter.
    SystemLabelAdapter = "settings.system.label.adapter",
    /// No graphics adapter was found.
    SystemAdaptersNone = "settings.system.adapters_none",
    /// Graphics adapters are not listed on this system.
    SystemAdaptersUnlisted = "settings.system.adapters_unlisted",
    /// An adapter's video memory, `{count}` gigabytes.
    SystemAdapterGb = "settings.system.adapter_gb",
    /// An adapter's video memory, `{count}` megabytes.
    SystemAdapterMb = "settings.system.adapter_mb",
    /// Said of a software adapter, in brackets after its name.
    SystemAdapterSoftware = "settings.system.adapter_software",
    /// A hardware device at feature `{level}`, then the `{warp}` clause.
    SystemDirect3dHardware = "settings.system.direct3d_hardware",
    /// No hardware device, then the `{warp}` clause.
    SystemDirect3dNoHardware = "settings.system.direct3d_no_hardware",
    /// The software rasterizer is there.
    SystemWarpAvailable = "settings.system.warp_available",
    /// The software rasterizer is not there.
    SystemWarpUnavailable = "settings.system.warp_unavailable",
    /// The software rasterizer was not probed.
    SystemWarpUnknown = "settings.system.warp_unknown",
    /// The line of the NVIDIA encoder.
    SystemLabelNvenc = "settings.system.label.nvenc",
    /// The driver is there, with NVENC API `{major}`.`{minor}`.
    SystemNvencPresent = "settings.system.nvenc_present",
    /// The driver is too old, at NVENC API `{major}`.`{minor}`.
    SystemNvencTooOld = "settings.system.nvenc_too_old",
    /// No NVIDIA driver.
    SystemNvencAbsent = "settings.system.nvenc_absent",
    /// The line of window transparency.
    SystemLabelTransparency = "settings.system.label.transparency",
    /// The path of display capture.
    SystemLabelCapture = "settings.system.label.capture",
    /// Displays captured by duplication alone.
    SystemCaptureDuplication = "settings.system.capture_duplication",
    /// The path of drawing.
    SystemLabelDrawing = "settings.system.label.drawing",
    /// Drawing on the adapter at feature `{level}`.
    SystemRenderHardware = "settings.system.render_hardware",
    /// Drawing in software.
    SystemRenderWarp = "settings.system.render_warp",
    /// The path of the video encoder.
    SystemLabelEncoder = "settings.system.label.encoder",
    /// The software encoder.
    SystemEncoderSoftware = "settings.system.encoder_software",
    /// The encoder: the H.264 one Windows lists first.
    SystemEncoderWindows = "settings.system.encoder_windows",
    /// The encoder, where this page did not look for one.
    SystemEncoderOnOutput = "settings.system.encoder_on_output",
    /// The path of the window surfaces.
    SystemLabelSurfaces = "settings.system.label.surfaces",
    /// Glass surfaces, as set in Appearance.
    SystemSurfacesGlass = "settings.system.surfaces_glass",
    /// Opaque surfaces are advised.
    SystemSurfacesOpaque = "settings.system.surfaces_opaque",
    /// Notice: this Windows is too old.
    SystemNoticeUnsupportedWindows = "settings.system.notice.unsupported_windows",
    /// Notice: the system's version could not be read.
    SystemNoticeUnknownOs = "settings.system.notice.unknown_os",
    /// Notice: the virtual camera needs Windows 11.
    SystemNoticeNoVirtualCamera = "settings.system.notice.no_virtual_camera",
    /// Notice: displays are captured by duplication.
    SystemNoticeCaptureByDuplication = "settings.system.notice.capture_by_duplication",
    /// Notice: no display capture.
    SystemNoticeNoScreenCapture = "settings.system.notice.no_screen_capture",
    /// Notice: drawing in software.
    SystemNoticeSoftwareRendering = "settings.system.notice.software_rendering",
    /// Notice: the default adapter is a software one.
    SystemNoticeSoftwareAdapter = "settings.system.notice.software_adapter",
    /// Notice: no Direct3D 11.
    SystemNoticeNoDirect3d11 = "settings.system.notice.no_direct3d11",
    /// Notice: the NVIDIA driver is too old.
    SystemNoticeNvencDriverTooOld = "settings.system.notice.nvenc_driver_too_old",
    /// Notice: encoding in software.
    SystemNoticeSoftwareEncoding = "settings.system.notice.software_encoding",
    /// Notice: no translucent windows.
    SystemNoticeOpaqueWindows = "settings.system.notice.opaque_windows",

    /// The Theme section's title.
    AppearanceThemeTitle = "settings.appearance.theme",
    /// The dark theme.
    AppearanceDarkGlass = "settings.appearance.theme.dark_glass",
    /// The light theme.
    AppearanceLightGlass = "settings.appearance.theme.light_glass",
    /// The Glass section's title.
    AppearanceGlassTitle = "settings.appearance.glass",
    /// Said in the Glass section while the system's high contrast is on.
    AppearanceHighContrast = "settings.appearance.high_contrast",
    /// In the Glass section while the system's transparency effects are
    /// off.
    AppearanceNoTransparency = "settings.appearance.no_transparency",
    /// The window opacity slider.
    AppearanceOpacity = "settings.appearance.opacity",
    /// Under the window opacity slider.
    AppearanceOpacityCaption = "settings.appearance.opacity_caption",
    /// The background blur slider.
    AppearanceBlur = "settings.appearance.blur",
    /// Under the background blur slider.
    AppearanceBlurCaption = "settings.appearance.blur_caption",
    /// The ambient light slider.
    AppearanceLight = "settings.appearance.light",
    /// Under the ambient light slider.
    AppearanceLightCaption = "settings.appearance.light_caption",
    /// The glow slider.
    AppearanceGlow = "settings.appearance.glow",
    /// Under the glow slider.
    AppearanceGlowCaption = "settings.appearance.glow_caption",
    /// The blur material row.
    AppearanceMaterialTitle = "settings.appearance.material",
    /// Under the blur material row.
    AppearanceMaterialCaption = "settings.appearance.material_caption",
    /// The acrylic material.
    AppearanceAcrylic = "settings.appearance.material.acrylic",
    /// The Mica material.
    AppearanceMica = "settings.appearance.material.mica",
    /// The opaque mode switch.
    AppearanceOpaque = "settings.appearance.opaque",
    /// Under the opaque mode switch.
    AppearanceOpaqueCaption = "settings.appearance.opaque_caption",
    /// The opaque canvases switch.
    AppearanceOpaqueCanvases = "settings.appearance.opaque_canvases",
    /// Under the opaque canvases switch.
    AppearanceOpaqueCanvasesCaption = "settings.appearance.opaque_canvases_caption",
    /// The pointer light switch.
    AppearancePointerLight = "settings.appearance.pointer_light",
    /// Under the pointer light switch.
    AppearancePointerLightCaption = "settings.appearance.pointer_light_caption",
    /// The Display section's title.
    AppearanceDisplayTitle = "settings.appearance.display",
    /// The interface scale row.
    AppearanceScaleTitle = "settings.appearance.scale",
    /// Under the interface scale row.
    AppearanceScaleCaption = "settings.appearance.scale_caption",
    /// The motion row.
    AppearanceMotionTitle = "settings.appearance.motion",
    /// Under the motion row, where the system's setting is read.
    AppearanceMotionCaption = "settings.appearance.motion_caption",
    /// Under the motion row, where the system's setting is not read.
    AppearanceMotionCaptionUnread = "settings.appearance.motion_caption_unread",
    /// Motion as the system says.
    AppearanceMotionSystem = "settings.appearance.motion.system",
    /// Full motion.
    AppearanceMotionFull = "settings.appearance.motion.full",
    /// Reduced motion.
    AppearanceMotionReduced = "settings.appearance.motion.reduced",
    /// The preview quality row.
    AppearancePreviewQualityTitle = "settings.appearance.preview_quality",
    /// Under the preview quality row.
    AppearancePreviewQualityCaption = "settings.appearance.preview_quality_caption",
    /// The full preview quality.
    PreviewQualityFull = "settings.appearance.preview_quality.full",
    /// The balanced preview quality.
    PreviewQualityBalanced = "settings.appearance.preview_quality.balanced",
    /// The low preview quality.
    PreviewQualityLow = "settings.appearance.preview_quality.low",
    /// The layout row.
    AppearanceLayoutTitle = "settings.appearance.layout",
    /// Under the layout row.
    AppearanceLayoutCaption = "settings.appearance.layout_caption",
    /// The first layout preset.
    AppearanceLayoutDefault = "settings.appearance.layout.default",
    /// The layout preset that gives the preview the room.
    AppearanceLayoutPreview = "settings.appearance.layout.preview",
    /// The layout preset with a large mixer.
    AppearanceLayoutMixer = "settings.appearance.layout.mixer",
    /// The display settings could not be read: `{error}`.
    DisplayReadFailed = "settings.appearance.display_read_failed",
    /// The display settings could not be saved: `{error}`.
    DisplaySaveFailed = "settings.appearance.display_save_failed",

    // Settings > Recording: the Canvases and tracks section (ADR-0191), and
    // the shared menu.
    /// A menu entry that cannot be used now, and `{reason}`.
    MenuUnavailable = "common.menu.unavailable",
    /// The Canvases and tracks section's title.
    SelectionTitle = "settings.recording.selection.title",
    /// What the section is for; `{canvas}` is the pattern's own token, shown as it is.
    SelectionHelp = "settings.recording.selection.help",
    /// Before the first answer.
    SelectionReading = "settings.recording.selection.reading",
    /// The canvas choice's title.
    SelectionCanvas = "settings.recording.selection.canvas",
    /// The PC canvas alone.
    SelectionPc = "settings.recording.selection.pc",
    /// The Mobile canvas alone.
    SelectionMobile = "settings.recording.selection.mobile",
    /// Both canvases.
    SelectionBoth = "settings.recording.selection.both",
    /// The Every track switch.
    SelectionEveryTrack = "settings.recording.selection.every_track",
    /// Under the switches when every track is recorded.
    SelectionEveryTrackHelp = "settings.recording.selection.every_track_help",
    /// Under the switches when no track is chosen.
    SelectionNoTrack = "settings.recording.selection.no_track",
    /// When the routing could not be read.
    SelectionNoRouting = "settings.recording.selection.no_routing",
    /// Mobile or Both where only the PC canvas is recorded.
    SelectionPcOnly = "settings.recording.selection.pc_only",
    /// After a save.
    SelectionSaved = "settings.recording.selection.saved",
    /// A save that failed, with the port's `{reason}`.
    SelectionNotSaved = "settings.recording.selection.not_saved",

    // The shared text field's reveal button.
    /// The button that shows a secret field's text.
    TextInputShow = "common.text_input.show",
    /// The button that hides a secret field's text again.
    TextInputHide = "common.text_input.hide",
    /// The Show button's name: show the field `{name}`.
    TextInputShowNamed = "common.text_input.show_named",
    /// The Hide button's name: hide the field `{name}`.
    TextInputHideNamed = "common.text_input.hide_named",

    // Settings > Audio: the Devices panel (TASK.md 6.10b, ADR-0113).
    /// Above the refusals of the feedback guard.
    AudioDevicesRefusedTitle = "settings.audio.devices.refused_title",
    /// What Opening means.
    AudioDevicesMeansOpening = "settings.audio.devices.means.opening",
    /// The buffer sizes of a source's device.
    AudioDevicesBufferLabel = "settings.audio.devices.buffer_label",
    /// The same for a screen reader.
    AudioDevicesBufferName = "settings.audio.devices.buffer_name",
    /// What Reconnecting means.
    AudioDevicesMeansReconnecting = "settings.audio.devices.means.reconnecting",
    /// What Disconnected means.
    AudioDevicesMeansGone = "settings.audio.devices.means.gone",
    /// A source whose application is not open.
    AudioDevicesMeansClosed = "settings.audio.devices.means.closed",
    /// The buffer runs at `{size}` instead: another input has the device
    /// open at `{other}`.
    AudioDevicesBufferShared = "settings.audio.devices.buffer_shared",
    /// No buffer size can be chosen, for the port's `{reason}`.
    AudioDevicesBufferRefused = "settings.audio.devices.buffer_refused",
    /// An input's part of the latency, not known yet.
    AudioDevicesInputNotOpen = "settings.audio.devices.input_not_open",
    /// The `{processing}` time, of which `{effects}` for effects.
    AudioDevicesProcessingWithEffects = "settings.audio.devices.processing_with_effects",
    /// The `{total}` time to the monitor and its `{input}`, `{processing}` and `{output}` parts.
    AudioDevicesLatency = "settings.audio.devices.latency",
    /// At least `{total}` to the monitor, without the output's part.
    AudioDevicesLatencyAtLeast = "settings.audio.devices.latency_at_least",
    /// An input whose buffer is longer than the engine's latency.
    AudioDevicesInputLate = "settings.audio.devices.input_late",
    /// Why a loopback of the monitor's device is kept off the monitor.
    AudioDevicesFeedbackLoopback = "settings.audio.devices.feedback_loopback",
    /// Why a microphone on the monitor's device is kept off the monitor.
    AudioDevicesFeedbackSameDevice = "settings.audio.devices.feedback_same_device",
    /// A source that is not one of the report's inputs.
    AudioDevicesAnotherInput = "settings.audio.devices.another_input",
    /// `{name}` is kept off the monitor, for `{reason}`.
    AudioDevicesKeptOff = "settings.audio.devices.kept_off",
    /// One other source, `{names}`, silenced with the mix it shares.
    AudioDevicesSharesOne = "settings.audio.devices.shares_one",
    /// Other sources, `{names}`, silenced with the mix they share.
    AudioDevicesSharesMany = "settings.audio.devices.shares_many",
    /// The monitor's buffer of `{size}`.
    AudioDevicesMonitorBuffer = "settings.audio.devices.monitor_buffer",
    /// The monitor's device reports no buffer size.
    AudioDevicesMonitorNoBuffer = "settings.audio.devices.monitor_no_buffer",
    /// The monitor's device cannot be used, for the port's `{reason}`.
    AudioDevicesMonitorUnusable = "settings.audio.devices.monitor_unusable",
    /// The report could not be read: `{error}`.
    AudioDevicesReadFailed = "settings.audio.devices.read_failed",
    /// A buffer size that was not set: `{error}`.
    AudioDevicesBufferNotChanged = "settings.audio.devices.buffer_not_changed",

    // The choice of the monitoring device on the Audio page (ADR-0254).
    /// The monitoring device's title.
    MonitorDeviceTitle = "settings.audio.monitor_device.title",
    /// What the monitoring device is for, and when it plays.
    MonitorDeviceCaption = "settings.audio.monitor_device.caption",
    /// The choice that follows the default playback device.
    MonitorDeviceDefault = "settings.audio.monitor_device.default",
    MonitorDeviceDefaultNow = "settings.audio.monitor_device.default_now",
    MonitorDeviceOnly = "settings.audio.monitor_device.default_only",
    MonitorDeviceNumber = "settings.audio.monitor_device.default_number",
    MonitorDeviceAdd = "settings.audio.monitor_device.default_add",
    MonitorDeviceFull = "settings.audio.monitor_device.default_full",
    MonitorDeviceNoOther = "settings.audio.monitor_device.default_no_other",
    AudioOutputsTitle = "settings.audio.monitor_device.default_outputs_title",
    AudioOutputsCaption = "settings.audio.monitor_device.default_outputs_caption",
    AudioOutputsAdd = "settings.audio.monitor_device.default_outputs_add",
    AudioOutputsFull = "settings.audio.monitor_device.default_outputs_full",
    AudioSourceDeviceName = "settings.audio.monitor_device.default_source_device_name",
    AudioSourceMonitorName = "settings.audio.monitor_device.default_source_monitor_name",
    AudioDevicesDialogTitle = "settings.audio.monitor_device.default_dialog_title",
    AudioDevicesDialogCaption = "settings.audio.monitor_device.default_dialog_caption",
    AudioDevicesDialogClose = "settings.audio.monitor_device.default_dialog_close",
    MixerDevices = "settings.audio.monitor_device.default_mixer",
    MixerDevicesName = "settings.audio.monitor_device.default_mixer_name",
    /// The chosen device `{name}`, which is not connected now.
    MonitorDeviceMissing = "settings.audio.monitor_device.missing",
    /// A chosen device whose name was not kept.
    MonitorDeviceUnnamed = "settings.audio.monitor_device.unnamed",
    /// The playback devices are being read.
    MonitorDeviceReading = "settings.audio.monitor_device.reading",
    /// The playback devices could not be read: `{error}`.
    MonitorDeviceReadFailed = "settings.audio.monitor_device.read_failed",

    // Encoding on the processor (ADR-0349).
    /// The canvases need `{needed}` GB of the `{free}` GB free.
    SoftwareLargeMemory = "settings.video.software.large_memory",
    /// The same where a smaller canvas needs no less.
    SoftwareLargeMemorySmall = "settings.video.software.large_memory_small",
    /// The encoder leaves out `{percent}` percent of the pictures.
    SoftwareBehind = "notice.software.behind",
    /// What to change: a faster preset first.
    SoftwareBehindFasterPreset = "notice.software.behind.faster_preset",
    /// What to change: the size or the rate of the canvas.
    SoftwareBehindSmallerPicture = "notice.software.behind.smaller_picture",
    /// What to change where the picture is small already.
    SoftwareBehindLessWork = "notice.software.behind.less_work",

    // The adaptive resource policy (ADR-0220, ADR-0266).
    /// The section's title in Settings > Advanced.
    AdaptiveSection = "settings.advanced.adaptive.section",
    /// The switch that turns the policy on.
    AdaptiveSwitch = "settings.advanced.adaptive.switch",
    /// What the policy does, under the switch.
    AdaptiveSwitchHelp = "settings.advanced.adaptive.switch_help",
    /// The same where the stream's bitrate cannot change while it runs.
    AdaptiveSwitchHelpPreview = "settings.advanced.adaptive.switch_help_preview",
    /// The leave to lower a recording that shares the stream's encoder.
    AdaptiveRecording = "settings.advanced.adaptive.recording",
    /// What that leave means.
    AdaptiveRecordingHelp = "settings.advanced.adaptive.recording_help",
    /// The lowest share of the stream's bitrate.
    AdaptiveFloor = "settings.advanced.adaptive.floor",
    /// What the lowest share means.
    AdaptiveFloorHelp = "settings.advanced.adaptive.floor_help",
    /// One choice of the lowest share: `{percent}`.
    AdaptiveFloorChoice = "settings.advanced.adaptive.floor_choice",
    /// The build runs no policy.
    AdaptiveUnavailable = "settings.advanced.adaptive.unavailable",
    /// The setting was not saved: `{reason}`.
    AdaptiveNotSaved = "settings.advanced.adaptive.not_saved",
    /// The preview drawn at three quarters of its size.
    AdaptivePreviewReduced = "notice.adaptive.preview_reduced",
    /// The preview drawn at half its size.
    AdaptivePreviewLowest = "notice.adaptive.preview_lowest",
    /// The preview drawn as chosen again.
    AdaptivePreviewFull = "notice.adaptive.preview_full",
    /// The stream sent at `{percent}` of its bitrate.
    AdaptiveStreamLowered = "notice.adaptive.stream_lowered",
    /// The stream back at its full bitrate.
    AdaptiveStreamFull = "notice.adaptive.stream_full",
    /// The recording follows the stream's bitrate.
    AdaptiveRecordingFollows = "notice.adaptive.recording_follows",

    // The transition settings and the preview switches (ADR-0291).
    /// The button that opens the settings, naming the `{transition}`.
    StudioSettingsOne = "production.studio.settings.one",
    /// The same button, when the canvases differ.
    StudioSettingsEach = "production.studio.settings.each",
    /// The panel of settings.
    StudioSettings = "production.studio.settings.title",
    /// The canvases the settings are for.
    StudioSettingsFor = "production.studio.settings.for",
    /// The `{transition}` of `{canvas}`.
    StudioSettingsLine = "production.studio.settings.line",
    /// The kind of transition.
    StudioKind = "production.studio.settings.kind",
    /// The new scene at once.
    StudioKindCut = "production.studio.settings.kind.cut",
    /// The new scene fades in.
    StudioKindFade = "production.studio.settings.kind.fade",
    /// The new scene slides over.
    StudioKindWipe = "production.studio.settings.kind.wipe",
    /// Images played over the change.
    StudioKindStinger = "production.studio.settings.kind.stinger",
    /// A `{kind}` lasting `{ms}` milliseconds.
    StudioTimed = "production.studio.settings.timed",
    /// The same going `{direction}`.
    StudioWiped = "production.studio.settings.wiped",
    /// The direction of a wipe.
    StudioDirection = "production.studio.settings.direction",
    /// A wipe from right to left.
    StudioWipeLeft = "production.studio.settings.direction.left",
    /// A wipe from left to right.
    StudioWipeRight = "production.studio.settings.direction.right",
    /// A wipe from bottom to top.
    StudioWipeUp = "production.studio.settings.direction.up",
    /// A wipe from top to bottom.
    StudioWipeDown = "production.studio.settings.direction.down",
    /// The duration's field.
    StudioDuration = "production.studio.settings.duration",
    /// A number a field takes, `{min}` to `{max}`.
    StudioRange = "production.studio.settings.range",
    /// A number a field refused.
    StudioNotInRange = "production.studio.settings.not_in_range",

    /// Opens the folder dialog.
    StudioStingerChoose = "production.studio.stinger.choose",
    /// No folder was chosen yet.
    StudioStingerNone = "production.studio.stinger.none",
    /// The name of the `{folder}` chosen.
    StudioStingerFolder = "production.studio.stinger.folder",
    /// While the images are read.
    StudioStingerReading = "production.studio.stinger.reading",
    /// The rate the images play at.
    StudioStingerRate = "production.studio.stinger.rate",
    /// The cut point's field.
    StudioStingerCut = "production.studio.stinger.cut",
    /// What the cut point is, up to `{max}`.
    StudioStingerCutHelp = "production.studio.stinger.cut_help",
    /// The folder was refused, for `{reason}`.
    StudioStingerRefused = "production.studio.stinger.refused",
    /// A stinger too short or too long.
    StudioStingerLength = "production.studio.stinger.length",
    /// The stinger kept cannot be read, for `{reason}`.
    StudioStingerNotReady = "production.studio.stinger.not_ready",

    /// The stinger's images do not make a stinger.
    ServiceTheStingerFramesCannotBePlayed = "service.the_stinger_frames_cannot_be_played",
    /// Image `{number}` of `{total}` of a stinger was not read, for
    /// `{error}`.
    ServiceStingerFrameOfFailed = "service.stinger_frame_of_failed",
    /// A stinger shorter than `{min}` or longer than `{max}`.
    ServiceAStingerLastsBetween = "service.a_stinger_lasts_between",
    /// A stinger's cut point past its end.
    ServiceAStingerCutPointIsWithin = "service.a_stinger_cut_point_is_within",

    /// The Mobile Program well, read by a screen reader.
    StudioProgramMobile = "production.studio.program.mobile_well",
    /// The switch of a canvas's previews.
    StudioPreviewSwitch = "production.studio.preview.switch",
    /// A canvas's previews are switched off.
    StudioPreviewOff = "production.studio.preview.off",

    // The Motion transition and the pairs of scenes (ADR-0463).
    /// The sources move to their new place.
    StudioKindMotion = "production.studio.settings.kind.motion",
    /// What a motion does.
    MotionHelp = "production.studio.motion.help",
    /// The motions ready to use.
    MotionPreset = "production.studio.motion.preset",
    /// Slow at both ends.
    MotionPresetSmooth = "production.studio.motion.preset.smooth",
    /// A short one.
    MotionPresetQuick = "production.studio.motion.preset.quick",
    /// Goes a little too far and comes back.
    MotionPresetSpring = "production.studio.motion.preset.spring",
    /// The new sources push the former ones.
    MotionPresetPush = "production.studio.motion.preset.push",
    /// The delay's field.
    MotionDelay = "production.studio.motion.delay",
    /// The speed along the way.
    MotionEasing = "production.studio.motion.easing",
    /// The same speed all along.
    MotionEasingLinear = "production.studio.motion.easing.linear",
    /// Starts slowly.
    MotionEasingIn = "production.studio.motion.easing.in",
    /// Ends slowly.
    MotionEasingOut = "production.studio.motion.easing.out",
    /// Starts and ends slowly.
    MotionEasingInOut = "production.studio.motion.easing.in_out",
    /// A curve the user set.
    MotionEasingCurve = "production.studio.motion.easing.curve",
    /// The curve's field.
    MotionCurve = "production.studio.motion.curve",
    /// What the field of the curve takes.
    MotionCurveHelp = "production.studio.motion.curve_help",
    /// What was typed is no curve.
    MotionCurveWrong = "production.studio.motion.curve_wrong",
    /// Which way a source turns.
    MotionTurn = "production.studio.motion.turn",
    /// The shorter way.
    MotionTurnShortest = "production.studio.motion.turn.shortest",
    /// Always clockwise.
    MotionTurnClockwise = "production.studio.motion.turn.clockwise",
    /// Always counterclockwise.
    MotionTurnCounterclockwise = "production.studio.motion.turn.counterclockwise",
    /// How the sources of the new scene alone come.
    MotionEnter = "production.studio.motion.enter",
    /// How the sources of the former scene alone go.
    MotionLeave = "production.studio.motion.leave",
    /// In place, by the opacity.
    MotionFade = "production.studio.motion.passage.fade",
    /// Past the left side.
    MotionLeft = "production.studio.motion.passage.left",
    /// Past the right side.
    MotionRight = "production.studio.motion.passage.right",
    /// Past the top.
    MotionTop = "production.studio.motion.passage.top",
    /// Past the bottom.
    MotionBottom = "production.studio.motion.passage.bottom",
    /// In place, by the size.
    MotionScale = "production.studio.motion.passage.scale",
    /// The scene left.
    PairFrom = "production.studio.pair.from",
    /// The scene shown after.
    PairTo = "production.studio.pair.to",
    /// No scene in particular.
    PairAny = "production.studio.pair.any",
    /// The two scenes chosen have no transition of their own.
    PairShared = "production.studio.pair.shared",
    /// The two scenes chosen have one.
    PairOwn = "production.studio.pair.own",
    /// Lets the two scenes use the transition of the canvas again.
    PairForget = "production.studio.pair.forget",
    /// The pairs that have their own.
    PairList = "production.studio.pair.list",
    /// One of them, `{from}` a scene `{to}` another on `{canvas}`.
    PairLine = "production.studio.pair.line",
    /// A curve out of its range.
    RefusedMotionCurve = "service.refused.motion_curve",
    /// A delay past `{max}`.
    RefusedMotionDelay = "service.refused.motion_delay",
    /// A stinger for two scenes.
    RefusedPairStinger = "service.refused.pair_stinger",
    /// More than `{max}` pairs.
    RefusedTooManyPairs = "service.refused.too_many_pairs",

    // The animation of an item (ADR-0463).
    /// The section of the animation.
    AnimationTitle = "production.inspector.animation.title",
    /// Gives the item an animation.
    AnimationAdd = "production.inspector.animation.add",
    /// Adds a key.
    AnimationAddKey = "production.inspector.animation.add_key",
    /// Removes the key chosen.
    AnimationRemoveKey = "production.inspector.animation.remove_key",
    /// Takes the animation away.
    AnimationClear = "production.inspector.animation.clear",
    /// Plays it now.
    AnimationPlay = "production.inspector.animation.play",
    /// The keys on the line of time.
    AnimationKeys = "production.inspector.animation.keys",
    /// A key at `{ms}` milliseconds.
    AnimationKeyAt = "production.inspector.animation.key_at",
    /// What the numbers of a key are.
    AnimationHelp = "production.inspector.animation.help",
    /// How long it lasts.
    AnimationLength = "production.inspector.animation.length",
    /// When the key is.
    AnimationTime = "production.inspector.animation.time",
    /// How far to the right.
    AnimationRight = "production.inspector.animation.right",
    /// How far under.
    AnimationDown = "production.inspector.animation.down",
    /// How much it is turned.
    AnimationTurn = "production.inspector.animation.turn",
    /// The size there.
    AnimationSize = "production.inspector.animation.size",
    /// The opacity there.
    AnimationOpacity = "production.inspector.animation.opacity",
    /// Whether it plays when the scene starts.
    AnimationOnStart = "production.inspector.animation.on_start",
    /// Whether it starts again.
    AnimationRepeats = "production.inspector.animation.repeats",
    /// What was typed is no number.
    AnimationNumber = "production.inspector.animation.number",
    /// Another key is at that time.
    AnimationTaken = "production.inspector.animation.taken",
    /// No key fits there.
    AnimationNoRoom = "production.inspector.animation.no_room",
    RefusedTooManyKeys = "service.refused.too_many_keys",
    RefusedAnimationLength = "service.refused.animation_length",
    RefusedKeyOrder = "service.refused.key_order",
    RefusedKeyValue = "service.refused.key_value",
    RefusedKeyOpacity = "service.refused.key_opacity",
    RefusedAnimation = "service.refused.animation",

    // SRT and WHIP in the destination form (ADR-0312).
    /// The label of the SRT latency.
    TransportLatency = "settings.destinations.transport.latency",
    /// The SRT latency nobody typed.
    TransportLatencyAutomatic = "settings.destinations.transport.latency_automatic",
    /// What the latency is for; `{default}` milliseconds without one.
    TransportLatencyHelp = "settings.destinations.transport.latency_help",
    /// A latency that is no number from `{min}` to `{max}`.
    TransportLatencyWrong = "settings.destinations.transport.latency_wrong",
    /// An SRT address without a port, or with a path.
    TransportSrtServer = "settings.destinations.transport.srt_server",
    /// An SRT key length that does not exist.
    TransportSrtKeyLength = "settings.destinations.transport.srt_key_length",
    /// An SRT address that asks for another mode than calling live.
    TransportSrtMode = "settings.destinations.transport.srt_mode",
    /// An SRT address that carries a secret.
    TransportSrtSecret = "settings.destinations.transport.srt_secret",
    /// What SRT carries.
    TransportSrtCarries = "settings.destinations.transport.srt_carries",
    /// What WHIP carries.
    TransportWhipCarries = "settings.destinations.transport.whip_carries",
    /// `{protocol}` does not carry the video codec chosen, `{codec}`.
    TransportCodec = "settings.destinations.transport.codec",

    // The upload and the relay on the Destinations page (ADR-0179).
    /// The section's title.
    UploadSection = "settings.destinations.upload.section",
    /// The build keeps no upload settings.
    UploadUnavailable = "settings.destinations.upload.unavailable",
    /// Before the first read.
    UploadReading = "settings.destinations.upload.reading",
    /// The settings could not be read: `{reason}`.
    UploadReadFailed = "settings.destinations.upload.read_failed",
    /// The upload speed field's label.
    UploadSpeed = "settings.destinations.upload.speed",
    /// What the upload speed is for.
    UploadSpeedHelp = "settings.destinations.upload.speed_help",
    /// A speed that is not a whole number.
    UploadSpeedNotANumber = "settings.destinations.upload.speed_not_a_number",
    /// A speed out of its range, up to `{max}`.
    UploadSpeedOutOfRange = "settings.destinations.upload.speed_out_of_range",
    /// The button that saves the speed.
    UploadSpeedSave = "settings.destinations.upload.speed_save",
    /// The relay's title within the section.
    UploadRelay = "settings.destinations.upload.relay",
    /// What a relay is.
    UploadRelayHelp = "settings.destinations.upload.relay_help",
    /// The relay URL field's label.
    UploadRelayUrl = "settings.destinations.upload.relay_url",
    /// What the relay URL holds.
    UploadRelayUrlHelp = "settings.destinations.upload.relay_url_help",
    /// A relay URL that cannot be used: `{reason}`.
    UploadRelayUrlRefused = "settings.destinations.upload.relay_url_refused",
    /// The relay key field's label.
    UploadRelayKeyField = "settings.destinations.upload.relay_key",
    /// The relay key field's placeholder when no key is saved.
    UploadRelayKeyNew = "settings.destinations.upload.relay_key_new",
    /// The relay key field's placeholder when a key is saved.
    UploadRelayKeySaved = "settings.destinations.upload.relay_key_saved",
    /// The switch that sends the stream through the relay.
    UploadRelaySwitch = "settings.destinations.upload.relay_switch",
    /// What the switch off means.
    UploadRelaySwitchHelp = "settings.destinations.upload.relay_switch_help",
    /// The button that saves the relay.
    UploadRelaySave = "settings.destinations.upload.relay_save",
    /// The button that forgets the relay and its key.
    UploadRelayRemove = "settings.destinations.upload.relay_remove",
    /// After a change was saved.
    UploadSaved = "settings.destinations.upload.saved",
    /// A change was not saved: `{reason}`.
    UploadNotSaved = "settings.destinations.upload.not_saved",
    /// Under the protocol of a destination that sends its key in clear.
    DestinationPlainRtmp = "settings.destinations.form.plain_rtmp",
    /// Words the Settings search finds the section by.
    SearchWordsUpload = "settings.search.words.upload",

    // The notification centre (ADR-0206).
    /// The title of the notification centre, and what its button is called.
    NoticeCentre = "window.notifications.title",
    /// What the button is called with one notification not seen yet.
    NoticeCentreOneNew = "window.notifications.one_new",
    /// What the button is called with `{count}` not seen yet.
    NoticeCentreManyNew = "window.notifications.many_new",
    /// What the button does, and its shortcut `{keys}`.
    NoticeCentreOpens = "window.notifications.opens",
    /// The button that hides a toast.
    NoticeHide = "window.notifications.hide",
    /// The button that removes a notification.
    NoticeDismiss = "window.notifications.dismiss",
    /// The button that copies the details of a failure.
    NoticeCopyDetails = "window.notifications.copy_details",
    /// The same button once they are copied.
    NoticeCopied = "window.notifications.copied",
    /// The button that removes every notification.
    NoticeClearAll = "window.notifications.clear_all",
    /// The button that closes the centre.
    NoticeCentreClose = "window.notifications.close",
    /// The centre with nothing in it.
    NoticeCentreEmpty = "window.notifications.empty",

    // The window's tabs and the appearance's save.
    /// The Production tab.
    ShellTabProduction = "window.tab.production",
    /// The Library tab.
    ShellTabLibrary = "window.tab.library",
    /// The Settings tab.
    ShellTabSettings = "window.tab.settings",
    /// The Marketplace tab.
    ShellTabMarketplace = "window.tab.marketplace",
    /// What a screen reader calls the tab list.
    ShellTabs = "window.tabs",
    /// The appearance settings could not be saved: `{error}`.
    ShellAppearanceNotSaved = "window.appearance_not_saved",
    /// The Production tab's layout could not be saved: `{reason}`.
    WorkspaceNotSaved = "production.workspace.not_saved",
    /// The Output page's video encoder section title (ADR-0245).
    OutputEncoderSection = "settings.output.encoder.section",
    /// Said when the build does not say which encoder records.
    OutputEncoderUnknown = "settings.output.encoder.unknown",
    /// Before the saved settings are read.
    OutputEncoderReading = "settings.output.encoder.reading",
    /// The encoder the settings are for, `{name}`.
    OutputEncoderBackend = "settings.output.encoder.backend",
    /// NVENC encodes.
    EncoderWhyNvenc = "settings.output.encoder_why.nvenc",
    /// The graphics card of `{vendor}` encodes.
    EncoderWhyCard = "settings.output.encoder_why.card",
    /// The graphics card of another vendor encodes.
    EncoderWhyOtherCard = "settings.output.encoder_why.other_card",
    /// Microsoft's encoder encodes on the processor.
    EncoderWhyMicrosoft = "settings.output.encoder_why.microsoft",
    /// The AV1 encoder encodes on the processor.
    EncoderWhyAv1 = "settings.output.encoder_why.av1",
    /// No NVIDIA graphics card.
    EncoderWhyNoNvidia = "settings.output.encoder_why.no_nvidia",
    /// NVENC is not offered by the card or its driver.
    EncoderWhyNvencNotOffered = "settings.output.encoder_why.nvenc_not_offered",
    /// No graphics card offers an H.264 encoder.
    EncoderWhyNoHardware = "settings.output.encoder_why.no_hardware",
    /// The graphics card of `{vendor}` could not be used.
    EncoderWhyCardNoDevice = "settings.output.encoder_why.card_no_device",
    /// The graphics card of another vendor could not be used.
    EncoderWhyOtherCardNoDevice = "settings.output.encoder_why.other_card_no_device",
    /// The encoder of the graphics card of `{vendor}` did not open.
    EncoderWhyCardNotOpened = "settings.output.encoder_why.card_not_opened",
    /// The encoder of the graphics card of another vendor did not open.
    EncoderWhyOtherCardNotOpened = "settings.output.encoder_why.other_card_not_opened",
    /// Microsoft's encoder is not installed.
    EncoderWhyNoMicrosoft = "settings.output.encoder_why.no_microsoft",
    /// Microsoft's encoder did not open.
    EncoderWhyMicrosoftNotOpened = "settings.output.encoder_why.microsoft_not_opened",
    /// The graphics card chosen on the Advanced page is not there.
    EncoderWhyChosenCardMissing = "settings.output.encoder_why.chosen_card_missing",
    /// The graphics card chosen on the Advanced page is not an NVIDIA one.
    EncoderWhyChosenCardNotNvidia = "settings.output.encoder_why.chosen_card_not_nvidia",
    /// The graphics card chosen on the Advanced page has no H.264 encoder.
    EncoderWhyChosenCardNoEncoder = "settings.output.encoder_why.chosen_card_no_encoder",
    /// The Advanced page's section on the graphics card and the threads
    /// (ADR-0345).
    ProcessingSection = "settings.advanced.processing.section",
    /// Said when the build does not let them be chosen.
    ProcessingUnavailable = "settings.advanced.processing.unavailable",
    /// While the cards are listed.
    ProcessingReading = "settings.advanced.processing.reading",
    /// The saved choices were not read, for `{reason}`.
    ProcessingNotRead = "settings.advanced.processing.not_read",
    /// The last choice was not saved, for `{reason}`.
    ProcessingNotSaved = "settings.advanced.processing.not_saved",
    /// When a choice is used.
    ProcessingApplies = "settings.advanced.processing.applies",
    /// The default of both choices.
    ProcessingAutomatic = "settings.advanced.processing.automatic",
    /// The choice of the graphics card.
    ProcessingCard = "settings.advanced.processing.card",
    /// What the choice of the card does.
    ProcessingCardHelp = "settings.advanced.processing.card_help",
    /// A card of which there are several, by its `{name}` and `{number}`.
    ProcessingCardNumbered = "settings.advanced.processing.card_numbered",
    /// The choice of a card that is not there.
    ProcessingCardGone = "settings.advanced.processing.card_gone",
    /// What happens while the chosen card is not there.
    ProcessingCardGoneHelp = "settings.advanced.processing.card_gone_help",
    /// The only card, `{name}`.
    ProcessingOneCard = "settings.advanced.processing.one_card",
    /// No hardware card.
    ProcessingNoCard = "settings.advanced.processing.no_card",
    /// The cards were not listed, for `{reason}`.
    ProcessingCardsNotListed = "settings.advanced.processing.cards_not_listed",
    /// The choice of the threads.
    ProcessingThreads = "settings.advanced.processing.threads",
    /// What the choice of the threads does.
    ProcessingThreadsHelp = "settings.advanced.processing.threads_help",
    /// The rate control choice's title.
    OutputEncoderRate = "settings.output.encoder.rate",
    /// A constant bitrate.
    OutputEncoderRateCbr = "settings.output.encoder.rate_cbr",
    /// A variable bitrate.
    OutputEncoderRateVbr = "settings.output.encoder.rate_vbr",
    /// A constant quality.
    OutputEncoderRateCq = "settings.output.encoder.rate_cq",
    /// A constant quantization parameter.
    OutputEncoderRateCqp = "settings.output.encoder.rate_cqp",
    /// Under the rate control choice.
    OutputEncoderRateHelp = "settings.output.encoder.rate_help",
    /// The bitrate field.
    OutputEncoderBitrate = "settings.output.encoder.bitrate",
    /// Under the bitrate field.
    OutputEncoderBitrateHelp = "settings.output.encoder.bitrate_help",
    /// The peak field of a variable bitrate.
    OutputEncoderPeak = "settings.output.encoder.peak",
    /// Under the peak field.
    OutputEncoderPeakHelp = "settings.output.encoder.peak_help",
    /// Under the peak field when the encoder follows only the average.
    OutputEncoderPeakNotHeld = "settings.output.encoder.peak_not_held",
    /// The quality field.
    OutputEncoderQuality = "settings.output.encoder.quality",
    /// Under the quality field.
    OutputEncoderQualityHelp = "settings.output.encoder.quality_help",
    /// The keyframe interval field, in seconds.
    OutputEncoderKeyframe = "settings.output.encoder.keyframe",
    /// Under the keyframe interval field.
    OutputEncoderKeyframeHelp = "settings.output.encoder.keyframe_help",
    /// The B-frames field.
    OutputEncoderBFrames = "settings.output.encoder.b_frames",
    /// Under the B-frames field, `{max}`.
    OutputEncoderBFramesHelp = "settings.output.encoder.b_frames_help",
    /// Said when the encoder makes no B-frames.
    OutputEncoderNoBFrames = "settings.output.encoder.no_b_frames",
    /// The preset choice's title.
    OutputEncoderPreset = "settings.output.encoder.preset",
    /// The fastest preset.
    OutputEncoderPresetFastest = "settings.output.encoder.preset_fastest",
    /// A fast preset.
    OutputEncoderPresetFast = "settings.output.encoder.preset_fast",
    /// The balanced preset.
    OutputEncoderPresetBalanced = "settings.output.encoder.preset_balanced",
    /// A slower, better preset.
    OutputEncoderPresetQuality = "settings.output.encoder.preset_quality",
    /// The slowest, best preset.
    OutputEncoderPresetBest = "settings.output.encoder.preset_best",
    /// What the preset is on this encoder, `{parameters}`.
    OutputEncoderPresetHelp = "settings.output.encoder.preset_help",
    /// The low-latency switch.
    OutputEncoderLowLatency = "settings.output.encoder.low_latency",
    /// Under the low-latency switch.
    OutputEncoderLowLatencyHelp = "settings.output.encoder.low_latency_help",
    /// A field left empty.
    OutputEncoderEmpty = "settings.output.encoder.empty",
    /// A field that holds no whole number.
    OutputEncoderNotANumber = "settings.output.encoder.not_a_number",
    /// A number outside `{min}` to `{max}`.
    OutputEncoderRange = "settings.output.encoder.range",
    /// A rate control the encoder does not offer.
    OutputEncoderNotOffered = "settings.output.encoder.not_offered",
    /// A peak below the average.
    OutputEncoderPeakBelow = "settings.output.encoder.peak_below",
    /// After a save.
    OutputEncoderSaved = "settings.output.encoder.saved",
    /// A save that failed, `{reason}`.
    OutputEncoderNotSaved = "settings.output.encoder.not_saved",
    // The recordings of sources (ADR-0465).
    /// The title of the block.
    SourceRecTitle = "production.source_recordings.title",
    /// Under the title.
    SourceRecHelp = "production.source_recordings.help",
    /// In place of an empty list.
    SourceRecNone = "production.source_recordings.none",
    /// No source, no scene and no canvas can be chosen.
    SourceRecNothingToRecord = "production.source_recordings.nothing_to_record",
    /// Opens the settings of a new one.
    SourceRecAdd = "production.source_recordings.add",
    /// Starts every one.
    SourceRecStartAll = "production.source_recordings.start_all",
    /// Stops every one.
    SourceRecStopAll = "production.source_recordings.stop_all",
    /// Starts one.
    SourceRecStart = "production.source_recordings.start",
    /// The name of its button.
    SourceRecStartName = "production.source_recordings.start_name",
    /// Stops one.
    SourceRecStop = "production.source_recordings.stop",
    /// The name of its button.
    SourceRecStopName = "production.source_recordings.stop_name",
    /// Opens the settings of one.
    SourceRecEdit = "production.source_recordings.edit",
    /// The name of its button.
    SourceRecEditName = "production.source_recordings.edit_name",
    /// Removes one; its files stay.
    SourceRecRemove = "production.source_recordings.remove",
    /// The name of its button.
    SourceRecRemoveName = "production.source_recordings.remove_name",
    /// It does nothing and recorded nothing yet.
    SourceRecReady = "production.source_recordings.ready",
    /// It opens.
    SourceRecStarting = "production.source_recordings.starting",
    /// For how long it records, and how large its file is.
    SourceRecRunning = "production.source_recordings.running",
    /// It closes its file.
    SourceRecStopping = "production.source_recordings.stopping",
    /// What it recorded last.
    SourceRecLast = "production.source_recordings.last",
    /// A field of the settings.
    SourceRecName = "production.source_recordings.name",
    /// A name that cannot be kept.
    SourceRecNameWrong = "production.source_recordings.name_wrong",
    /// A field of the settings.
    SourceRecTarget = "production.source_recordings.target",
    /// The choice shown for a target that is gone.
    SourceRecTargetGone = "production.source_recordings.target_gone",
    /// A canvas to record.
    SourceRecTargetCanvas = "production.source_recordings.target_canvas",
    /// A scene to record.
    SourceRecTargetScene = "production.source_recordings.target_scene",
    /// A group to record.
    SourceRecTargetGroup = "production.source_recordings.target_group",
    /// A group without a name.
    SourceRecTargetGroupUnnamed = "production.source_recordings.target_group_unnamed",
    /// A source to record as it is.
    SourceRecTargetSource = "production.source_recordings.target_source",
    /// A source to record with its filters.
    SourceRecTargetFiltered = "production.source_recordings.target_filtered",
    /// Under the choice.
    SourceRecTargetHelp = "production.source_recordings.target_help",
    /// A field of the settings.
    SourceRecSize = "production.source_recordings.size",
    /// A field of the settings.
    SourceRecFrameRate = "production.source_recordings.frame_rate",
    /// A field of the settings.
    SourceRecCodec = "production.source_recordings.codec",
    /// A field of the settings.
    SourceRecEncoder = "production.source_recordings.encoder",
    /// The encoder of the program.
    SourceRecEncoderAutomatic = "production.source_recordings.encoder_automatic",
    /// An encoder on the processor.
    SourceRecEncoderProcessor = "production.source_recordings.encoder_processor",
    /// Under the choice.
    SourceRecEncoderHelp = "production.source_recordings.encoder_help",
    /// A field of the settings.
    SourceRecBitrate = "production.source_recordings.bitrate",
    /// As many bits as the picture needs.
    SourceRecBitrateQuality = "production.source_recordings.bitrate_quality",
    /// An average.
    SourceRecBitrateMbps = "production.source_recordings.bitrate_mbps",
    /// A field of the settings.
    SourceRecContainer = "production.source_recordings.container",
    /// A field of the settings.
    SourceRecSound = "production.source_recordings.sound",
    /// Every recorded track.
    SourceRecSoundAll = "production.source_recordings.sound_all",
    /// No sound.
    SourceRecSoundNone = "production.source_recordings.sound_none",
    /// The tracks chosen under it.
    SourceRecSoundSome = "production.source_recordings.sound_some",
    /// A field of the settings.
    SourceRecFolder = "production.source_recordings.folder",
    /// No folder of its own.
    SourceRecFolderMain = "production.source_recordings.folder_main",
    /// Gives up its own folder.
    SourceRecFolderReset = "production.source_recordings.folder_reset",
    /// A field of the settings.
    SourceRecFileName = "production.source_recordings.file_name",
    /// Under the pattern.
    SourceRecFileNameHelp = "production.source_recordings.file_name_help",
    /// A field of the settings.
    SourceRecShortcut = "production.source_recordings.shortcut",
    /// No shortcut.
    SourceRecShortcutNone = "production.source_recordings.shortcut_none",
    /// Waits for the keys.
    SourceRecShortcutSet = "production.source_recordings.shortcut_set",
    /// While it waits.
    SourceRecShortcutPress = "production.source_recordings.shortcut_press",
    /// Takes the keys away.
    SourceRecShortcutClear = "production.source_recordings.shortcut_clear",
    /// Keys the recording `{name}` has.
    SourceRecKeysHeld = "production.source_recordings.keys_held",
    /// Under the shortcut.
    SourceRecShortcutHelp = "production.source_recordings.shortcut_help",
    /// A switch of the settings.
    SourceRecWithMain = "production.source_recordings.with_main",
    /// Closes the settings without a change.
    SourceRecCancel = "production.source_recordings.cancel",
    // What the services say of the recordings of sources.
    ServiceThisRecordingWasRemoved = "service.this_recording_was_removed",
    ServiceStopThisRecordingFirst = "service.stop_this_recording_first",
    ServiceThereAreAlreadyRecordingsOfSources = "service.there_are_already_recordings_of_sources",
    ServiceTheseSettingsDoNotGoTogether = "service.these_settings_do_not_go_together",
    ServiceRecordingsOfSourcesNotSaved = "service.recordings_of_sources_not_saved",
    ServiceOpenRecordIsClosing = "service.open_record_is_closing",
    ServiceCannotComposeASource = "service.cannot_compose_a_source",
    ServiceWhatItRecordsIsGone = "service.what_it_records_is_gone",
    ServiceItsCanvasIsOff = "service.its_canvas_is_off",
    ServiceNoSceneOnItsCanvas = "service.no_scene_on_its_canvas",
    ServiceCardOpenedNoEncoder = "service.card_opened_no_encoder",
    ServiceProcessorOpenedNoEncoder = "service.processor_opened_no_encoder",
    ServiceNoEncoderForItsCodec = "service.no_encoder_for_its_codec",
    ServiceAv1OnTheProcessorIsSmaller = "service.av1_on_the_processor_is_smaller",
    ServiceOpenItsSceneCollection = "service.open_its_scene_collection",
    ServiceItsDiskStoppedTakingData = "service.its_disk_stopped_taking_data",
    /// Permission `media-session`.
    PluginsConsentMediaSession = "plugins.consent.media_session",
    /// Permission `hotkeys`.
    PluginsConsentHotkeys = "plugins.consent.hotkeys",
    /// The plugin `{name}` cannot be told what plays on this system.
    NoticePlayingNotTold = "plugins.notice.playing_not_told",
    /// What that changes.
    NoticePlayingNotToldBody = "plugins.notice.playing_not_told_body",
    /// The Hotkeys page's panel of the actions of plugins.
    HotkeysPlugins = "settings.hotkeys.plugins",
    /// What it lists.
    HotkeysPluginsHint = "settings.hotkeys.plugins_hint",
    /// One of them: `{action}` of the plugin `{name}`.
    HotkeysPluginAction = "settings.hotkeys.plugin_action",
    /// The button that takes its shortcut away.
    HotkeysPluginRemove = "settings.hotkeys.plugin_remove",
    /// Its accessible name.
    HotkeysPluginRemoveName = "settings.hotkeys.plugin_remove_name",
    /// Its keys were given to something else since.
    HotkeysPluginIdle = "settings.hotkeys.plugin_idle",
    /// Keys refused: `{action}` of the plugin `{name}` has them.
    HotkeysTakenByPlugin = "settings.hotkeys.taken_by_plugin",
    /// The section of a plugin's actions in the menu of its source.
    RailPluginActions = "rail.plugin_actions",
    /// An action that did not reach the plugin.
    RailPluginActionLost = "rail.plugin_action_lost",
    /// Permission `input-events` (ADR-0461).
    PluginsConsentInputEvents = "plugins.consent.input_events",
    /// The shortcut that hides the inputs.
    HotkeysHideInputs = "settings.hotkeys.hide_inputs",
    /// The sign while a plugin is told of the inputs.
    InputsShown = "inputs.shown",
    /// The sign while the user hides them.
    InputsHidden = "inputs.hidden",
    /// The sign while the system tells nothing of them.
    InputsNotSeen = "inputs.not_seen",
    /// What the sign says with `{plugins}` and the `{keys}` that hide them.
    InputsShownTip = "inputs.shown.tip",
    /// The same while they are hidden.
    InputsHiddenTip = "inputs.hidden.tip",
    /// The same with the `{reason}` why nothing is told.
    InputsProblemTip = "inputs.not_seen.tip",
    /// Why nothing is told, a sentence, as the three below.
    InputsNotInThisBuild = "inputs.why.build",
    InputsLinux = "inputs.why.linux",
    InputsMacOs = "inputs.why.macos",
    InputsRefused = "inputs.why.refused",
}

impl Key {
    /// Position in [`Key::ALL`].
    fn index(self) -> usize {
        self as usize
    }
}

/// The tables of `language`, one per area.
pub(super) fn tables(language: Language) -> &'static [&'static [(Key, &'static str)]] {
    match language {
        Language::English => english::TABLES,
        Language::French => french::TABLES,
        Language::Portuguese => portuguese::TABLES,
        Language::Spanish => spanish::TABLES,
        Language::German => german::TABLES,
        Language::Russian => russian::TABLES,
    }
}

/// `tables` as one array indexed by key; a key they lack takes
/// `fallback`'s text for that key.
fn build(
    tables: &[&[(Key, &'static str)]],
    fallback: impl Fn(Key) -> &'static str,
) -> Box<[&'static str]> {
    let mut texts: Vec<Option<&'static str>> = vec![None; Key::ALL.len()];
    for (key, text) in tables.iter().copied().flatten() {
        texts[key.index()] = Some(text);
    }
    Key::ALL
        .iter()
        .map(|key| texts[key.index()].unwrap_or_else(|| fallback(*key)))
        .collect()
}

static ENGLISH: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::English), Key::id));

static FRENCH: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::French), |key| ENGLISH[key.index()]));

static PORTUGUESE: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::Portuguese), |key| ENGLISH[key.index()]));

static SPANISH: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::Spanish), |key| ENGLISH[key.index()]));

static GERMAN: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::German), |key| ENGLISH[key.index()]));

static RUSSIAN: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::Russian), |key| ENGLISH[key.index()]));

/// The text of `key` in `language`.
pub(crate) fn text(key: Key, language: Language) -> &'static str {
    #[cfg(test)]
    super::asked::note(key, language);
    let table = match language {
        Language::English => &ENGLISH,
        Language::French => &FRENCH,
        Language::Portuguese => &PORTUGUESE,
        Language::Spanish => &SPANISH,
        Language::German => &GERMAN,
        Language::Russian => &RUSSIAN,
    };
    table[key.index()]
}

/// The English text of `key`, for matching what a service said.
pub(super) fn english(key: Key) -> &'static str {
    ENGLISH[key.index()]
}

/// The slots that hold what a service said: why something failed, or what
/// a recording captures.
const SERVICE_SLOTS: [&str; 6] = ["error", "reason", "problem", "cause", "setup", "issue"];

/// The text of `key` in `language`, its `{name}` slots replaced by the
/// values of `slots`. The value of a slot that holds what a service said,
/// in English, is said in `language` when the catalog has it
/// (ADR-0294). It allocates: the Settings pages call it while
/// drawing, but a view held to drawing without building text (the
/// transport bar) must make the sentence once, when its value changes.
pub(crate) fn fill(key: Key, language: Language, slots: &[(&str, &str)]) -> String {
    // The plural groups first: a value may hold anything.
    let mut out = super::plural::worded(text(key, language), language, slots).into_owned();
    for (name, value) in slots {
        let said = (language != Language::English && SERVICE_SLOTS.contains(name))
            .then(|| super::service::cause_words(value, language))
            .flatten();
        out = out.replace(&format!("{{{name}}}"), said.as_deref().unwrap_or(value));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The `{name}` slots of `text`, sorted: lower-case names only, so
    /// `{{` and the like are not slots.
    fn slots(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            rest = &rest[open + 1..];
            let Some(close) = rest.find('}') else {
                break;
            };
            let name = &rest[..close];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                found.push(name);
            }
        }
        found.sort_unstable();
        found
    }

    #[test]
    fn every_key_is_in_every_language_once() {
        let mut missing = Vec::new();
        for language in Language::ALL {
            let mut seen = HashSet::new();
            for (key, text) in tables(language).iter().copied().flatten() {
                assert!(seen.insert(*key), "{key:?} twice in {language:?}");
                assert!(!text.trim().is_empty(), "{key:?} empty in {language:?}");
                assert_eq!(text.trim(), *text, "{key:?} padded in {language:?}");
                assert!(!text.contains("  "), "{key:?} spaced twice in {language:?}");
            }
            for key in Key::ALL.iter().filter(|key| !seen.contains(key)) {
                let english = text(*key, Language::English);
                missing.push(format!("{language:?}: {key:?}: {english}"));
            }
        }
        assert!(
            missing.is_empty(),
            "{} texts are missing:\n{}",
            missing.len(),
            missing.join("\n")
        );
    }

    #[test]
    fn identifiers_are_stable_dotted_lower_case_and_unique() {
        let mut ids = HashSet::new();
        for key in Key::ALL {
            let id = key.id();
            assert!(ids.insert(id), "{id} twice");
            assert!(id.contains('.'), "{id}");
            for part in id.split('.') {
                assert!(!part.is_empty(), "{id}");
                assert!(
                    part.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "{id}"
                );
            }
        }
        // A shipped identifier never changes.
        assert_eq!(Key::CommonSave.id(), "common.save");
        assert_eq!(Key::FolderChoose.id(), "settings.recording.folder.choose");
    }

    /// The keys that are clauses, joined into a sentence by the code that
    /// says them (a reason after a colon, a note after a semicolon), so
    /// they start with a small letter in every language.
    const FRAGMENTS: &[Key] = &[
        Key::StreamWhyNotConfigured,
        Key::StreamWhyUnsupportedProtocol,
        Key::StreamWhyUnsupportedCodec,
        Key::StreamWhyNoAac,
        Key::StreamWhyInvalidServerUrl,
        Key::StreamWhyHostNotFound,
        Key::StreamWhyConnectionRefused,
        Key::StreamWhyTimedOut,
        Key::StreamWhyConnectionLost,
        Key::StreamWhyStalled,
        Key::StreamWhyCertificate,
        Key::StreamWhyTls,
        Key::StreamWhyHandshake,
        Key::StreamWhyRejected,
        Key::StreamWhyProtocol,
        Key::StreamWhyPluginOff,
        Key::StreamWhyPluginBehind,
        Key::StreamWhyPluginRefused,
        Key::StreamWhyInternal,
        Key::StreamShareUnder,
        Key::StreamLostFramesOne,
        Key::StreamLostFramesMany,
        Key::StreamJumpedOne,
        Key::StreamJumpedMany,
        Key::StreamDriftedOne,
        Key::StreamDriftedMany,
        Key::UpdateWhileRecording,
        Key::UpdateWhileLive,
        Key::UpdateEndedEarly,
        Key::UpdateProblemCut,
        Key::UpdateProblemMismatch,
        Key::UpdateProblemNoChecksum,
        Key::UpdateProblemDiskFull,
        Key::UpdateProblemNotSaved,
        Key::UpdateProblemNotStarted,
        Key::UpdateProblemOther,
    ];

    /// The nouns and names a German clause starts with: they keep their
    /// capital inside a sentence. Another word with one is a clause written
    /// as a sentence.
    const GERMAN_NOUNS: &[&str] = &[
        "Alpha",
        "Animation",
        "Anordnung",
        "Audio",
        "Audio-Bitrate",
        "Audio-Routing",
        "Audiogeräte",
        "Aufnahme",
        "Aufnahmeformat",
        "Aufnahmen",
        "Aufnahmequalität",
        "Aufteilen",
        "Beta",
        "Bildaufnahme",
        "Bilder",
        "Bildgröße",
        "Bildrate",
        "Datenträger",
        "Deckkraft",
        "Ebene",
        "Effekt",
        "Effekt-Preset",
        "Effekte",
        "Effektketten",
        "Eingang",
        "Eingänge",
        "Element",
        "Elemente",
        "Encoder",
        "Entwicklermodus",
        "Filter",
        "Gruppe",
        "Gruppen",
        "Knoten",
        "Länge",
        "Metadaten",
        "Mischmodus",
        "Mithören",
        "Mixe",
        "Name",
        "Neuverbindung",
        "Pause",
        "Position",
        "Preset",
        "Programm-Thread",
        "Prozessor",
        "Quelle",
        "RAM",
        "Rückkopplung",
        "Sammlung",
        "Schreiben",
        "Sekunden",
        "Skalierungsfilter",
        "Software",
        "Software-Rasterizer",
        "Spur",
        "Spuren",
        "Stereo",
        "Stream",
        "Stream-Delay",
        "Szene",
        "Szenen",
        "Szenensammlungen",
        "Titel",
        "Ton",
        "Verbindung",
        "Verbindungen",
        "Video",
        "Video-Bitrate",
        "Videospeicher",
        "Ziel",
        "Ziele",
    ];

    /// Whether `text` starts as its English does: with a capital, a
    /// number, a slot or an opening mark, or small for a clause.
    fn starts_well(text: &str, fragment: bool, language: Language) -> bool {
        if fragment {
            let word = text
                .split(|c: char| !c.is_alphanumeric() && c != '-')
                .next()
                .unwrap_or_default();
            return text.starts_with(char::is_lowercase)
                || (language == Language::German && GERMAN_NOUNS.contains(&word));
        }
        // The rule is about words: a number may have a "less than" sign
        // before it, as "< 1 MiB" does.
        super::super::starts_a_sentence(text)
            || text.starts_with('{')
            || text
                .strip_prefix('<')
                .is_some_and(|rest| rest.trim_start().starts_with(char::is_numeric))
    }

    #[test]
    fn translations_keep_the_slots_and_the_closing_punctuation() {
        for key in Key::ALL {
            let english = text(*key, Language::English);
            let fragment = FRAGMENTS.contains(key)
                || super::super::english_audio::FRAGMENTS.contains(key)
                || super::super::english::MORE_FRAGMENTS
                    .iter()
                    .any(|list| list.contains(key));
            for language in Language::ALL {
                let said = text(*key, language);
                assert_eq!(slots(english), slots(said), "{key:?} in {language:?}");
                for end in ['.', '…', ':'] {
                    assert_eq!(
                        english.ends_with(end),
                        said.ends_with(end),
                        "{key:?}: {english} / {said}"
                    );
                }
                assert!(starts_well(said, fragment, language), "{key:?}: {said}");
            }
        }
    }

    #[test]
    fn a_plural_group_has_every_form_and_a_slot_of_the_sentence() {
        for key in Key::ALL {
            let known = slots(text(*key, Language::English));
            for language in Language::ALL {
                let said = text(*key, language);
                for (slot, forms) in super::super::plural::groups(said) {
                    assert!(known.contains(&slot), "{key:?}: {said}");
                    assert_eq!(
                        forms.len(),
                        language.plural_rule().forms(),
                        "{key:?}: {said}"
                    );
                    assert!(forms.iter().all(|form| !form.is_empty()), "{key:?}: {said}");
                }
            }
        }
    }

    /// Whether `key` is listed as spelled in `language` as in English.
    fn same_as_english(key: Key, language: Language) -> bool {
        match language {
            Language::English => true,
            Language::French => {
                french::SAME_AS_ENGLISH.contains(&key)
                    || super::super::french_audio::SAME_AS_ENGLISH.contains(&key)
                    || super::super::french::MORE_SAME_AS_ENGLISH
                        .iter()
                        .any(|list| list.contains(&key))
            }
            Language::Portuguese => portuguese::SAME_AS_ENGLISH.contains(&key),
            Language::Spanish => spanish::SAME_AS_ENGLISH.contains(&key),
            Language::German => german::SAME_AS_ENGLISH.contains(&key),
            Language::Russian => russian::SAME_AS_ENGLISH.contains(&key),
        }
    }

    #[test]
    fn a_translation_differs_from_the_english_unless_it_is_listed() {
        for key in Key::ALL {
            let english = text(*key, Language::English);
            for language in Language::ALL {
                let said = text(*key, language);
                assert_eq!(
                    english == said,
                    same_as_english(*key, language),
                    "{key:?} is not translated in {language:?}, or is listed as the same: {said}"
                );
            }
        }
    }

    #[test]
    fn the_punctuation_is_spaced_as_the_language_does() {
        // The forbidden characters of a file name are listed as
        // themselves, not as punctuation.
        for key in Key::ALL
            .iter()
            .filter(|key| **key != Key::TemplateForbiddenCharacter)
        {
            for language in Language::ALL {
                let said = text(*key, language);
                if language == Language::English {
                    continue;
                }
                for mark in [':', ';', '?', '!'] {
                    // French has a no-break space before these marks, never
                    // a plain one; the others have none.
                    assert!(!said.contains(&format!(" {mark}")), "{key:?}: {said}");
                    assert!(
                        language == Language::French || !said.contains(&format!("\u{a0}{mark}")),
                        "{key:?}: {said}"
                    );
                }
            }
        }
        for key in Key::ALL {
            for language in Language::ALL {
                // Typographic apostrophes.
                let said = text(*key, language);
                assert!(
                    language == Language::English || !said.contains('\''),
                    "{key:?}: {said}"
                );
            }
        }
    }

    #[test]
    fn a_lookup_reads_the_table_and_slots_are_filled() {
        assert_eq!(text(Key::CommonSave, Language::English), "Save");
        assert_eq!(text(Key::CommonSave, Language::French), "Enregistrer");
        assert_eq!(text(Key::CommonSave, Language::Portuguese), "Salvar");
        assert_eq!(text(Key::CommonSave, Language::Spanish), "Guardar");
        assert_eq!(text(Key::CommonSave, Language::German), "Speichern");
        assert_eq!(text(Key::CommonSave, Language::Russian), "Сохранить");
        assert_eq!(
            fill(
                Key::NamesExample,
                Language::French,
                &[("name", "Prise 001.mp4")]
            ),
            "Par exemple\u{a0}: Prise 001.mp4"
        );
        // A slot with no value stays as it is; a value is not read again.
        assert_eq!(
            fill(Key::FolderRefused, Language::English, &[("other", "x")]),
            "Could not use that folder. {problem}"
        );
        assert_eq!(
            fill(
                Key::FolderRefused,
                Language::English,
                &[("problem", "{problem}")]
            ),
            "Could not use that folder. {problem}"
        );
        assert_eq!(
            slots("Close each brace, or write {{ or }}."),
            Vec::<&str>::new()
        );
        assert_eq!(slots("{date} and {time} {Not}"), vec!["date", "time"]);
    }

    #[test]
    fn a_missing_translation_falls_back_to_english_then_to_the_identifier() {
        let french = build(&[&[(Key::CommonSave, "Enregistrer")]], |key| {
            text(key, Language::English)
        });
        assert_eq!(french[Key::CommonSave.index()], "Enregistrer");
        assert_eq!(french[Key::FolderOpen.index()], "Open folder");
        let english = build(&[], Key::id);
        assert_eq!(
            english[Key::FolderOpen.index()],
            "settings.recording.folder.open"
        );
    }
}
