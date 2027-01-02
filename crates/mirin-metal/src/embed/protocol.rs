//! The embed protocol, version 1: what a producer (a browser engine's Ozone
//! platform, a video decoder, a stand-in) and the host say over the embed's
//! socket. `docs/metal.md`, "Embedded surfaces", is its specification; a
//! producer in another language implements it from there.
//!
//! On Linux, a `SOCK_SEQPACKET` Unix socket the producer listens on: one message per
//! packet, little-endian, a `u32` kind first and the fields after it in
//! order, with no padding. A `frame` carries the buffer's descriptor as an
//! `SCM_RIGHTS` file descriptor. On macOS, `macos.rs` reads length-prefixed
//! messages for Mach port negotiation, inline JPEG fallback and input.

/// The version a `hello` names.
pub(crate) const VERSION: u32 = 1;

/// The most bytes a message takes, ancillary data aside.
pub(crate) const MAX_MESSAGE: usize = 160;

/// What a producer sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FromProducer {
    /// `1`: the producer's protocol version, first.
    Hello { version: u32 },
    /// `2`: a finished frame in `buffer`, whose descriptor comes with it. A
    /// buffer id names one buffer for the connection's life: the producer
    /// retires it before the id could mean another.
    Frame(FrameInfo),
    /// `3`: `buffer` will not be sent again; the host forgets its import.
    Retire { buffer: u64 },
    /// `4`: the pointer's shape over the embed, one of `cursors` (an
    /// unknown one is the arrow).
    Cursor { cursor: u32 },
    /// `5`: whether what has the keyboard in the embed takes text (a text
    /// field), and where its caret is: logical pixels from the embed's top
    /// left. While it does, the host gives the embed the window's input
    /// method: compositions come as `compose`, finished text as `commit`.
    TextInput(TextInput),
    /// `6`: the producer copied: it offers `selection` (`SELECTION_*`) whole,
    /// in the descriptor that comes with it (a file of entries, each a
    /// `u32` length and a MIME type, then a `u32` length and its bytes;
    /// `clipboard::parse_offer`). `hint` bit 1: don't keep it (a password; a
    /// clipboard history skips it).
    ClipboardOffer { selection: u32, hint: u32 },
    /// `7`: the producer pastes: write `selection`'s `mime` (as the producer
    /// names it; `text/plain` takes the owner's own spelling of text) into the
    /// pipe whose writing end comes with it, and close it; closed at once
    /// with nothing written when there is none.
    ClipboardRead { selection: u32, mime: MimeValue },
    /// `8`: write `selection`'s MIME types, one per line, into the pipe whose
    /// writing end comes with it, and close it.
    ClipboardTypes { selection: u32 },
}

/// `selection`, in the clipboard messages: what copy and paste use.
pub(crate) const SELECTION_CLIPBOARD: u32 = 0;
/// `selection`: the primary selection (selected text, the middle button).
pub(crate) const SELECTION_PRIMARY: u32 = 1;

/// The bytes a `clipboardRead` message gives its MIME type.
pub(crate) const MIME_BYTES: usize = 128;

/// A MIME type within `MIME_BYTES`, padded with zeros.
pub(crate) type MimeValue = Padded<MIME_BYTES>;

/// A `textInput` message's fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextInput {
    pub enabled: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The pointer shapes a `cursor` message names, as CSS's `cursor` values.
pub(crate) mod cursors {
    // 0 is the default arrow, and so is any shape this host does not know.
    pub(crate) const POINTER: u32 = 1;
    pub(crate) const TEXT: u32 = 2;
    pub(crate) const CROSSHAIR: u32 = 3;
    pub(crate) const GRAB: u32 = 4;
    pub(crate) const GRABBING: u32 = 5;
    pub(crate) const NOT_ALLOWED: u32 = 6;
    pub(crate) const EW_RESIZE: u32 = 7;
    pub(crate) const NS_RESIZE: u32 = 8;
    pub(crate) const NESW_RESIZE: u32 = 9;
    pub(crate) const NWSE_RESIZE: u32 = 10;
    pub(crate) const COL_RESIZE: u32 = 11;
    pub(crate) const ROW_RESIZE: u32 = 12;
    pub(crate) const VERTICAL_TEXT: u32 = 13;
    pub(crate) const CONTEXT_MENU: u32 = 14;
    pub(crate) const COPY: u32 = 15;
    pub(crate) const ALIAS: u32 = 16;
}

