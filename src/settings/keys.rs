use super::choices::{
    AvatarSize, ChatNavigation, ColorScheme, PerformanceMode, RosterLayout, TabGrouping,
    TabPosition, Wording,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Key<T: 'static> {
    pub(crate) name: &'static str,
    pub(crate) default: T,
}

impl<T> Key<T> {
    const fn new(name: &'static str, default: T) -> Self {
        Self { name, default }
    }
}

/// Unset reads as an empty list.
pub(crate) type ListKey = Key<&'static [&'static str]>;

/// One text value per room, stored as `a{ss}`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RoomKey(pub(super) &'static str);

pub(super) const WINDOW_WIDTH: &str = "window-width";
pub(super) const WINDOW_HEIGHT: &str = "window-height";
pub(super) const WINDOW_MAXIMIZED: &str = "window-maximized";
pub(super) const CHAT_WINDOW_WIDTH: &str = "chat-window-width";
pub(super) const CHAT_WINDOW_HEIGHT: &str = "chat-window-height";
pub(super) const CHAT_WINDOW_MAXIMIZED: &str = "chat-window-maximized";
pub(crate) const REOPEN_ROOMS: Key<bool> = Key::new("reopen-rooms", true);
pub(crate) const OPEN_ROOMS: ListKey = Key::new("open-rooms", &[]);
pub(crate) const OPEN_ROOM_CURRENT: Key<&'static str> = Key::new("open-room-current", "");
pub(crate) const OPEN_LAYOUT: Key<&'static str> = Key::new("open-layout", "");
pub(crate) const SHOW_TECHNICAL_EVENTS: Key<bool> = Key::new("show-technical-events", false);
/// Per room: `true` shows every room event, `false` closes them, no entry follows
/// `SHOW_TECHNICAL_EVENTS`. Only the timeline arrow writes it.
pub(super) const ROOM_TECH: &str = "room-show-technical";
pub(super) const ROOM_SHOW_JOINS: &str = "room-show-joins";
pub(super) const ROOM_SHOW_LEAVES: &str = "room-show-leaves";
pub(super) const ROOM_SHOW_INVITES: &str = "room-show-invites";
pub(super) const ROOM_SHOW_BANS: &str = "room-show-bans";
pub(super) const ROOM_SHOW_PROFILE_CHANGES: &str = "room-show-profile-changes";
pub(super) const ROOM_SHOW_OTHER_ROOM_EVENTS: &str = "room-show-other-room-events";
pub(crate) const COLLAPSE_ROOM_EVENTS: Key<bool> = Key::new("fold-room-events", true);
pub(crate) const SHOW_JOINS: Key<bool> = Key::new("show-joins", false);
pub(crate) const SHOW_LEAVES: Key<bool> = Key::new("show-leaves", false);
pub(crate) const SHOW_INVITES: Key<bool> = Key::new("show-invites", false);
pub(crate) const SHOW_BANS: Key<bool> = Key::new("show-bans", false);
pub(crate) const SHOW_PROFILE_CHANGES: Key<bool> = Key::new("show-profile-changes", false);
pub(crate) const SHOW_OTHER_ROOM_EVENTS: Key<bool> = Key::new("show-other-room-events", false);
pub(crate) const ROOM_EVENTS_COUNT_AS_UNREAD: Key<bool> =
    Key::new("room-events-count-as-unread", false);
pub(crate) const NO_WELL_KNOWN_LOOKUP: Key<bool> = Key::new("no-well-known-lookup", false);
/// Read at client build, so a change needs a restart.
pub(crate) const VERIFIED_DEVICES_ONLY: Key<bool> = Key::new("verified-devices-only", false);
/// User ID that turned on the dehydrated device (MSC3814) here. Empty or another user means off.
pub(crate) const DEHYDRATED_DEVICE_USER: Key<&'static str> = Key::new("dehydrated-device-user", "");
pub(super) const PARENTAL_RULES_USERS: &str = "parental-rules-users";
pub(crate) const NOTIFICATIONS_ENABLED: Key<bool> = Key::new("notifications-enabled", true);
pub(crate) const NOTIFICATION_SHOW_CONTENT: Key<bool> = Key::new("notification-show-content", true);
pub(crate) const NOTIFICATION_IMAGES: Key<bool> = Key::new("notification-pictures", true);
pub(crate) const NOTIFICATION_ROOM_NAME: Key<bool> = Key::new("notification-room-name", true);
pub(crate) const NOTIFICATION_SPACE_NAME: Key<bool> = Key::new("notification-space-name", true);
pub(crate) const NOTIFICATION_SENDER_AVATAR: Key<bool> =
    Key::new("notification-sender-picture", true);
