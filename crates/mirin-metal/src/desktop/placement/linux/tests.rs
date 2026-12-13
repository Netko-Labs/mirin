use super::*;

fn frame(x: f32, width: f32) -> Rect {
    Rect {
        x,
        y: 14.0,
        width,
        height: 180.0,
    }
}

#[test]
fn dimensions_use_device_pixels_with_frame_extents_removed_once() {
    assert_eq!(
        geometry(frame(-20.0, 300.0), 1.5, [2, 4, 22, 3]),
        Ok((-30, 21, 444, 245))
    );
    assert_eq!(
        geometry(frame(10.0, 400.0), 1.0, [0; 4]),
        Ok((10, 14, 400, 180))
    );
}

#[test]
fn invalid_coordinates_or_sizes_cannot_wrap_in_x11_requests() {
    for bounds in [
        frame(16_384.0, 300.0),
        frame(-16_385.0, 300.0),
        frame(0.0, 32_770.0),
        frame(0.0, 2.0),
        frame(f32::NAN, 100.0),
    ] {
        assert_eq!(
            geometry(bounds, 2.0, [2, 2, 20, 2]),
            Err(DesktopError::Invalid)
        );
    }
}

#[test]
fn only_a_missing_extents_property_means_an_undecorated_client() {
    assert_eq!(decode_extents(&GetPropertyReply::default()), Ok([0; 4]));
    let mut reply = GetPropertyReply {
        format: 32,
        type_: AtomEnum::CARDINAL.into(),
        value_len: 4,
        value: [3u32, 4, 22, 1]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect(),
        ..Default::default()
    };
    assert_eq!(decode_extents(&reply), Ok([3, 4, 22, 1]));
    reply.bytes_after = 4;
    assert_eq!(decode_extents(&reply), Err(DesktopError::Unavailable));
    reply.bytes_after = 0;
    reply.format = 16;
    assert_eq!(decode_extents(&reply), Err(DesktopError::Unavailable));
    reply.format = 32;
    reply.value[..4].fill(255);
    assert_eq!(decode_extents(&reply), Err(DesktopError::Unavailable));
}