/// A frame's buffer: its id, its size in pixels and how its pixels lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameInfo {
    pub buffer: u64,
    pub width: u32,
    pub height: u32,
    pub fourcc: u32,
    pub stride: u32,
    pub offset: u32,
    pub modifier: u64,
    /// Counts up by one each frame the producer sends.
    pub sequence: u64,
}

/// What the host sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ToProducer {
    /// `16`: the embed is shown `width` × `height` device pixels at `scale`
    /// device pixels per logical pixel; frames should be that size.
    Configure { width: u32, height: u32, scale: f32 },
    /// `17`: the host no longer reads `buffer`; the producer may draw into it.
    Release { buffer: u64 },
    /// `18`: the pointer, in logical pixels from the embed's top left corner.
    Pointer(Pointer),
    /// `19`: a wheel or touchpad scroll at `x`, `y`, by `dx`, `dy` logical
    /// pixels (positive is right and down, as content moves the other way).
    /// For macOS remote layers, modifiers also carry precision and gesture
    /// phases above the keyboard bits (see `embed/scroll.rs`).
    Scroll {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        modifiers: u32,
    },
    /// `20`: whether the embed has the keyboard.
    Focus { focused: bool },
    /// `21`: frame `sequence` was first painted at `time_ns`
    /// (`CLOCK_MONOTONIC`), in a window whose display refreshes every
    /// `interval_ns` (`0` when the host doesn't know). A producer paces
    /// its frames to it.
    Presented {
        sequence: u64,
        time_ns: u64,
        interval_ns: u32,
    },
    /// `22`: a key went down, came up or repeated while the embed has the
    /// keyboard. `code` is the Linux evdev code (`0` when the host doesn't
    /// know it), and `key` the W3C `KeyboardEvent.key` value ("a", "A",
    /// "Enter", "ArrowLeft", "Unidentified"), sent as `KEY_BYTES` of UTF-8
    /// padded with zeros.
    Key {
        action: KeyAction,
        code: u32,
        modifiers: u32,
        key: KeyValue,
    },
    /// `23`: buffers of `fourcc` can be shown with these DRM format
    /// modifiers (one plane each), so the producer allocates with them
    /// instead of linear ones. Sent when the host connects, before
    /// `configure`, in as many messages as it takes (`MODIFIERS_PER_MESSAGE`
    /// each): each adds to the list.
    Modifiers {
        fourcc: u32,
        modifiers: ModifierList,
    },
    /// `24`: an input method's composition (a dead key, a compose sequence,
    /// an IME's pre-edit) at the caret, shown and not yet typed; `cursor` is
    /// where in it the caret is, in UTF-16 code units. Empty `text` ends the
    /// composition without typing it. `TEXT_BYTES` of UTF-8 padded with
    /// zeros, cut at a character.
    Compose { cursor: u32, text: TextValue },
    /// `25`: text an input method typed, in place of the composition if one
    /// is shown. Longer text comes as several, in order (`text_chunks`).
    Commit { text: TextValue },
    /// `26`: the host keeps the desktop's selections for the producer:
    /// `flags` bit 1 the clipboard, bit 2 the primary selection. Sent when
    /// the host connects, before `configure`; a host that doesn't send it
    /// (an older one) takes no clipboard messages.
    Clipboard { flags: u32 },
    /// `27`: `selection` changed hands: `state` `0` another program's (or the
    /// host's own) now, `1` the producer's offer is published, `2` the
    /// producer's offer couldn't be published (no input to take it with):
    /// the producer keeps it to itself.
    Selection { selection: u32, state: u32 },
    /// `28`: where the embed's top left corner is on the desktop, in logical
    /// pixels from the top left of the primary display, for what the producer
    /// opens in a window of its own (a page's drop-down). Only to a macOS
    /// producer that asked for it (`watchPlace`, `macos.rs`), before the press
    /// or the key that could open something.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Place { x: f32, y: f32 },
}

/// `clipboard` flags.
pub(crate) mod clipboard_flags {
    pub(crate) const CLIPBOARD: u32 = 1;
    pub(crate) const PRIMARY: u32 = 2;
}

/// `selection`'s `state`.
pub(crate) mod selection_state {
    pub(crate) const ANOTHERS: u32 = 0;
    pub(crate) const OURS: u32 = 1;
    pub(crate) const REFUSED: u32 = 2;
}