pub(crate) const STRIP_IMAGE_METADATA: Key<bool> = Key::new("strip-image-metadata", true);
pub(crate) const SYNC_SETTINGS: Key<bool> = Key::new("sync-settings", false);
pub(super) const SYNC_TIMES: &str = "settings-sync-times";
pub(super) const SYNC_HELD: &str = "settings-sync-held";
pub(crate) const WINDOWS_TOAST_TEXT: Key<bool> = Key::new("windows-toast-text", false);
pub(crate) const MESSAGE_SOUND: Key<bool> = Key::new("message-sound", false);
pub(crate) const SENT_SOUND: Key<bool> = Key::new("sent-sound", false);
pub(crate) const MENTION_SOUND: Key<bool> = Key::new("mention-sound", true);
pub(crate) const INVITE_SOUND: Key<bool> = Key::new("invite-sound", false);
pub(crate) const CALL_NOTICE: Key<bool> = Key::new("call-notice", true);
pub(crate) const CALL_SOUND: Key<bool> = Key::new("call-sound", false);
pub(crate) const FAILURE_SOUND: Key<bool> = Key::new("failure-sound", false);
pub(crate) const UPDATE_CHECK: Key<bool> = Key::new("update-check", true);
pub(crate) const UPDATE_ANNOUNCED: Key<&'static str> = Key::new("update-announced", "");
/// Version whose change list the user closed. Empty means a new user, who sees nothing.
pub(crate) const WHATS_NEW_SEEN: Key<&'static str> = Key::new("whats-new-seen", "");
pub(crate) const MAIN_MENU_SEEN: Key<&'static str> = Key::new("main-menu-seen", "");
pub(crate) const PLATFORM_NOTICE_SEEN: Key<&'static str> = Key::new("platform-notice-seen", "");
/// KLIPY consent from before consent was per provider. `gif::has_consent` still reads it.
pub(crate) const GIF_CONSENT: Key<bool> = Key::new("gif-consent", false);
pub(crate) const DIRECTORY_SERVERS: ListKey = Key::new("directory-servers", &[]);
pub(crate) const DIRECTORY_LISTINGS_OFF: ListKey = Key::new("directory-listings-off", &[]);
pub(super) const DIRECTORY_LOOKED_AT: &str = "directory-looked-at";
pub(super) const ROOM_PRIVATE_RECEIPTS: &str = "room-private-receipts";
pub(crate) const GIF_CONSENTS: ListKey = Key::new("gif-consents", &[]);
pub(crate) const INTEGRATION_MANAGER_CONSENTS: ListKey =
    Key::new("integration-manager-consents", &[]);
pub(crate) const GIF_PROVIDER: Key<&'static str> = Key::new("gif-provider", "auto");
pub(crate) const SEARCH_PROVIDER: Key<&'static str> =
    Key::new("search-provider", crate::search::PROVIDERS[0].id);
pub(crate) const IMAGE_PROVIDER: Key<&'static str> =
    Key::new("image-provider", crate::search::IMAGE_PROVIDERS[0].id);
