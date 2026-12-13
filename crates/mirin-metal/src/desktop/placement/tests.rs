use super::*;
use crate::DesktopRequest;
use serde_json::{json, Value};

fn parse(bounds: Value) -> Result<Operation, DesktopError> {
    let request = json!({"desktop":{"op":"setWindowBounds","id":1,"bounds":bounds}});
    DesktopRequest::parse(&request.to_string()).unwrap().op
}

#[test]
fn only_accept_named_finite_bounds_with_a_safe_display_id() {
    let good = json!({"displayId":0,"x":-60.5,"y":90.0,"width":800.0,"height":600.0});
    let Operation::SetWindowBounds { bounds } = parse(good.clone()).unwrap() else {
        panic!("missing placement")
    };
    assert_eq!(serde_json::to_value(Payload::Frame(bounds)).unwrap(), good);
    for (key, value) in [
        ("displayId", json!(MAX_ID + 1)),
        ("displayId", json!(-1)),
        ("displayId", json!(1.25)),
        ("width", json!(0)),
        ("width", json!("600")),
        ("height", json!(16385)),
        ("x", json!(-1_000_001)),
        ("y", json!(1_000_001)),
        ("extra", json!(true)),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert_eq!(parse(bad), Err(DesktopError::Invalid), "{key}");
    }
    for bad in [
        json!([0, 0, 0, 800, 600]),
        json!({"displayId":1}),
        json!(null),
    ] {
        assert_eq!(parse(bad), Err(DesktopError::Invalid));
    }
    let duplicate = r#"{"desktop":{"op":"setWindowBounds","id":1,"bounds":{"displayId":1,"x":0,"x":10,"y":40,"width":800,"height":600}}}"#;
    assert_eq!(
        DesktopRequest::parse(duplicate).unwrap().op,
        Err(DesktopError::Invalid)
    );
}

#[test]
fn a_missing_monitor_and_oversized_frame_fit_the_new_work_area() {
    let screen = Rect {
        x: -1200.,
        y: -600.,
        width: 1200.,
        height: 900.,
    };
    let work = Rect {
        x: -1160.,
        y: -572.,
        width: 1160.,
        height: 820.,
    };
    let requested = Frame {
        display_id: 99,
        bounds: Rect {
            x: 2200.,
            y: -400.,
            width: 800.,
            height: 1000.,
        },
    };
    let placed = requested.fit(2, screen, work).unwrap();
    assert_eq!(placed.display_id, 2);
    assert_eq!(
        placed.bounds,
        Rect {
            x: 400.,
            y: 28.,
            width: 800.,
            height: 820.
        }
    );
    assert_eq!(placed.fit(2, screen, work).unwrap(), placed);
}