/// Up to `MODIFIERS_PER_MESSAGE` modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModifierList {
    modifiers: [u64; MODIFIERS_PER_MESSAGE],
    count: usize,
}

impl ModifierList {
    /// The first `MODIFIERS_PER_MESSAGE` of `modifiers`.
    pub(crate) fn new(modifiers: &[u64]) -> Self {
        let count = modifiers.len().min(MODIFIERS_PER_MESSAGE);
        let mut list = [0; MODIFIERS_PER_MESSAGE];
        list[..count].copy_from_slice(&modifiers[..count]);
        Self {
            modifiers: list,
            count,
        }
    }
}

/// The most modifiers one `modifiers` message carries.
pub(crate) const MODIFIERS_PER_MESSAGE: usize = 6;

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum KeyAction {
    Down = 0,
    Up = 1,
    /// Held down: the system's key repeat.
    Repeat = 2,
}

/// The bytes a `key` message gives its value.
pub(crate) const KEY_BYTES: usize = 24;

/// UTF-8 cut to whole characters within `N` bytes, padded with zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Padded<const N: usize>([u8; N]);

impl<const N: usize> Padded<N> {
    /// The text before the padding (an invalid one is empty).
    pub(crate) fn as_str(&self) -> &str {
        let end = self.0.iter().position(|&b| b == 0).unwrap_or(N);
        std::str::from_utf8(&self.0[..end]).unwrap_or("")
    }

    pub(crate) fn new(value: &str) -> Self {
        let end = cut(value, N);
        let mut bytes = [0; N];
        bytes[..end].copy_from_slice(&value.as_bytes()[..end]);
        Self(bytes)
    }
}