pub(crate) const SEARCH_CONSENT: Key<bool> = Key::new("search-consent", false);
pub(crate) const WIDGET_OPEN_EXTERNAL: Key<bool> = Key::new("widget-open-external", true);
pub(crate) const DIRECTORY_FIND_BRIDGES: Key<bool> = Key::new("directory-find-bridges", true);
pub(crate) const WIDGET_HOSTS_ALLOWED: ListKey = Key::new("widget-hosts-allowed", &[]);
#[cfg(any(test, feature = "web-embed"))]
pub(crate) const WIDGET_SURFACE: Key<&'static str> = Key::new("widget-surface", "auto");
#[cfg(feature = "web-embed")]
pub(super) const WIDGET_STRIP_HEIGHTS: &str = "widget-strip-heights";
#[cfg(any(test, feature = "web-embed"))]
pub(crate) const WIDGET_CONSENTS: ListKey = Key::new("widget-consents", &[]);
pub(crate) const ONBOARDING_TOUR_SEEN: Key<bool> = Key::new("onboarding-tour-seen", false);
pub(crate) const ONBOARDING_LAYOUT_SEEN: Key<bool> = Key::new("onboarding-layout-seen", false);
pub(crate) const ONBOARDING_SETUP_SEEN: Key<bool> = Key::new("onboarding-setup-seen", false);
pub(crate) const ONBOARDING_SETUP_STEP: Key<&'static str> = Key::new("onboarding-setup-step", "");
pub(crate) const ONBOARDING_COACHMARKS_SEEN: Key<bool> =
    Key::new("onboarding-coachmarks-seen", false);
pub(crate) const ONBOARDING_TIPS_SEEN: ListKey = Key::new("onboarding-tips-seen", &[]);
pub(crate) const ONBOARDING_WALKS_SEEN: ListKey = Key::new("onboarding-walks-seen", &[]);
pub(crate) const RECOVERY_OFFERED: ListKey = Key::new("recovery-offered", &[]);
pub(crate) const ONBOARDING_CHECKLIST: ListKey = Key::new("onboarding-checklist", &[]);
pub(crate) const ONBOARDING_CHECKLIST_OPEN: Key<bool> =
    Key::new("onboarding-checklist-open", false);
