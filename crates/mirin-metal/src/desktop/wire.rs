//! Version 1 of the desktop request and reply envelopes.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::display::Display;
use super::placement::Frame;
use super::{menu, popup_menu, shortcuts, tray::TrayOptions};

pub(super) const MAX_ID: u64 = (1 << 53) - 1;

/// A request with an unambiguous driver id. Even malformed operations get
/// a correlated error if their envelope identifies the caller.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopRequest {
    pub(super) id: u64,
    pub(super) op: Result<Operation, DesktopError>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Operation {
    ReadHtml {},
    WriteHtml {
        html: String,
        text: String,
    },
    ReadImage {},
    WriteImage {
        png: String,
    },
    ReadText {},
    WriteText {
        text: String,
    },
    OpenExternal {
        url: String,
    },
    OpenPath {
        path: String,
    },
    RevealPath {
        path: String,
    },
    Displays {},
    WindowBounds {},
    SetWindowBounds {
        #[serde(deserialize_with = "window_bounds")]
        bounds: Frame,
    },
    SetAlwaysOnTop {
        enabled: bool,
    },
    Focus {},
    Minimize {},
    ToggleZoom {},
    ToggleFullScreen {},
    OpenDialog {
        directory: bool,
        multiple: bool,
    },
    SaveDialog {
        directory: String,
        name: String,
    },
    Confirm {
        message: String,
        detail: String,
    },
    IdleSeconds {},
    SetBadge {
        #[serde(deserialize_with = "Deserialize::deserialize")]
        count: Option<u32>,
    },
    NotifyAction {
        title: String,
        body: String,
    },
    Notify {
        title: String,
        body: String,
    },
    PowerMode {},
    PreventIdleSleep {
        enabled: bool,
    },
    SetApplicationMenu {
        #[serde(deserialize_with = "records")]
        menus: Vec<menu::Group>,
    },
    PopupMenu {
        /// The driver's name for it, in the update and close it may send.
        menu: u64,
        #[serde(deserialize_with = "records")]
        items: Vec<popup_menu::Row>,
        #[serde(deserialize_with = "popup_place")]
        at: popup_menu::At,
    },
    UpdatePopupMenu {
        menu: u64,
        #[serde(deserialize_with = "records")]
        items: Vec<popup_menu::Row>,
    },
    ClosePopupMenu {
        menu: u64,
    },
    SetGlobalShortcuts {
        #[serde(deserialize_with = "records")]
        shortcuts: Vec<shortcuts::Shortcut>,
    },
    CaptureScreenshot {},
    ShareWindow {},
    ShareFrame {
        session: u64,
    },
    StopSharing {
        session: u64,
    },
    SetProgress {
        #[serde(deserialize_with = "Deserialize::deserialize")]
        value: Option<f64>,
    },
    SetTray {
        // Clearing the item requires an explicit null.
        #[serde(deserialize_with = "tray_options")]
        tray: Option<TrayOptions>,
    },
}

// A plain serde struct also accepts positional arrays. The desktop
// protocol requires named fields, including inside the request.
struct Record<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Record<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{value::MapAccessDeserializer, MapAccess, Visitor};

        struct Object<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
            type Value = Record<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a desktop object with named fields")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Record)
            }
        }
        d.deserialize_map(Object(std::marker::PhantomData))
    }
}

pub(super) fn records<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    let records = Vec::<Record<T>>::deserialize(d)?;
    Ok(records.into_iter().map(|r| r.0).collect())
}

fn window_bounds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Frame, D::Error> {
    Ok(Record::<Frame>::deserialize(d)?.0)
}

fn popup_place<'de, D: serde::Deserializer<'de>>(d: D) -> Result<popup_menu::At, D::Error> {
    Ok(Record::<popup_menu::At>::deserialize(d)?.0)
}

fn tray_options<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<TrayOptions>, D::Error> {
    Ok(Option::<Record<TrayOptions>>::deserialize(d)?.map(|r| r.0))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    desktop: Request,
}

#[derive(Deserialize)]
struct Request {
    id: u64,
    #[serde(flatten)]
    op: Operation,
}