/// The longest prefix of `value` of whole characters within `max` bytes.
fn cut(value: &str, max: usize) -> usize {
    let mut end = value.len().min(max);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// A W3C key value cut to whole characters within `KEY_BYTES`.
pub(crate) type KeyValue = Padded<KEY_BYTES>;

/// The bytes a `compose` or `commit` message gives its text.
pub(crate) const TEXT_BYTES: usize = 48;

/// A composition's or a commit's text, within `TEXT_BYTES`.
pub(crate) type TextValue = Padded<TEXT_BYTES>;

/// `text` as `commit` messages' texts, in order, each whole characters.
pub(crate) fn text_chunks(mut text: &str) -> Vec<TextValue> {
    let mut chunks = Vec::new();
    while !text.is_empty() {
        let end = cut(text, TEXT_BYTES).max(text.chars().next().map_or(0, char::len_utf8));
        chunks.push(TextValue::new(&text[..end]));
        text = &text[end..];
    }
    chunks
}

/// A pointer event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pointer {
    pub action: PointerAction,
    /// `1` left, `2` middle, `3` right; `0` for a move.
    pub button: u32,
    pub x: f32,
    pub y: f32,
    pub modifiers: u32,
    /// 1 for a single click, 2 for a double, and so on.
    pub clicks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerAction {
    Move = 0,
    Down = 1,
    Up = 2,
    Leave = 3,
}

/// Modifier bits, as `modifiers` carries them.
pub(crate) mod modifiers {
    pub(crate) const SHIFT: u32 = 1;
    pub(crate) const CONTROL: u32 = 2;
    pub(crate) const ALT: u32 = 4;
    pub(crate) const SUPER: u32 = 8;
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.bytes.split_first_chunk::<4>()?;
        self.bytes = rest;
        Some(u32::from_le_bytes(*head))
    }

    fn u64(&mut self) -> Option<u64> {
        let (head, rest) = self.bytes.split_first_chunk::<8>()?;
        self.bytes = rest;
        Some(u64::from_le_bytes(*head))
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.bytes.split_first_chunk::<N>()?;
        self.bytes = rest;
        Some(*head)
    }

    fn done(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Parses one packet from a producer; `None` for a malformed or unknown one.
pub(crate) fn parse(packet: &[u8]) -> Option<FromProducer> {
    let mut reader = Reader { bytes: packet };
    let message = match reader.u32()? {
        1 => FromProducer::Hello {
            version: reader.u32()?,
        },
        2 => FromProducer::Frame(FrameInfo {
            buffer: reader.u64()?,
            width: reader.u32()?,
            height: reader.u32()?,
            fourcc: reader.u32()?,
            stride: reader.u32()?,
            offset: reader.u32()?,
            modifier: reader.u64()?,
            sequence: reader.u64()?,
        }),
        3 => FromProducer::Retire {
            buffer: reader.u64()?,
        },
        4 => FromProducer::Cursor {
            cursor: reader.u32()?,
        },
        5 => FromProducer::TextInput(TextInput {
            enabled: reader.u32()? != 0,
            x: f32::from_bits(reader.u32()?),
            y: f32::from_bits(reader.u32()?),
            width: f32::from_bits(reader.u32()?),
            height: f32::from_bits(reader.u32()?),
        }),
        6 => FromProducer::ClipboardOffer {
            selection: reader.u32()?,
            hint: reader.u32()?,
        },
        7 => FromProducer::ClipboardRead {
            selection: reader.u32()?,
            mime: Padded(reader.bytes::<MIME_BYTES>()?),
        },
        8 => FromProducer::ClipboardTypes {
            selection: reader.u32()?,
        },
        _ => return None,
    };
    reader.done().then_some(message)
}

/// The packet for `message`.
pub(crate) fn encode(message: &ToProducer) -> Vec<u8> {
    let mut out = Vec::with_capacity(MAX_MESSAGE);
    let u32 = |out: &mut Vec<u8>, value: u32| out.extend_from_slice(&value.to_le_bytes());
    match *message {
        ToProducer::Configure {
            width,
            height,
            scale,
        } => {
            u32(&mut out, 16);
            u32(&mut out, width);
            u32(&mut out, height);
            u32(&mut out, scale.to_bits());
        }
        ToProducer::Release { buffer } => {
            u32(&mut out, 17);
            out.extend_from_slice(&buffer.to_le_bytes());
        }
        ToProducer::Pointer(pointer) => {
            u32(&mut out, 18);
            u32(&mut out, pointer.action as u32);
            u32(&mut out, pointer.button);
            u32(&mut out, pointer.x.to_bits());
            u32(&mut out, pointer.y.to_bits());
            u32(&mut out, pointer.modifiers);
            u32(&mut out, pointer.clicks);
        }
        ToProducer::Scroll {
            x,
            y,
            dx,
            dy,
            modifiers,
        } => {
            u32(&mut out, 19);
            for value in [x, y, dx, dy] {
                u32(&mut out, value.to_bits());
            }
            u32(&mut out, modifiers);
        }
        ToProducer::Focus { focused } => {
            u32(&mut out, 20);
            u32(&mut out, u32::from(focused));
        }
        ToProducer::Presented {
            sequence,
            time_ns,
            interval_ns,
        } => {
            u32(&mut out, 21);
            out.extend_from_slice(&sequence.to_le_bytes());
            out.extend_from_slice(&time_ns.to_le_bytes());
            u32(&mut out, interval_ns);
        }
        ToProducer::Key {
            action,
            code,
            modifiers,
            key,
        } => {
            u32(&mut out, 22);
            u32(&mut out, action as u32);
            u32(&mut out, code);
            u32(&mut out, modifiers);
            out.extend_from_slice(&key.0);
        }
        ToProducer::Modifiers { fourcc, modifiers } => {
            u32(&mut out, 23);
            u32(&mut out, fourcc);
            u32(&mut out, modifiers.count as u32);
            for modifier in &modifiers.modifiers[..modifiers.count] {
                out.extend_from_slice(&modifier.to_le_bytes());
            }
        }
        ToProducer::Compose { cursor, text } => {
            u32(&mut out, 24);
            u32(&mut out, cursor);
            out.extend_from_slice(&text.0);
        }
        ToProducer::Commit { text } => {
            u32(&mut out, 25);
            out.extend_from_slice(&text.0);
        }
        ToProducer::Clipboard { flags } => {
            u32(&mut out, 26);
            u32(&mut out, flags);
        }
        ToProducer::Selection { selection, state } => {
            u32(&mut out, 27);
            u32(&mut out, selection);
            u32(&mut out, state);
        }
        ToProducer::Place { x, y } => {
            u32(&mut out, 28);
            u32(&mut out, x.to_bits());
            u32(&mut out, y.to_bits());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_packet(info: &FrameInfo) -> Vec<u8> {
        let mut out = 2u32.to_le_bytes().to_vec();
        out.extend_from_slice(&info.buffer.to_le_bytes());
        for value in [
            info.width,
            info.height,
            info.fourcc,
            info.stride,
            info.offset,
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&info.modifier.to_le_bytes());
        out.extend_from_slice(&info.sequence.to_le_bytes());
        out
    }

    #[test]
    fn parses_a_frame() {
        let info = FrameInfo {
            buffer: 7,
            width: 1280,
            height: 800,
            fourcc: u32::from_le_bytes(*b"AR24"),
            stride: 5120,
            offset: 0,
            modifier: 0x0200_0000_0000_0001,
            sequence: 42,
        };
        assert_eq!(parse(&frame_packet(&info)), Some(FromProducer::Frame(info)));
    }

    #[test]
    fn parses_the_clipboard_messages_and_encodes_the_answers() {
        let mut offer = 6u32.to_le_bytes().to_vec();
        offer.extend_from_slice(&SELECTION_PRIMARY.to_le_bytes());
        offer.extend_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            parse(&offer),
            Some(FromProducer::ClipboardOffer {
                selection: SELECTION_PRIMARY,
                hint: 1
            })
        );
        let mut read = 7u32.to_le_bytes().to_vec();
        read.extend_from_slice(&SELECTION_CLIPBOARD.to_le_bytes());
        read.extend_from_slice(&MimeValue::new("text/html").0);
        let Some(FromProducer::ClipboardRead { selection, mime }) = parse(&read) else {
            panic!("not a read");
        };
        assert_eq!(
            (selection, mime.as_str()),
            (SELECTION_CLIPBOARD, "text/html")
        );
        // The type's padding is part of the message: cut short, it isn't one.
        assert_eq!(parse(&read[..read.len() - 1]), None);
        let mut types = 8u32.to_le_bytes().to_vec();
        types.extend_from_slice(&SELECTION_CLIPBOARD.to_le_bytes());
        assert_eq!(
            parse(&types),
            Some(FromProducer::ClipboardTypes {
                selection: SELECTION_CLIPBOARD
            })
        );
        let words = |packet: Vec<u8>| -> Vec<u32> {
            packet
                .chunks(4)
                .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
                .collect()
        };
        assert_eq!(words(encode(&ToProducer::Clipboard { flags: 3 })), [26, 3]);
        assert_eq!(
            words(encode(&ToProducer::Selection {
                selection: SELECTION_PRIMARY,
                state: selection_state::REFUSED
            })),
            [27, 1, 2]
        );
        assert!(read.len() <= MAX_MESSAGE);
    }

    #[test]
    fn refuses_short_long_and_unknown_packets() {
        let info = FrameInfo {
            buffer: 1,
            width: 1,
            height: 1,
            fourcc: 0,
            stride: 4,
            offset: 0,
            modifier: 0,
            sequence: 0,
        };
        let packet = frame_packet(&info);
        assert_eq!(parse(&packet[..packet.len() - 1]), None);
        let mut long = packet.clone();
        long.push(0);
        assert_eq!(parse(&long), None);
        assert_eq!(parse(&99u32.to_le_bytes()), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn parses_hello_and_retire() {
        let mut hello = 1u32.to_le_bytes().to_vec();
        hello.extend_from_slice(&VERSION.to_le_bytes());
        assert_eq!(parse(&hello), Some(FromProducer::Hello { version: 1 }));
        let mut retire = 3u32.to_le_bytes().to_vec();
        retire.extend_from_slice(&9u64.to_le_bytes());
        assert_eq!(parse(&retire), Some(FromProducer::Retire { buffer: 9 }));
    }

    #[test]
    fn parses_a_cursor() {
        let mut cursor = 4u32.to_le_bytes().to_vec();
        cursor.extend_from_slice(&super::cursors::TEXT.to_le_bytes());
        assert_eq!(parse(&cursor), Some(FromProducer::Cursor { cursor: 2 }));
        assert_eq!(parse(&4u32.to_le_bytes()), None);
    }

    #[test]
    fn encodes_in_order_without_padding() {
        let packet = encode(&ToProducer::Configure {
            width: 800,
            height: 600,
            scale: 1.5,
        });
        assert_eq!(packet.len(), 16);
        assert_eq!(&packet[..4], &16u32.to_le_bytes());
        assert_eq!(&packet[12..], &1.5f32.to_bits().to_le_bytes());
        let pointer = encode(&ToProducer::Pointer(Pointer {
            action: PointerAction::Down,
            button: 1,
            x: 10.0,
            y: 20.0,
            modifiers: modifiers::SHIFT,
            clicks: 2,
        }));
        assert_eq!(pointer.len(), 28);
        assert!(pointer.len() <= MAX_MESSAGE);
        assert_eq!(encode(&ToProducer::Release { buffer: 3 }).len(), 12);
        assert_eq!(
            encode(&ToProducer::Scroll {
                x: 0.0,
                y: 0.0,
                dx: 0.0,
                dy: 40.0,
                modifiers: 0
            })
            .len(),
            24
        );
        let presented = encode(&ToProducer::Presented {
            sequence: 5,
            time_ns: 1_000,
            interval_ns: 8_333_333,
        });
        assert_eq!(presented.len(), 24);
        assert_eq!(&presented[..4], &21u32.to_le_bytes());
        assert_eq!(&presented[4..12], &5u64.to_le_bytes());
        assert_eq!(&presented[20..], &8_333_333u32.to_le_bytes());
        let key = encode(&ToProducer::Key {
            action: KeyAction::Repeat,
            code: 30,
            modifiers: modifiers::SHIFT,
            key: KeyValue::new("A"),
        });
        assert_eq!(key.len(), 16 + KEY_BYTES);
        assert!(key.len() <= MAX_MESSAGE);
        assert_eq!(&key[..4], &22u32.to_le_bytes());
        assert_eq!(&key[4..8], &2u32.to_le_bytes());
        assert_eq!(&key[16..18], b"A\0");
    }

    #[test]
    fn modifiers_fill_a_message_at_most() {
        let all: Vec<u64> = (1..=9).collect();
        let packet = encode(&ToProducer::Modifiers {
            fourcc: 0x3432_5241,
            modifiers: ModifierList::new(&all),
        });
        assert_eq!(packet.len(), 12 + 8 * MODIFIERS_PER_MESSAGE);
        assert!(packet.len() <= MAX_MESSAGE);
        assert_eq!(&packet[..4], &23u32.to_le_bytes());
        assert_eq!(&packet[8..12], &6u32.to_le_bytes());
        assert_eq!(&packet[12..20], &1u64.to_le_bytes());
        let one = encode(&ToProducer::Modifiers {
            fourcc: 0x3432_5241,
            modifiers: ModifierList::new(&[0]),
        });
        assert_eq!(one.len(), 20);
    }

    #[test]
    fn key_values_are_cut_at_a_character() {
        // 23 bytes of ASCII, then a two-byte character that doesn't fit.
        let value = format!("{}é", "a".repeat(23));
        let cut = KeyValue::new(&value);
        assert_eq!(&cut.0[..23], "a".repeat(23).as_bytes());
        assert_eq!(cut.0[23], 0);
    }

    #[test]
    fn parses_text_input() {
        let mut packet = 5u32.to_le_bytes().to_vec();
        for value in [
            1u32,
            10.5f32.to_bits(),
            20f32.to_bits(),
            1f32.to_bits(),
            18f32.to_bits(),
        ] {
            packet.extend_from_slice(&value.to_le_bytes());
        }
        assert_eq!(
            parse(&packet),
            Some(FromProducer::TextInput(TextInput {
                enabled: true,
                x: 10.5,
                y: 20.0,
                width: 1.0,
                height: 18.0
            }))
        );
        assert_eq!(parse(&packet[..20]), None);
    }

    #[test]
    fn compose_and_commit_fit_a_message() {
        let compose = encode(&ToProducer::Compose {
            cursor: 1,
            text: TextValue::new("´"),
        });
        assert_eq!(compose.len(), 8 + TEXT_BYTES);
        assert!(compose.len() <= MAX_MESSAGE);
        assert_eq!(&compose[..4], &24u32.to_le_bytes());
        assert_eq!(&compose[4..8], &1u32.to_le_bytes());
        assert_eq!(&compose[8..10], "´".as_bytes());
        assert_eq!(compose[10], 0);
        let commit = encode(&ToProducer::Commit {
            text: TextValue::new("é"),
        });
        assert_eq!(commit.len(), 4 + TEXT_BYTES);
        assert_eq!(&commit[..4], &25u32.to_le_bytes());
    }

    #[test]
    fn long_text_commits_in_whole_characters() {
        // 47 bytes of ASCII and a three-byte character: two messages.
        let text = format!("{}漢字", "a".repeat(47));
        let chunks = text_chunks(&text);
        assert_eq!(chunks.len(), 2);
        assert_eq!(&chunks[0].0[..47], "a".repeat(47).as_bytes());
        assert_eq!(chunks[0].0[47], 0);
        assert_eq!(&chunks[1].0[..6], "漢字".as_bytes());
        assert!(text_chunks("").is_empty());
    }
}