pub(crate) const COLOR_SCHEME: Key<ColorScheme> = Key::new("color-scheme", ColorScheme::System);
pub(crate) const TEXT_SCALE: Key<f64> = Key::new("text-scale", 1.0);
pub(crate) const VIDEO_VOLUME: Key<f64> = Key::new("video-volume", 1.0);
pub(crate) const VIEWER_DETAILS: Key<bool> = Key::new("viewer-details", false);
pub(super) const UI_DENSITY: &str = "ui-density";
pub(super) const LINE_WIDTH: &str = "line-width";
pub(crate) const ROSTER_WIDTH: Key<i32> = Key::new("roster-width", 460);
pub(crate) const ROOM_DIRECTORY_WIDTH: Key<i32> = Key::new("room-directory-width", 0);
pub(crate) const ROOM_DIRECTORY_HEIGHT: Key<i32> = Key::new("room-directory-height", 0);
pub(crate) const ROOM_CHAT_COLOUR: RoomKey = RoomKey("room-chat-colour");
pub(crate) const KEYBOARD_SHORTCUTS: &str = "keyboard-shortcuts";
pub(crate) const ROOM_SKIN: RoomKey = RoomKey("room-skin");
pub(crate) const ROOM_BOT_BAN: RoomKey = RoomKey("room-bot-ban");
pub(crate) const ROOM_SOUND: RoomKey = RoomKey("room-sound");
pub(crate) const ROOM_BACKGROUND: RoomKey = RoomKey("room-background");
pub(crate) const ROOM_BACKGROUND_FIT: RoomKey = RoomKey("room-background-fit");
pub(super) const ROOM_BACKGROUND_VEIL: &str = "room-background-veil";
pub(super) const ROOM_TEXT_SCALE: &str = "room-text-scale";
pub(crate) const LAST_HOMESERVER: Key<&'static str> = Key::new("last-homeserver", "");
pub(crate) const URL_PREVIEW_ENABLED: Key<bool> = Key::new("url-preview-enabled", true);
pub(crate) const URL_PREVIEW_ENCRYPTED: Key<bool> = Key::new("url-preview-encrypted", false);
pub(crate) const SHOW_ROOM_NAMES_IN_LINKS: Key<bool> = Key::new("show-room-names-in-links", true);
/// Off by default, as the fetch sends the user's IP address to the video site.
pub(crate) const VIDEO_THUMBNAILS_DIRECT: Key<bool> = Key::new("video-thumbnails-direct", false);
pub(crate) const SHOW_LINK_USER_NAMES: Key<bool> = Key::new("show-people-names-in-links", true);
pub(crate) const IMAGE_AUTOLOAD_ENABLED: Key<bool> = Key::new("image-autoload-enabled", true);
pub(crate) const ANIMATION_AUTOPLAY: Key<bool> = Key::new("animation-autoplay", false);
pub(crate) const ANIMATION_HOVER: Key<bool> = Key::new("animation-hover", false);
/// Off by default, as the image is sent unencrypted and some clients show a link.
pub(crate) const IMAGE_REACTIONS_ENABLED: Key<bool> = Key::new("image-reactions-enabled", false);
pub(crate) const SHOW_MESSAGE_SOURCE: Key<bool> = Key::new("show-message-source", false);
pub(crate) const ADVANCED_OPTIONS: Key<bool> = Key::new("advanced-options", false);
pub(crate) const SEND_READ_RECEIPTS: Key<bool> = Key::new("send-read-receipts", true);
pub(crate) const RESTORE_READ_POSITION: Key<bool> = Key::new("restore-read-position", true);
pub(crate) const FOLLOW_NEW_MESSAGES: Key<bool> = Key::new("follow-new-messages", true);
pub(crate) const SEND_TYPING_NOTIFICATIONS: Key<bool> = Key::new("send-typing-notifications", true);
pub(crate) const SEND_ON_ENTER: Key<bool> = Key::new("send-on-enter", true);
pub(crate) const SPELLCHECK_ENABLED: Key<bool> = Key::new("spellcheck-enabled", true);
/// The composer buffer holds Markdown in both modes.
pub(crate) const COMPOSER_WYSIWYG: Key<bool> = Key::new("composer-wysiwyg", false);
pub(crate) const SINGLE_WINDOW: Key<bool> = Key::new("single-window", true);
pub(crate) const SIDEBAR_COLLAPSED: Key<bool> = Key::new("sidebar-collapsed", false);
/// Takes precedence over [`SIDEBAR_COLLAPSED`], which keeps the stage the buddy list returns to.
pub(crate) const ROSTER_HIDDEN: Key<bool> = Key::new("roster-hidden", false);
pub(crate) const ROSTER_COLLAPSE: Key<&'static str> = Key::new("roster-fold", "");
pub(crate) const LAYOUT_PRESET: Key<&'static str> = Key::new("layout-preset", "home");
pub(crate) const HOME_SURFACE: Key<bool> = Key::new("home-surface", true);
pub(crate) const LAND_ON_HOME: Key<bool> = Key::new("land-on-home", true);
pub(crate) const HOME_SORT_WAITING: Key<&'static str> = Key::new("home-sort-waiting", "attention");
pub(crate) const GROUP_ROOMS_BY_SPACE: Key<bool> = Key::new("group-rooms-by-space", false);
pub(crate) const SPACES_REORDER: Key<bool> = Key::new("spaces-reorder", true);
pub(crate) const ROSTER_ON_RIGHT: Key<bool> = Key::new("roster-on-right", false);
pub(crate) const ICON_STRIP_ON_RIGHT: Key<bool> = Key::new("icon-strip-on-right", false);
pub(crate) const TAB_FILTER: Key<bool> = Key::new("tab-filter", true);
pub(crate) const TAB_ROOM_AVATARS: Key<bool> = Key::new("tab-room-pictures", true);
pub(crate) const AUTO_SCALE_TO_WINDOW: Key<bool> = Key::new("auto-scale-to-window", true);
pub(crate) const ROSTER_LAYOUT: Key<RosterLayout> =
    Key::new("roster-layout", RosterLayout::Sections);
pub(crate) const ROSTER_LAYOUT_BEFORE_TREE: Key<&'static str> =
    Key::new("roster-layout-before-tree", "");
pub(crate) const ROSTER_SORT: Key<&'static str> = Key::new("roster-sort", "activity");
pub(crate) const CHAT_NAVIGATION: Key<ChatNavigation> =
    Key::new("chat-navigation", ChatNavigation::Tabs);
