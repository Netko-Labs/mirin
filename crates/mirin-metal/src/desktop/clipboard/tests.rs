use super::*;

#[test]
fn valid_png_survives_both_directions_without_reencoding() {
    let bytes = test_image();
    let encoded = STANDARD.encode(&bytes);
    let op = Operation::WriteImage {
        png: encoded.clone(),
    };
    let Transfer::WriteImage(image) = prepare(op).unwrap() else {
        panic!("wrong clipboard operation")
    };
    assert_eq!(bytes, image);
    assert_eq!(
        reply(Format::Png, Some(image)),
        Ok(Payload::Text(Some(encoded)))
    );
    assert_eq!(reply(Format::Png, None), Ok(Payload::Text(None)));
}

#[test]
fn invalid_or_oversized_data_never_reaches_a_pasteboard() {
    let valid = test_image();
    let mut corrupt = valid.clone();
    corrupt[45] ^= 1;
    let mut trailing = valid.clone();
    trailing.extend_from_slice(b"tail");
    for image in [
        corrupt,
        trailing,
        valid[..valid.len() - 1].to_vec(),
        vec![0; MAX_PNG + 1],
    ] {
        let op = Operation::WriteImage {
            png: STANDARD.encode(&image),
        };
        assert!(matches!(prepare(op), Err(DesktopError::Invalid)));
        assert_eq!(reply(Format::Png, Some(image)), Err(DesktopError::Failed));
    }
    let png = format!("{}\n", STANDARD.encode(&valid));
    assert!(matches!(
        prepare(Operation::WriteImage { png }),
        Err(DesktopError::Invalid)
    ));
    for html in ["", "a\0", &"é".repeat(MAX_TEXT / 2 + 1)] {
        let op = Operation::WriteHtml {
            html: html.into(),
            text: "text".into(),
        };
        assert!(matches!(prepare(op), Err(DesktopError::Invalid)));
        assert_eq!(
            reply(Format::Html, Some(html.as_bytes().to_vec())),
            Err(DesktopError::Failed)
        );
    }
    assert_eq!(
        reply(Format::Html, Some(vec![255])),
        Err(DesktopError::Failed)
    );
    assert_eq!(reply(Format::Html, None), Ok(Payload::Text(None)));
}

#[test]
fn wire_requires_both_html_and_its_fallback() {
    let parse = serde_json::from_str::<Operation>;
    assert!(parse(r#"{"op":"writeHtml","html":"<div/>"}"#).is_err());
    assert!(parse(r#"{"op":"readImage","png":""}"#).is_err());
    assert!(parse(r#"{"op":"writeImage","png":[0,1]}"#).is_err());
    let op = parse(r#"{"op":"writeHtml","html":"<i/>","text":"\u0000"}"#).unwrap();
    assert!(matches!(prepare(op), Err(DesktopError::Invalid)));
    let op = parse(r#"{"op":"writeHtml","html":"<i/>","text":""}"#).unwrap();
    assert!(matches!(prepare(op), Ok(Transfer::WriteHtml { .. })));
}