impl DesktopRequest {
    /// Decode a complete stdin line. Only senders with no valid id cannot
    /// receive an error. Never echo clipboard data or URLs to diagnostics.
    pub fn parse(line: &str) -> Result<Self, String> {
        let (id, op) = match serde_json::from_str::<Envelope>(line) {
            Ok(Envelope { desktop: request }) => (request.id, request.op.validate()),
            Err(_) => {
                #[derive(Deserialize)]
                struct Address {
                    desktop: Id,
                }
                #[derive(Deserialize)]
                struct Id {
                    id: u64,
                }
                let address: Address =
                    serde_json::from_str(line).map_err(|_| "invalid desktop request".to_owned())?;
                (address.desktop.id, Err(DesktopError::Invalid))
            }
        };
        if !(1..=MAX_ID).contains(&id) {
            return Err("invalid desktop request id".into());
        }
        Ok(Self { id, op })
    }
}

pub(crate) fn valid_path(path: &str) -> bool {
    #[cfg(target_os = "windows")]
    if !matches!(Path::new(path).components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
    {
        return false;
    }
    Path::new(path).is_absolute() && !path.contains(char::is_control)
}

impl Operation {
    fn validate(mut self) -> Result<Self, DesktopError> {
        let valid = match &mut self {
            Self::ShareFrame { session } | Self::StopSharing { session } => {
                (1..=MAX_ID).contains(session)
            }
            Self::WriteText { text } => !text.contains('\0'),
            Self::OpenExternal { url } => {
                let parsed = url::Url::parse(url).map_err(|_| DesktopError::Invalid)?;
                if !matches!(parsed.scheme(), "http" | "https")
                    || !parsed.has_host()
                    || !parsed.username().is_empty()
                    || parsed.password().is_some()
                    || url.contains('\\')
                    || url.contains(char::is_control)
                    || url.contains(char::is_whitespace)
                    || !url.split_once("://").is_some_and(|(scheme, rest)| {
                        scheme.eq_ignore_ascii_case(parsed.scheme()) && !rest.starts_with('/')
                    })
                {
                    return Err(DesktopError::Invalid);
                }
                *url = parsed.into();
                true
            }
            Self::OpenPath { path } | Self::RevealPath { path } => valid_path(path),
            Self::SaveDialog { directory, name } => {
                valid_path(directory)
                    && !name.trim().is_empty()
                    && !matches!(name.as_str(), "." | "..")
                    && !name.contains(['/', '\\', ':'])
                    && !name.contains(char::is_control)
            }
            Self::Confirm {
                message: title,
                detail: body,
            }
            | Self::NotifyAction { title, body }
            | Self::Notify { title, body } => {
                !title.trim().is_empty() && !title.contains('\0') && !body.contains('\0')
            }
            Self::SetWindowBounds { bounds } => bounds.valid(),
            Self::SetTray { tray } => tray.as_ref().is_none_or(TrayOptions::valid),
            Self::SetApplicationMenu { menus } => menu::valid(menus),
            Self::PopupMenu { items, at, .. } => popup_menu::valid(items) && at.valid(),
            Self::UpdatePopupMenu { items, .. } => popup_menu::valid(items),
            Self::SetGlobalShortcuts { shortcuts } => shortcuts::valid(shortcuts),
            Self::SetProgress { value } => value.is_none_or(|n| (0.0..=1.0).contains(&n)),
            _ => true,
        };
        valid.then_some(self).ok_or(DesktopError::Invalid)
    }
}

/// The id and either a result or an error. The host adds the event type.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DesktopReply {
    id: u64,
    #[serde(flatten)]
    outcome: Outcome,
}

impl DesktopReply {
    pub(super) fn new(id: u64, result: Result<Payload, DesktopError>) -> Self {
        let outcome = match result {
            Ok(payload) => Outcome::Result(payload),
            Err(error) => Outcome::Error(error),
        };
        Self { id, outcome }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    Result(Payload),
    Error(DesktopError),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(super) enum Payload {
    Done,
    Flag(bool),
    Seconds(u32),
    Text(Option<String>),
    Paths(Option<Vec<String>>),
    Displays(Vec<Display>),
    Frame(Frame),
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    Shortcuts(Vec<shortcuts::BoundShortcut>),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum DesktopError {
    Invalid,
    Unsupported,
    Unavailable,
    Failed,
}