pub(crate) const CLOSE_ACTION: Key<&'static str> = Key::new("close-action", "ask");
pub(crate) const OPEN_AT_LOGIN: Key<bool> = Key::new("open-at-login", false);
pub(crate) const BACKGROUND_NOTICE_SHOWN: Key<bool> = Key::new("background-notice-shown", false);
pub(super) const MESSAGE_STYLE: &str = "message-style";
pub(crate) const WORDING: Key<Wording> = Key::new("wording", Wording::Matrix);
pub(crate) const OWN_MESSAGES_ON_RIGHT: Key<bool> = Key::new("own-messages-on-right", true);
pub(super) const TAB_TINY_AFTER: &str = "tab-tiny-after";
pub(crate) const TAB_POSITION: Key<TabPosition> = Key::new("tab-position", TabPosition::Top);
pub(crate) const PERFORMANCE_MODE: Key<PerformanceMode> =
    Key::new("performance-mode", PerformanceMode::Automatic);
pub(crate) const TAB_GROUPING: Key<TabGrouping> = Key::new("tab-grouping", TabGrouping::Single);
pub(crate) const MENTION_BADGE_WHEN_MUTED: Key<bool> = Key::new("mention-badge-when-muted", true);
pub(crate) const MEMBER_LIST_SECTIONS: Key<bool> = Key::new("member-list-sections", true);
pub(super) const ROSTER_IDENTITY_COLOUR: &str = "roster-identity-colour";
pub(crate) const ROSTER_RECENCY_TINT: Key<bool> = Key::new("roster-recency-tint", true);
pub(crate) const ROSTER_FRESH_EDGE: Key<bool> = Key::new("roster-fresh-edge", true);
pub(crate) const ROSTER_SPACE_DOT: Key<bool> = Key::new("roster-space-dot", true);
pub(crate) const ROSTER_SPACE_NAME: Key<bool> = Key::new("roster-space-name", false);
pub(crate) const SPACE_RAIL_COLOURS: Key<bool> = Key::new("space-rail-colours", true);
pub(crate) const ROSTER_OPEN_WINDOW_EDGE: Key<bool> = Key::new("roster-open-window-edge", true);
pub(crate) const ROSTER_TYPING_DOTS: Key<bool> = Key::new("roster-typing-dots", true);
pub(crate) const ROSTER_CALL_MARK: Key<bool> = Key::new("roster-call-mark", true);
pub(crate) const ROSTER_LOCK_MARK: Key<bool> = Key::new("roster-lock-mark", false);
pub(crate) const ROSTER_UNREAD_COUNT: Key<bool> = Key::new("roster-unread-count", true);
/// Off by default, as a display name isn't unique.
pub(crate) const GROUP_ACCOUNTS_BY_NAME: Key<bool> = Key::new("group-accounts-by-name", false);
pub(crate) const ACCOUNT_BESIDE_NAME: Key<bool> = Key::new("account-beside-name", false);
pub(crate) const ACCOUNT_GROUPS: ListKey = Key::new("account-groups", &[]);
pub(crate) const ACCOUNTS_KEPT_APART: ListKey = Key::new("accounts-kept-apart", &[]);
pub(crate) const SKIN: Key<&'static str> = Key::new("skin", "breve");
pub(crate) const AVATAR_SIZE_KEY: Key<AvatarSize> = Key::new("picture-size", AvatarSize::Large);
pub(crate) const ACCENT: Key<&'static str> = Key::new("accent", "auto");
pub(crate) const FONT_FAMILY: Key<&'static str> = Key::new("font-family", "system");
pub(crate) const EMOJI_FONT: Key<&'static str> = Key::new("emoji-font", "");
pub(crate) const MOTION_ENABLED: Key<bool> = Key::new("motion-enabled", true);
pub(crate) const ANIMATE_AVATARS: Key<bool> = Key::new("animate-avatars", true);
pub(crate) const PRESENCE: Key<&'static str> = Key::new("presence", "online");
pub(crate) const PERSONAL_MESSAGE: Key<&'static str> = Key::new("personal-message", "");
pub(crate) const LAST_RUN_VERSION: Key<&'static str> = Key::new("last-run-version", "");
pub(crate) const PROXY_MODE: Key<&'static str> = Key::new("proxy-mode", "system");
/// The HTTP proxy of the "manual" mode, with no user name or password.
pub(crate) const PROXY_URL: Key<&'static str> = Key::new("proxy-address", "");
pub(crate) const STORE_REBUILT_NOTICE: Key<bool> = Key::new("store-rebuilt-notice", false);
